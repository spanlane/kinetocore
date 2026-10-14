//! Exponential inertia decay and landing trajectory calculations.

use std::time::Duration;

/// Configuration parameters for inertia decay simulation.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct InertiaConfig {
    /// Characteristic deceleration time constant (tau in seconds, default ~0.35s).
    pub time_constant: Duration,
    /// Velocity threshold below which movement is considered stopped (default 10.0 px/s).
    pub velocity_cutoff: f64,
    /// Position tolerance to resting target (default 0.5 px).
    pub position_tolerance: f64,
}

impl Default for InertiaConfig {
    fn default() -> Self {
        Self {
            time_constant: Duration::from_millis(350),
            velocity_cutoff: 10.0,
            position_tolerance: 0.5,
        }
    }
}

impl InertiaConfig {
    /// Create a new inertia configuration with explicit parameters.
    pub fn new(time_constant: Duration, velocity_cutoff: f64, position_tolerance: f64) -> Self {
        Self {
            time_constant,
            velocity_cutoff,
            position_tolerance,
        }
    }

    /// Create a new inertia configuration from a time constant tau in seconds.
    pub fn from_tau(tau_secs: f64) -> Self {
        Self {
            time_constant: Duration::from_secs_f64(tau_secs.max(0.0)),
            ..Default::default()
        }
    }

    /// Return the time constant tau in seconds.
    #[inline]
    pub fn tau(&self) -> f64 {
        self.time_constant.as_secs_f64()
    }

    /// Builder method to update the time constant.
    pub fn with_time_constant(mut self, time_constant: Duration) -> Self {
        self.time_constant = time_constant;
        self
    }

    /// Builder method to update the time constant from seconds.
    pub fn with_tau(mut self, tau_secs: f64) -> Self {
        self.time_constant = Duration::from_secs_f64(tau_secs.max(0.0));
        self
    }

    /// Builder method to update the velocity cutoff threshold.
    pub fn with_velocity_cutoff(mut self, velocity_cutoff: f64) -> Self {
        self.velocity_cutoff = velocity_cutoff;
        self
    }

    /// Builder method to update the position tolerance.
    pub fn with_position_tolerance(mut self, position_tolerance: f64) -> Self {
        self.position_tolerance = position_tolerance;
        self
    }
}

/// Headless inertia motion continuation modeling exponential viscous deceleration
/// and deterministic landing target projection.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct InertiaContinuation {
    /// Initial position coordinate at continuation start ($x_0$).
    pub initial_position: f64,
    /// Initial velocity at continuation start ($v_0$).
    pub initial_velocity: f64,
    /// Characteristic deceleration time constant ($\tau$ in seconds).
    pub tau: f64,
    /// Final landing destination target ($x_{\text{target}}$).
    pub target: f64,
    /// Dual-bound finite settle duration satisfying both velocity and position tolerances.
    pub duration: Duration,
}

impl InertiaContinuation {
    /// Create a new inertia continuation resolving natural landing target $x_{\infty} = x_0 + v_0 \tau$.
    pub fn new(initial_position: f64, initial_velocity: f64, config: InertiaConfig) -> Self {
        let tau = config.tau();
        let target = initial_position + initial_velocity * tau;
        Self::with_target(initial_position, initial_velocity, target, config)
    }

    /// Create an inertia continuation targeting an explicit (e.g. snapped) coordinate.
    ///
    /// Recalculates trajectory amplitude $A = x_{\text{target}} - x_0$ to guarantee $C^0$ spatial
    /// continuity without initial position jump.
    pub fn with_target(
        initial_position: f64,
        initial_velocity: f64,
        target: f64,
        config: InertiaConfig,
    ) -> Self {
        let tau = config.tau();
        let amplitude = target - initial_position;

        let duration = if tau <= 0.0 || (amplitude.abs() == 0.0 && initial_velocity == 0.0) {
            Duration::ZERO
        } else {
            // Effective velocity amplitude for trajectory derivative: v_eff = A / tau.
            // If natural target is preserved, A = v0 * tau => v_eff = v0.
            let v_eff = amplitude / tau;

            let v_ratio = if config.velocity_cutoff > 0.0 {
                v_eff.abs() / config.velocity_cutoff
            } else {
                1.0
            };
            let t_v = if v_ratio > 1.0 {
                tau * v_ratio.ln()
            } else {
                0.0
            };

            let x_ratio = if config.position_tolerance > 0.0 {
                amplitude.abs() / config.position_tolerance
            } else {
                1.0
            };
            let t_x = if x_ratio > 1.0 {
                tau * x_ratio.ln()
            } else {
                0.0
            };

            let t_settle = t_v.max(t_x);
            if t_settle > 0.0 {
                Duration::from_secs_f64(t_settle)
            } else {
                Duration::ZERO
            }
        };

        Self {
            initial_position,
            initial_velocity,
            tau,
            target,
            duration,
        }
    }

    /// Return the asymptotic natural resting target $x_{\infty} = x_0 + v_0 \tau$.
    #[inline]
    pub fn natural_target(&self) -> f64 {
        self.initial_position + self.initial_velocity * self.tau
    }

    /// Access the initial position.
    #[inline]
    pub fn initial_position(&self) -> f64 {
        self.initial_position
    }

    /// Access the initial velocity.
    #[inline]
    pub fn initial_velocity(&self) -> f64 {
        self.initial_velocity
    }

    /// Access the deceleration time constant in seconds.
    #[inline]
    pub fn tau(&self) -> f64 {
        self.tau
    }

    /// Access the final landing target.
    #[inline]
    pub fn target(&self) -> f64 {
        self.target
    }

    /// Access the total duration until motion settles.
    #[inline]
    pub fn duration(&self) -> Duration {
        self.duration
    }

    /// Sample the position $x(t)$ and velocity $v(t)$ at elapsed time `time`.
    ///
    /// For $t \le 0$, returns `(initial_position, initial_velocity)`.
    /// For $t \ge \text{duration}$, clamps deterministically to `(target, 0.0)`.
    pub fn sample_at(&self, time: Duration) -> (f64, f64) {
        if time <= Duration::ZERO {
            return (self.initial_position, self.initial_velocity);
        }

        if time >= self.duration {
            return (self.target, 0.0);
        }

        if self.tau <= 0.0 {
            return (self.target, 0.0);
        }

        let t_secs = time.as_secs_f64();
        let amplitude = self.target - self.initial_position;
        let decay = (-t_secs / self.tau).exp();

        let pos = self.target - amplitude * decay;
        let vel = (amplitude / self.tau) * decay;

        (pos, vel)
    }

    /// Sample the instantaneous kinematic state at elapsed time `time`.
    pub fn sample_kinematic_state(&self, time: Duration) -> crate::physics::state::KinematicState {
        let (pos, vel) = self.sample_at(time);
        crate::physics::state::KinematicState::new(pos, vel, time)
    }
}
