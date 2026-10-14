//! Declarative authoring IR and compiler resolving absolute intervals with overlap rejection.

use std::any::TypeId;
use std::collections::HashMap;
use std::marker::PhantomData;
use std::time::Duration;

use crate::ease::Ease;
use crate::interpolate::Interpolate;
use crate::spring::SpringConfig;
use crate::timeline::clip::{Clip, ClipKind, InstantClipKind, SpannedClipKind, SpringClipEnd};
use crate::timeline::compiled::{AnyCompiledTrack, CompiledTimeline, CompiledTrack};
use crate::timeline::error::TimelineError;
use crate::timeline::keyframe::{validate_keyframes, Keyframe};
use crate::timeline::position::Position;

/// Type-erased authoring representation of a timeline clip.
pub trait ErasedClipAuthoring: Send + Sync {
    /// Return the name of the target track channel.
    fn track_name(&self) -> &str;
    /// Return the authored position reference.
    fn position(&self) -> &Position;
    /// Return the resolved or authored duration of the clip.
    fn duration(&self) -> Duration;
    /// Update the authored duration of the clip.
    fn set_duration(&mut self, duration: Duration);
    /// Resolve analytical durations (such as spring settling times).
    fn resolve_duration(&mut self);
    /// Validate clip boundaries and parameter configurations.
    fn validate(&self) -> Result<(), TimelineError>;
    /// Return the TypeId of the channel's target value.
    fn track_type_id(&self) -> TypeId;
    /// Return the human-readable type name of the channel.
    fn track_type_name(&self) -> &'static str;
    /// Create a type-erased track builder suitable for this clip.
    fn create_track_builder(&self) -> Box<dyn ErasedTrackBuilder>;
    /// Build the concrete typed clip instance.
    fn build_clip(
        self: Box<Self>,
        id: usize,
        start_time: Duration,
    ) -> Box<dyn std::any::Any + Send + Sync>;
    /// Clone this erased authoring container.
    fn clone_box(&self) -> Box<dyn ErasedClipAuthoring>;
    /// Downcast reference to concrete any.
    fn as_any(&self) -> &dyn std::any::Any;
    /// Downcast mutable reference to concrete any.
    fn as_any_mut(&mut self) -> &mut dyn std::any::Any;
    /// Return the authored clip identifier.
    fn clip_id(&self) -> u64;
    /// Set the authored clip identifier.
    fn set_clip_id(&mut self, id: u64);
}

impl Clone for Box<dyn ErasedClipAuthoring> {
    fn clone(&self) -> Self {
        self.clone_box()
    }
}

/// Strongly typed authoring representation of a clip targeting channel type `T`.
pub struct TypedClipAuthoring<T: Interpolate + Send + Sync + 'static> {
    /// Unique authoring identifier.
    pub id: u64,
    /// Target track channel name.
    pub track: String,
    /// Placement position in timeline space.
    pub position: Position,
    /// Duration of the clip.
    pub duration: Duration,
    /// Kind and parameters of the clip.
    pub kind: ClipKind<T>,
}

impl<T: Interpolate + Send + Sync + 'static> TypedClipAuthoring<T> {
    /// Create a new typed clip authoring definition.
    pub fn new(
        track: impl Into<String>,
        position: Position,
        duration: Duration,
        kind: ClipKind<T>,
    ) -> Self {
        Self {
            id: 0,
            track: track.into(),
            position,
            duration,
            kind,
        }
    }

    /// Set the authoring clip identifier.
    pub fn with_id(mut self, id: u64) -> Self {
        self.id = id;
        self
    }

    /// Update the authored position reference.
    pub fn set_position(&mut self, position: Position) {
        self.position = position;
    }

    /// Update the authored clip duration.
    pub fn set_duration(&mut self, duration: Duration) {
        self.duration = duration;
    }
}

