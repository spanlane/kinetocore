//! Tests for C^1 velocity-preserving handoffs into InertiaContinuation and Spring.

use std::time::Duration;

use kinetocore::physics::{
    handoff_to_inertia, handoff_to_inertia_snapped, handoff_to_inertia_with_target,
    handoff_to_spring, handoff_to_spring_clip, InertiaConfig, KinematicSampleBuffer,
    KinematicState, SnapPolicy,
};
use kinetocore::spring::SpringConfig;
use kinetocore::timeline::SpringClipEnd;

#[test]
fn test_hitchless_handoff_to_inertia_c1_continuity() {
    // Simulate pointer drag with active release velocity
    let mut buffer = KinematicSampleBuffer::<16>::new();
    buffer.push(100.0, Duration::from_millis(0));
    buffer.push(120.0, Duration::from_millis(16));
    buffer.push(140.0, Duration::from_millis(32));
    buffer.push(160.0, Duration::from_millis(48)); // dx = 20px / 16ms = 1250 px/s

    let release_state = buffer
        .estimate_kinematic_state(
            Duration::from_millis(100),
            Duration::from_millis(200),
            1.0,
        )
        .expect("buffer should produce valid state");

    assert_eq!(release_state.position, 160.0);
    assert!((release_state.velocity - 1250.0).abs() < 1e-4);

    let config = InertiaConfig::from_tau(0.35); // tau = 350ms
    let continuation = handoff_to_inertia(&release_state, config);

    // C^0 Spatial Continuity: zero coordinate jump at t = 0
    let (pos_0, vel_0) = continuation.sample_at(Duration::ZERO);
    assert_eq!(pos_0, release_state.position);

    // C^1 Velocity Continuity: exact matching instantaneous velocity at t = 0 (zero hitch)
    assert_eq!(vel_0, release_state.velocity);

    // Verify numerical derivative as dt -> 0: dx/dt = (x(dt) - x(0)) / dt == v0
    let dt = Duration::from_micros(100); // 0.1ms
    let (pos_dt, _) = continuation.sample_at(dt);
    let numerical_v0 = (pos_dt - pos_0) / dt.as_secs_f64();
    assert!(
        (numerical_v0 - release_state.velocity).abs() < 1.0,
        "Numerical derivative {} deviates from expected v0 {}",
        numerical_v0,
        release_state.velocity
    );

    // Projected natural target
    let expected_target = release_state.position + release_state.velocity * config.tau();
    assert!((continuation.natural_target() - expected_target).abs() < 1e-6);
    assert!((continuation.target() - expected_target).abs() < 1e-6);
}

#[test]
fn test_hitchless_handoff_to_inertia_with_snap_c1_continuity() {
    let state = KinematicState::new(100.0, 800.0, Duration::from_millis(200));
    let config = InertiaConfig::from_tau(0.4); // natural target = 100 + 800 * 0.4 = 420.0

    // Snap to discrete 100px grid
    let snap_policy = SnapPolicy::interval(100.0, 0.0); // 420 snaps to 400.0
    let continuation = handoff_to_inertia_snapped(&state, snap_policy, config);

    // C^0 position preservation
    assert_eq!(continuation.initial_position(), 100.0);
    // C^1 velocity preservation
    assert_eq!(continuation.initial_velocity(), 800.0);

    // Snapped destination
    assert_eq!(continuation.target(), 400.0);

    // Sample at t = 0 must retain state position and velocity
    let (pos_0, vel_0) = continuation.sample_at(Duration::ZERO);
    assert_eq!(pos_0, 100.0);
    assert_eq!(vel_0, 800.0);
}

#[test]
fn test_hitchless_handoff_to_inertia_with_explicit_target() {
    let state = KinematicState::new(50.0, -400.0, Duration::from_millis(100));
    let config = InertiaConfig::from_tau(0.3);
    let target = 0.0;

    let continuation = handoff_to_inertia_with_target(&state, target, config);
    assert_eq!(continuation.initial_position(), 50.0);
    assert_eq!(continuation.initial_velocity(), -400.0);
    assert_eq!(continuation.target(), 0.0);

    let (pos_0, vel_0) = continuation.sample_at(Duration::ZERO);
    assert_eq!(pos_0, 50.0);
    assert_eq!(vel_0, -400.0);
}

#[test]
fn test_hitchless_handoff_to_spring_c1_continuity() {
    // Interrupted mid-flight state: position = 120.0, moving right at 350.0 px/s
    let state = KinematicState::new(120.0, 350.0, Duration::from_millis(300));
    let target = 500.0;
    let config = SpringConfig::DEFAULT;

    let spring = handoff_to_spring(&state, target, config).unwrap();

    // C^0 Spatial Continuity: x(0) == state.position
    let s0 = spring.sample(Duration::ZERO);
    assert_eq!(s0.position, state.position);

    // C^1 Velocity Continuity: v(0) == state.velocity (zero hitch!)
    assert_eq!(s0.velocity, state.velocity);

    // Verify numerical derivative at small dt
    let dt = Duration::from_micros(100);
    let s_dt = spring.sample(dt);
    let numerical_v0 = (s_dt.position - s0.position) / dt.as_secs_f64();
    assert!(
        (numerical_v0 - state.velocity).abs() < 2.0,
        "Numerical derivative {} deviates from expected spring v0 {}",
        numerical_v0,
        state.velocity
    );
}

#[test]
fn test_hitchless_handoff_to_spring_clip() {
    let state = KinematicState::new(80.0, -150.0, Duration::from_millis(400));
    let target = 0.0;
    let config = SpringConfig::BOUNCY;
    let end_policy = SpringClipEnd::DEFAULT;

    let clip = handoff_to_spring_clip(
        42,
        Duration::from_secs(1),
        &state,
        target,
        config,
        end_policy,
    );

    assert_eq!(clip.id, 42);
    assert_eq!(clip.start_time, Duration::from_secs(1));
    assert!(clip.duration > Duration::ZERO);

    // At clip start_time (t = 1s): position is state.position
    let (pos_start, _) = clip.sample_with_velocity_at(Duration::from_secs(1));
    assert_eq!(pos_start, 80.0);
}
