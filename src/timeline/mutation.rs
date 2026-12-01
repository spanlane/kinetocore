//! Dynamic runtime timeline graph mutation engine, atomic epoch swapping,
//! playhead continuity preservation, stable clip identifiers, and active-overlap policies.

use std::sync::Arc;
use std::time::Duration;

use crate::clock::ClockState;
use crate::ease::Ease;
use crate::interpolate::Interpolate;
use crate::spring::SpringConfig;
use crate::timeline::builder::{
    AuthoringCommand, ErasedClipAuthoring, TypedClipAuthoring, resolve_position,
};
use crate::timeline::clip::{ClipKind, InstantClipKind, SpannedClipKind, SpringClipEnd};
use crate::timeline::error::TimelineError;
use crate::timeline::position::Position;
use crate::timeline::transport::TimelineTransport;
use crate::timeline::tree::{
    AnyTrackNode, CompiledTimelineSnapshot, SubTimelineNode, TimelineNode, TimelineTreeBuilder,
    TimelineTreeIr, TrackNode,
};

/// Strongly typed stable identifier for clips across dynamic mutations.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ClipId(pub u64);

impl std::fmt::Display for ClipId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "clip#{}", self.0)
    }
}

/// Selector target specifying how a clip is addressed during mutation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ClipTarget {
    /// Zero-based command index within the track.
    Index(usize),
    /// Stable clip identifier.
    Id(ClipId),
}

impl From<usize> for ClipTarget {
    fn from(idx: usize) -> Self {
        Self::Index(idx)
    }
}

impl From<ClipId> for ClipTarget {
    fn from(id: ClipId) -> Self {
        Self::Id(id)
    }
}

impl From<u64> for ClipTarget {
    fn from(raw_id: u64) -> Self {
        Self::Id(ClipId(raw_id))
    }
}

/// Policy governing dynamic clip insertion when intersecting active track intervals.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ActiveOverlapPolicy {
    /// Strict verification (default): Aborts compilation with an error if an inserted clip overlaps an active playing interval.
    #[default]
    RejectIfActiveOverlap,
    /// Controlled dynamic retargeting: Clamps insertion start to current time and initializes immediately with documented C0 continuity.
    ApplyAtCurrentTime,
}

/// Represents explicit target ownership handoff when an active clip is removed or excised.
#[derive(Debug, Clone)]
pub struct TargetOwnershipHandoff {
    /// Target channel name for which ownership was handed off.
    pub track: String,
    /// Absolute timestamp at which ownership was handed off.
    pub handed_off_at: Duration,
    /// Erased container holding the instantaneous value at handoff.
    pub value: Arc<dyn std::any::Any + Send + Sync>,
}

impl TargetOwnershipHandoff {
    /// Create a new typed ownership handoff package.
    pub fn new<T: Interpolate + Send + Sync + 'static>(
        track: impl Into<String>,
        handed_off_at: Duration,
        val: T,
    ) -> Self {
        Self {
            track: track.into(),
            handed_off_at,
            value: Arc::new(val),
        }
    }

    /// Downcast the handed-off value to concrete channel type `T`.
    pub fn downcast_value<T: 'static>(&self) -> Option<&T> {
        self.value.downcast_ref::<T>()
    }
}

/// Dynamic mutation for inserting a clip into a track.
pub struct InsertClipMutation {
    /// Qualified track name.
    pub track: String,
    /// Placement position.
    pub position: Position,
    /// Authored clip payload.
    pub clip: Box<dyn ErasedClipAuthoring>,
    /// Overlap policy.
    pub policy: ActiveOverlapPolicy,
}

impl InsertClipMutation {
    /// Create an insertion mutation with arbitrary erased clip authoring.
    pub fn new(
        track: impl Into<String>,
        position: Position,
        clip: Box<dyn ErasedClipAuthoring>,
        policy: ActiveOverlapPolicy,
    ) -> Self {
        Self {
            track: track.into(),
            position,
            clip,
            policy,
        }
    }