impl<T: Interpolate + Send + Sync + 'static> ErasedClipAuthoring for TypedClipAuthoring<T> {
    fn track_name(&self) -> &str {
        &self.track
    }

    fn position(&self) -> &Position {
        &self.position
    }

    fn duration(&self) -> Duration {
        self.duration
    }

    fn set_duration(&mut self, duration: Duration) {
        self.duration = duration;
    }

    fn resolve_duration(&mut self) {
        if let ClipKind::Spanned(SpannedClipKind::Spring {
            from,
            to,
            config,
            end_policy,
        }) = &self.kind
        {
            match end_policy {
                SpringClipEnd::Fixed(d) => {
                    self.duration = *d;
                }
                SpringClipEnd::Settled {
                    position_epsilon,
                    velocity_epsilon,
                } => {
                    let disp = from.displacement(to);
                    let d = crate::spring::estimate_settle_duration(
                        config,
                        disp,
                        0.0,
                        *position_epsilon,
                        *velocity_epsilon,
                    );
                    self.duration = d.max(Duration::from_micros(1));
                }
            }
        }
    }

    fn validate(&self) -> Result<(), TimelineError> {
        match &self.kind {
            ClipKind::Instant(_) => Ok(()),
            ClipKind::Spanned(spanned) => {
                if self.duration == Duration::ZERO {
                    return Err(TimelineError::InvalidPosition(
                        "spanned clip duration must be greater than zero".into(),
                    ));
                }
                match spanned {
                    SpannedClipKind::Keyframes { keyframes } => {
                        validate_keyframes(keyframes)?;
                    }
                    SpannedClipKind::Spring { config, .. } => {
                        if config.mass <= 0.0 || config.mass.is_nan() {
                            return Err(TimelineError::InvalidPosition(format!(
                                "invalid spring mass: {}", config.mass
                            )));
                        }
                        if config.stiffness <= 0.0 || config.stiffness.is_nan() {
                            return Err(TimelineError::InvalidPosition(format!(
                                "invalid spring stiffness: {}", config.stiffness
                            )));
                        }
                        if config.damping < 0.0 || config.damping.is_nan() {
                            return Err(TimelineError::InvalidPosition(format!(
                                "invalid spring damping: {}", config.damping
                            )));
                        }
                    }
                    _ => {}
                }
                Ok(())
            }
        }
    }

    fn track_type_id(&self) -> TypeId {
        TypeId::of::<T>()
    }

    fn track_type_name(&self) -> &'static str {
        std::any::type_name::<T>()
    }

    fn create_track_builder(&self) -> Box<dyn ErasedTrackBuilder> {
        Box::new(TypedTrackBuilder::<T> {
            name: self.track.clone(),
            initial_value: None,
            clips: Vec::new(),
        })
    }

    fn build_clip(
        self: Box<Self>,
        id: usize,
        start_time: Duration,
    ) -> Box<dyn std::any::Any + Send + Sync> {
        let actual_id = if self.id != 0 { self.id as usize } else { id };
        let clip = Clip {
            id: actual_id,
            start_time,
            duration: self.duration,
            kind: self.kind,
        };
        Box::new(clip)
    }

    fn clone_box(&self) -> Box<dyn ErasedClipAuthoring> {
        Box::new(Self {
            id: self.id,
            track: self.track.clone(),
            position: self.position.clone(),
            duration: self.duration,
            kind: self.kind.clone(),
        })
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
        self
    }

    fn clip_id(&self) -> u64 {
        self.id
    }

    fn set_clip_id(&mut self, id: u64) {
        self.id = id;
    }
}

/// Type-erased track builder used during timeline compilation.
pub trait ErasedTrackBuilder: Send + Sync {
    /// Return the TypeId of the channel's target value.
    fn track_type_id(&self) -> TypeId;
    /// Return the human-readable type name of the channel.
    fn track_type_name(&self) -> &'static str;
    /// Set the type-erased initial value for this track.
    fn set_erased_initial_value(&mut self, val_box: Box<dyn std::any::Any + Send + Sync>);
    /// Append a type-erased clip to this track.
    fn add_erased_clip(&mut self, clip_box: Box<dyn std::any::Any + Send + Sync>);
    /// Compile the track into an immutable erased compiled track.
    fn compile_track(
        self: Box<Self>,
        track_duration: Duration,
    ) -> Result<Box<dyn AnyCompiledTrack>, TimelineError>;
}

