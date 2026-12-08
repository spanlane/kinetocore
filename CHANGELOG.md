# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.3.1](https://github.com/spanlane/kinetocore/compare/v0.3.0...v0.3.1) - 2026-12-08

### Other

- migrate metadata and workflows from techton to spanlane
- *(readme)* add icon header, update physics/timeline docs, and remove ephemeral notes
- apply rustfmt across src and tests

## [0.3.0] - 2026-10-14

### Added
- **Phase 9: Interactive Physics & Gesture Continuations (`kinetocore::physics`)**:
  - Headless analytical inertia decay solver with power-law velocity dissipation ($v(t) = v_0 \cdot d^t$).
  - Boundary resolution policies: `None`, `Clamp { min, max }`, and `Bounce { min, max, spring, overdrag_elasticity }`.
  - Rubberband overdrag elasticity transform with monotonic hyperbolic scaling.
  - Anchor point snapping (`SnapPolicy::Nearest`, `SnapPolicy::Directional`, `SnapPolicy::Custom`).
  - Kinematic state capture buffer (`KinematicSampleBuffer`) tracking velocity and acceleration history with exponentially weighted moving averages.
  - Interruption outcome and policy model (`InterruptionPolicy::HandoffToSpring`, `InterruptionPolicy::Cancel`, `InterruptionPolicy::ClampToBoundary`).
  - Finite `SpringClip` duration resolution with analytical settle-time estimation (`estimate_settle_duration`).
- **Phase 10: Composable Timeline Graphs & Dynamic Mutation (`kinetocore::timeline`)**:
  - Hierarchical authoring IR (`TimelineTreeBuilder`, `SubTimelineBuilder`, `TimelineNode`, `TimelineTreeIr`).
  - Multi-level affine local time coordinate mapping ($t_{\text{local}} = (t_{\text{parent}} - t_{\text{offset}}) \times \text{timeScale}$) with dynamic duration aggregation.
  - Fail-closed structured label paths (`LabelPath`) with `::` delimiter addressing and collision rejection.
  - Flattening compiler emitting immutable flat `CompiledTimelineSnapshot` for zero-overhead hot-loop playback.
  - Dynamic runtime graph mutator (`TimelineGraphMutator`, `DynamicTimeline`) with monotonic epoch advancement (`epoch += 1`).
  - Non-retroactive past insertion invariant ($t_{\text{end}} < t_{\text{current}}$) and playhead position preservation across snapshot swaps.
  - Active overlap policies (`ActiveOverlapPolicy::RejectIfActiveOverlap`, `ActiveOverlapPolicy::ApplyAtCurrentTime`) with $C^0$ continuity clamping.

### Changed
- **Boundary Policy Separation**:
  - Root and prelude `BoundaryPolicy` (and alias `TrackBoundaryPolicy`) strictly preserves the timeline boundary policy (`HoldInitial`, `ForwardFill`, `HoldTerminal`) with 0% breaking changes for existing timeline code.
  - Physics boundary policy (`None`, `Clamp`, `Bounce`) is namespaced at `kinetocore::physics::BoundaryPolicy` and re-exported in the prelude as `PhysicsBoundaryPolicy`.

### Migration Guide: `BoundaryPolicy` in Timelines vs Physics
```rust
use kinetocore::prelude::*;

// 1. Existing timeline code compiles unchanged:
let _timeline_hold = BoundaryPolicy::HoldInitial;
let _timeline_fill = BoundaryPolicy::ForwardFill;
let _timeline_term: TrackBoundaryPolicy = BoundaryPolicy::HoldTerminal;

// 2. Physics boundary policy is accessed via PhysicsBoundaryPolicy or physics namespace:
let _physics_none = PhysicsBoundaryPolicy::None;
let _physics_clamp = PhysicsBoundaryPolicy::Clamp { min: -100.0, max: 100.0 };
let _physics_bounce = kinetocore::physics::BoundaryPolicy::Bounce {
    min: 0.0,
    max: 500.0,
    spring: SpringConfig::default(),
    overdrag_elasticity: 0.5,
};
```

## [0.2.0] - 2026-10-08

### Added

- Closed-form analytical spring solver supporting underdamped, critically damped, and overdamped regimes (`kinetocore::spring`).
- Near-critical stability boundary protection ($|\zeta - 1.0| \le 10^{-5}$) eliminating division-by-zero or numerical blowup.
- Pure $C^1$ velocity-preserving mid-flight retargeting.
- Settle detection (`is_settled`) and settle duration estimation.
- Multi-track timeline sequencing engine with authoring IR, Position grammar (`Absolute`, `Offset`, `RecentStart`, `RecentEnd`, `Label`), and compiler (`kinetocore::timeline`).
- Monotonic Keyframe boundary validation and compile-time single-track overlap rejection.
- Zero-alloc type-erased track sampling (`TrackSampler`) and deterministic boundary policies (pre-roll hold, gap forward-fill, post-roll hold).
- Master clock transport state machine (`TimelineTransport`) with play, pause, seek, reverse, time_scale, and scrubber support.
- Comprehensive analytical verification test suite with sampling cadence independence (100 tests).

## [0.1.1](https://github.com/techton7/kinetocore/compare/v0.1.0...v0.1.1) - 2026-09-21

### Added

- *(kinetocore)* add phase-1 value core

### Other

- release v0.1.0

## [0.1.0](https://github.com/techton7/kinetocore/releases/tag/v0.1.0) - 2026-09-15

### Added

- initial commit for kinetocore