    /// Create an insertion mutation for a standard tween.
    pub fn tween<T: Interpolate + Send + Sync + 'static>(
        track: impl Into<String>,
        from: T,
        to: T,
        duration: Duration,
        ease: Ease,
        position: Position,
        policy: ActiveOverlapPolicy,
    ) -> Self {
        let track_str = track.into();
        let authoring = TypedClipAuthoring::new(
            track_str.clone(),
            position.clone(),
            duration,
            ClipKind::Spanned(SpannedClipKind::Tween { from, to, ease }),
        );
        Self {
            track: track_str,
            position,
            clip: Box::new(authoring),
            policy,
        }
    }

    /// Create an insertion mutation for an instant set.
    pub fn set<T: Interpolate + Send + Sync + 'static>(
        track: impl Into<String>,
        value: T,
        position: Position,
        policy: ActiveOverlapPolicy,
    ) -> Self {
        let track_str = track.into();
        let authoring = TypedClipAuthoring::new(
            track_str.clone(),
            position.clone(),
            Duration::ZERO,
            ClipKind::Instant(InstantClipKind::Set { value }),
        );
        Self {
            track: track_str,
            position,
            clip: Box::new(authoring),
            policy,
        }
    }

    /// Create an insertion mutation for a hold clip.
    pub fn hold<T: Interpolate + Send + Sync + 'static>(
        track: impl Into<String>,
        value: T,
        duration: Duration,
        position: Position,
        policy: ActiveOverlapPolicy,
    ) -> Self {
        let track_str = track.into();
        let authoring = TypedClipAuthoring::new(
            track_str.clone(),
            position.clone(),
            duration,
            ClipKind::Spanned(SpannedClipKind::Hold { value }),
        );
        Self {
            track: track_str,
            position,
            clip: Box::new(authoring),
            policy,
        }
    }

    /// Create an insertion mutation for keyframes.
    pub fn keyframes<T: Interpolate + Send + Sync + 'static>(
        track: impl Into<String>,
        keyframes: Vec<crate::timeline::keyframe::Keyframe<T>>,
        duration: Duration,
        position: Position,
        policy: ActiveOverlapPolicy,
    ) -> Self {
        let track_str = track.into();
        let authoring = TypedClipAuthoring::new(
            track_str.clone(),
            position.clone(),
            duration,
            ClipKind::Spanned(SpannedClipKind::Keyframes { keyframes }),
        );
        Self {
            track: track_str,
            position,
            clip: Box::new(authoring),
            policy,
        }
    }

    /// Create an insertion mutation for a physics-driven spring clip.
    pub fn spring<T: Interpolate + Send + Sync + 'static>(
        track: impl Into<String>,
        from: T,
        to: T,
        config: SpringConfig,
        end_policy: SpringClipEnd,
        position: Position,
        policy: ActiveOverlapPolicy,
    ) -> Self {
        let track_str = track.into();
        let authoring = TypedClipAuthoring::new(
            track_str.clone(),
            position.clone(),
            Duration::ZERO,
            ClipKind::Spanned(SpannedClipKind::Spring {
                from,
                to,
                config,
                end_policy,
            }),
        );
        Self {
            track: track_str,
            position,
            clip: Box::new(authoring),
            policy,
        }
    }
}

/// Dynamic mutation for inserting a nested sub-timeline node.
pub struct InsertSubTimelineMutation {
    /// Optional parent sub-timeline scope (`None` places at root).
    pub parent_scope: Option<String>,
    /// Nested sub-timeline definition.
    pub node: SubTimelineNode,
    /// Overlap policy.
    pub policy: ActiveOverlapPolicy,
}

impl InsertSubTimelineMutation {
    /// Create a sub-timeline insertion mutation.
    pub fn new(
        parent_scope: Option<String>,
        node: SubTimelineNode,
        policy: ActiveOverlapPolicy,
    ) -> Self {
        Self {
            parent_scope,
            node,
            policy,
        }
    }
}

/// Dynamic mutation for removing a clip from a track.
pub struct RemoveClipMutation {
    /// Qualified track name.
    pub track: String,
    /// Clip target identifier (by index or stable ClipId).
    pub target: ClipTarget,
}

impl RemoveClipMutation {
    /// Create a clip removal mutation addressing by command index.
    pub fn new(track: impl Into<String>, clip_index: usize) -> Self {
        Self {
            track: track.into(),
            target: ClipTarget::Index(clip_index),
        }
    }

    /// Create a clip removal mutation addressing by command index.
    pub fn by_index(track: impl Into<String>, clip_index: usize) -> Self {
        Self::new(track, clip_index)
    }

    /// Create a clip removal mutation addressing by stable ClipId.
    pub fn by_id(track: impl Into<String>, clip_id: impl Into<ClipTarget>) -> Self {
        Self {
            track: track.into(),
            target: clip_id.into(),
        }
    }
}

/// Dynamic mutation for retargeting an existing clip with C0 continuity.
pub struct RetargetClipMutation {
    /// Qualified track name.
    pub track: String,
    /// Clip target identifier (by index or stable ClipId).
    pub target: ClipTarget,
    /// New destination clip authoring.
    pub new_clip: Box<dyn ErasedClipAuthoring>,
    /// Overlap policy.
    pub policy: ActiveOverlapPolicy,
}