struct TypedTrackBuilder<T: Interpolate + Send + Sync + 'static> {
    name: String,
    initial_value: Option<T>,
    clips: Vec<Clip<T>>,
}

impl<T: Interpolate + Send + Sync + 'static> ErasedTrackBuilder for TypedTrackBuilder<T> {
    fn track_type_id(&self) -> TypeId {
        TypeId::of::<T>()
    }

    fn track_type_name(&self) -> &'static str {
        std::any::type_name::<T>()
    }

    fn set_erased_initial_value(&mut self, val_box: Box<dyn std::any::Any + Send + Sync>) {
        if let Ok(val) = val_box.downcast::<T>() {
            self.initial_value = Some(*val);
        }
    }

    fn add_erased_clip(&mut self, clip_box: Box<dyn std::any::Any + Send + Sync>) {
        let clip = *clip_box
            .downcast::<Clip<T>>()
            .expect("downcast clip type match");
        self.clips.push(clip);
    }

    fn compile_track(
        mut self: Box<Self>,
        track_duration: Duration,
    ) -> Result<Box<dyn AnyCompiledTrack>, TimelineError> {
        // Sort clips deterministically by start_time, breaking ties by insertion ID
        self.clips
            .sort_by(|a, b| a.start_time.cmp(&b.start_time).then(a.id.cmp(&b.id)));

        // Single-track overlap check: reject if two spanned clips overlap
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

        let initial_value = match self.initial_value {
            Some(v) => v,
            None => {
                self.clips
                    .first()
                    .map(|c| c.start_value())
                    .ok_or(TimelineError::EmptyTimeline)?
            }
        };

        let compiled = CompiledTrack::new(self.name, initial_value, self.clips, track_duration);
        Ok(Box::new(compiled))
    }
}

/// Command representing an authored clip or synchronization label in a track.
#[derive(Clone)]
pub enum AuthoringCommand {
    /// Named synchronization label marker.
    Label {
        /// Name of the label.
        name: String,
        /// Placement position in timeline space.
        position: Position,
    },
    /// Authored timeline clip.
    Clip(Box<dyn ErasedClipAuthoring>),
}

impl AuthoringCommand {
    /// Return the clip ID if this command is a clip.
    pub fn clip_id(&self) -> Option<u64> {
        match self {
            Self::Clip(c) => Some(c.clip_id()),
            Self::Label { .. } => None,
        }
    }

    /// Set the clip ID if this command is a clip.
    pub fn set_clip_id(&mut self, id: u64) {
        if let Self::Clip(c) = self {
            c.set_clip_id(id);
        }
    }
}

/// Declarative builder for authoring multi-track timeline choreographies.
#[derive(Default)]
pub struct TimelineBuilder {
    pub(crate) commands: Vec<AuthoringCommand>,
    initial_values: HashMap<String, (Box<dyn std::any::Any + Send + Sync>, TypeId, &'static str)>,
}

impl TimelineBuilder {
    /// Create a new, empty timeline builder.
    #[inline]
    pub fn new() -> Self {
        Self {
            commands: Vec::new(),
            initial_values: HashMap::new(),
        }
    }

    /// Explicitly set an initial value for a track.
    pub fn set_initial_value<T: Interpolate + Send + Sync + 'static>(
        &mut self,
        track: impl Into<String>,
        value: T,
    ) -> &mut Self {
        self.initial_values.insert(
            track.into(),
            (
                Box::new(value),
                TypeId::of::<T>(),
                std::any::type_name::<T>(),
            ),
        );
        self
    }

    /// Add a named synchronization label at `position`.
    pub fn add_label(
        &mut self,
        name: impl Into<String>,
        position: impl Into<Position>,
    ) -> &mut Self {
        self.commands.push(AuthoringCommand::Label {
            name: name.into(),
            position: position.into(),
        });
        self
    }

    /// Alias for `add_label`.
    #[inline]
    pub fn label(&mut self, name: impl Into<String>, position: impl Into<Position>) -> &mut Self {
        self.add_label(name, position)
    }

