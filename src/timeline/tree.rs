//! Hierarchical authoring intermediate representation (IR), structured label paths,
//! affine playhead time mapping, and flattening compiler.

use std::any::TypeId;
use std::collections::HashMap;
use std::time::Duration;

use crate::ease::Ease;
use crate::interpolate::Interpolate;
use crate::spring::SpringConfig;
use crate::timeline::builder::{
    AuthoringCommand, TrackBuilder, TypedClipAuthoring, resolve_position,
};
use crate::timeline::clip::{Clip, ClipKind, InstantClipKind, SpannedClipKind, SpringClipEnd};
use crate::timeline::compiled::{AnyCompiledTrack, CompiledTimeline, CompiledTrack};
use crate::timeline::error::TimelineError;
use crate::timeline::keyframe::Keyframe;
use crate::timeline::position::Position;

/// Strongly typed namespaced label path using `::` delimiter syntax.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct LabelPath {
    segments: Vec<String>,
}

impl LabelPath {
    /// Parse a path from delimiter syntax (e.g. `"modal::card::flip"`).
    ///
    /// Rejects empty path strings, leading or trailing delimiters (e.g. `"::intro"`, `"intro::"`),
    /// consecutive delimiters (`"modal::::card"`), and single colons (`"foo:bar"`).
    pub fn parse(s: &str) -> Result<Self, TimelineError> {
        let s = s.trim();
        if s.is_empty() {
            return Err(TimelineError::InvalidLabelPath("empty path string".into()));
        }
        if s.starts_with(':') || s.ends_with(':') || s.contains("::::") {
            return Err(TimelineError::InvalidLabelPath(
                "malformed delimiter usage".into(),
            ));
        }
        let mut segments = Vec::new();
        for seg in s.split("::") {
            if seg.is_empty() || seg.contains(':') {
                return Err(TimelineError::InvalidLabelPath(
                    "empty or invalid segment".into(),
                ));
            }
            segments.push(seg.to_string());
        }
        if segments.is_empty() {
            return Err(TimelineError::InvalidLabelPath(
                "no valid segments found".into(),
            ));
        }
        Ok(Self { segments })
    }

    /// Format as canonical string representation with `::` delimiter.
    #[inline]
    pub fn as_str(&self) -> String {
        self.segments.join("::")
    }

    /// Access the underlying path segments.
    #[inline]
    pub fn segments(&self) -> &[String] {
        &self.segments
    }

    /// Append a single child segment to this path.
    ///
    /// # Errors
    /// Returns `TimelineError::InvalidLabelPath` if `child` is empty or contains `:` delimiters.
    pub fn join(&self, child: &str) -> Result<Self, TimelineError> {
        let child = child.trim();
        if child.is_empty() || child.contains(':') {
            return Err(TimelineError::InvalidLabelPath(
                "invalid child segment".into(),
            ));
        }
        let mut segments = self.segments.clone();
        segments.push(child.to_string());
        Ok(Self { segments })
    }

    /// Join another `LabelPath` onto the end of this path.
    pub fn join_path(&self, other: &LabelPath) -> Self {
        let mut segments = self.segments.clone();
        segments.extend(other.segments.iter().cloned());
        Self { segments }
    }
}

impl std::fmt::Display for LabelPath {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.as_str())
    }
}

impl std::str::FromStr for LabelPath {
    type Err = TimelineError;

    #[inline]
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::parse(s)
    }
}

/// Type-erased track node in the hierarchical authoring IR.
pub trait AnyTrackNode: Send + Sync + std::fmt::Debug {
    /// Return the name of this track channel within its scope.
    fn name(&self) -> &str;
    /// Clone this erased track node into a heap box.
    fn clone_box(&self) -> Box<dyn AnyTrackNode>;
    /// Return the `TypeId` of the track's channel type.
    fn track_type_id(&self) -> TypeId;
    /// Return the name of the track's channel type.
    fn track_type_name(&self) -> &'static str;
    /// Compile the track locally within its parent sub-timeline scope.
    fn compile_local(
        &self,
        labels: &HashMap<String, Duration>,
    ) -> Result<Box<dyn AnyCompiledTrack>, TimelineError>;
    /// Transform and compile this track's clips into root coordinates and append them to the collector.
    fn compile_into_collector(
        &self,
        labels: &HashMap<String, Duration>,
        target_name: &str,
        s_eff: f64,
        t_eff: Duration,
        collector: &mut TrackCollectorMap,
    ) -> Result<(), TimelineError>;
    /// Downcast to concrete type reference.
    fn as_any(&self) -> &dyn std::any::Any;
    /// Downcast to concrete type mutable reference.
    fn as_any_mut(&mut self) -> &mut dyn std::any::Any;
    /// Return the number of authored commands.
    fn command_count(&self) -> usize;
    /// Append an authored command.
    fn add_command(&mut self, cmd: AuthoringCommand);
    /// Insert an authored command at a specific position.
    fn insert_command(&mut self, index: usize, cmd: AuthoringCommand);
    /// Remove an authored command by index.
    fn remove_command(&mut self, index: usize) -> Result<(), TimelineError>;
    /// Get reference to authored command by index.
    fn get_command(&self, index: usize) -> Option<&AuthoringCommand>;
}

impl Clone for Box<dyn AnyTrackNode> {
    fn clone(&self) -> Self {
        self.clone_box()
    }
}

/// Strongly typed track node holding authored commands for a specific channel type `T`.
pub struct TrackNode<T: Interpolate + Send + Sync + 'static> {
    /// Track name.
    pub name: String,
    /// Pre-roll initial value.
    pub initial_value: T,
    /// Authored clip commands.
    pub commands: Vec<AuthoringCommand>,
}

impl<T: Interpolate + Send + Sync + 'static> std::fmt::Debug for TrackNode<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TrackNode")
            .field("name", &self.name)
            .field("command_count", &self.commands.len())
            .finish()
    }
}

impl<T: Interpolate + Send + Sync + 'static> Clone for TrackNode<T> {
    fn clone(&self) -> Self {
        Self {
            name: self.name.clone(),
            initial_value: self.initial_value.clone(),
            commands: self.commands.clone(),
        }
    }
}