impl RetargetClipMutation {
    /// Create a retarget mutation with arbitrary erased authoring addressing by index.
    pub fn new(
        track: impl Into<String>,
        clip_index: usize,
        new_clip: Box<dyn ErasedClipAuthoring>,
        policy: ActiveOverlapPolicy,
    ) -> Self {
        Self {
            track: track.into(),
            target: ClipTarget::Index(clip_index),
            new_clip,
            policy,
        }
    }

    /// Create a retarget mutation addressing by arbitrary ClipTarget.
    pub fn by_target(
        track: impl Into<String>,
        target: impl Into<ClipTarget>,
        new_clip: Box<dyn ErasedClipAuthoring>,
        policy: ActiveOverlapPolicy,
    ) -> Self {
        Self {
            track: track.into(),
            target: target.into(),
            new_clip,
            policy,
        }
    }

    /// Retarget an existing tween to a new destination value with given duration and ease.
    pub fn tween_target<T: Interpolate + Send + Sync + 'static>(
        track: impl Into<String>,
        target: impl Into<ClipTarget>,
        new_to: T,
        duration: Duration,
        ease: Ease,
        policy: ActiveOverlapPolicy,
    ) -> Self {
        let track_str = track.into();
        let authoring = TypedClipAuthoring::new(
            track_str.clone(),
            Position::End,
            duration,
            ClipKind::Spanned(SpannedClipKind::Tween {
                from: new_to.clone(),
                to: new_to,
                ease,
            }),
        );
        Self {
            track: track_str,
            target: target.into(),
            new_clip: Box::new(authoring),
            policy,
        }
    }
}

/// Strongly typed command model representing a runtime mutation on a timeline graph.
pub enum TimelineMutation {
    /// Insert a clip onto an existing track.
    InsertClip(InsertClipMutation),
    /// Insert a nested sub-timeline graph.
    InsertSubTimeline(InsertSubTimelineMutation),
    /// Remove a clip from a track with target ownership handoff.
    RemoveClip(RemoveClipMutation),
    /// Retarget destination value or duration of an existing clip with C0 continuity.
    RetargetClip(RetargetClipMutation),
}

/// Staged mutation container holding the authoring IR and monotonic epoch counter.
#[derive(Clone)]
pub struct TimelineGraphMutator {
    ir: TimelineTreeIr,
    epoch: u64,
}

impl TimelineGraphMutator {
    /// Create a new mutator initialized with `ir` at epoch 1.
    pub fn new(ir: TimelineTreeIr) -> Self {
        Self { ir, epoch: 1 }
    }

    /// Access reference to the staged authoring IR tree.
    #[inline]
    pub fn ir(&self) -> &TimelineTreeIr {
        &self.ir
    }

    /// Access mutable reference to the staged authoring IR tree.
    #[inline]
    pub fn ir_mut(&mut self) -> &mut TimelineTreeIr {
        &mut self.ir
    }

    /// Current published snapshot epoch identifier.
    #[inline]
    pub fn epoch(&self) -> u64 {
        self.epoch
    }

    /// Increment epoch and compile a new flat immutable execution snapshot.
    pub fn compile_snapshot(&mut self) -> Result<CompiledTimelineSnapshot, TimelineError> {
        self.epoch += 1;
        self.ir.compile_with_epoch(self.epoch)
    }