    /// Add a generic clip to a track at `position`.
    pub fn add_clip<T: Interpolate + Send + Sync + 'static>(
        &mut self,
        track: impl Into<String>,
        position: impl Into<Position>,
        duration: Duration,
        kind: ClipKind<T>,
    ) -> &mut Self {
        let authoring = TypedClipAuthoring::new(
            track,
            position.into(),
            duration,
            kind,
        );
        self.commands
            .push(AuthoringCommand::Clip(Box::new(authoring)));
        self
    }

    /// Add an instant `Set` clip updating `track` to `value` at `position`.
    pub fn set<T: Interpolate + Send + Sync + 'static>(
        &mut self,
        track: impl Into<String>,
        value: T,
        position: impl Into<Position>,
    ) -> &mut Self {
        self.add_clip(
            track,
            position,
            Duration::ZERO,
            ClipKind::Instant(InstantClipKind::Set { value }),
        )
    }

    /// Add a continuous `Tween` clip interpolating between `from` and `to` over `duration`.
    pub fn tween<T: Interpolate + Send + Sync + 'static>(
        &mut self,
        track: impl Into<String>,
        from: T,
        to: T,
        duration: Duration,
        ease: Ease,
        position: impl Into<Position>,
    ) -> &mut Self {
        self.add_clip(
            track,
            position,
            duration,
            ClipKind::Spanned(SpannedClipKind::Tween { from, to, ease }),
        )
    }

    /// Add a `Hold` clip maintaining `value` constant over `duration`.
    pub fn hold<T: Interpolate + Send + Sync + 'static>(
        &mut self,
        track: impl Into<String>,
        value: T,
        duration: Duration,
        position: impl Into<Position>,
    ) -> &mut Self {
        self.add_clip(
            track,
            position,
            duration,
            ClipKind::Spanned(SpannedClipKind::Hold { value }),
        )
    }

    /// Add a multi-keyframe clip over `duration`.
    pub fn keyframes<T: Interpolate + Send + Sync + 'static>(
        &mut self,
        track: impl Into<String>,
        keyframes: Vec<Keyframe<T>>,
        duration: Duration,
        position: impl Into<Position>,
    ) -> &mut Self {
        self.add_clip(
            track,
            position,
            duration,
            ClipKind::Spanned(SpannedClipKind::Keyframes { keyframes }),
        )
    }

    /// Add an analytical spring clip interpolating between `from` and `to`.
    pub fn spring<T: Interpolate + Send + Sync + 'static>(
        &mut self,
        track: impl Into<String>,
        from: T,
        to: T,
        config: SpringConfig,
        end_policy: SpringClipEnd,
        position: impl Into<Position>,
    ) -> &mut Self {
        self.add_clip(
            track,
            position,
            Duration::ZERO,
            ClipKind::Spanned(SpannedClipKind::Spring {
                from,
                to,
                config,
                end_policy,
            }),
        )
    }

    /// Scope clip authoring to a specific typed track with an explicit initial value.
    pub fn track_with_initial<T: Interpolate + Send + Sync + 'static>(
        &mut self,
        name: impl Into<String>,
        initial_value: T,
        f: impl FnOnce(&mut TrackBuilder<T>),
    ) -> &mut Self {
        let name_str = name.into();
        self.set_initial_value(name_str.clone(), initial_value.clone());
        let mut track_builder = TrackBuilder {
            builder: self,
            track_name: name_str,
            last_value: Some(initial_value),
            has_clips: false,
            _marker: PhantomData,
        };
        f(&mut track_builder);
        self
    }

    /// Scope clip authoring to a specific typed track.
    pub fn track<T: Interpolate + Send + Sync + 'static>(
        &mut self,
        name: impl Into<String>,
        f: impl FnOnce(&mut TrackBuilder<T>),
    ) -> &mut Self {
        let name_str = name.into();
        let initial_val = self.initial_values.get(&name_str).and_then(|(b, id, _)| {
            if *id == TypeId::of::<T>() {
                b.downcast_ref::<T>().cloned()
            } else {
                None
            }
        });
        let mut track_builder = TrackBuilder {
            builder: self,
            track_name: name_str,
            last_value: initial_val,
            has_clips: false,
            _marker: PhantomData,
        };
        f(&mut track_builder);
        self
    }

    /// Compile authoring commands into a validated, flat `CompiledTimeline`.
    ///
    /// # Resolution Steps
    /// 1. Resolves all positions in sequential insertion order.
    /// 2. Tracks `recent_clip: Option<(Duration, Duration)>` and `timeline_duration`.
    /// 3. Validates label references and keyframe sequences.
    /// 4. Groups clips by track and sorts each track by `start_time`.
    /// 5. Validates non-overlapping intervals for spanned clips on the same track.
    ///
    /// # Errors
    /// Returns `TimelineError::TrackIntervalOverlap` if two spanned clips on the same track overlap.
    /// Returns `TimelineError::UnknownLabel` if a position references an unknown label.
    /// Returns `TimelineError::EmptyTimeline` if no tracks or clips are registered.
    pub fn compile(self) -> Result<CompiledTimeline, TimelineError> {
        let mut labels: HashMap<String, Duration> = HashMap::new();
        let mut timeline_duration = Duration::ZERO;
        let mut recent_clip: Option<(Duration, Duration)> = None;

        let mut track_builders: HashMap<String, Box<dyn ErasedTrackBuilder>> = HashMap::new();
        let mut track_durations: HashMap<String, Duration> = HashMap::new();
        let mut track_names: Vec<String> = Vec::new();
        let mut next_clip_id = 0;
        let mut total_clips = 0;

        for cmd in self.commands {
            match cmd {
                AuthoringCommand::Label { name, position } => {
                    let label_time = resolve_position(
                        &position,
                        &labels,
                        recent_clip,
                        timeline_duration,
                    )?;
                    labels.insert(name, label_time);
                    if label_time > timeline_duration {
                        timeline_duration = label_time;
                    }
                }
                AuthoringCommand::Clip(mut authoring_clip) => {
                    authoring_clip.resolve_duration();
                    authoring_clip.validate()?;

                    let track_name = authoring_clip.track_name().to_string();
                    let position = authoring_clip.position().clone();
                    let duration = authoring_clip.duration();

                    let start_time = resolve_position(
                        &position,
                        &labels,
                        recent_clip,
                        timeline_duration,
                    )?;
                    let end_time = start_time + duration;

                    recent_clip = Some((start_time, duration));
                    if end_time > timeline_duration {
                        timeline_duration = end_time;
                    }

                    let current_track_dur = track_durations.entry(track_name.clone()).or_insert(Duration::ZERO);
                    if end_time > *current_track_dur {
                        *current_track_dur = end_time;
                    }

                    let builder = match track_builders.get_mut(&track_name) {
                        Some(existing) => {
                            if existing.track_type_id() != authoring_clip.track_type_id() {
                                return Err(TimelineError::InvalidPosition(format!(
                                    "track '{track_name}' channel type mismatch: expected {}, found {}",
                                    existing.track_type_name(),
                                    authoring_clip.track_type_name()
                                )));
                            }
                            existing
                        }
                        None => {
                            let new_builder = authoring_clip.create_track_builder();
                            track_names.push(track_name.clone());
                            track_builders.insert(track_name.clone(), new_builder);
                            track_builders.get_mut(&track_name).unwrap()
                        }
                    };

                    let clip_id = next_clip_id;
                    next_clip_id += 1;
                    total_clips += 1;

                    let compiled_clip = authoring_clip.build_clip(clip_id, start_time);
                    builder.add_erased_clip(compiled_clip);
                }
            }
        }

        if total_clips == 0 {
            return Err(TimelineError::EmptyTimeline);
        }

        for (track_name, (initial_box, type_id, type_name)) in self.initial_values {
            if let Some(builder) = track_builders.get_mut(&track_name) {
                if builder.track_type_id() != type_id {
                    return Err(TimelineError::InvalidPosition(format!(
                        "track '{track_name}' channel type mismatch: expected {}, found {}",
                        builder.track_type_name(),
                        type_name
                    )));
                }
                builder.set_erased_initial_value(initial_box);
            }
        }

        let mut compiled_tracks: HashMap<String, Box<dyn AnyCompiledTrack>> = HashMap::new();
        for (name, builder) in track_builders {
            let dur = track_durations.get(&name).copied().unwrap_or(Duration::ZERO);
            let compiled = builder.compile_track(dur)?;
            compiled_tracks.insert(name, compiled);
        }

        Ok(CompiledTimeline {
            tracks: compiled_tracks,
            labels,
            duration: timeline_duration,
            track_names,
        })
    }
}