impl<T: Interpolate + Send + Sync + 'static> AnyTrackNode for TrackNode<T> {
    fn name(&self) -> &str {
        &self.name
    }

    fn clone_box(&self) -> Box<dyn AnyTrackNode> {
        Box::new(self.clone())
    }

    fn track_type_id(&self) -> TypeId {
        TypeId::of::<T>()
    }

    fn track_type_name(&self) -> &'static str {
        std::any::type_name::<T>()
    }

    fn compile_local(
        &self,
        labels: &HashMap<String, Duration>,
    ) -> Result<Box<dyn AnyCompiledTrack>, TimelineError> {
        let mut clips: Vec<Clip<T>> = Vec::new();
        let mut recent_clip: Option<(Duration, Duration)> = None;
        let mut track_duration = Duration::ZERO;
        let mut next_id = 0;

        for cmd in &self.commands {
            if let AuthoringCommand::Clip(authoring_box) = cmd {
                let mut authoring = authoring_box.clone();
                authoring.resolve_duration();
                authoring.validate()?;

                let start_time =
                    resolve_position(authoring.position(), labels, recent_clip, track_duration)?;
                let duration = authoring.duration();
                let end_time = start_time + duration;

                recent_clip = Some((start_time, duration));
                if end_time > track_duration {
                    track_duration = end_time;
                }

                let clip_id = next_id;
                next_id += 1;

                let built_box = authoring.build_clip(clip_id, start_time);
                let clip = *built_box
                    .downcast::<Clip<T>>()
                    .expect("downcast to typed clip");
                clips.push(clip);
            }
        }

        // Sort clips deterministically by start_time, breaking ties by insertion ID
        clips.sort_by(|a, b| a.start_time.cmp(&b.start_time).then(a.id.cmp(&b.id)));

        // Validate non-overlapping intervals for spanned clips on this track
        let mut prev_spanned: Option<&Clip<T>> = None;
        for curr in &clips {
            if curr.is_spanned() {
                if let Some(prev) = prev_spanned {
                    if curr.start_time < prev.end_time() {
                        return Err(TimelineError::TrackIntervalOverlap {
                            track: self.name.clone(),
                            start1: prev.start_time,
                            end1: prev.end_time(),
                            start2: curr.start_time,
                            end2: curr.end_time(),
                        });
                    }
                    if curr.end_time() > prev.end_time() {
                        prev_spanned = Some(curr);
                    }
                } else {
                    prev_spanned = Some(curr);
                }
            }
        }

        let compiled = CompiledTrack::new(
            self.name.clone(),
            self.initial_value.clone(),
            clips,
            track_duration,
        );
        Ok(Box::new(compiled))
    }

    fn compile_into_collector(
        &self,
        labels: &HashMap<String, Duration>,
        target_name: &str,
        s_eff: f64,
        t_eff: Duration,
        collector: &mut TrackCollectorMap,
    ) -> Result<(), TimelineError> {
        let local_compiled_box = self.compile_local(labels)?;
        let local_track = local_compiled_box
            .as_any()
            .downcast_ref::<CompiledTrack<T>>()
            .expect("downcast local track");

        let entry = collector.get_or_create_typed::<T>(target_name, self.initial_value.clone())?;

        for c in local_track.clips() {
            // Affine time translation into root coordinates:
            // t_root = T_eff + t_local / S_eff
            let t_root_start = t_eff + Duration::from_secs_f64(c.start_time.as_secs_f64() / s_eff);
            let d_root = if c.is_instant() {
                Duration::ZERO
            } else {
                Duration::from_secs_f64(c.duration.as_secs_f64() / s_eff)
            };

            let transformed_kind = match &c.kind {
                ClipKind::Instant(InstantClipKind::Set { value }) => {
                    ClipKind::Instant(InstantClipKind::Set {
                        value: value.clone(),
                    })
                }
                ClipKind::Spanned(SpannedClipKind::Tween { from, to, ease }) => {
                    ClipKind::Spanned(SpannedClipKind::Tween {
                        from: from.clone(),
                        to: to.clone(),
                        ease: *ease,
                    })
                }
                ClipKind::Spanned(SpannedClipKind::Hold { value }) => {
                    ClipKind::Spanned(SpannedClipKind::Hold {
                        value: value.clone(),
                    })
                }
                ClipKind::Spanned(SpannedClipKind::Keyframes { keyframes }) => {
                    ClipKind::Spanned(SpannedClipKind::Keyframes {
                        keyframes: keyframes.clone(),
                    })
                }
                ClipKind::Spanned(SpannedClipKind::Spring {
                    from,
                    to,
                    config,
                    end_policy,
                }) => {
                    let mut scaled_config = *config;
                    // In scaled time, stiffness scales with s^2 and damping with s
                    scaled_config.stiffness *= s_eff * s_eff;
                    scaled_config.damping *= s_eff;

                    let scaled_end = match end_policy {
                        SpringClipEnd::Fixed(d) => {
                            SpringClipEnd::Fixed(Duration::from_secs_f64(d.as_secs_f64() / s_eff))
                        }
                        SpringClipEnd::Settled {
                            position_epsilon,
                            velocity_epsilon,
                        } => SpringClipEnd::Settled {
                            position_epsilon: *position_epsilon,
                            velocity_epsilon: *velocity_epsilon,
                        },
                    };

                    ClipKind::Spanned(SpannedClipKind::Spring {
                        from: from.clone(),
                        to: to.clone(),
                        config: scaled_config,
                        end_policy: scaled_end,
                    })
                }
            };

            entry.clips.push(Clip {
                id: c.id,
                start_time: t_root_start,
                duration: d_root,
                kind: transformed_kind,
            });
        }

        Ok(())
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
        self
    }

    fn command_count(&self) -> usize {
        self.commands.len()
    }

    fn add_command(&mut self, cmd: AuthoringCommand) {
        self.commands.push(cmd);
    }

    fn insert_command(&mut self, index: usize, cmd: AuthoringCommand) {
        if index <= self.commands.len() {
            self.commands.insert(index, cmd);
        } else {
            self.commands.push(cmd);
        }
    }

    fn remove_command(&mut self, index: usize) -> Result<(), TimelineError> {
        if index < self.commands.len() {
            self.commands.remove(index);
            Ok(())
        } else {
            Err(TimelineError::InvalidPosition(format!(
                "clip command index {index} out of bounds"
            )))
        }
    }

    fn get_command(&self, index: usize) -> Option<&AuthoringCommand> {
        self.commands.get(index)
    }
}

/// Node in the authoring timeline graph tree.
#[derive(Debug, Clone)]
pub enum TimelineNode {
    /// A track containing clips targeting a specific channel.
    Track(Box<dyn AnyTrackNode>),
    /// A nested sub-timeline with its own local coordinate space and children.
    SubTimeline(SubTimelineNode),
}

/// Structural definition of a nested sub-timeline node in the IR.
#[derive(Debug, Clone)]
pub struct SubTimelineNode {
    /// Node identifier name within its parent scope.
    pub name: String,
    /// Placement position in parent timeline coordinates.
    pub position: Position,
    /// Local time dilation factor (speed multiplier, strictly > 0.0).
    pub time_scale: f64,
    /// Finite repeat count ($R \ge 0$).
    pub repeat_count: usize,
    /// Inter-cycle delay between repetitions ($\delta_r \ge 0$).
    pub repeat_delay: Duration,
    /// Child nodes (tracks and nested sub-timelines).
    pub children: Vec<TimelineNode>,
    /// Local labels registered within this sub-timeline scope.
    pub labels: HashMap<String, Position>,
}

/// Complete hierarchical authoring IR tree.
#[derive(Debug, Clone)]
pub struct TimelineTreeIr {
    /// Root nodes comprising the top-level timeline.
    pub root_nodes: Vec<TimelineNode>,
    /// Root-level label dictionary.
    pub root_labels: HashMap<String, Position>,
}

impl TimelineTreeIr {
    /// Compiles this authoring IR tree into an immutable execution snapshot at epoch 1.
    pub fn compile(&self) -> Result<CompiledTimelineSnapshot, TimelineError> {
        self.compile_with_epoch(1)
    }

    /// Compiles this authoring IR tree into an immutable execution snapshot with explicit `epoch`.
    pub fn compile_with_epoch(
        &self,
        epoch: u64,
    ) -> Result<CompiledTimelineSnapshot, TimelineError> {
        compile_ir_to_snapshot_with_epoch(self.clone(), epoch)
    }
}

/// Declarative builder for hierarchical multi-track timeline graphs.
pub struct TimelineTreeBuilder {
    nodes: Vec<TimelineNode>,
    labels: HashMap<String, Position>,
}

impl Default for TimelineTreeBuilder {
    fn default() -> Self {
        Self::new()
    }
}

impl TimelineTreeBuilder {
    /// Create a new empty hierarchical timeline builder.
    pub fn new() -> Self {
        Self {
            nodes: Vec::new(),
            labels: HashMap::new(),
        }
    }