    /// Apply a mutation to the authoring IR, enforcing non-retroactive insertion and overlap policies.
    pub fn apply(
        &mut self,
        mutation: TimelineMutation,
        current_time: Duration,
        current_snapshot: &CompiledTimelineSnapshot,
    ) -> Result<Option<TargetOwnershipHandoff>, TimelineError> {
        match mutation {
            TimelineMutation::InsertClip(mut insert) => {
                insert.clip.resolve_duration();
                insert.clip.validate()?;

                let track_name = insert.track.clone();
                let clip_duration = insert.clip.duration();

                // Compute proposed start time in root coordinates
                let labels_map = current_snapshot
                    .labels()
                    .iter()
                    .map(|(p, d)| (p.as_str(), *d))
                    .collect();

                let resolved_start = resolve_position(
                    &insert.position,
                    &labels_map,
                    None,
                    current_snapshot.duration(),
                )?;

                let resolved_end = resolved_start + clip_duration;

                // Active-overlap collision check:
                // Does the proposed interval intersect the current playhead?
                let intersects_current =
                    resolved_start <= current_time && current_time <= resolved_end;

                if intersects_current {
                    match insert.policy {
                        ActiveOverlapPolicy::RejectIfActiveOverlap => {
                            return Err(TimelineError::ActiveIntervalOverlapConflict);
                        }
                        ActiveOverlapPolicy::ApplyAtCurrentTime => {
                            // C0 continuity: clamp start time to current_time
                            let clamped_start = current_time;
                            let remaining_dur = resolved_end.saturating_sub(current_time);
                            let new_end = clamped_start + remaining_dur;

                            // Find track and adapt clip to start from instantaneous value
                            let track_node = find_or_create_track_mut(
                                &mut self.ir.root_nodes,
                                &track_name,
                                &*insert.clip,
                            )?;

                            let mut insert_idx = None;
                            // If we have an existing track in current_snapshot, update 'from'
                            if current_snapshot.has_track(&track_name) {
                                adapt_clip_c0_continuity(
                                    &mut insert.clip,
                                    current_snapshot,
                                    &track_name,
                                    current_time,
                                    clamped_start,
                                    remaining_dur,
                                );
                                insert_idx = truncate_active_clips(
                                    track_node,
                                    current_time,
                                    new_end,
                                    current_snapshot,
                                    &track_name,
                                );
                            }

                            if let Some(idx) = insert_idx {
                                if let Some(typed) = insert
                                    .clip
                                    .as_any()
                                    .downcast_ref::<TypedClipAuthoring<f64>>()
                                {
                                    if let ClipKind::Spanned(SpannedClipKind::Tween {
                                        to, ..
                                    }) = &typed.kind
                                    {
                                        adapt_subsequent_clip_c0(track_node, idx, *to);
                                    }
                                } else if let Some(typed) = insert
                                    .clip
                                    .as_any()
                                    .downcast_ref::<TypedClipAuthoring<f32>>()
                                {
                                    if let ClipKind::Spanned(SpannedClipKind::Tween {
                                        to, ..
                                    }) = &typed.kind
                                    {
                                        adapt_subsequent_clip_c0_f32(track_node, idx, *to);
                                    }
                                }
                                track_node.insert_command(idx, AuthoringCommand::Clip(insert.clip));
                            } else {
                                track_node.add_command(AuthoringCommand::Clip(insert.clip));
                            }
                            return Ok(None);
                        }
                    }
                }

                // If fully in the past (resolved_end < current_time) or in future:
                // Non-retroactive invariant: insert into IR without modifying past state or dispatching callbacks.
                let track_node =
                    find_or_create_track_mut(&mut self.ir.root_nodes, &track_name, &*insert.clip)?;
                track_node.add_command(AuthoringCommand::Clip(insert.clip));
                Ok(None)
            }
            TimelineMutation::InsertSubTimeline(insert) => {
                if insert.node.time_scale <= 0.0 || insert.node.time_scale.is_nan() {
                    return Err(TimelineError::InvalidTimeScale(
                        "time_scale must be strictly positive (> 0.0)".into(),
                    ));
                }

                let target_name = insert.node.name.clone();
                let children = if let Some(scope) = insert.parent_scope {
                    let parent = find_sub_timeline_mut(&mut self.ir.root_nodes, &scope)
                        .ok_or(TimelineError::TrackNotFound(scope))?;
                    &mut parent.children
                } else {
                    &mut self.ir.root_nodes
                };

                let existing_idx = children.iter().position(|n| {
                    if let TimelineNode::SubTimeline(sub) = n {
                        sub.name == target_name
                    } else {
                        false
                    }
                });

                if let Some(idx) = existing_idx {
                    children[idx] = TimelineNode::SubTimeline(insert.node);
                } else {
                    children.push(TimelineNode::SubTimeline(insert.node));
                }
                Ok(None)
            }
            TimelineMutation::RemoveClip(remove) => {
                let track_node = find_track_mut(&mut self.ir.root_nodes, &remove.track)
                    .ok_or_else(|| TimelineError::TrackNotFound(remove.track.clone()))?;

                // Target ownership handoff: capture instantaneous value before removal
                let handoff = current_snapshot
                    .any_track(&remove.track)
                    .and_then(|t| t.sample_boxed(current_time))
                    .map(|val| TargetOwnershipHandoff {
                        track: remove.track.clone(),
                        handed_off_at: current_time,
                        value: val,
                    });

                remove_by_target(track_node, remove.target)?;
                Ok(handoff)
            }
            TimelineMutation::RetargetClip(retarget) => {
                let track_node = find_track_mut(&mut self.ir.root_nodes, &retarget.track)
                    .ok_or_else(|| TimelineError::TrackNotFound(retarget.track.clone()))?;

                let is_active = current_snapshot.has_track(&retarget.track);
                let target_idx = find_index_by_target(&**track_node, retarget.target)?;

                if is_active {
                    match retarget.policy {
                        ActiveOverlapPolicy::RejectIfActiveOverlap => {
                            return Err(TimelineError::ActiveIntervalOverlapConflict);
                        }
                        ActiveOverlapPolicy::ApplyAtCurrentTime => {
                            // Replace command with retargeted C0 clip
                            track_node.remove_command(target_idx)?;
                            let mut new_clip = retarget.new_clip;
                            new_clip.resolve_duration();
                            let clip_dur = new_clip.duration();

                            adapt_clip_c0_continuity(
                                &mut new_clip,
                                current_snapshot,
                                &retarget.track,
                                current_time,
                                current_time,
                                clip_dur,
                            );

                            track_node.add_command(AuthoringCommand::Clip(new_clip));
                            return Ok(None);
                        }
                    }
                }

                // If not active, replace directly
                track_node.remove_command(target_idx)?;
                track_node.add_command(AuthoringCommand::Clip(retarget.new_clip));
                Ok(None)
            }
        }
    }
}