/// Helper for building sequential clips on a specific track channel.
pub struct TrackBuilder<'a, T: Interpolate + Send + Sync + 'static> {
    builder: &'a mut TimelineBuilder,
    track_name: String,
    last_value: Option<T>,
    has_clips: bool,
    _marker: PhantomData<T>,
}

impl<'a, T: Interpolate + Send + Sync + 'static> TrackBuilder<'a, T> {
    pub(crate) fn new(
        builder: &'a mut TimelineBuilder,
        track_name: String,
        initial_value: Option<T>,
    ) -> Self {
        Self {
            builder,
            track_name,
            last_value: initial_value,
            has_clips: false,
            _marker: PhantomData,
        }
    }

    /// Explicitly set an initial value for this track.
    pub fn initial_value(&mut self, value: T) -> &mut Self {
        self.last_value = Some(value.clone());
        self.builder.set_initial_value(self.track_name.clone(), value);
        self
    }

    /// Add an instant `Set` clip to this track.
    pub fn set(&mut self, value: T, position: impl Into<Position>) -> &mut Self {
        self.last_value = Some(value.clone());
        self.has_clips = true;
        self.builder.set(self.track_name.clone(), value, position);
        self
    }

    /// Add a continuous chained `Tween` clip from the current track value to `to` over `duration`.
    pub fn tween(&mut self, to: T, duration: Duration, ease: Ease) -> &mut Self {
        let from = self.last_value.clone().unwrap_or_else(|| to.clone());
        self.last_value = Some(to.clone());
        let pos = if self.has_clips {
            Position::RecentEnd
        } else {
            Position::Absolute(Duration::ZERO)
        };
        self.has_clips = true;
        self.builder
            .tween(self.track_name.clone(), from, to, duration, ease, pos);
        self
    }

    /// Alias for chained `tween`.
    #[inline]
    pub fn to(&mut self, to: T, duration: Duration, ease: Ease) -> &mut Self {
        self.tween(to, duration, ease)
    }

    /// Add an explicit `from -> to` continuous `Tween` clip to this track.
    pub fn from_to(
        &mut self,
        from: T,
        to: T,
        duration: Duration,
        ease: Ease,
        position: impl Into<Position>,
    ) -> &mut Self {
        self.last_value = Some(to.clone());
        self.has_clips = true;
        self.builder
            .tween(self.track_name.clone(), from, to, duration, ease, position);
        self
    }

    /// Alias for `from_to`.
    #[inline]
    pub fn tween_from_to(
        &mut self,
        from: T,
        to: T,
        duration: Duration,
        ease: Ease,
        position: impl Into<Position>,
    ) -> &mut Self {
        self.from_to(from, to, duration, ease, position)
    }

    /// Add an analytical chained `Spring` clip to `to` with custom `config` and `end_policy`.
    pub fn spring(
        &mut self,
        to: T,
        config: SpringConfig,
        end_policy: SpringClipEnd,
    ) -> &mut Self {
        let from = self.last_value.clone().unwrap_or_else(|| to.clone());
        self.last_value = Some(to.clone());
        let pos = if self.has_clips {
            Position::RecentEnd
        } else {
            Position::Absolute(Duration::ZERO)
        };
        self.has_clips = true;
        self.builder.spring(
            self.track_name.clone(),
            from,
            to,
            config,
            end_policy,
            pos,
        );
        self
    }

    /// Add an analytical chained `Spring` clip to `to` with custom `config` and default settled end policy.
    #[inline]
    pub fn spring_with_config(&mut self, to: T, config: SpringConfig) -> &mut Self {
        self.spring(to, config, SpringClipEnd::default())
    }

    /// Add an explicit `from -> to` analytical `Spring` clip to this track.
    pub fn from_to_spring(
        &mut self,
        from: T,
        to: T,
        config: SpringConfig,
        end_policy: SpringClipEnd,
        position: impl Into<Position>,
    ) -> &mut Self {
        self.last_value = Some(to.clone());
        self.has_clips = true;
        self.builder.spring(
            self.track_name.clone(),
            from,
            to,
            config,
            end_policy,
            position,
        );
        self
    }

    /// Alias for `from_to_spring`.
    #[inline]
    pub fn spring_from_to(
        &mut self,
        from: T,
        to: T,
        config: SpringConfig,
        end_policy: SpringClipEnd,
        position: impl Into<Position>,
    ) -> &mut Self {
        self.from_to_spring(from, to, config, end_policy, position)
    }

    /// Add a `Hold` clip to this track.
    pub fn hold(
        &mut self,
        value: T,
        duration: Duration,
        position: impl Into<Position>,
    ) -> &mut Self {
        self.last_value = Some(value.clone());
        self.has_clips = true;
        self.builder.hold(self.track_name.clone(), value, duration, position);
        self
    }

    /// Add a multi-keyframe clip to this track.
    pub fn keyframes(
        &mut self,
        keyframes: Vec<Keyframe<T>>,
        duration: Duration,
        position: impl Into<Position>,
    ) -> &mut Self {
        if let Some(last) = keyframes.last() {
            self.last_value = Some(last.value.clone());
        }
        self.has_clips = true;
        self.builder
            .keyframes(self.track_name.clone(), keyframes, duration, position);
        self
    }

    /// Add a raw clip to this track.
    pub fn add_clip(
        &mut self,
        position: impl Into<Position>,
        duration: Duration,
        kind: ClipKind<T>,
    ) -> &mut Self {
        self.has_clips = true;
        self.builder
            .add_clip(self.track_name.clone(), position, duration, kind);
        self
    }
}