    /// Appends a typed track directly to the root timeline level.
    pub fn track<T: Interpolate + Send + Sync + 'static>(
        &mut self,
        name: impl Into<String>,
        initial_value: T,
        init: impl FnOnce(&mut TrackBuilder<T>),
    ) -> &mut Self {
        let name_str = name.into();
        let mut tb = crate::timeline::builder::TimelineBuilder::new();
        tb.set_initial_value(name_str.clone(), initial_value.clone());
        let mut track_builder =
            TrackBuilder::new(&mut tb, name_str.clone(), Some(initial_value.clone()));
        init(&mut track_builder);
        let track_node = TrackNode {
            name: name_str,
            initial_value,
            commands: tb.commands,
        };
        self.nodes.push(TimelineNode::Track(Box::new(track_node)));
        self
    }

    /// Declares a nested sub-timeline with its own local builder.
    pub fn sub_timeline(
        &mut self,
        name: impl Into<String>,
        position: Position,
        init: impl FnOnce(&mut SubTimelineBuilder),
    ) -> &mut Self {
        let name_str = name.into();
        let mut builder = SubTimelineBuilder::new(name_str, position);
        init(&mut builder);
        let sub_node = builder.build_node();
        self.nodes.push(TimelineNode::SubTimeline(sub_node));
        self
    }

    /// Directly appends a pre-built sub-timeline node to the root timeline level.
    pub fn add_sub_timeline_node(&mut self, node: SubTimelineNode) -> &mut Self {
        self.nodes.push(TimelineNode::SubTimeline(node));
        self
    }

    /// Adds a named label at the root timeline level.
    pub fn add_label(&mut self, name: impl Into<String>, position: Position) -> &mut Self {
        self.labels.insert(name.into(), position);
        self
    }

    /// Alias for [`add_label`](Self::add_label).
    #[inline]
    pub fn label(&mut self, name: impl Into<String>, position: impl Into<Position>) -> &mut Self {
        self.add_label(name, position.into())
    }

    /// Explicitly sets an initial value for a track.
    pub fn set_initial_value<T: Interpolate + Send + Sync + 'static>(
        &mut self,
        track: impl Into<String>,
        value: T,
    ) -> &mut Self {
        set_initial_value_in_nodes(&mut self.nodes, track, value);
        self
    }

    /// Scopes clip authoring to a typed track without requiring an initial value up front if one was already set or can be inferred.
    pub fn raw_track<T: Interpolate + Send + Sync + 'static>(
        &mut self,
        name: impl Into<String>,
        f: impl FnOnce(&mut TrackBuilder<T>),
    ) -> &mut Self {
        raw_track_in_nodes(&mut self.nodes, name, f);
        self
    }

    /// Adds a continuous `Tween` clip interpolating between `from` and `to` over `duration`.
    pub fn tween<T: Interpolate + Send + Sync + 'static>(
        &mut self,
        track: impl Into<String>,
        from: T,
        to: T,
        duration: Duration,
        ease: Ease,
        position: impl Into<Position>,
    ) -> &mut Self {
        let name_str = track.into();
        let authoring = TypedClipAuthoring::new(
            name_str.clone(),
            position.into(),
            duration,
            ClipKind::Spanned(SpannedClipKind::Tween {
                from: from.clone(),
                to,
                ease,
            }),
        );
        append_clip_command_to_nodes(
            &mut self.nodes,
            name_str,
            from,
            AuthoringCommand::Clip(Box::new(authoring)),
        );
        self
    }

    /// Adds an instant `Set` clip updating `track` to `value` at `position`.
    pub fn set<T: Interpolate + Send + Sync + 'static>(
        &mut self,
        track: impl Into<String>,
        value: T,
        position: impl Into<Position>,
    ) -> &mut Self {
        let name_str = track.into();
        let authoring = TypedClipAuthoring::new(
            name_str.clone(),
            position.into(),
            Duration::ZERO,
            ClipKind::Instant(InstantClipKind::Set {
                value: value.clone(),
            }),
        );
        append_clip_command_to_nodes(
            &mut self.nodes,
            name_str,
            value,
            AuthoringCommand::Clip(Box::new(authoring)),
        );
        self
    }

    /// Adds a `Hold` clip maintaining `value` constant over `duration`.
    pub fn hold<T: Interpolate + Send + Sync + 'static>(
        &mut self,
        track: impl Into<String>,
        value: T,
        duration: Duration,
        position: impl Into<Position>,
    ) -> &mut Self {
        let name_str = track.into();
        let authoring = TypedClipAuthoring::new(
            name_str.clone(),
            position.into(),
            duration,
            ClipKind::Spanned(SpannedClipKind::Hold {
                value: value.clone(),
            }),
        );
        append_clip_command_to_nodes(
            &mut self.nodes,
            name_str,
            value,
            AuthoringCommand::Clip(Box::new(authoring)),
        );
        self
    }

    /// Adds a multi-keyframe clip over `duration`.
    pub fn keyframes<T: Interpolate + Send + Sync + 'static>(
        &mut self,
        track: impl Into<String>,
        keyframes: Vec<Keyframe<T>>,
        duration: Duration,
        position: impl Into<Position>,
    ) -> &mut Self {
        let name_str = track.into();
        let initial_val = keyframes
            .first()
            .map(|k| k.value.clone())
            .expect("keyframes must not be empty");
        let authoring = TypedClipAuthoring::new(
            name_str.clone(),
            position.into(),
            duration,
            ClipKind::Spanned(SpannedClipKind::Keyframes { keyframes }),
        );
        append_clip_command_to_nodes(
            &mut self.nodes,
            name_str,
            initial_val,
            AuthoringCommand::Clip(Box::new(authoring)),
        );
        self
    }

    /// Adds a physics spring-driven clip with analytical settle resolution.
    pub fn spring<T: Interpolate + Send + Sync + 'static>(
        &mut self,
        track: impl Into<String>,
        from: T,
        to: T,
        config: SpringConfig,
        end_policy: SpringClipEnd,
        position: impl Into<Position>,
    ) -> &mut Self {
        let name_str = track.into();
        let authoring = TypedClipAuthoring::new(
            name_str.clone(),
            position.into(),
            Duration::ZERO,
            ClipKind::Spanned(SpannedClipKind::Spring {
                from: from.clone(),
                to,
                config,
                end_policy,
            }),
        );
        append_clip_command_to_nodes(
            &mut self.nodes,
            name_str,
            from,
            AuthoringCommand::Clip(Box::new(authoring)),
        );
        self
    }

    /// Builds the validated hierarchical intermediate representation tree.
    ///
    /// # Errors
    /// Returns `TimelineError::InvalidTimeScale` if any sub-timeline specifies `time_scale <= 0.0`.
    pub fn build_ir(self) -> Result<TimelineTreeIr, TimelineError> {
        validate_nodes_time_scale(&self.nodes)?;
        Ok(TimelineTreeIr {
            root_nodes: self.nodes,
            root_labels: self.labels,
        })
    }

    /// Compiles the hierarchical timeline into a flat, immutable `CompiledTimelineSnapshot`.
    pub fn compile(self) -> Result<CompiledTimelineSnapshot, TimelineError> {
        let ir = self.build_ir()?;
        compile_ir_to_snapshot(ir)
    }
}

/// Scoped builder for authoring nested sub-timelines.
pub struct SubTimelineBuilder {
    name: String,
    position: Position,
    time_scale: f64,
    repeat_count: usize,
    repeat_delay: Duration,
    children: Vec<TimelineNode>,
    labels: HashMap<String, Position>,
}

impl SubTimelineBuilder {
    /// Create a new sub-timeline builder with `name` at `position`.
    pub fn new(name: impl Into<String>, position: Position) -> Self {
        Self {
            name: name.into(),
            position,
            time_scale: 1.0,
            repeat_count: 0,
            repeat_delay: Duration::ZERO,
            children: Vec::new(),
            labels: HashMap::new(),
        }
    }

    /// Sets the local time dilation factor (speed multiplier).
    ///
    /// # Errors
    /// Returns `TimelineError::InvalidTimeScale` if `scale <= 0.0` or `NaN`.
    pub fn set_time_scale(&mut self, scale: f64) -> Result<&mut Self, TimelineError> {
        if scale <= 0.0 || scale.is_nan() {
            return Err(TimelineError::InvalidTimeScale(
                "time_scale must be strictly positive (> 0.0)".into(),
            ));
        }
        self.time_scale = scale;
        Ok(self)
    }

    /// Configures finite repetition and cycle delay for this sub-timeline.
    pub fn set_repeat(&mut self, count: usize, delay: Duration) -> &mut Self {
        self.repeat_count = count;
        self.repeat_delay = delay;
        self
    }