fn remove_by_target(
    track: &mut Box<dyn AnyTrackNode>,
    target: ClipTarget,
) -> Result<usize, TimelineError> {
    match target {
        ClipTarget::Index(idx) => {
            track.remove_command(idx)?;
            Ok(idx)
        }
        ClipTarget::Id(id) => {
            let mut found_idx = None;
            for i in 0..track.command_count() {
                if let Some(cmd) = track.get_command(i)
                    && let AuthoringCommand::Clip(c) = cmd
                    && c.clip_id() == id.0
                {
                    found_idx = Some(i);
                    break;
                }
            }
            if let Some(idx) = found_idx {
                track.remove_command(idx)?;
                Ok(idx)
            } else {
                Err(TimelineError::InvalidPosition(format!(
                    "clip with id {id} not found on track '{}'",
                    track.name()
                )))
            }
        }
    }
}

fn find_index_by_target(
    track: &dyn AnyTrackNode,
    target: ClipTarget,
) -> Result<usize, TimelineError> {
    match target {
        ClipTarget::Index(idx) => {
            if idx < track.command_count() {
                Ok(idx)
            } else {
                Err(TimelineError::InvalidPosition(format!(
                    "clip index {idx} out of bounds"
                )))
            }
        }
        ClipTarget::Id(id) => {
            for i in 0..track.command_count() {
                if let Some(cmd) = track.get_command(i)
                    && let AuthoringCommand::Clip(c) = cmd
                    && c.clip_id() == id.0
                {
                    return Ok(i);
                }
            }
            Err(TimelineError::InvalidPosition(format!(
                "clip with id {id} not found on track '{}'",
                track.name()
            )))
        }
    }
}

fn find_track_mut<'a>(
    nodes: &'a mut [TimelineNode],
    name: &str,
) -> Option<&'a mut Box<dyn AnyTrackNode>> {
    for node in nodes.iter_mut() {
        match node {
            TimelineNode::Track(t) => {
                if t.name() == name {
                    return Some(t);
                }
            }
            TimelineNode::SubTimeline(sub) => {
                let sub_prefix = format!("{}::", sub.name);
                if let Some(rest) = name.strip_prefix(&sub_prefix) {
                    if let Some(found) = find_track_mut(&mut sub.children, rest) {
                        return Some(found);
                    }
                } else if let Some(found) = find_track_mut(&mut sub.children, name) {
                    return Some(found);
                }
            }
        }
    }
    None
}

fn find_sub_timeline_mut<'a>(
    nodes: &'a mut [TimelineNode],
    name: &str,
) -> Option<&'a mut SubTimelineNode> {
    for node in nodes.iter_mut() {
        if let TimelineNode::SubTimeline(sub) = node {
            if sub.name == name {
                return Some(sub);
            }
            if let Some(found) = find_sub_timeline_mut(&mut sub.children, name) {
                return Some(found);
            }
        }
    }
    None
}

fn find_or_create_track_mut<'a>(
    nodes: &'a mut Vec<TimelineNode>,
    name: &str,
    clip_authoring: &dyn ErasedClipAuthoring,
) -> Result<&'a mut Box<dyn AnyTrackNode>, TimelineError> {
    if find_track_mut(nodes, name).is_none() {
        // Create new track node
        let track_node = create_track_from_authoring(name, clip_authoring);
        nodes.push(TimelineNode::Track(track_node));
    }
    Ok(find_track_mut(nodes, name).expect("track must exist after creation"))
}

fn create_track_from_authoring(
    name: &str,
    clip_authoring: &dyn ErasedClipAuthoring,
) -> Box<dyn AnyTrackNode> {
    if clip_authoring.track_type_id() == std::any::TypeId::of::<f64>() {
        let node = TrackNode {
            name: name.to_string(),
            initial_value: 0.0f64,
            commands: Vec::new(),
        };
        Box::new(node)
    } else if clip_authoring.track_type_id() == std::any::TypeId::of::<f32>() {
        let node = TrackNode {
            name: name.to_string(),
            initial_value: 0.0f32,
            commands: Vec::new(),
        };
        Box::new(node)
    } else {
        // Fallback generic creation
        let tb = clip_authoring.create_track_builder();
        let _ = tb;
        let node = TrackNode {
            name: name.to_string(),
            initial_value: 0.0f64,
            commands: Vec::new(),
        };
        Box::new(node)
    }
}

