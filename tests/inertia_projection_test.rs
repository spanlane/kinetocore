use std::time::Duration;

use kinetocore::prelude::*;

#[test]
fn test_natural_target_positive_velocity() {
    let x0 = 100.0;
    let v0 = 500.0;
    let tau = 0.4;
    let config = InertiaConfig::from_tau(tau);
    let continuation = InertiaContinuation::new(x0, v0, config);

    let expected = x0 + v0 * tau; // 100 + 200 = 300.0
    assert_eq!(continuation.natural_target(), expected);
    assert_eq!(continuation.target(), expected);
}

#[test]
fn test_natural_target_negative_velocity() {
    let x0 = 200.0;
    let v0 = -400.0;
    let tau = 0.35;
    let config = InertiaConfig::from_tau(tau);
    let continuation = InertiaContinuation::new(x0, v0, config);

    let expected = x0 + v0 * tau; // 200 - 140 = 60.0
    assert_eq!(continuation.natural_target(), expected);
    assert_eq!(continuation.target(), expected);
}

#[test]
fn test_natural_target_zero_velocity() {
    let x0 = 42.5;
    let v0 = 0.0;
    let config = InertiaConfig::default();
    let continuation = InertiaContinuation::new(x0, v0, config);

    assert_eq!(continuation.natural_target(), x0);
    assert_eq!(continuation.target(), x0);
}

#[test]
fn test_natural_target_multiple_tau_configurations() {
    let test_cases = [
        (0.0, 1000.0, 0.1, 100.0),
        (50.0, -200.0, 0.25, 0.0),
        (-100.0, 500.0, 0.5, 150.0),
        (300.0, -150.0, 0.8, 180.0),
        (0.0, 250.0, 1.0, 250.0),
    ];

    for (x0, v0, tau, expected) in test_cases {
        let config = InertiaConfig::from_tau(tau);
        let continuation = InertiaContinuation::new(x0, v0, config);
        let natural = continuation.natural_target();
        assert!(
            (natural - expected).abs() < 1e-9,
            "x0={x0}, v0={v0}, tau={tau}: got {natural}, expected {expected}"
        );
    }
}

#[test]
fn test_with_target_retains_natural_target_reference() {
    let x0 = 0.0;
    let v0 = 700.0;
    let tau = 0.4;
    let config = InertiaConfig::from_tau(tau);

    let natural = x0 + v0 * tau; // 280.0
    let snapped_target = 300.0;

    let continuation = InertiaContinuation::with_target(x0, v0, snapped_target, config);

    // Explicit landing target is 300.0
    assert_eq!(continuation.target(), snapped_target);
    // Natural unconstrained landing target is still 280.0
    assert_eq!(continuation.natural_target(), natural);
}

#[test]
fn test_analytical_limit_matches_projected_target() {
    let x0 = 150.0;
    let v0 = 1200.0;
    let tau = 0.45;
    let config = InertiaConfig::from_tau(tau);
    let continuation = InertiaContinuation::new(x0, v0, config);

    let projected = continuation.natural_target();

    // Sample at 10 time constants (where e^-10 ~= 4.5e-5)
    let t_far = Duration::from_secs_f64(10.0 * tau);
    let (pos_far, _) = continuation.sample_at(t_far);

    assert!(
        (pos_far - projected).abs() < 0.1,
        "Position at 10*tau ({pos_far}) must be extremely close to projected target ({projected})"
    );
}