    /// Appends a typed track directly to this sub-timeline scope.
    pub fn track<T: Interpolate + Send + Sync + 'static>(
        &mut self,
        name: impl Into<String>,
        initial_value: T,
        init: impl FnOnce(&mut TrackBuilder<T>),
    ) -> &mut Self {
        let name_str = name.into();
        let mut tb = crate::timeline::builder::TimelineBuilder::new();
        tb.set_initial_value(name_str.clone(), initial_value.clone());
        let mut track_builder =
            TrackBuilder::new(&mut tb, name_str.clone(), Some(initial_value.clone()));
        init(&mut track_builder);
        let track_node = TrackNode {
            name: name_str,
            initial_value,
            commands: tb.commands,
        };
        self.children
            .push(TimelineNode::Track(Box::new(track_node)));
        self
    }

    /// Explicitly sets an initial value for a track within this sub-timeline.
    pub fn set_initial_value<T: Interpolate + Send + Sync + 'static>(
        &mut self,
        track: impl Into<String>,
        value: T,
    ) -> &mut Self {
        set_initial_value_in_nodes(&mut self.children, track, value);
        self
    }

    /// Scopes clip authoring to a typed track within this sub-timeline.
    pub fn raw_track<T: Interpolate + Send + Sync + 'static>(
        &mut self,
        name: impl Into<String>,
        f: impl FnOnce(&mut TrackBuilder<T>),
    ) -> &mut Self {
        raw_track_in_nodes(&mut self.children, name, f);
        self
    }

    /// Adds a continuous `Tween` clip within this sub-timeline.
    pub fn tween<T: Interpolate + Send + Sync + 'static>(
        &mut self,
        track: impl Into<String>,
        from: T,
        to: T,
        duration: Duration,
        ease: Ease,
        position: impl Into<Position>,
    ) -> &mut Self {
        let name_str = track.into();
        let authoring = TypedClipAuthoring::new(
            name_str.clone(),
            position.into(),
            duration,
            ClipKind::Spanned(SpannedClipKind::Tween {
                from: from.clone(),
                to,
                ease,
            }),
        );
        append_clip_command_to_nodes(
            &mut self.children,
            name_str,
            from,
            AuthoringCommand::Clip(Box::new(authoring)),
        );
        self
    }

    /// Adds an instant `Set` clip within this sub-timeline.
    pub fn set<T: Interpolate + Send + Sync + 'static>(
        &mut self,
        track: impl Into<String>,
        value: T,
        position: impl Into<Position>,
    ) -> &mut Self {
        let name_str = track.into();
        let authoring = TypedClipAuthoring::new(
            name_str.clone(),
            position.into(),
            Duration::ZERO,
            ClipKind::Instant(InstantClipKind::Set {
                value: value.clone(),
            }),
        );
        append_clip_command_to_nodes(
            &mut self.children,
            name_str,
            value,
            AuthoringCommand::Clip(Box::new(authoring)),
        );
        self
    }

    /// Adds a `Hold` clip within this sub-timeline.
    pub fn hold<T: Interpolate + Send + Sync + 'static>(
        &mut self,
        track: impl Into<String>,
        value: T,
        duration: Duration,
        position: impl Into<Position>,
    ) -> &mut Self {
        let name_str = track.into();
        let authoring = TypedClipAuthoring::new(
            name_str.clone(),
            position.into(),
            duration,
            ClipKind::Spanned(SpannedClipKind::Hold {
                value: value.clone(),
            }),
        );
        append_clip_command_to_nodes(
            &mut self.children,
            name_str,
            value,
            AuthoringCommand::Clip(Box::new(authoring)),
        );
        self
    }

    /// Adds a multi-keyframe clip within this sub-timeline.
    pub fn keyframes<T: Interpolate + Send + Sync + 'static>(
        &mut self,
        track: impl Into<String>,
        keyframes: Vec<Keyframe<T>>,
        duration: Duration,
        position: impl Into<Position>,
    ) -> &mut Self {
        let name_str = track.into();
        let initial_val = keyframes
            .first()
            .map(|k| k.value.clone())
            .expect("keyframes must not be empty");
        let authoring = TypedClipAuthoring::new(
            name_str.clone(),
            position.into(),
            duration,
            ClipKind::Spanned(SpannedClipKind::Keyframes { keyframes }),
        );
        append_clip_command_to_nodes(
            &mut self.children,
            name_str,
            initial_val,
            AuthoringCommand::Clip(Box::new(authoring)),
        );
        self
    }

    /// Adds a physics spring-driven clip within this sub-timeline.
    pub fn spring<T: Interpolate + Send + Sync + 'static>(
        &mut self,
        track: impl Into<String>,
        from: T,
        to: T,
        config: SpringConfig,
        end_policy: SpringClipEnd,
        position: impl Into<Position>,
    ) -> &mut Self {
        let name_str = track.into();
        let authoring = TypedClipAuthoring::new(
            name_str.clone(),
            position.into(),
            Duration::ZERO,
            ClipKind::Spanned(SpannedClipKind::Spring {
                from: from.clone(),
                to,
                config,
                end_policy,
            }),
        );
        append_clip_command_to_nodes(
            &mut self.children,
            name_str,
            from,
            AuthoringCommand::Clip(Box::new(authoring)),
        );
        self
    }

    /// Declares a nested child sub-timeline within this sub-timeline scope.
    pub fn sub_timeline(
        &mut self,
        name: impl Into<String>,
        position: Position,
        init: impl FnOnce(&mut SubTimelineBuilder),
    ) -> &mut Self {
        let name_str = name.into();
        let mut builder = SubTimelineBuilder::new(name_str, position);
        init(&mut builder);
        let sub_node = builder.build_node();
        self.children.push(TimelineNode::SubTimeline(sub_node));
        self
    }

    /// Directly appends a pre-built sub-timeline node into this sub-timeline scope.
    pub fn add_sub_timeline_node(&mut self, node: SubTimelineNode) -> &mut Self {
        self.children.push(TimelineNode::SubTimeline(node));
        self
    }

    /// Adds a named label within this sub-timeline scope.
    pub fn add_label(&mut self, name: impl Into<String>, position: Position) -> &mut Self {
        self.labels.insert(name.into(), position);
        self
    }

    /// Alias for [`add_label`](Self::add_label).
    #[inline]
    pub fn label(&mut self, name: impl Into<String>, position: impl Into<Position>) -> &mut Self {
        self.add_label(name, position.into())
    }

    /// Package this builder into a `SubTimelineNode`.
    pub fn build_node(self) -> SubTimelineNode {
        SubTimelineNode {
            name: self.name,
            position: self.position,
            time_scale: self.time_scale,
            repeat_count: self.repeat_count,
            repeat_delay: self.repeat_delay,
            children: self.children,
            labels: self.labels,
        }
    }
}

fn append_clip_command_to_nodes<T: Interpolate + Send + Sync + 'static>(
    nodes: &mut Vec<TimelineNode>,
    track_name: String,
    initial_val: T,
    cmd: AuthoringCommand,
) {
    for node in nodes.iter_mut() {
        if let TimelineNode::Track(t) = node {
            if t.name() == track_name {
                if let Some(typed) = t.as_any_mut().downcast_mut::<TrackNode<T>>() {
                    typed.commands.push(cmd);
                    return;
                }
            }
        }
    }
    let track_node = TrackNode {
        name: track_name,
        initial_value: initial_val,
        commands: vec![cmd],
    };
    nodes.push(TimelineNode::Track(Box::new(track_node)));
}

fn set_initial_value_in_nodes<T: Interpolate + Send + Sync + 'static>(
    nodes: &mut Vec<TimelineNode>,
    track: impl Into<String>,
    value: T,
) {
    let name_str = track.into();
    for node in nodes.iter_mut() {
        if let TimelineNode::Track(t) = node {
            if t.name() == name_str {
                if let Some(typed) = t.as_any_mut().downcast_mut::<TrackNode<T>>() {
                    typed.initial_value = value;
                    return;
                }
            }
        }
    }
    let track_node = TrackNode {
        name: name_str,
        initial_value: value,
        commands: Vec::new(),
    };
    nodes.push(TimelineNode::Track(Box::new(track_node)));
}

fn raw_track_in_nodes<T: Interpolate + Send + Sync + 'static>(
    nodes: &mut Vec<TimelineNode>,
    name: impl Into<String>,
    f: impl FnOnce(&mut TrackBuilder<T>),
) {
    let name_str = name.into();
    let mut tb = crate::timeline::builder::TimelineBuilder::new();
    let existing_initial = nodes.iter().find_map(|node| {
        if let TimelineNode::Track(t) = node {
            if t.name() == name_str {
                return t
                    .as_any()
                    .downcast_ref::<TrackNode<T>>()
                    .map(|n| n.initial_value.clone());
            }
        }
        None
    });

    if let Some(init) = &existing_initial {
        tb.set_initial_value(name_str.clone(), init.clone());
    }

    let mut track_builder = TrackBuilder::new(&mut tb, name_str.clone(), existing_initial.clone());
    f(&mut track_builder);

    for node in nodes.iter_mut() {
        if let TimelineNode::Track(t) = node {
            if t.name() == name_str {
                if let Some(typed) = t.as_any_mut().downcast_mut::<TrackNode<T>>() {
                    typed.commands.extend(tb.commands);
                    return;
                }
            }
        }
    }

    let initial_val = existing_initial.unwrap_or_else(|| {
        tb.commands
            .iter()
            .find_map(|cmd| {
                if let AuthoringCommand::Clip(c) = cmd {
                    c.as_any()
                        .downcast_ref::<TypedClipAuthoring<T>>()
                        .map(|typed| match &typed.kind {
                            ClipKind::Instant(InstantClipKind::Set { value }) => value.clone(),
                            ClipKind::Spanned(SpannedClipKind::Tween { from, .. }) => from.clone(),
                            ClipKind::Spanned(SpannedClipKind::Hold { value }) => value.clone(),
                            ClipKind::Spanned(SpannedClipKind::Keyframes { keyframes }) => {
                                keyframes.first().unwrap().value.clone()
                            }
                            ClipKind::Spanned(SpannedClipKind::Spring { from, .. }) => from.clone(),
                        })
                } else {
                    None
                }
            })
            .expect("raw_track requires at least one clip or prior set_initial_value")
    });

    let track_node = TrackNode {
        name: name_str,
        initial_value: initial_val,
        commands: tb.commands,
    };
    nodes.push(TimelineNode::Track(Box::new(track_node)));
}