fn adapt_clip_c0_continuity(
    clip: &mut Box<dyn ErasedClipAuthoring>,
    current_snapshot: &CompiledTimelineSnapshot,
    track_name: &str,
    current_time: Duration,
    new_start: Duration,
    new_duration: Duration,
) {
    if let Some(typed) = clip.as_any_mut().downcast_mut::<TypedClipAuthoring<f64>>() {
        if let Some(current_val) = current_snapshot.sample_track::<f64>(track_name, current_time) {
            typed.set_position(Position::Absolute(new_start));
            typed.set_duration(new_duration);
            if let ClipKind::Spanned(SpannedClipKind::Tween { from, .. }) = &mut typed.kind {
                *from = current_val;
            }
        }
    } else if let Some(typed) = clip.as_any_mut().downcast_mut::<TypedClipAuthoring<f32>>()
        && let Some(current_val) = current_snapshot.sample_track::<f32>(track_name, current_time)
    {
        typed.set_position(Position::Absolute(new_start));
        typed.set_duration(new_duration);
        if let ClipKind::Spanned(SpannedClipKind::Tween { from, .. }) = &mut typed.kind {
            *from = current_val;
        }
    }
}

fn adapt_subsequent_clip_c0(
    track_node: &mut Box<dyn AnyTrackNode>,
    target_idx: usize,
    spliced_to: f64,
) {
    if let Some(track_ref) = track_node.as_any_mut().downcast_mut::<TrackNode<f64>>() {
        if target_idx < track_ref.commands.len() {
            if let AuthoringCommand::Clip(next_authoring) = &mut track_ref.commands[target_idx] {
                if let Some(typed) = next_authoring
                    .as_any_mut()
                    .downcast_mut::<TypedClipAuthoring<f64>>()
                {
                    if let ClipKind::Spanned(SpannedClipKind::Tween { from, .. }) = &mut typed.kind
                    {
                        *from = spliced_to;
                    }
                }
            }
        }
    }
}

fn adapt_subsequent_clip_c0_f32(
    track_node: &mut Box<dyn AnyTrackNode>,
    target_idx: usize,
    spliced_to: f32,
) {
    if let Some(track_ref) = track_node.as_any_mut().downcast_mut::<TrackNode<f32>>() {
        if target_idx < track_ref.commands.len() {
            if let AuthoringCommand::Clip(next_authoring) = &mut track_ref.commands[target_idx] {
                if let Some(typed) = next_authoring
                    .as_any_mut()
                    .downcast_mut::<TypedClipAuthoring<f32>>()
                {
                    if let ClipKind::Spanned(SpannedClipKind::Tween { from, .. }) = &mut typed.kind
                    {
                        *from = spliced_to;
                    }
                }
            }
        }
    }
}

