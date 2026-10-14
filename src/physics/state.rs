//! Headless kinematic state representation decoupled from host DOM or pointer event types.

use std::time::Duration;

/// Headless kinematic state capturing instantaneous position, velocity, and timestamp.
///
/// Completely decoupled from host DOM, windowing, or pointer event types, operating
/// with nanosecond numerical precision.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct KinematicState {
    /// Instantaneous scalar position coordinate $x(t)$.
    pub position: f64,
    /// Instantaneous scalar velocity $v(t) = dx/dt$ in units per second.
    pub velocity: f64,
    /// Absolute or relative elapsed timestamp associated with this state.
    pub timestamp: Duration,
}

impl KinematicState {
    /// Create a new kinematic state with position, velocity, and timestamp.
    #[inline]
    pub const fn new(position: f64, velocity: f64, timestamp: Duration) -> Self {
        Self {
            position,
            velocity,
            timestamp,
        }
    }

    /// Create a resting kinematic state with zero velocity at `timestamp`.
    #[inline]
    pub const fn at_rest(position: f64, timestamp: Duration) -> Self {
        Self {
            position,
            velocity: 0.0,
            timestamp,
        }
    }

    /// Advance kinematic state forward by duration `dt` assuming ballistic / constant velocity progression:
    ///
    /// $$x(t + \Delta t) = x(t) + v(t) \cdot \Delta t$$
    /// $$t' = t + \Delta t$$
    pub fn step(&self, dt: Duration) -> Self {
        let dt_secs = dt.as_secs_f64();
        Self {
            position: self.position + self.velocity * dt_secs,
            velocity: self.velocity,
            timestamp: self.timestamp + dt,
        }
    }

    /// Advance kinematic state forward by duration `dt` with an explicit updated velocity:
    ///
    /// $$x(t + \Delta t) = x(t) + v_{\text{new}} \cdot \Delta t$$
    /// $$v' = v_{\text{new}}$$
    /// $$t' = t + \Delta t$$
    pub fn step_with_velocity(&self, dt: Duration, new_velocity: f64) -> Self {
        let dt_secs = dt.as_secs_f64();
        Self {
            position: self.position + new_velocity * dt_secs,
            velocity: new_velocity,
            timestamp: self.timestamp + dt,
        }
    }

    /// Advance kinematic state forward under constant acceleration $a$:
    ///
    /// $$x(t + \Delta t) = x(t) + v(t) \cdot \Delta t + \frac{1}{2} a \Delta t^2$$
    /// $$v(t + \Delta t) = v(t) + a \Delta t$$
    pub fn step_with_acceleration(&self, dt: Duration, acceleration: f64) -> Self {
        let dt_secs = dt.as_secs_f64();
        Self {
            position: self.position
                + self.velocity * dt_secs
                + 0.5 * acceleration * dt_secs * dt_secs,
            velocity: self.velocity + acceleration * dt_secs,
            timestamp: self.timestamp + dt,
        }
    }

    /// Return `true` if instantaneous velocity magnitude is within `epsilon` threshold of zero.
    #[inline]
    pub fn is_at_rest(&self, epsilon: f64) -> bool {
        self.velocity.abs() <= epsilon.abs()
    }

    /// Builder method to update the position coordinate.
    #[inline]
    pub fn with_position(mut self, position: f64) -> Self {
        self.position = position;
        self
    }

    /// Builder method to update the velocity.
    #[inline]
    pub fn with_velocity(mut self, velocity: f64) -> Self {
        self.velocity = velocity;
        self
    }

    /// Builder method to update the timestamp.
    #[inline]
    pub fn with_timestamp(mut self, timestamp: Duration) -> Self {
        self.timestamp = timestamp;
        self
    }
}

impl Default for KinematicState {
    #[inline]
    fn default() -> Self {
        Self::at_rest(0.0, Duration::ZERO)
    }
}

impl std::fmt::Display for KinematicState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "KinematicState(pos: {:.4}, vel: {:.4}, t: {:?})",
            self.position, self.velocity, self.timestamp
        )
    }
}