fn validate_nodes_time_scale(nodes: &[TimelineNode]) -> Result<(), TimelineError> {
    for node in nodes {
        if let TimelineNode::SubTimeline(sub) = node {
            if sub.time_scale <= 0.0 || sub.time_scale.is_nan() {
                return Err(TimelineError::InvalidTimeScale(
                    "time_scale must be strictly positive (> 0.0)".into(),
                ));
            }
            validate_nodes_time_scale(&sub.children)?;
        }
    }
    Ok(())
}

/// Flat, immutable compiled execution snapshot of a complete timeline graph.
#[derive(Clone)]
pub struct CompiledTimelineSnapshot {
    /// Monotonically increasing epoch identifier.
    pub epoch: u64,
    /// Resolved root duration of the entire timeline graph.
    pub duration: Duration,
    /// Flat collection of compiled tracks indexed by fully qualified path.
    pub tracks: HashMap<String, Box<dyn AnyCompiledTrack>>,
    /// Flattened label dictionary with structured paths.
    pub labels: HashMap<LabelPath, Duration>,
    /// Stable track names in topological compilation order.
    pub track_names: Vec<String>,
}

impl CompiledTimelineSnapshot {
    /// Total duration of the compiled timeline snapshot across all tracks and labels.
    #[inline]
    pub fn duration(&self) -> Duration {
        self.duration
    }

    /// Monotonically increasing epoch identifier for this snapshot.
    #[inline]
    pub fn epoch(&self) -> u64 {
        self.epoch
    }

    /// Return reference to the structured label dictionary.
    #[inline]
    pub fn labels(&self) -> &HashMap<LabelPath, Duration> {
        &self.labels
    }

    /// Query the absolute root timestamp of a structured label path.
    #[inline]
    pub fn label(&self, path: &LabelPath) -> Option<Duration> {
        self.labels.get(path).copied()
    }

    /// Query the absolute root timestamp of a label by its string path representation.
    #[inline]
    pub fn label_str(&self, path_str: &str) -> Option<Duration> {
        LabelPath::parse(path_str)
            .ok()
            .and_then(|p| self.labels.get(&p).copied())
    }

    /// Return `true` if a track with `name` exists in this snapshot.
    #[inline]
    pub fn has_track(&self, name: &str) -> bool {
        self.tracks.contains_key(name)
    }

    /// Return the total number of tracks in this snapshot.
    #[inline]
    pub fn track_count(&self) -> usize {
        self.tracks.len()
    }

    /// Query a type-erased track reference by qualified name.
    #[inline]
    pub fn any_track(&self, name: &str) -> Option<&dyn AnyCompiledTrack> {
        self.tracks.get(name).map(|b| &**b)
    }

    /// Return track names in insertion order.
    #[inline]
    pub fn track_names(&self) -> &[String] {
        &self.track_names
    }

    /// Query a strongly typed track by qualified name.
    ///
    /// # Errors
    /// Returns `TimelineError::TrackNotFound` if the track name does not exist
    /// or if the channel type `T` does not match the track's compiled type.
    pub fn track<T: Interpolate + 'static>(
        &self,
        name: &str,
    ) -> Result<&CompiledTrack<T>, TimelineError> {
        let boxed = self
            .tracks
            .get(name)
            .ok_or_else(|| TimelineError::TrackNotFound(name.to_string()))?;
        boxed
            .as_any()
            .downcast_ref::<CompiledTrack<T>>()
            .ok_or_else(|| {
                TimelineError::TrackNotFound(format!(
                    "track '{name}' exists but channel type does not match requested type"
                ))
            })
    }

    /// Sample a strongly typed track by qualified name at root playhead `time`.
    #[inline]
    pub fn sample_track<T: Interpolate + 'static>(&self, name: &str, time: Duration) -> Option<T> {
        let track = self.track::<T>(name).ok()?;
        Some(track.sample_at(time))
    }

    /// Sample instantaneous kinematic state for a track by qualified name at timestamp `time`.
    #[inline]
    pub fn sample_kinematic_state(
        &self,
        name: &str,
        time: Duration,
    ) -> Option<crate::physics::state::KinematicState> {
        self.any_track(name)?.sample_kinematic_state(time)
    }

    /// Sample instantaneous position and velocity $(x(t), v(t))$ for a track by qualified name at `time`.
    #[inline]
    pub fn sample_with_velocity_at(&self, name: &str, time: Duration) -> Option<(f64, f64)> {
        self.sample_kinematic_state(name, time)
            .map(|s| (s.position, s.velocity))
    }
}

impl std::fmt::Debug for CompiledTimelineSnapshot {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CompiledTimelineSnapshot")
            .field("epoch", &self.epoch)
            .field("duration", &self.duration)
            .field("track_count", &self.tracks.len())
            .field("label_count", &self.labels.len())
            .field("track_names", &self.track_names)
            .finish()
    }
}

impl From<CompiledTimelineSnapshot> for CompiledTimeline {
    fn from(snapshot: CompiledTimelineSnapshot) -> Self {
        let labels = snapshot
            .labels
            .into_iter()
            .map(|(p, d)| (p.as_str(), d))
            .collect();
        CompiledTimeline {
            tracks: snapshot.tracks,
            labels,
            duration: snapshot.duration,
            track_names: snapshot.track_names,
        }
    }
}

// ---------------------------------------------------------------------------
// Flattening Compiler Implementation
// ---------------------------------------------------------------------------

trait ErasedTrackCollector: Send + Sync {
    fn track_type_id(&self) -> TypeId;
    fn track_type_name(&self) -> &'static str;
    fn compile(self: Box<Self>) -> Result<Box<dyn AnyCompiledTrack>, TimelineError>;
}

struct TypedTrackCollector<T: Interpolate + Send + Sync + 'static> {
    name: String,
    initial_value: Option<T>,
    clips: Vec<Clip<T>>,
}

impl<T: Interpolate + Send + Sync + 'static> ErasedTrackCollector for TypedTrackCollector<T> {
    fn track_type_id(&self) -> TypeId {
        TypeId::of::<T>()
    }

    fn track_type_name(&self) -> &'static str {
        std::any::type_name::<T>()
    }

    fn compile(mut self: Box<Self>) -> Result<Box<dyn AnyCompiledTrack>, TimelineError> {
        // Sort clips deterministically by start_time, breaking ties by insertion ID
        self.clips
            .sort_by(|a, b| a.start_time.cmp(&b.start_time).then(a.id.cmp(&b.id)));

        // Validate non-overlapping intervals for spanned clips on this track
        let mut prev_spanned: Option<&Clip<T>> = None;
        for curr in &self.clips {
            if curr.is_spanned() {
                if let Some(prev) = prev_spanned {
                    if curr.start_time < prev.end_time() {
                        return Err(TimelineError::TrackIntervalOverlap {
                            track: self.name.clone(),
                            start1: prev.start_time,
                            end1: prev.end_time(),
                            start2: curr.start_time,
                            end2: curr.end_time(),
                        });
                    }
                    if curr.end_time() > prev.end_time() {
                        prev_spanned = Some(curr);
                    }
                } else {
                    prev_spanned = Some(curr);
                }
            }
        }

        let track_duration = self
            .clips
            .last()
            .map(|c| c.end_time())
            .unwrap_or(Duration::ZERO);

        let initial_value = match self.initial_value {
            Some(v) => v,
            None => self
                .clips
                .first()
                .map(|c| c.start_value())
                .ok_or(TimelineError::EmptyTimeline)?,
        };

        let compiled = CompiledTrack::new(self.name, initial_value, self.clips, track_duration);
        Ok(Box::new(compiled))
    }
}

