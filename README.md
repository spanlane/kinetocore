<p align="center">
  <img src="https://raw.githubusercontent.com/spanlane/kinetocore/main/assets/icon.svg" alt="kinetocore logo" width="160" height="160" />
</p>

<h1 align="center">kinetocore</h1>

<p align="center">
  <strong>Pure Rust, framework-agnostic physics and multi-track timeline motion engine.</strong>
</p>

<p align="center">
  <a href="https://crates.io/crates/kinetocore"><img src="https://img.shields.io/crates/v/kinetocore.svg" alt="Crates.io" /></a>
  <a href="https://docs.rs/kinetocore"><img src="https://docs.rs/kinetocore/badge.svg" alt="docs.rs" /></a>
  <a href="https://github.com/spanlane/kinetocore/blob/main/LICENSE-MIT"><img src="https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg" alt="License" /></a>
</p>

---

**Kinetocore** is a headless, universal motion and timeline sequencing engine written in pure Rust with **zero UI framework dependencies**. It powers deterministic tweens, analytical spring physics, gesture inertia/handoff, and multi-track timelines across WGPU viewports, Dioxus applications (via [`kinetoxus`](https://github.com/spanlane/kinetoxus)), and headless Rust pipelines.

## Features

- **Interpolation & Easing (`interpolate`, `ease`)**: Generic numeric and array interpolation (`Interpolate`, `lerp`) paired with Robert Penner easing curves (`Ease`, `easing`).
- **Clocks & Tweens (`clock`, `tween`, `repeat`, `direction`)**: Deterministic timekeeping (`AnimClock`, `ClockState`) with repeat, yoyo, playback direction, seek, and `Tween` (`set`, `from_to`).
- **Target-Aware Value Wrappers (`target`)**: Headless target abstractions (`Target`, `TargetSampler`, `IntoTargetSampler`) for lazy start-value sampling and runtime-agnostic value binding.
- **Analytical Spring Engine (`spring`)**: Closed-form 1D mass-spring-damper solver (`Spring`, `SpringConfig`, `SpringState`, `DampingRegime`, `estimate_settle_duration`) with:
  - Built-in presets: `DEFAULT`, `GENTLE`, `WOBBLY`, `STIFF`, `BOUNCY`.
  - Underdamped, critically damped, and overdamped regimes with near-critical stability guards.
  - $C^1$ velocity-preserving mid-flight retargeting (`retarget`) and exact settle detection.
- **Physics & Gesture Continuation (`physics`)**: Velocity tracking (`KinematicState`, `KinematicSampleBuffer`), rubber-band overdrag (`apply_overdrag`), inertial deceleration (`InertiaConfig`, `InertiaContinuation`), snap policies (`SnapPolicy`), interruption handling (`InterruptionPolicy`, `InterruptionOutcome`), and spring/inertia handoffs (`handoff_to_inertia`, `handoff_to_inertia_snapped`, `handoff_to_inertia_with_target`, `handoff_to_spring`, `handoff_to_spring_clip`).
- **Multi-Track Timelines (`timeline`)**: Composable multi-track sequencing with `Timeline`, `TimelineBuilder`, `TrackBuilder`, `CompiledTimeline`, `Keyframe`, `Clip`, `Position`, `BoundaryPolicy`, and `TimelineTransport` (`TransportState`).

## Quick Start

Add `kinetocore` to your `Cargo.toml`:

```toml
[dependencies]
kinetocore = "0.3"
```

```rust
use std::time::Duration;
use kinetocore::{ClockState, Ease, Tween};

fn main() {
    let mut tween = Tween::from_to(0.0_f32, 100.0_f32, Duration::from_secs(1))
        .ease(Ease::QuadInOut);

    let (value, state) = tween.step(Duration::from_millis(500));
    assert!((value - 50.0).abs() < 1e-4);
    assert_eq!(state, ClockState::Active);
}
```

## Ecosystem

- [`kinetoxus`](https://github.com/spanlane/kinetoxus): Dioxus-facing motion hooks (`use_motion`, `use_spring`, `use_timeline`, `use_gesture_continuation`) and signal/handle target adapters built on `kinetocore`.

## License

Dual-licensed under either of:

- Apache License, Version 2.0 ([LICENSE-APACHE](https://github.com/spanlane/kinetocore/blob/main/LICENSE-APACHE) or <http://www.apache.org/licenses/LICENSE-2.0>)
- MIT License ([LICENSE-MIT](https://github.com/spanlane/kinetocore/blob/main/LICENSE-MIT) or <http://opensource.org/licenses/MIT>)

at your option.
