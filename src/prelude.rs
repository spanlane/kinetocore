//! Convenience re-exports of core kinetocore types.

pub use crate::clock::{AnimClock, ClockState};
pub use crate::direction::PlaybackDirection;
pub use crate::ease::Ease;
pub use crate::interpolate::{Interpolate, lerp};
pub use crate::physics::{
    BoundaryPolicy as PhysicsBoundaryPolicy, InertiaConfig, InertiaContinuation,
    InterruptionOutcome, InterruptionPolicy, KinematicSampleBuffer, KinematicState, SnapPolicy,
    apply_overdrag, handoff_to_inertia, handoff_to_inertia_snapped, handoff_to_inertia_with_target,
    handoff_to_spring, handoff_to_spring_clip,
};
pub use crate::repeat::{RepeatCount, RepeatStrategy};
pub use crate::spring::{
    DampingRegime, Spring, SpringConfig, SpringError, SpringState, estimate_settle_duration,
};
pub use crate::state::TweenEndpoints;
pub use crate::target::{IntoTargetSampler, Target, TargetSampler};
pub use crate::timeline::{
    BoundaryPolicy, Clip, ClipKind, CompiledTimeline, CompiledTrack, InstantClipKind, Keyframe,
    OffsetSign, Position, SignedDuration, SpannedClipKind, SpringClipEnd, Timeline,
    TimelineBuilder, TimelineError, TimelineTransport, TrackBoundaryPolicy, TrackBuilder,
    TrackSampler, TransportState, sample_spring_clip, validate_keyframes,
};
pub use crate::tween::Tween;