/// Collector mapping target channel names to their assembled flat tracks during flattening compilation.
pub struct TrackCollectorMap {
    order: Vec<String>,
    collectors: HashMap<String, Box<dyn ErasedTrackCollector>>,
}

impl TrackCollectorMap {
    fn new() -> Self {
        Self {
            order: Vec::new(),
            collectors: HashMap::new(),
        }
    }

    fn get_or_create_typed<T: Interpolate + Send + Sync + 'static>(
        &mut self,
        name: &str,
        initial_value: T,
    ) -> Result<&mut TypedTrackCollector<T>, TimelineError> {
        if !self.collectors.contains_key(name) {
            let collector = TypedTrackCollector::<T> {
                name: name.to_string(),
                initial_value: Some(initial_value),
                clips: Vec::new(),
            };
            self.order.push(name.to_string());
            self.collectors
                .insert(name.to_string(), Box::new(collector));
        }

        let boxed = self.collectors.get_mut(name).unwrap();
        if boxed.track_type_id() != TypeId::of::<T>() {
            return Err(TimelineError::InvalidPosition(format!(
                "track '{name}' channel type mismatch: expected {}, found {}",
                boxed.track_type_name(),
                std::any::type_name::<T>()
            )));
        }

        let ptr = &mut **boxed as *mut dyn ErasedTrackCollector;
        let typed_ptr = ptr as *mut TypedTrackCollector<T>;
        Ok(unsafe { &mut *typed_ptr })
    }
}

/// Resolved timing information for a sub-timeline node in Phase 1.
#[derive(Debug, Clone)]
struct ResolvedSubTiming {
    offset: Duration,
    span: Duration,
    local_duration: Duration,
    local_labels: HashMap<String, Duration>,
}

fn solve_phase1_sub_timeline(
    sub: &SubTimelineNode,
    parent_labels: &HashMap<String, Duration>,
    parent_recent: Option<(Duration, Duration)>,
    parent_running_duration: Duration,
) -> Result<ResolvedSubTiming, TimelineError> {
    if sub.time_scale <= 0.0 || sub.time_scale.is_nan() {
        return Err(TimelineError::InvalidTimeScale(
            "time_scale must be strictly positive (> 0.0)".into(),
        ));
    }

    // Solve sub-timeline local duration and child timings
    let mut local_running_duration = Duration::ZERO;
    let mut local_labels: HashMap<String, Duration> = HashMap::new();
    let mut local_recent: Option<(Duration, Duration)> = None;

    // First pass: resolve any labels with absolute duration
    for (name, pos) in &sub.labels {
        if let Position::Absolute(d) = pos {
            local_labels.insert(name.clone(), *d);
            if *d > local_running_duration {
                local_running_duration = *d;
            }
        }
    }

    for child in &sub.children {
        match child {
            TimelineNode::Track(track) => {
                let local_compiled = track.compile_local(&local_labels)?;
                let track_dur = local_compiled.duration();
                if track_dur > local_running_duration {
                    local_running_duration = track_dur;
                }
                local_recent = Some((Duration::ZERO, track_dur));
            }
            TimelineNode::SubTimeline(nested) => {
                let nested_timing = solve_phase1_sub_timeline(
                    nested,
                    &local_labels,
                    local_recent,
                    local_running_duration,
                )?;
                let end = nested_timing.offset + nested_timing.span;
                if end > local_running_duration {
                    local_running_duration = end;
                }
                local_recent = Some((nested_timing.offset, nested_timing.span));
            }
        }
    }

    // Second pass: resolve remaining relative labels
    for (name, pos) in &sub.labels {
        if !local_labels.contains_key(name) {
            let label_time =
                resolve_position(pos, &local_labels, local_recent, local_running_duration)?;
            local_labels.insert(name.clone(), label_time);
            if label_time > local_running_duration {
                local_running_duration = label_time;
            }
        }
    }

    let intrinsic_local_duration = local_running_duration;

    // Cyclic repeat expansion:
    // D_total_local = D_local + R * (D_local + delta_r)
    let total_local_duration = if sub.repeat_count > 0 && intrinsic_local_duration > Duration::ZERO
    {
        let cycle_span = intrinsic_local_duration + sub.repeat_delay;
        intrinsic_local_duration
            + Duration::from_secs_f64(sub.repeat_count as f64 * cycle_span.as_secs_f64())
    } else {
        intrinsic_local_duration
    };

    // Project span into parent space: D_parent_span = D_total_local / time_scale
    let parent_span = Duration::from_secs_f64(total_local_duration.as_secs_f64() / sub.time_scale);

    // Resolve offset in parent space
    let offset = resolve_position(
        &sub.position,
        parent_labels,
        parent_recent,
        parent_running_duration,
    )?;

    Ok(ResolvedSubTiming {
        offset,
        span: parent_span,
        local_duration: intrinsic_local_duration,
        local_labels,
    })
}

/// Compile hierarchical IR into flat snapshot with epoch 1.
pub fn compile_ir_to_snapshot(
    ir: TimelineTreeIr,
) -> Result<CompiledTimelineSnapshot, TimelineError> {
    compile_ir_to_snapshot_with_epoch(ir, 1)
}

/// Compile hierarchical IR into flat snapshot with explicit epoch identifier.
pub fn compile_ir_to_snapshot_with_epoch(
    ir: TimelineTreeIr,
    epoch: u64,
) -> Result<CompiledTimelineSnapshot, TimelineError> {
    validate_nodes_time_scale(&ir.root_nodes)?;

    // -----------------------------------------------------------------------
    // Phase 1 (Post-Order Duration Solve):
    // Determine intrinsic durations, child timings, and local offsets.
    // -----------------------------------------------------------------------
    let mut root_running_duration = Duration::ZERO;
    let mut root_labels: HashMap<String, Duration> = HashMap::new();
    let mut root_recent: Option<(Duration, Duration)> = None;
    let mut resolved_sub_timings: Vec<ResolvedSubTiming> = Vec::new();

    // First pass: resolve absolute root labels
    for (name, pos) in &ir.root_labels {
        if let Position::Absolute(d) = pos {
            root_labels.insert(name.clone(), *d);
            if *d > root_running_duration {
                root_running_duration = *d;
            }
        }
    }

    for node in &ir.root_nodes {
        match node {
            TimelineNode::Track(track) => {
                let local_compiled = track.compile_local(&root_labels)?;
                let track_dur = local_compiled.duration();
                if track_dur > root_running_duration {
                    root_running_duration = track_dur;
                }
                root_recent = Some((Duration::ZERO, track_dur));
            }
            TimelineNode::SubTimeline(sub) => {
                let timing = solve_phase1_sub_timeline(
                    sub,
                    &root_labels,
                    root_recent,
                    root_running_duration,
                )?;
                let end = timing.offset + timing.span;
                if end > root_running_duration {
                    root_running_duration = end;
                }
                root_recent = Some((timing.offset, timing.span));
                resolved_sub_timings.push(timing);
            }
        }
    }

    // Second pass: resolve remaining relative root labels
    for (name, pos) in &ir.root_labels {
        if !root_labels.contains_key(name) {
            let label_time =
                resolve_position(pos, &root_labels, root_recent, root_running_duration)?;
            root_labels.insert(name.clone(), label_time);
            if label_time > root_running_duration {
                root_running_duration = label_time;
            }
        }
    }

    // -----------------------------------------------------------------------
    // Phase 2 (Pre-Order Coordinate Flattening):
    // Top-down multi-level affine coordinate folding and clip collection.
    // -----------------------------------------------------------------------
    let mut collector_map = TrackCollectorMap::new();
    let mut compiled_labels: HashMap<LabelPath, Duration> = HashMap::new();

    // Flatten root labels
    for (name, dur) in &root_labels {
        let path = LabelPath::parse(name)?;
        compiled_labels.insert(path, *dur);
    }

    let mut sub_idx = 0;
    for node in &ir.root_nodes {
        match node {
            TimelineNode::Track(track) => {
                track.compile_into_collector(
                    &root_labels,
                    track.name(),
                    1.0,
                    Duration::ZERO,
                    &mut collector_map,
                )?;
            }
            TimelineNode::SubTimeline(sub) => {
                let timing = &resolved_sub_timings[sub_idx];
                sub_idx += 1;

                flatten_sub_timeline(
                    sub,
                    &sub.name,
                    timing.offset,
                    sub.time_scale,
                    timing,
                    &mut collector_map,
                    &mut compiled_labels,
                )?;
            }
        }
    }

    // -----------------------------------------------------------------------
    // Phase 3 (Track Merging & Canonical Sorting):
    // Sort clips, validate non-overlap on each target channel, build tracks.
    // -----------------------------------------------------------------------
    if collector_map.collectors.is_empty() {
        return Err(TimelineError::EmptyTimeline);
    }

    let mut compiled_tracks: HashMap<String, Box<dyn AnyCompiledTrack>> = HashMap::new();
    let mut total_clips = 0;
    let track_names = collector_map.order.clone();

    for name in &track_names {
        let boxed_collector = collector_map.collectors.remove(name).unwrap();
        let compiled_track = boxed_collector.compile()?;
        total_clips += compiled_track.clip_count();
        compiled_tracks.insert(name.clone(), compiled_track);
    }

    if total_clips == 0 {
        return Err(TimelineError::EmptyTimeline);
    }

    // -----------------------------------------------------------------------
    // Phase 4 (Snapshot Sealing):
    // Compute total root duration and package into CompiledTimelineSnapshot.
    // -----------------------------------------------------------------------
    let max_track_dur = compiled_tracks
        .values()
        .map(|t| t.duration())
        .max()
        .unwrap_or(Duration::ZERO);

    let max_label_dur = compiled_labels
        .values()
        .copied()
        .max()
        .unwrap_or(Duration::ZERO);

    let final_duration = root_running_duration.max(max_track_dur).max(max_label_dur);

    Ok(CompiledTimelineSnapshot {
        epoch,
        duration: final_duration,
        tracks: compiled_tracks,
        labels: compiled_labels,
        track_names,
    })
}

