//! Headless interactive physics, momentum continuations, and boundary kinematic resolvers.

pub mod boundary;
pub mod buffer;
pub mod inertia;
pub mod interruption;
pub mod snap;
pub mod state;

pub use boundary::{apply_overdrag, BoundaryPolicy};
pub use buffer::KinematicSampleBuffer;
pub use inertia::{InertiaConfig, InertiaContinuation};
pub use interruption::{
    handoff_to_inertia, handoff_to_inertia_snapped, handoff_to_inertia_with_target,
    handoff_to_spring, handoff_to_spring_clip, interrupt_inertia, interrupt_spring,
    InterruptionOutcome, InterruptionPolicy,
};
pub use snap::SnapPolicy;
pub use state::KinematicState;
