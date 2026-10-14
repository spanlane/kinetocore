//! Timeline clip representations separating instant updates from spanned animations.

use std::time::Duration;

use crate::ease::Ease;
use crate::interpolate::Interpolate;
use crate::spring::SpringConfig;
use crate::timeline::keyframe::Keyframe;

/// Termination policy for a spanned spring clip.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SpringClipEnd {
    /// Clip ends when the spring has analytically settled within position and velocity thresholds.
    Settled {
        /// Position threshold epsilon.
        position_epsilon: f64,
        /// Velocity threshold epsilon.
        velocity_epsilon: f64,
    },
    /// Clip has a fixed, user-specified duration.
    Fixed(Duration),
}

impl Default for SpringClipEnd {
    #[inline]
    fn default() -> Self {
        Self::Settled {
            position_epsilon: 1e-3,
            velocity_epsilon: 1e-2,
        }
    }
}

impl SpringClipEnd {
    /// Default settled policy (position_epsilon = 1e-3, velocity_epsilon = 1e-2).
    pub const DEFAULT: Self = Self::Settled {
        position_epsilon: 1e-3,
        velocity_epsilon: 1e-2,
    };

    /// Create a settled policy with custom epsilon thresholds.
    #[inline]
    pub const fn settled(position_epsilon: f64, velocity_epsilon: f64) -> Self {
        Self::Settled {
            position_epsilon,
            velocity_epsilon,
        }
    }

    /// Create a fixed duration policy.
    #[inline]
    pub const fn fixed(duration: Duration) -> Self {
        Self::Fixed(duration)
    }
}

/// Spanned clips with finite, non-zero durations.
#[derive(Debug, Clone, PartialEq)]
pub enum SpannedClipKind<T: Interpolate> {
    /// Continuous tween between `from` and `to` using an easing curve.
    Tween {
        /// Starting value at `start_time`.
        from: T,
        /// Ending value at `start_time + duration`.
        to: T,
        /// Easing formula applied during interpolation.
        ease: Ease,
    },
    /// Constant value held across the clip's duration.
    Hold {
        /// Constant value to maintain.
        value: T,
    },
    /// Multi-keyframe sequence with per-segment easing curves.
    Keyframes {
        /// Monotonically sorted keyframes spanning normalized `[0.0, 1.0]`.
        keyframes: Vec<Keyframe<T>>,
    },
    /// Analytical mass-spring-damper clip between `from` and `to`.
    Spring {
        /// Starting value at `start_time`.
        from: T,
        /// Target equilibrium value at `start_time + duration`.
        to: T,
        /// Physical mass, stiffness, and damping configuration.
        config: SpringConfig,
        /// End policy (settled epsilon thresholds or fixed duration).
        end_policy: SpringClipEnd,
    },
}

/// Instant clips taking place at a discrete point in time (`duration == 0`).
#[derive(Debug, Clone, PartialEq)]
pub enum InstantClipKind<T: Interpolate> {
    /// Discrete set operation immediately applying `value` at `start_time`.
    Set {
        /// Target value to assign.
        value: T,
    },
}

/// Kind of timeline clip: either Instant or Spanned.
#[derive(Debug, Clone, PartialEq)]
pub enum ClipKind<T: Interpolate> {
    /// Zero-duration instant clip.
    Instant(InstantClipKind<T>),
    /// Finite-duration spanned clip.
    Spanned(SpannedClipKind<T>),
}

/// A resolved clip positioned along a track's timeline.
#[derive(Debug, Clone, PartialEq)]
pub struct Clip<T: Interpolate> {
    /// Monotonic unique identifier for this clip.
    pub id: usize,
    /// Absolute timestamp when this clip begins.
    pub start_time: Duration,
    /// Duration of the clip (`Duration::ZERO` for Instant clips).
    pub duration: Duration,
    /// Specific clip variant and parameters.
    pub kind: ClipKind<T>,
}

impl<T: Interpolate> Clip<T> {
    /// Create an instant `Set` clip.
    #[inline]
    pub fn set(id: usize, start_time: Duration, value: T) -> Self {
        Self {
            id,
            start_time,
            duration: Duration::ZERO,
            kind: ClipKind::Instant(InstantClipKind::Set { value }),
        }
    }

    /// Create a spanned `Tween` clip.
    #[inline]
    pub fn tween(
        id: usize,
        start_time: Duration,
        duration: Duration,
        from: T,
        to: T,
        ease: Ease,
    ) -> Self {
        Self {
            id,
            start_time,
            duration,
            kind: ClipKind::Spanned(SpannedClipKind::Tween { from, to, ease }),
        }
    }

    /// Create a spanned `Hold` clip.
    #[inline]
    pub fn hold(id: usize, start_time: Duration, duration: Duration, value: T) -> Self {
        Self {
            id,
            start_time,
            duration,
            kind: ClipKind::Spanned(SpannedClipKind::Hold { value }),
        }
    }

