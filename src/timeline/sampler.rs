//! Boundary evaluation policies and type-erased track sampling contracts.

use std::time::Duration;

/// Deterministic boundary evaluation policy for timeline tracks.
///
/// Dictates playback and evaluation semantics when querying timestamps
/// that fall outside of active clip intervals.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BoundaryPolicy {
    /// Pre-roll policy ($t < t_{\text{start}}$): holds initial value of the track.
    HoldInitial,
    /// Inter-clip gap policy ($t_{\text{prev.end}} < t < t_{\text{next.start}}$): forward-fills terminal value of preceding clip.
    ForwardFill,
    /// Post-roll policy ($t > t_{\text{end}}$): holds terminal value of the track's last clip.
    HoldTerminal,
}

/// Type alias for timeline [`BoundaryPolicy`] to avoid naming collisions with physics boundary policies.
pub type TrackBoundaryPolicy = BoundaryPolicy;

/// Type-erased trait for querying and sampling compiled tracks without knowing their target generic type.
pub trait TrackSampler: std::any::Any + Send + Sync {
    /// Return the name of the track.
    fn name(&self) -> &str;
    /// Return the total duration of the track.
    fn duration(&self) -> Duration;
    /// Cast this track to `&dyn Any` for type-erased downcasting.
    fn as_any(&self) -> &dyn std::any::Any;
}

use crate::interpolate::Interpolate;
use crate::spring::{Spring, SpringConfig};

/// Sample an analytical spring transition from `from` to `to` at local elapsed duration `tau`.
///
/// Returns `from` if `tau <= Duration::ZERO`.
/// Evaluates the normalized analytical step response and interpolates `from` to `to`.
pub fn sample_spring_clip<T: Interpolate>(
    from: &T,
    to: &T,
    config: &SpringConfig,
    tau: Duration,
) -> T {
    let tau_secs = tau.as_secs_f64();
    if tau_secs <= 0.0 {
        return from.clone();
    }
    let spring = match Spring::new(*config, 0.0, 1.0, 0.0) {
        Ok(s) => s,
        Err(_) => return to.clone(),
    };
    let ratio = spring.sample_secs(tau_secs).position;
    from.interpolate_f64(to, ratio)
}

/// Sample an analytical spring transition ratio alongside its instantaneous velocity.
///
/// Returns `(position_ratio, velocity_ratio)` where `position_ratio` advances towards `1.0`
/// and `velocity_ratio` is the time derivative in $\text{s}^{-1}$.
pub fn sample_spring_clip_ratio_with_velocity(
    config: &SpringConfig,
    tau: Duration,
) -> (f64, f64) {
    let tau_secs = tau.as_secs_f64();
    if tau_secs <= 0.0 {
        return (0.0, 0.0);
    }
    let spring = match Spring::new(*config, 0.0, 1.0, 0.0) {
        Ok(s) => s,
        Err(_) => return (1.0, 0.0),
    };
    let state = spring.sample_secs(tau_secs);
    (state.position, state.velocity)
}
