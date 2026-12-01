//! Boundary constraint policies and overdrag resistance resolution.

use crate::spring::SpringConfig;

/// Pure functional overdrag resistance calculation scaling displacement beyond bounds
/// by elasticity factor $\rho \in (0.0, 1.0]$ (default 0.35).
#[inline]
pub fn apply_overdrag(pos: f64, min: f64, max: f64, elasticity: f64) -> f64 {
    let (lo, hi) = if min <= max { (min, max) } else { (max, min) };
    if pos < lo {
        lo + (pos - lo) * elasticity
    } else if pos > hi {
        hi + (pos - hi) * elasticity
    } else {
        pos
    }
}

/// Boundary resolution policy governing allowable kinematic motion limits.
#[derive(Debug, Clone, PartialEq, Default)]
pub enum BoundaryPolicy {
    /// Unconstrained: No spatial bounds enforced.
    #[default]
    None,
    /// Hard clamp: Physical hard wall strictly restricting position to $[\min, \max]$.
    Clamp {
        /// Lower spatial boundary limit.
        min: f64,
        /// Upper spatial boundary limit.
        max: f64,
    },
    /// Elastic bounce-back: Overdrag resistance during active drag, spring snapback on release.
    Bounce {
        /// Lower spatial boundary limit.
        min: f64,
        /// Upper spatial boundary limit.
        max: f64,
        /// Damped return spring configuration targeting the violated boundary.
        spring: SpringConfig,
        /// Elasticity factor scaling overdrag displacement ($\rho \in (0.0, 1.0]$, default 0.35).
        overdrag_elasticity: f64,
    },
}

impl BoundaryPolicy {
    /// Create a hard clamping boundary policy.
    pub fn clamp(min: f64, max: f64) -> Self {
        Self::Clamp { min, max }
    }

    /// Create an elastic bounce boundary policy with default overdrag elasticity (0.35).
    pub fn bounce(min: f64, max: f64, spring: SpringConfig) -> Self {
        Self::Bounce {
            min,
            max,
            spring,
            overdrag_elasticity: 0.35,
        }
    }

    /// Create an elastic bounce boundary policy with custom overdrag elasticity.
    pub fn bounce_with_elasticity(
        min: f64,
        max: f64,
        spring: SpringConfig,
        overdrag_elasticity: f64,
    ) -> Self {
        Self::Bounce {
            min,
            max,
            spring,
            overdrag_elasticity,
        }
    }

    /// Associated function applying elastic overdrag damping beyond $[\min, \max]$.
    #[inline]
    pub fn apply_overdrag(pos: f64, min: f64, max: f64, elasticity: f64) -> f64 {
        apply_overdrag(pos, min, max, elasticity)
    }

    /// Clamp a position coordinate strictly to the policy boundaries.
    ///
    /// For [`BoundaryPolicy::None`], returns `pos` unconstrained.
    /// For [`BoundaryPolicy::Clamp`] and [`BoundaryPolicy::Bounce`], restricts `pos` to $[\min, \max]$.
    pub fn clamp_position(&self, pos: f64) -> f64 {
        match self {
            Self::None => pos,
            Self::Clamp { min, max } | Self::Bounce { min, max, .. } => {
                let (lo, hi) = if min <= max {
                    (*min, *max)
                } else {
                    (*max, *min)
                };
                pos.clamp(lo, hi)
            }
        }
    }

    /// Return the boundary bounds $(\min, \max)$ if constrained.
    pub fn bounds(&self) -> Option<(f64, f64)> {
        match self {
            Self::None => None,
            Self::Clamp { min, max } | Self::Bounce { min, max, .. } => {
                let (lo, hi) = if min <= max {
                    (*min, *max)
                } else {
                    (*max, *min)
                };
                Some((lo, hi))
            }
        }
    }
}