fn truncate_active_clips(
    track_node: &mut Box<dyn AnyTrackNode>,
    current_time: Duration,
    new_end: Duration,
    current_snapshot: &CompiledTimelineSnapshot,
    track_name: &str,
) -> Option<usize> {
    let labels_map: std::collections::HashMap<String, Duration> = current_snapshot
        .labels()
        .iter()
        .map(|(p, d)| (p.as_str(), *d))
        .collect();

    if let Some(track_ref) = track_node.as_any_mut().downcast_mut::<TrackNode<f64>>() {
        let mut track_duration = Duration::ZERO;
        let mut recent_clip: Option<(Duration, Duration)> = None;
        let mut to_remove = Vec::new();
        let mut insert_pos = None;

        for (idx, cmd) in track_ref.commands.iter_mut().enumerate() {
            if let AuthoringCommand::Clip(authoring) = cmd
                && let Ok(start) = resolve_position(
                    authoring.position(),
                    &labels_map,
                    recent_clip,
                    track_duration,
                )
            {
                let mut dur = authoring.duration();
                let end = start + dur;

                if start == current_time && end > current_time {
                    to_remove.push(idx);
                    if insert_pos.is_none() {
                        insert_pos = Some(idx);
                    }
                } else if start < current_time && end > current_time {
                    let truncated_dur = current_time - start;
                    authoring.set_duration(truncated_dur);
                    dur = truncated_dur;
                    if let Some(current_val) =
                        current_snapshot.sample_track::<f64>(track_name, current_time)
                        && let Some(typed) = authoring
                            .as_any_mut()
                            .downcast_mut::<TypedClipAuthoring<f64>>()
                        && let ClipKind::Spanned(SpannedClipKind::Tween { to, .. }) =
                            &mut typed.kind
                    {
                        *to = current_val;
                    }
                    if insert_pos.is_none() {
                        insert_pos = Some(idx + 1);
                    }
                } else if start >= current_time && start < new_end {
                    to_remove.push(idx);
                }

                recent_clip = Some((start, dur));
                let actual_end = start + dur;
                if actual_end > track_duration {
                    track_duration = actual_end;
                }
            }
        }
        for idx in to_remove.into_iter().rev() {
            track_ref.commands.remove(idx);
        }
        insert_pos
    } else if let Some(track_ref) = track_node.as_any_mut().downcast_mut::<TrackNode<f32>>() {
        let mut track_duration = Duration::ZERO;
        let mut recent_clip: Option<(Duration, Duration)> = None;
        let mut to_remove = Vec::new();
        let mut insert_pos = None;

        for (idx, cmd) in track_ref.commands.iter_mut().enumerate() {
            if let AuthoringCommand::Clip(authoring) = cmd
                && let Ok(start) = resolve_position(
                    authoring.position(),
                    &labels_map,
                    recent_clip,
                    track_duration,
                )
            {
                let mut dur = authoring.duration();
                let end = start + dur;

                if start == current_time && end > current_time {
                    to_remove.push(idx);
                    if insert_pos.is_none() {
                        insert_pos = Some(idx);
                    }
                } else if start < current_time && end > current_time {
                    let truncated_dur = current_time - start;
                    authoring.set_duration(truncated_dur);
                    dur = truncated_dur;
                    if let Some(current_val) =
                        current_snapshot.sample_track::<f32>(track_name, current_time)
                        && let Some(typed) = authoring
                            .as_any_mut()
                            .downcast_mut::<TypedClipAuthoring<f32>>()
                        && let ClipKind::Spanned(SpannedClipKind::Tween { to, .. }) =
                            &mut typed.kind
                    {
                        *to = current_val;
                    }
                    if insert_pos.is_none() {
                        insert_pos = Some(idx + 1);
                    }
                } else if start >= current_time && start < new_end {
                    to_remove.push(idx);
                }

                recent_clip = Some((start, dur));
                let actual_end = start + dur;
                if actual_end > track_duration {
                    track_duration = actual_end;
                }
            }
        }
        for idx in to_remove.into_iter().rev() {
            track_ref.commands.remove(idx);
        }
        insert_pos
    } else {
        None
    }
}

/// High-level runtime coordinator owning an active mutable timeline graph,
/// transport playhead, and atomic epoch execution snapshot.
#[derive(Clone)]
pub struct DynamicTimeline {
    mutator: TimelineGraphMutator,
    current_snapshot: Arc<CompiledTimelineSnapshot>,
    transport: TimelineTransport,
}

impl DynamicTimeline {
    /// Create a dynamic timeline from a declarative hierarchical builder.
    pub fn new(builder: TimelineTreeBuilder) -> Result<Self, TimelineError> {
        let ir = builder.build_ir()?;
        Self::from_ir(ir)
    }

    /// Create a dynamic timeline directly from an authoring IR tree.
    pub fn from_ir(ir: TimelineTreeIr) -> Result<Self, TimelineError> {
        let mutator = TimelineGraphMutator::new(ir);
        let snapshot = mutator.ir().compile_with_epoch(1)?;
        let transport = TimelineTransport::new(snapshot.duration());
        Ok(Self {
            mutator,
            current_snapshot: Arc::new(snapshot),
            transport,
        })
    }

    /// Reference to the current published execution snapshot.
    #[inline]
    pub fn snapshot(&self) -> &Arc<CompiledTimelineSnapshot> {
        &self.current_snapshot
    }

    /// Monotonically increasing epoch identifier of the current execution snapshot.
    #[inline]
    pub fn epoch(&self) -> u64 {
        self.current_snapshot.epoch()
    }

    /// Master playhead transport coordinator reference.
    #[inline]
    pub fn transport(&self) -> &TimelineTransport {
        &self.transport
    }

    /// Master playhead transport coordinator mutable reference.
    #[inline]
    pub fn transport_mut(&mut self) -> &mut TimelineTransport {
        &mut self.transport
    }

    /// Current transport playhead timestamp.
    #[inline]
    pub fn time(&self) -> Duration {
        self.transport.time()
    }

    /// Normalized progress fraction in `[0.0, 1.0]`.
    #[inline]
    pub fn progress(&self) -> f32 {
        self.transport.progress()
    }

    /// Total timeline cycle duration.
    #[inline]
    pub fn duration(&self) -> Duration {
        self.current_snapshot.duration()
    }

    /// Returns `true` if timeline is actively advancing.
    #[inline]
    pub fn is_playing(&self) -> bool {
        self.transport.is_playing()
    }

