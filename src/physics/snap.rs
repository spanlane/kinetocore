//! Target snapping policies for inertia continuation trajectories.

/// Pure deterministic snapping policies for momentum-projected landing targets.
#[allow(unpredictable_function_pointer_comparisons)]
#[derive(Debug, Clone, PartialEq, Default)]
pub enum SnapPolicy {
    /// None: Natural projected resting target is accepted without modification.
    #[default]
    None,
    /// Grid interval: Snaps to regular discrete intervals.
    Interval {
        /// Discrete interval step magnitude (e.g. column width or card size).
        step: f64,
        /// Origin offset shift for the grid interval.
        offset: f64,
    },
    /// Discrete anchor points: Snaps to nearest coordinate in a predefined set.
    Points(Vec<f64>),
    /// Pure custom modifier: Evaluates a side-effect-free function pointer.
    Custom(fn(f64) -> f64),
}

impl SnapPolicy {
    /// Create a regular interval snapping policy with explicit offset.
    pub fn interval(step: f64, offset: f64) -> Self {
        Self::Interval { step, offset }
    }

    /// Create a discrete anchor points snapping policy.
    pub fn points(pts: impl Into<Vec<f64>>) -> Self {
        Self::Points(pts.into())
    }

    /// Create a custom function pointer snapping policy.
    pub fn custom(f: fn(f64) -> f64) -> Self {
        Self::Custom(f)
    }

    /// Resolve the final landing target from a projected natural resting position.
    ///
    /// Pure, deterministic, and side-effect-free.
    pub fn resolve(&self, natural_target: f64) -> f64 {
        match self {
            Self::None => natural_target,
            Self::Interval { step, offset } => {
                if step.abs() < 1e-9 {
                    natural_target
                } else {
                    let k = ((natural_target - offset) / step).round();
                    k * step + offset
                }
            }
            Self::Points(points) => {
                if points.is_empty() {
                    return natural_target;
                }
                let mut best = points[0];
                let mut best_dist = (best - natural_target).abs();
                for &p in &points[1..] {
                    let dist = (p - natural_target).abs();
                    if dist < best_dist {
                        best = p;
                        best_dist = dist;
                    }
                }
                best
            }
            Self::Custom(f) => f(natural_target),
        }
    }

    /// Alias for [`Self::resolve`].
    #[inline]
    pub fn snap(&self, natural_target: f64) -> f64 {
        self.resolve(natural_target)
    }
}