pub(crate) fn resolve_position(
    position: &Position,
    labels: &HashMap<String, Duration>,
    recent_clip: Option<(Duration, Duration)>,
    timeline_duration: Duration,
) -> Result<Duration, TimelineError> {
    match position {
        Position::End => Ok(timeline_duration),
        Position::Absolute(d) => Ok(*d),
        Position::Offset(signed) => Ok(signed.apply_to(timeline_duration)),
        Position::RecentStart => {
            let start = recent_clip.map(|(s, _)| s).unwrap_or(Duration::ZERO);
            Ok(start)
        }
        Position::RecentEnd => {
            let end = recent_clip
                .map(|(s, d)| s + d)
                .unwrap_or(timeline_duration);
            Ok(end)
        }
        Position::RecentStartOffset(signed) => {
            let start = recent_clip.map(|(s, _)| s).unwrap_or(Duration::ZERO);
            Ok(signed.apply_to(start))
        }
        Position::RecentEndOffset(signed) => {
            let end = recent_clip
                .map(|(s, d)| s + d)
                .unwrap_or(timeline_duration);
            Ok(signed.apply_to(end))
        }
        Position::Label(name) => labels
            .get(name)
            .copied()
            .ok_or_else(|| TimelineError::UnknownLabel(name.clone())),
        Position::LabelOffset(name, signed) => {
            let base = labels
                .get(name)
                .copied()
                .ok_or_else(|| TimelineError::UnknownLabel(name.clone()))?;
            Ok(signed.apply_to(base))
        }
        Position::ScopedLabel(path) => labels
            .get(&path.as_str())
            .copied()
            .ok_or_else(|| TimelineError::UnknownLabel(path.as_str())),
        Position::ScopedLabelOffset(path, signed) => {
            let base = labels
                .get(&path.as_str())
                .copied()
                .ok_or_else(|| TimelineError::UnknownLabel(path.as_str()))?;
            Ok(signed.apply_to(base))
        }
    }
}