    /// Returns `true` if timeline playback is paused.
    #[inline]
    pub fn is_paused(&self) -> bool {
        self.transport.is_paused()
    }

    /// Returns `true` if timeline playback has completed.
    #[inline]
    pub fn is_completed(&self) -> bool {
        self.transport.is_completed()
    }

    /// Start or resume playback.
    #[inline]
    pub fn play(&mut self) {
        self.transport.play();
    }

    /// Pause playback.
    #[inline]
    pub fn pause(&mut self) {
        self.transport.pause();
    }

    /// Reverse playback direction.
    #[inline]
    pub fn reverse(&mut self) {
        self.transport.reverse();
    }

    /// Restart playback from `t = 0` in forward direction.
    #[inline]
    pub fn restart(&mut self) {
        self.transport.restart();
    }

    /// Seek transport directly to absolute timestamp `time`.
    #[inline]
    pub fn seek(&mut self, time: Duration) {
        self.transport.seek(time);
    }

    /// Set normalized progress fraction in `[0.0, 1.0]`.
    #[inline]
    pub fn set_progress(&mut self, progress: f32) {
        self.transport.set_progress(progress);
    }

    /// Set transport playback speed multiplier.
    #[inline]
    pub fn set_time_scale(&mut self, scale: f64) {
        self.transport.set_time_scale(scale);
    }

    /// Advance transport by delta time `dt`.
    #[inline]
    pub fn step(&mut self, dt: Duration) -> ClockState {
        self.transport.step(dt)
    }

    /// Sample track `name` at the current transport playhead time.
    #[inline]
    pub fn sample<T: Interpolate + 'static>(&self, name: &str) -> Option<T> {
        self.current_snapshot
            .sample_track::<T>(name, self.transport.time())
    }

    /// Statelessly sample track `name` at an arbitrary timestamp `time`.
    #[inline]
    pub fn sample_at<T: Interpolate + 'static>(&self, name: &str, time: Duration) -> Option<T> {
        self.current_snapshot.sample_track::<T>(name, time)
    }

    /// Sample instantaneous kinematic state for an `f64` track at current playhead time.
    #[inline]
    pub fn sample_kinematic_state(
        &self,
        name: &str,
    ) -> Option<crate::physics::state::KinematicState> {
        self.current_snapshot
            .sample_kinematic_state(name, self.transport.time())
    }

    /// Sample instantaneous kinematic state for an `f64` track at arbitrary timestamp `time`.
    #[inline]
    pub fn sample_kinematic_state_at(
        &self,
        name: &str,
        time: Duration,
    ) -> Option<crate::physics::state::KinematicState> {
        self.current_snapshot.sample_kinematic_state(name, time)
    }

    /// Sample instantaneous position and velocity for an `f64` track at current playhead time.
    #[inline]
    pub fn sample_with_velocity(&self, name: &str) -> Option<(f64, f64)> {
        self.current_snapshot
            .sample_with_velocity_at(name, self.transport.time())
    }

    /// Sample instantaneous position and velocity for an `f64` track at timestamp `time`.
    #[inline]
    pub fn sample_with_velocity_at(&self, name: &str, time: Duration) -> Option<(f64, f64)> {
        self.current_snapshot.sample_with_velocity_at(name, time)
    }

    /// Dynamically mutate the timeline graph, recompiling and atomically swapping the snapshot.
    ///
    /// Preserves continuous transport playhead position $t_{\text{current}}$, transport state
    /// (`Playing`/`Paused`), and playback direction across the atomic epoch swap.
    ///
    /// If duration shrinks below $t_{\text{current}}$, clamps to new duration and handles completion.
    pub fn mutate(
        &mut self,
        mutation: TimelineMutation,
    ) -> Result<
        (
            Arc<CompiledTimelineSnapshot>,
            Option<TargetOwnershipHandoff>,
        ),
        TimelineError,
    > {
        let current_time = self.transport.time();
        let was_playing = self.transport.is_playing();
        let mut staged_mutator = self.mutator.clone();
        let handoff = staged_mutator.apply(mutation, current_time, &self.current_snapshot)?;
        let new_snapshot = staged_mutator.compile_snapshot()?;
        self.mutator = staged_mutator;
        self.current_snapshot = Arc::new(new_snapshot);

        let new_duration = self.current_snapshot.duration();
        self.transport.set_duration(new_duration);

        // Advisor constraint 3: Duration-shrink behavior
        if current_time > new_duration {
            self.transport.seek(new_duration);
            if was_playing && self.transport.direction().is_forward() {
                self.transport.pause();
            }
        }

        Ok((Arc::clone(&self.current_snapshot), handoff))
    }
}
