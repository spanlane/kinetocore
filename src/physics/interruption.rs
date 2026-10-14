//! Mid-flight interruption handling, policy contracts, and C^1 velocity-preserving handoffs.

use std::time::Duration;

use crate::physics::inertia::{InertiaConfig, InertiaContinuation};
use crate::physics::snap::SnapPolicy;
use crate::physics::state::KinematicState;
use crate::spring::{estimate_settle_duration, Spring, SpringConfig, SpringError};
use crate::timeline::clip::{Clip, SpringClipEnd};

/// Formal interruption policy dictating how an active motion or timeline is handled when interrupted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum InterruptionPolicy {
    /// Captures instantaneous kinematic state and pauses active evaluation.
    #[default]
    Pause,
    /// Captures instantaneous kinematic state and smoothly redirects trajectory towards a new target
    /// while strictly preserving $C^1$ velocity continuity.
    Retarget,
    /// Immediately halts active motion, capturing instantaneous state and aborting playback.
    Cancel,
}

impl InterruptionPolicy {
    /// Returns `true` if this policy is [`InterruptionPolicy::Pause`].
    #[inline]
    pub fn is_pause(&self) -> bool {
        matches!(self, Self::Pause)
    }

    /// Returns `true` if this policy is [`InterruptionPolicy::Retarget`].
    #[inline]
    pub fn is_retarget(&self) -> bool {
        matches!(self, Self::Retarget)
    }

    /// Returns `true` if this policy is [`InterruptionPolicy::Cancel`].
    #[inline]
    pub fn is_cancel(&self) -> bool {
        matches!(self, Self::Cancel)
    }
}

/// Create an inertia continuation from a kinematic state, preserving $C^1$ velocity.
///
/// Projects natural resting target $x_{\infty} = x_0 + v_0 \tau$.
/// At continuation start ($t = 0$), $x(0) = \text{state.position}$ and $v(0) = \text{state.velocity}$.
#[inline]
pub fn handoff_to_inertia(
    state: &KinematicState,
    config: InertiaConfig,
) -> InertiaContinuation {
    InertiaContinuation::new(state.position, state.velocity, config)
}

/// Create an inertia continuation from a kinematic state targeting an explicit coordinate,
/// preserving initial position and initial velocity ($C^1$ continuity).
#[inline]
pub fn handoff_to_inertia_with_target(
    state: &KinematicState,
    target: f64,
    config: InertiaConfig,
) -> InertiaContinuation {
    InertiaContinuation::with_target(state.position, state.velocity, target, config)
}

/// Create an inertia continuation from a kinematic state with an automatic snap policy.
///
/// Snaps the natural resting target while strictly preserving initial position
/// and initial velocity ($C^1$ continuity).
#[inline]
pub fn handoff_to_inertia_snapped(
    state: &KinematicState,
    snap_policy: SnapPolicy,
    config: InertiaConfig,
) -> InertiaContinuation {
    let natural_target = state.position + state.velocity * config.tau();
    let snapped_target = snap_policy.snap(natural_target);
    InertiaContinuation::with_target(state.position, state.velocity, snapped_target, config)
}

/// Create an analytical spring motion from a kinematic state, preserving $C^1$ velocity.
///
/// Initiates mass-spring-damper dynamics starting at `state.position` moving with instantaneous
/// velocity `state.velocity` towards destination equilibrium `target`.
#[inline]
pub fn handoff_to_spring(
    state: &KinematicState,
    target: f64,
    config: SpringConfig,
) -> Result<Spring, SpringError> {
    Spring::new(config, state.position, target, state.velocity)
}

/// Create a timeline spring clip from a kinematic state and destination coordinate,
/// preserving $C^1$ initial velocity.
pub fn handoff_to_spring_clip(
    id: usize,
    start_time: Duration,
    state: &KinematicState,
    target: f64,
    config: SpringConfig,
    end_policy: SpringClipEnd,
) -> Clip<f64> {
    let duration = match end_policy {
        SpringClipEnd::Fixed(d) => d,
        SpringClipEnd::Settled {
            position_epsilon,
            velocity_epsilon,
        } => {
            let disp = (target - state.position).abs();
            let d = estimate_settle_duration(
                &config,
                disp,
                state.velocity,
                position_epsilon,
                velocity_epsilon,
            );
            d.max(Duration::from_micros(1))
        }
    };

    Clip::spring(
        id,
        start_time,
        duration,
        state.position,
        target,
        config,
        end_policy,
    )
}

/// High-level outcome of evaluating an interruption policy against an active kinematic state.
#[derive(Debug, Clone, PartialEq)]
pub enum InterruptionOutcome {
    /// Motion paused at captured state.
    Paused(KinematicState),
    /// Motion retargeted into a new spring continuation preserving $C^1$ velocity.
    RetargetedSpring(Spring),
    /// Motion retargeted into an inertia continuation preserving $C^1$ velocity.
    RetargetedInertia(InertiaContinuation),
    /// Motion canceled at captured state.
    Canceled(KinematicState),
}

/// Apply an interruption policy to an active kinematic state targeting a spring continuation.
pub fn interrupt_spring(
    policy: InterruptionPolicy,
    current_state: &KinematicState,
    new_target: f64,
    config: SpringConfig,
) -> Result<InterruptionOutcome, SpringError> {
    match policy {
        InterruptionPolicy::Pause => Ok(InterruptionOutcome::Paused(*current_state)),
        InterruptionPolicy::Retarget => {
            let spring = handoff_to_spring(current_state, new_target, config)?;
            Ok(InterruptionOutcome::RetargetedSpring(spring))
        }
        InterruptionPolicy::Cancel => Ok(InterruptionOutcome::Canceled(*current_state)),
    }
}

/// Apply an interruption policy to an active kinematic state targeting an inertia continuation.
pub fn interrupt_inertia(
    policy: InterruptionPolicy,
    current_state: &KinematicState,
    config: InertiaConfig,
) -> InterruptionOutcome {
    match policy {
        InterruptionPolicy::Pause => InterruptionOutcome::Paused(*current_state),
        InterruptionPolicy::Retarget => {
            let inertia = handoff_to_inertia(current_state, config);
            InterruptionOutcome::RetargetedInertia(inertia)
        }
        InterruptionPolicy::Cancel => InterruptionOutcome::Canceled(*current_state),
    }
}
