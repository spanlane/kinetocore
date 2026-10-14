use std::time::Duration;

use kinetocore::prelude::*;

#[test]
fn test_dual_bound_velocity_dominant() {
    let tau = 0.4;
    let v0 = 1000.0;
    let v_cutoff = 1.0;
    let x_tol = 10.0;

    let config = InertiaConfig::new(Duration::from_secs_f64(tau), v_cutoff, x_tol);
    let continuation = InertiaContinuation::new(0.0, v0, config);

    let t_v = tau * (v0 / v_cutoff).ln();
    let t_x = tau * ((v0 * tau) / x_tol).ln();

    assert!(
        t_v > t_x,
        "Test precondition: t_v ({t_v}) must be greater than t_x ({t_x})"
    );

    let expected_duration = Duration::from_secs_f64(t_v);
    let actual_duration = continuation.duration();

    let diff_ms = (actual_duration.as_secs_f64() - expected_duration.as_secs_f64()).abs() * 1000.0;
    assert!(
        diff_ms < 1.0,
        "Actual duration {:?} must match velocity bound {:?}",
        actual_duration,
        expected_duration
    );
}

#[test]
fn test_dual_bound_position_dominant() {
    let tau = 0.4;
    let v0 = 1000.0;
    let v_cutoff = 50.0;
    let x_tol = 0.1;

    let config = InertiaConfig::new(Duration::from_secs_f64(tau), v_cutoff, x_tol);
    let continuation = InertiaContinuation::new(0.0, v0, config);

    let t_v = tau * (v0 / v_cutoff).ln();
    let t_x = tau * ((v0 * tau) / x_tol).ln();

    assert!(
        t_x > t_v,
        "Test precondition: t_x ({t_x}) must be greater than t_v ({t_v})"
    );

    let expected_duration = Duration::from_secs_f64(t_x);
    let actual_duration = continuation.duration();

    let diff_ms = (actual_duration.as_secs_f64() - expected_duration.as_secs_f64()).abs() * 1000.0;
    assert!(
        diff_ms < 1.0,
        "Actual duration {:?} must match position bound {:?}",
        actual_duration,
        expected_duration
    );
}

#[test]
fn test_dual_bound_sub_threshold_velocity() {
    let tau = 0.4;
    let v0 = 5.0; // Less than cutoff 10.0
    let config = InertiaConfig::new(Duration::from_secs_f64(tau), 10.0, 5.0);
    let continuation = InertiaContinuation::new(100.0, v0, config);

    // Initial velocity is already below cutoff, displacement (5 * 0.4 = 2.0) is below tolerance (5.0)
    assert_eq!(continuation.duration(), Duration::ZERO);
}

#[test]
fn test_settle_duration_satisfies_both_constraints() {
    let tau = 0.35;
    let v0 = 1500.0;
    let v_cutoff = 10.0;
    let x_tol = 0.5;

    let config = InertiaConfig::new(Duration::from_secs_f64(tau), v_cutoff, x_tol);
    let continuation = InertiaContinuation::new(0.0, v0, config);

    let settle_time = continuation.duration();
    assert!(settle_time > Duration::ZERO);

    // Just before settle duration (e.g. 1ms before), evaluate pure trajectory
    let t_just_before = settle_time.saturating_sub(Duration::from_millis(1));
    let t_secs = t_just_before.as_secs_f64();
    let amplitude = continuation.target() - continuation.initial_position();
    let decay = (-t_secs / tau).exp();
    let raw_v = (amplitude / tau) * decay;
    let raw_pos_residual = amplitude * decay;

    // Just before settle, residuals should be near or slightly above tolerances
    assert!(raw_v < v_cutoff * 1.05);
    assert!(raw_pos_residual < x_tol * 1.05);

    // At settle duration, sample_at clamps to target and 0.0 velocity
    let (pos, vel) = continuation.sample_at(settle_time);
    assert_eq!(pos, continuation.target());
    assert_eq!(vel, 0.0);
}