    /// Create a spanned `Keyframes` clip.
    #[inline]
    pub fn keyframes(
        id: usize,
        start_time: Duration,
        duration: Duration,
        keyframes: Vec<Keyframe<T>>,
    ) -> Self {
        Self {
            id,
            start_time,
            duration,
            kind: ClipKind::Spanned(SpannedClipKind::Keyframes { keyframes }),
        }
    }

    /// Create a spanned `Spring` clip.
    #[inline]
    pub fn spring(
        id: usize,
        start_time: Duration,
        duration: Duration,
        from: T,
        to: T,
        config: SpringConfig,
        end_policy: SpringClipEnd,
    ) -> Self {
        Self {
            id,
            start_time,
            duration,
            kind: ClipKind::Spanned(SpannedClipKind::Spring {
                from,
                to,
                config,
                end_policy,
            }),
        }
    }

    /// Calculate the end time of this clip (`start_time + duration`).
    #[inline]
    pub fn end_time(&self) -> Duration {
        self.start_time + self.duration
    }

    /// Returns `true` if this clip is an instant clip (`duration == 0`).
    #[inline]
    pub fn is_instant(&self) -> bool {
        matches!(self.kind, ClipKind::Instant(_))
    }

    /// Returns `true` if this clip is a spanned clip (`duration > 0`).
    #[inline]
    pub fn is_spanned(&self) -> bool {
        matches!(self.kind, ClipKind::Spanned(_))
    }

    /// Return the starting value of this clip.
    pub fn start_value(&self) -> T {
        match &self.kind {
            ClipKind::Instant(InstantClipKind::Set { value }) => value.clone(),
            ClipKind::Spanned(SpannedClipKind::Tween { from, .. }) => from.clone(),
            ClipKind::Spanned(SpannedClipKind::Hold { value }) => value.clone(),
            ClipKind::Spanned(SpannedClipKind::Spring { from, .. }) => from.clone(),
            ClipKind::Spanned(SpannedClipKind::Keyframes { keyframes }) => {
                keyframes
                    .first()
                    .expect("keyframe sequence must contain at least one keyframe")
                    .value
                    .clone()
            }
        }
    }

    /// Return the terminal (ending) value of this clip.
    pub fn terminal_value(&self) -> T {
        match &self.kind {
            ClipKind::Instant(InstantClipKind::Set { value }) => value.clone(),
            ClipKind::Spanned(SpannedClipKind::Tween { to, .. }) => to.clone(),
            ClipKind::Spanned(SpannedClipKind::Hold { value }) => value.clone(),
            ClipKind::Spanned(SpannedClipKind::Spring { to, .. }) => to.clone(),
            ClipKind::Spanned(SpannedClipKind::Keyframes { keyframes }) => {
                keyframes
                    .last()
                    .expect("keyframe sequence must contain at least one keyframe")
                    .value
                    .clone()
            }
        }
    }

    /// Sample this clip at `time` within its active span.
    pub fn sample_at(&self, time: Duration) -> T {
        match &self.kind {
            ClipKind::Instant(InstantClipKind::Set { value }) => value.clone(),
            ClipKind::Spanned(SpannedClipKind::Hold { value }) => value.clone(),
            ClipKind::Spanned(SpannedClipKind::Spring { from, to, config, .. }) => {
                if self.duration.is_zero() || time <= self.start_time {
                    return from.clone();
                }
                if time >= self.end_time() {
                    return to.clone();
                }
                let local_t = time - self.start_time;
                crate::timeline::sampler::sample_spring_clip(from, to, config, local_t)
            }
            ClipKind::Spanned(SpannedClipKind::Tween { from, to, ease }) => {
                if self.duration.is_zero() || time <= self.start_time {
                    return from.clone();
                }
                if time >= self.end_time() {
                    return to.clone();
                }
                let elapsed_nanos = (time - self.start_time).as_nanos() as f64;
                let dur_nanos = self.duration.as_nanos() as f64;
                let tau = (elapsed_nanos / dur_nanos).clamp(0.0, 1.0) as f32;
                let ratio = ease.sample(tau);
                from.interpolate(to, ratio)
            }
            ClipKind::Spanned(SpannedClipKind::Keyframes { keyframes }) => {
                if keyframes.is_empty() {
                    panic!("keyframe sequence must not be empty");
                }
                if self.duration.is_zero() || time <= self.start_time {
                    return keyframes[0].value.clone();
                }
                if time >= self.end_time() {
                    return keyframes[keyframes.len() - 1].value.clone();
                }
                let elapsed_nanos = (time - self.start_time).as_nanos() as f64;
                let dur_nanos = self.duration.as_nanos() as f64;
                let tau = (elapsed_nanos / dur_nanos).clamp(0.0, 1.0) as f32;

                for i in 0..keyframes.len() - 1 {
                    let k_curr = &keyframes[i];
                    let k_next = &keyframes[i + 1];
                    if tau <= k_next.offset {
                        let span = k_next.offset - k_curr.offset;
                        let seg_tau = if span <= 0.0 {
                            0.0
                        } else {
                            ((tau - k_curr.offset) / span).clamp(0.0, 1.0)
                        };
                        let ratio = k_curr.ease.sample(seg_tau);
                        return k_curr.value.interpolate(&k_next.value, ratio);
                    }
                }

                keyframes[keyframes.len() - 1].value.clone()
            }
        }
    }
}

