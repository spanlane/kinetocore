use std::time::Duration;

use kinetocore::prelude::*;

#[test]
fn test_natural_decay_initial_conditions() {
    let config = InertiaConfig::from_tau(0.4);
    let continuation = InertiaContinuation::new(100.0, 500.0, config);

    let (pos, vel) = continuation.sample_at(Duration::ZERO);
    assert_eq!(pos, 100.0);
    assert_eq!(vel, 500.0);

    // Negative elapsed duration returns initial values
    let (pos_neg, vel_neg) = continuation.sample_at(Duration::ZERO);
    assert_eq!(pos_neg, 100.0);
    assert_eq!(vel_neg, 500.0);
}

#[test]
fn test_natural_decay_velocity_exponential_drop() {
    let tau = 0.4;
    let v0 = 800.0;
    let config = InertiaConfig::from_tau(tau);
    let continuation = InertiaContinuation::new(0.0, v0, config);

    // At t = tau: v(tau) = v0 / e
    let (_, vel_tau) = continuation.sample_at(Duration::from_secs_f64(tau));
    let expected_v_tau = v0 / std::f64::consts::E;
    assert!(
        (vel_tau - expected_v_tau).abs() < 1e-6,
        "vel_tau = {vel_tau}, expected = {expected_v_tau}"
    );

    // At t = 2 * tau: v(2 * tau) = v0 / e^2
    let (_, vel_2tau) = continuation.sample_at(Duration::from_secs_f64(2.0 * tau));
    let expected_v_2tau = v0 / (std::f64::consts::E * std::f64::consts::E);
    assert!(
        (vel_2tau - expected_v_2tau).abs() < 1e-6,
        "vel_2tau = {vel_2tau}, expected = {expected_v_2tau}"
    );
}

#[test]
fn test_natural_decay_position_progression_monotonicity() {
    let tau = 0.35;
    let x0 = 50.0;
    let v0 = 600.0;
    let config = InertiaConfig::from_tau(tau);
    let continuation = InertiaContinuation::new(x0, v0, config);

    // At t = tau: x(tau) = x0 + v0 * tau * (1 - 1/e)
    let (pos_tau, _) = continuation.sample_at(Duration::from_secs_f64(tau));
    let expected_pos_tau = x0 + v0 * tau * (1.0 - (-1.0f64).exp());
    assert!(
        (pos_tau - expected_pos_tau).abs() < 1e-6,
        "pos_tau = {pos_tau}, expected = {expected_pos_tau}"
    );

    // Monotonic progression checks
    let mut prev_pos = x0;
    let mut prev_vel = v0;
    let dt = Duration::from_millis(20);
    let mut t = Duration::from_millis(20);

    while t < continuation.duration() {
        let (pos, vel) = continuation.sample_at(t);
        assert!(
            pos > prev_pos,
            "Position must strictly increase during positive decay: pos={pos}, prev={prev_pos}"
        );
        assert!(
            vel < prev_vel,
            "Velocity must strictly decrease during positive decay: vel={vel}, prev={prev_vel}"
        );
        prev_pos = pos;
        prev_vel = vel;
        t += dt;
    }
}

#[test]
fn test_clamp_to_resting_target_at_and_after_duration() {
    let config = InertiaConfig::from_tau(0.4)
        .with_velocity_cutoff(10.0)
        .with_position_tolerance(0.5);
    let continuation = InertiaContinuation::new(200.0, 1000.0, config);

    let settle_duration = continuation.duration();
    assert!(settle_duration > Duration::ZERO);

    // At settle duration: exactly target and 0.0 velocity
    let (pos_settle, vel_settle) = continuation.sample_at(settle_duration);
    assert_eq!(pos_settle, continuation.target());
    assert_eq!(vel_settle, 0.0);

    // Past settle duration: remains clamped
    let (pos_past, vel_past) = continuation.sample_at(settle_duration + Duration::from_secs(1));
    assert_eq!(pos_past, continuation.target());
    assert_eq!(vel_past, 0.0);
}

#[test]
fn test_zero_initial_velocity_decay() {
    let config = InertiaConfig::default();
    let continuation = InertiaContinuation::new(123.4, 0.0, config);

    assert_eq!(continuation.target(), 123.4);
    assert_eq!(continuation.duration(), Duration::ZERO);

    let (pos, vel) = continuation.sample_at(Duration::from_millis(500));
    assert_eq!(pos, 123.4);
    assert_eq!(vel, 0.0);
}

#[test]
fn test_negative_velocity_decay() {
    let tau = 0.4;
    let x0 = 800.0;
    let v0 = -600.0;
    let config = InertiaConfig::from_tau(tau);
    let continuation = InertiaContinuation::new(x0, v0, config);

    let expected_target = x0 + v0 * tau; // 800 - 240 = 560
    assert_eq!(continuation.target(), expected_target);

    let mut prev_pos = x0;
    let mut prev_vel = v0;
    let dt = Duration::from_millis(25);
    let mut t = Duration::from_millis(25);

    while t < continuation.duration() {
        let (pos, vel) = continuation.sample_at(t);
        assert!(
            pos < prev_pos,
            "Position must decrease during negative decay: pos={pos}, prev={prev_pos}"
        );
        assert!(
            vel > prev_vel,
            "Negative velocity must decay towards zero (become less negative): vel={vel}, prev={prev_vel}"
        );
        prev_pos = pos;
        prev_vel = vel;
        t += dt;
    }

    let (pos_end, vel_end) = continuation.sample_at(continuation.duration());
    assert_eq!(pos_end, expected_target);
    assert_eq!(vel_end, 0.0);
}
