//! Convenience re-exports of core kinetocore types.

pub use crate::clock::{AnimClock, ClockState};
pub use crate::direction::PlaybackDirection;
pub use crate::ease::Ease;
pub use crate::interpolate::{lerp, Interpolate};
pub use crate::physics::{
    apply_overdrag, BoundaryPolicy as PhysicsBoundaryPolicy, handoff_to_inertia, handoff_to_inertia_snapped,
    handoff_to_inertia_with_target, handoff_to_spring, handoff_to_spring_clip, InertiaConfig,
    InertiaContinuation, InterruptionOutcome, InterruptionPolicy, KinematicSampleBuffer,
    KinematicState, SnapPolicy,
};
pub use crate::repeat::{RepeatCount, RepeatStrategy};
pub use crate::spring::{
    estimate_settle_duration, DampingRegime, Spring, SpringConfig, SpringError, SpringState,
};
pub use crate::state::TweenEndpoints;
pub use crate::target::{IntoTargetSampler, Target, TargetSampler};
pub use crate::timeline::{
    sample_spring_clip, validate_keyframes, BoundaryPolicy, Clip, ClipKind, CompiledTimeline,
    CompiledTrack, InstantClipKind, Keyframe, OffsetSign, Position, SignedDuration, SpannedClipKind,
    SpringClipEnd, Timeline, TimelineBuilder, TimelineError, TimelineTransport, TrackBoundaryPolicy,
    TrackBuilder, TrackSampler, TransportState,
};
pub use crate::tween::Tween;