impl Clip<f64> {
    /// Sample instantaneous position and velocity $(x(t), v(t))$ at absolute timestamp `time`.
    ///
    /// For timestamps outside this clip's active span:
    /// - For $t \le \text{start\_time}$, returns `(start_value, 0.0)`.
    /// - For $t \ge \text{end\_time}$, returns `(terminal_value, 0.0)`.
    pub fn sample_with_velocity_at(&self, time: Duration) -> (f64, f64) {
        match &self.kind {
            ClipKind::Instant(InstantClipKind::Set { value }) => (*value, 0.0),
            ClipKind::Spanned(SpannedClipKind::Hold { value }) => (*value, 0.0),
            ClipKind::Spanned(SpannedClipKind::Spring {
                from,
                to,
                config,
                ..
            }) => {
                if self.duration.is_zero() || time <= self.start_time {
                    return (*from, 0.0);
                }
                if time >= self.end_time() {
                    return (*to, 0.0);
                }
                let local_t = time - self.start_time;
                let (pos_ratio, vel_ratio) =
                    crate::timeline::sampler::sample_spring_clip_ratio_with_velocity(config, local_t);
                let pos = from + (to - from) * pos_ratio;
                let vel = (to - from) * vel_ratio;
                (pos, vel)
            }
            ClipKind::Spanned(SpannedClipKind::Tween { from, to, ease }) => {
                if self.duration.is_zero() || time <= self.start_time {
                    return (*from, 0.0);
                }
                if time >= self.end_time() {
                    return (*to, 0.0);
                }
                let elapsed_nanos = (time - self.start_time).as_nanos() as f64;
                let dur_nanos = self.duration.as_nanos() as f64;
                let dur_secs = self.duration.as_secs_f64();
                let tau = (elapsed_nanos / dur_nanos).clamp(0.0, 1.0) as f32;

                let ratio = ease.sample(tau);
                let pos = from + (to - from) * (ratio as f64);

                let d_ratio = ease.derivative(tau) as f64;
                let vel = if dur_secs > 0.0 {
                    ((to - from) / dur_secs) * d_ratio
                } else {
                    0.0
                };
                (pos, vel)
            }
            ClipKind::Spanned(SpannedClipKind::Keyframes { keyframes }) => {
                if keyframes.is_empty() {
                    panic!("keyframe sequence must not be empty");
                }
                if self.duration.is_zero() || time <= self.start_time {
                    return (keyframes[0].value, 0.0);
                }
                if time >= self.end_time() {
                    return (keyframes[keyframes.len() - 1].value, 0.0);
                }
                let elapsed_nanos = (time - self.start_time).as_nanos() as f64;
                let dur_nanos = self.duration.as_nanos() as f64;
                let dur_secs = self.duration.as_secs_f64();
                let tau = (elapsed_nanos / dur_nanos).clamp(0.0, 1.0) as f32;

                for i in 0..keyframes.len() - 1 {
                    let k_curr = &keyframes[i];
                    let k_next = &keyframes[i + 1];
                    if tau <= k_next.offset {
                        let span = k_next.offset - k_curr.offset;
                        let seg_tau = if span <= 0.0 {
                            0.0
                        } else {
                            ((tau - k_curr.offset) / span).clamp(0.0, 1.0)
                        };
                        let ratio = k_curr.ease.sample(seg_tau);
                        let pos = k_curr.value + (k_next.value - k_curr.value) * (ratio as f64);

                        let seg_dur_secs = dur_secs * (span as f64);
                        let d_ratio = k_curr.ease.derivative(seg_tau) as f64;
                        let vel = if seg_dur_secs > 0.0 {
                            ((k_next.value - k_curr.value) / seg_dur_secs) * d_ratio
                        } else {
                            0.0
                        };
                        return (pos, vel);
                    }
                }

                (keyframes[keyframes.len() - 1].value, 0.0)
            }
        }
    }

    /// Sample the instantaneous kinematic state at absolute timestamp `time`.
    #[inline]
    pub fn sample_kinematic_state(&self, time: Duration) -> crate::physics::state::KinematicState {
        let (pos, vel) = self.sample_with_velocity_at(time);
        crate::physics::state::KinematicState::new(pos, vel, time)
    }
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_clip_constructors_and_helpers() {
        let set_clip = Clip::set(0, Duration::from_secs(1), 42.0f64);
        assert!(set_clip.is_instant());
        assert!(!set_clip.is_spanned());
        assert_eq!(set_clip.duration, Duration::ZERO);
        assert_eq!(set_clip.end_time(), Duration::from_secs(1));

        let tween_clip = Clip::tween(
            1,
            Duration::from_secs(2),
            Duration::from_secs(3),
            0.0f32,
            1.0f32,
            Ease::Linear,
        );
        assert!(!tween_clip.is_instant());
        assert!(tween_clip.is_spanned());
        assert_eq!(tween_clip.end_time(), Duration::from_secs(5));
    }
}
