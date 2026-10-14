//! Tests for headless KinematicState representations, state stepping, and instantaneous sampling.

use std::time::Duration;

use kinetocore::ease::Ease;
use kinetocore::physics::{
    InertiaConfig, InertiaContinuation, KinematicSampleBuffer, KinematicState,
};
use kinetocore::spring::{Spring, SpringConfig};
use kinetocore::timeline::{Clip, Timeline, TimelineBuilder};

#[test]
fn test_kinematic_state_constructors_and_properties() {
    let state = KinematicState::new(150.0, -250.0, Duration::from_millis(500));
    assert_eq!(state.position, 150.0);
    assert_eq!(state.velocity, -250.0);
    assert_eq!(state.timestamp, Duration::from_millis(500));

    let at_rest = KinematicState::at_rest(100.0, Duration::from_secs(1));
    assert_eq!(at_rest.position, 100.0);
    assert_eq!(at_rest.velocity, 0.0);
    assert_eq!(at_rest.timestamp, Duration::from_secs(1));
    assert!(at_rest.is_at_rest(1e-6));

    let default_state = KinematicState::default();
    assert_eq!(default_state.position, 0.0);
    assert_eq!(default_state.velocity, 0.0);
    assert_eq!(default_state.timestamp, Duration::ZERO);
    assert!(default_state.is_at_rest(0.0));

    // Test builder methods
    let modified = state
        .with_position(200.0)
        .with_velocity(50.0)
        .with_timestamp(Duration::from_secs(2));
    assert_eq!(modified.position, 200.0);
    assert_eq!(modified.velocity, 50.0);
    assert_eq!(modified.timestamp, Duration::from_secs(2));
}

#[test]
fn test_kinematic_state_ballistic_stepping() {
    let s0 = KinematicState::new(10.0, 50.0, Duration::ZERO); // 50 px/s

    // Step 200ms -> dt = 0.2s -> dx = 10.0px -> pos = 20.0px
    let s1 = s0.step(Duration::from_millis(200));
    assert!((s1.position - 20.0).abs() < 1e-9);
    assert_eq!(s1.velocity, 50.0);
    assert_eq!(s1.timestamp, Duration::from_millis(200));

    // Step another 800ms -> dt = 0.8s -> dx = 40.0px -> pos = 60.0px, t = 1000ms
    let s2 = s1.step(Duration::from_millis(800));
    assert!((s2.position - 60.0).abs() < 1e-9);
    assert_eq!(s2.velocity, 50.0);
    assert_eq!(s2.timestamp, Duration::from_secs(1));

    // Step with updated velocity
    let s3 = s2.step_with_velocity(Duration::from_millis(500), -100.0);
    // dx = -100.0 * 0.5 = -50.0 -> pos = 10.0px
    assert!((s3.position - 10.0).abs() < 1e-9);
    assert_eq!(s3.velocity, -100.0);
    assert_eq!(s3.timestamp, Duration::from_millis(1500));

    // Step with acceleration: a = -20.0 px/s^2, dt = 1.0s, v0 = -100.0
    // dx = v0 * dt + 0.5 * a * dt^2 = -100 - 10 = -110 -> pos = 10 - 110 = -100
    // v = v0 + a * dt = -100 - 20 = -120
    let s4 = s3.step_with_acceleration(Duration::from_secs(1), -20.0);
    assert!((s4.position - (-100.0)).abs() < 1e-9);
    assert!((s4.velocity - (-120.0)).abs() < 1e-9);
    assert_eq!(s4.timestamp, Duration::from_millis(2500));
}

#[test]
fn test_kinematic_sample_buffer_state_estimation() {
    let mut buffer = KinematicSampleBuffer::<16>::new();

    // Empty buffer returns None
    assert!(buffer
        .estimate_kinematic_state(
            Duration::from_millis(100),
            Duration::from_millis(200),
            1.0
        )
        .is_none());

    // Single sample returns None (needs at least 2 samples for velocity)
    buffer.push(10.0, Duration::from_millis(0));
    let single_state = buffer
        .estimate_kinematic_state(
            Duration::from_millis(100),
            Duration::from_millis(200),
            1.0
        )
        .unwrap();
    assert_eq!(single_state.position, 10.0);
    assert_eq!(single_state.velocity, 0.0); // Not enough samples for velocity

    // Push uniform motion: 1000 px/s
    buffer.push(20.0, Duration::from_millis(10));
    buffer.push(30.0, Duration::from_millis(20));
    buffer.push(40.0, Duration::from_millis(30));

    let state = buffer
        .estimate_kinematic_state(
            Duration::from_millis(100),
            Duration::from_millis(200),
            1.0,
        )
        .unwrap();

    assert_eq!(state.position, 40.0);
    assert!((state.velocity - 1000.0).abs() < 1e-6);
    assert_eq!(state.timestamp, Duration::from_millis(30));

    // Stale evaluation at future release timestamp
    let stale_state = buffer
        .estimate_kinematic_state_at(
            Duration::from_millis(500), // 470ms later > 200ms stale threshold
            Duration::from_millis(100),
            Duration::from_millis(200),
            1.0,
        )
        .unwrap();
    assert_eq!(stale_state.position, 40.0);
    assert_eq!(stale_state.velocity, 0.0); // Stale hold suppressed
    assert_eq!(stale_state.timestamp, Duration::from_millis(500));
}