fn flatten_sub_timeline(
    sub: &SubTimelineNode,
    prefix: &str,
    parent_t_eff: Duration,
    parent_s_eff: f64,
    timing: &ResolvedSubTiming,
    collector_map: &mut TrackCollectorMap,
    compiled_labels: &mut HashMap<LabelPath, Duration>,
) -> Result<(), TimelineError> {
    // Register local labels in root space (at r = 0 base cycle)
    for (name, local_dur) in &timing.local_labels {
        let full_name = format!("{prefix}::{name}");
        let path = LabelPath::parse(&full_name)?;
        let root_time =
            parent_t_eff + Duration::from_secs_f64(local_dur.as_secs_f64() / parent_s_eff);
        compiled_labels.insert(path, root_time);
    }

    // Recurse through repeat cycles: r in 0..=repeat_count
    for r in 0..=sub.repeat_count {
        let cycle_local_offset = if r > 0 && timing.local_duration > Duration::ZERO {
            let cycle_span = timing.local_duration + sub.repeat_delay;
            Duration::from_secs_f64(r as f64 * cycle_span.as_secs_f64())
        } else {
            Duration::ZERO
        };

        // Root offset for this cycle: parent_t_eff + cycle_local_offset / parent_s_eff
        let cycle_t_eff =
            parent_t_eff + Duration::from_secs_f64(cycle_local_offset.as_secs_f64() / parent_s_eff);

        for child in &sub.children {
            match child {
                TimelineNode::Track(track) => {
                    let target_name = format!("{prefix}::{}", track.name());
                    track.compile_into_collector(
                        &timing.local_labels,
                        &target_name,
                        parent_s_eff,
                        cycle_t_eff,
                        collector_map,
                    )?;
                }
                TimelineNode::SubTimeline(nested) => {
                    let nested_prefix = format!("{prefix}::{}", nested.name);
                    let nested_timing = solve_phase1_sub_timeline(
                        nested,
                        &timing.local_labels,
                        None,
                        timing.local_duration,
                    )?;

                    let nested_t_eff = cycle_t_eff
                        + Duration::from_secs_f64(
                            nested_timing.offset.as_secs_f64() / parent_s_eff,
                        );
                    let nested_s_eff = parent_s_eff * nested.time_scale;

                    flatten_sub_timeline(
                        nested,
                        &nested_prefix,
                        nested_t_eff,
                        nested_s_eff,
                        &nested_timing,
                        collector_map,
                        compiled_labels,
                    )?;
                }
            }
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ease::Ease;
    use crate::timeline::position::Position;
    use std::time::Duration;

    #[test]
    fn test_label_path_parsing_valid_and_invalid() {
        // Valid paths
        let p1 = LabelPath::parse("intro").unwrap();
        assert_eq!(p1.as_str(), "intro");
        assert_eq!(p1.segments(), &["intro"]);

        let p2 = LabelPath::parse("modal::card::flip").unwrap();
        assert_eq!(p2.as_str(), "modal::card::flip");
        assert_eq!(p2.segments(), &["modal", "card", "flip"]);

        let joined = p1.join("apex").unwrap();
        assert_eq!(joined.as_str(), "intro::apex");
        assert_eq!(joined.segments(), &["intro", "apex"]);

        // Invalid paths: empty, delimiters, colon misuse
        assert!(matches!(
            LabelPath::parse(""),
            Err(TimelineError::InvalidLabelPath(_))
        ));
        assert!(matches!(
            LabelPath::parse("::intro"),
            Err(TimelineError::InvalidLabelPath(_))
        ));
        assert!(matches!(
            LabelPath::parse("intro::"),
            Err(TimelineError::InvalidLabelPath(_))
        ));
        assert!(matches!(
            LabelPath::parse("intro:apex"),
            Err(TimelineError::InvalidLabelPath(_))
        ));
        assert!(matches!(
            LabelPath::parse("intro:::apex"),
            Err(TimelineError::InvalidLabelPath(_))
        ));
        assert!(matches!(
            LabelPath::parse("modal::::card"),
            Err(TimelineError::InvalidLabelPath(_))
        ));

        // Join invalid
        assert!(matches!(
            p1.join(""),
            Err(TimelineError::InvalidLabelPath(_))
        ));
        assert!(matches!(
            p1.join("a::b"),
            Err(TimelineError::InvalidLabelPath(_))
        ));
        assert!(matches!(
            p1.join("a:b"),
            Err(TimelineError::InvalidLabelPath(_))
        ));
    }

    #[test]
    fn test_time_scale_positive_validation() {
        let mut builder = SubTimelineBuilder::new("card", Position::Absolute(Duration::ZERO));
        assert!(builder.set_time_scale(0.0).is_err());
        assert!(builder.set_time_scale(-1.5).is_err());
        assert!(builder.set_time_scale(f64::NAN).is_err());
        assert!(builder.set_time_scale(1.25).is_ok());

        let mut tree_builder = TimelineTreeBuilder::new();
        tree_builder.sub_timeline("card", Position::Absolute(Duration::ZERO), |sub| {
            let _ = sub.set_time_scale(0.5);
            sub.track("x", 0.0, |t| {
                t.tween(10.0, Duration::from_millis(500), Ease::Linear);
            });
        });
        assert!(tree_builder.build_ir().is_ok());
    }

    #[test]
    fn test_label_scoping_isolation() {
        let mut builder = TimelineTreeBuilder::new();
        builder.add_label("root_start", Position::Absolute(Duration::ZERO));

        builder.sub_timeline(
            "sub1",
            Position::Absolute(Duration::from_millis(200)),
            |sub| {
                sub.add_label("apex", Position::Absolute(Duration::from_millis(100)));
                sub.track("val", 0.0, |t| {
                    t.tween(50.0, Duration::from_millis(300), Ease::Linear);
                });
            },
        );

        builder.sub_timeline(
            "sub2",
            Position::Absolute(Duration::from_millis(500)),
            |sub| {
                sub.add_label("apex", Position::Absolute(Duration::from_millis(150)));
                sub.track("val", 0.0, |t| {
                    t.tween(100.0, Duration::from_millis(300), Ease::Linear);
                });
            },
        );

        let snapshot = builder.compile().unwrap();

        let path_root = LabelPath::parse("root_start").unwrap();
        let path_sub1 = LabelPath::parse("sub1::apex").unwrap();
        let path_sub2 = LabelPath::parse("sub2::apex").unwrap();

        assert_eq!(snapshot.label(&path_root), Some(Duration::ZERO));
        assert_eq!(snapshot.label(&path_sub1), Some(Duration::from_millis(300))); // 200 + 100
        assert_eq!(snapshot.label(&path_sub2), Some(Duration::from_millis(650))); // 500 + 150
        assert_eq!(
            snapshot.label_str("sub1::apex"),
            Some(Duration::from_millis(300))
        );
        assert_eq!(
            snapshot.label_str("sub2::apex"),
            Some(Duration::from_millis(650))
        );
    }

    #[test]
    fn test_parent_duration_aggregation_with_time_scale() {
        let mut builder = TimelineTreeBuilder::new();

        // sub running at time_scale = 0.5 dilates 400ms duration into 800ms parent span
        builder.sub_timeline(
            "slow",
            Position::Absolute(Duration::from_millis(100)),
            |sub| {
                sub.set_time_scale(0.5).unwrap();
                sub.track("x", 0.0, |t| {
                    t.tween(10.0, Duration::from_millis(400), Ease::Linear);
                });
            },
        );

        let snapshot = builder.compile().unwrap();
        // 100ms offset + 400ms / 0.5 = 900ms total root duration
        assert_eq!(snapshot.duration(), Duration::from_millis(900));
    }

    #[test]
    fn test_multi_level_nested_timeline_authoring_and_sampling() {
        let mut builder = TimelineTreeBuilder::new();

        builder.sub_timeline(
            "outer",
            Position::Absolute(Duration::from_millis(100)),
            |outer| {
                outer.set_time_scale(2.0).unwrap();
                outer.sub_timeline(
                    "inner",
                    Position::Absolute(Duration::from_millis(200)),
                    |inner| {
                        inner.set_time_scale(0.5).unwrap();
                        inner.track("val", 10.0f64, |t| {
                            t.from_to(
                                10.0,
                                50.0,
                                Duration::from_millis(400),
                                Ease::Linear,
                                Position::Absolute(Duration::ZERO),
                            );
                        });
                    },
                );
            },
        );

        let snapshot = builder.compile().unwrap();
        assert!(snapshot.has_track("outer::inner::val"));

        // Effective scale S_eff = 2.0 * 0.5 = 1.0
        // Effective offset T_eff = 100ms + 200ms / 2.0 = 200ms
        // Duration = 400ms / 1.0 = 400ms -> active span in root [200ms, 600ms]
        assert_eq!(snapshot.duration(), Duration::from_millis(600));

        // Sampling pre-roll
        let val_pre = snapshot
            .sample_track::<f64>("outer::inner::val", Duration::from_millis(150))
            .unwrap();
        assert_eq!(val_pre, 10.0);

        // Sampling midpoint: 200ms + 200ms = 400ms -> 50% between 10.0 and 50.0 = 30.0
        let val_mid = snapshot
            .sample_track::<f64>("outer::inner::val", Duration::from_millis(400))
            .unwrap();
        assert!((val_mid - 30.0).abs() < 1e-9);

        // Sampling post-roll
        let val_post = snapshot
            .sample_track::<f64>("outer::inner::val", Duration::from_millis(700))
            .unwrap();
        assert_eq!(val_post, 50.0);
    }

    #[test]
    fn test_sub_timeline_repeat_expansion_and_sampling() {
        let mut builder = TimelineTreeBuilder::new();

        // sub running at time_scale = 1.0, clip duration = 300ms, repeat_count = 1, delay = 100ms
        // cycle 0: [0, 300ms], cycle 1: [400ms, 700ms]
        // Total duration = 300ms + 1 * (300ms + 100ms) = 700ms
        builder.sub_timeline("card", Position::Absolute(Duration::ZERO), |sub| {
            sub.set_repeat(1, Duration::from_millis(100));
            sub.track("alpha", 0.0f64, |t| {
                t.tween(1.0, Duration::from_millis(300), Ease::Linear);
            });
        });

        let snapshot = builder.compile().unwrap();
        assert_eq!(snapshot.duration(), Duration::from_millis(700));

        // Cycle 0 midpoint (150ms) -> 0.5
        let val_c0 = snapshot
            .sample_track::<f64>("card::alpha", Duration::from_millis(150))
            .unwrap();
        assert!((val_c0 - 0.5).abs() < 1e-9);

        // Gap between cycles (350ms) -> forward fill 1.0
        let val_gap = snapshot
            .sample_track::<f64>("card::alpha", Duration::from_millis(350))
            .unwrap();
        assert_eq!(val_gap, 1.0);

        // Cycle 1 midpoint (400ms + 150ms = 550ms) -> 0.5
        let val_c1 = snapshot
            .sample_track::<f64>("card::alpha", Duration::from_millis(550))
            .unwrap();
        assert!((val_c1 - 0.5).abs() < 1e-9);

        // Post-roll (800ms) -> 1.0
        let val_post = snapshot
            .sample_track::<f64>("card::alpha", Duration::from_millis(800))
            .unwrap();
        assert_eq!(val_post, 1.0);
    }

    #[test]
    fn test_empty_timeline_error_rejection() {
        let builder = TimelineTreeBuilder::new();
        assert!(matches!(
            builder.compile(),
            Err(TimelineError::EmptyTimeline)
        ));
    }

    #[test]
    fn test_sub_timeline_overlap_rejection() {
        let mut builder = TimelineTreeBuilder::new();
        builder.sub_timeline("card", Position::Absolute(Duration::ZERO), |sub| {
            sub.track("alpha", 0.0f64, |t| {
                t.from_to(
                    0.0,
                    1.0,
                    Duration::from_millis(500),
                    Ease::Linear,
                    Position::Absolute(Duration::ZERO),
                );
                // Overlaps! [200ms, 700ms) overlaps with [0ms, 500ms)
                t.from_to(
                    0.5,
                    2.0,
                    Duration::from_millis(500),
                    Ease::Linear,
                    Position::Absolute(Duration::from_millis(200)),
                );
            });
        });

        assert!(matches!(
            builder.compile(),
            Err(TimelineError::TrackIntervalOverlap { .. })
        ));
    }

    #[test]
    fn test_snapshot_to_compiled_timeline_conversion() {
        let mut builder = TimelineTreeBuilder::new();
        builder.add_label("start", Position::Absolute(Duration::ZERO));
        builder.track("opacity", 0.0f32, |t| {
            t.tween(1.0, Duration::from_millis(300), Ease::Linear);
        });

        let snapshot = builder.compile().unwrap();
        assert_eq!(snapshot.epoch(), 1);
        assert_eq!(snapshot.track_count(), 1);
        assert_eq!(snapshot.track_names(), &["opacity"]);

        let compiled: CompiledTimeline = snapshot.into();
        assert_eq!(compiled.duration(), Duration::from_millis(300));
        assert_eq!(compiled.label("start"), Some(Duration::ZERO));
        assert!(compiled.has_track("opacity"));
    }

    #[test]
    fn test_tree_ir_inspection() {
        let mut builder = TimelineTreeBuilder::new();
        builder.add_label("root_label", Position::Absolute(Duration::from_millis(50)));
        builder.sub_timeline("sub", Position::Absolute(Duration::ZERO), |sub| {
            let _ = sub.set_time_scale(2.5);
            sub.add_label(
                "child_label",
                Position::Absolute(Duration::from_millis(100)),
            );
            sub.track("pos", 0.0f64, |t| {
                t.tween(100.0, Duration::from_millis(200), Ease::Linear);
            });
        });

        let ir = builder.build_ir().unwrap();
        assert_eq!(ir.root_nodes.len(), 1);
        assert_eq!(ir.root_labels.len(), 1);

        if let TimelineNode::SubTimeline(sub) = &ir.root_nodes[0] {
            assert_eq!(sub.name, "sub");
            assert_eq!(sub.time_scale, 2.5);
            assert_eq!(sub.children.len(), 1);
            assert_eq!(sub.labels.len(), 1);
        } else {
            panic!("expected SubTimeline node");
        }
    }
}