#[test]
fn test_inertia_continuation_kinematic_state_sampling() {
    let config = InertiaConfig::from_tau(0.4); // tau = 400ms
    let continuation = InertiaContinuation::new(100.0, 500.0, config);

    // Sample at t = 0
    let s0 = continuation.sample_kinematic_state(Duration::ZERO);
    assert_eq!(s0.position, 100.0);
    assert_eq!(s0.velocity, 500.0);
    assert_eq!(s0.timestamp, Duration::ZERO);

    // Sample at t = tau (400ms): x(t) = target - amplitude * e^-1, v(t) = v0 * e^-1
    let s_tau = continuation.sample_kinematic_state(Duration::from_millis(400));
    let expected_v = 500.0 * (-1.0f64).exp();
    assert!((s_tau.velocity - expected_v).abs() < 1e-4);

    // Sample past duration: clamped to target at rest
    let s_end = continuation.sample_kinematic_state(continuation.duration() + Duration::from_millis(100));
    assert_eq!(s_end.position, continuation.target());
    assert_eq!(s_end.velocity, 0.0);
}

#[test]
fn test_spring_kinematic_state_sampling() {
    let config = SpringConfig::DEFAULT;
    let spring = Spring::new(config, 0.0, 200.0, 50.0).unwrap();

    // Sample at t = 0
    let s0 = spring.sample_kinematic_state(Duration::ZERO);
    assert_eq!(s0.position, 0.0);
    assert_eq!(s0.velocity, 50.0);
    assert_eq!(s0.timestamp, Duration::ZERO);

    // Sample at t = 100ms
    let s1 = spring.sample_kinematic_state(Duration::from_millis(100));
    assert_eq!(s1.position, spring.sample_position(Duration::from_millis(100)));
    assert_eq!(s1.velocity, spring.sample_velocity(Duration::from_millis(100)));
    assert_eq!(s1.timestamp, Duration::from_millis(100));
}

#[test]
fn test_clip_and_timeline_kinematic_state_sampling() {
    let clip = Clip::tween(
        0,
        Duration::from_secs(1),
        Duration::from_secs(2), // 1s to 3s
        0.0f64,
        100.0f64,
        Ease::Linear,
    );

    // Pre-clip
    let s_pre = clip.sample_kinematic_state(Duration::from_millis(500));
    assert_eq!(s_pre.position, 0.0);
    assert_eq!(s_pre.velocity, 0.0);

    // Mid-clip (t = 2s, half-way through 2s duration: v = 100 / 2 = 50 px/s)
    let s_mid = clip.sample_kinematic_state(Duration::from_secs(2));
    assert!((s_mid.position - 50.0).abs() < 1e-6);
    assert!((s_mid.velocity - 50.0).abs() < 1e-4);

    // Post-clip (t = 4s)
    let s_post = clip.sample_kinematic_state(Duration::from_secs(4));
    assert_eq!(s_post.position, 100.0);
    assert_eq!(s_post.velocity, 0.0);

    // Multi-track timeline sampling
    let mut builder = TimelineBuilder::new();
    builder.track::<f64>("x", |t| {
        t.set(0.0, kinetocore::timeline::Position::Absolute(Duration::ZERO))
            .from_to(
                0.0,
                200.0,
                Duration::from_secs(2),
                Ease::Linear,
                kinetocore::timeline::Position::RecentEnd,
            );
    });

    let compiled = builder.compile().unwrap();
    let mut timeline = Timeline::new(compiled);

    // Initial state at t = 0
    let t0_state = timeline.sample_kinematic_state("x").unwrap();
    assert_eq!(t0_state.position, 0.0);

    // Step 1s
    timeline.step(Duration::from_secs(1));
    let t1_state = timeline.sample_kinematic_state("x").unwrap();
    assert!((t1_state.position - 100.0).abs() < 1e-4);
    assert!((t1_state.velocity - 100.0).abs() < 1e-4);
    assert_eq!(t1_state.timestamp, Duration::from_secs(1));
}
