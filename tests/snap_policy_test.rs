use std::time::Duration;

use kinetocore::prelude::*;

#[test]
fn test_snap_policy_none() {
    let policy = SnapPolicy::None;
    assert_eq!(policy.resolve(123.456), 123.456);
    assert_eq!(policy.resolve(-50.0), -50.0);
}

#[test]
fn test_snap_policy_interval_zero_offset() {
    let policy = SnapPolicy::Interval {
        step: 50.0,
        offset: 0.0,
    };

    assert_eq!(policy.resolve(0.0), 0.0);
    assert_eq!(policy.resolve(24.0), 0.0);
    assert_eq!(policy.resolve(26.0), 50.0);
    assert_eq!(policy.resolve(74.0), 50.0);
    assert_eq!(policy.resolve(76.0), 100.0);
    assert_eq!(policy.resolve(-24.0), 0.0);
    assert_eq!(policy.resolve(-26.0), -50.0);
}

#[test]
fn test_snap_policy_interval_with_offset() {
    let policy = SnapPolicy::Interval {
        step: 100.0,
        offset: 25.0,
    };

    assert_eq!(policy.resolve(25.0), 25.0);
    assert_eq!(policy.resolve(74.0), 25.0);
    assert_eq!(policy.resolve(76.0), 125.0);
    assert_eq!(policy.resolve(-24.0), 25.0);
    assert_eq!(policy.resolve(-26.0), -75.0);
}

#[test]
fn test_snap_policy_interval_zero_step_safety() {
    let policy = SnapPolicy::Interval {
        step: 0.0,
        offset: 10.0,
    };
    assert_eq!(policy.resolve(42.0), 42.0);
}

#[test]
fn test_snap_policy_points() {
    let points = vec![0.0, 100.0, 250.0, 600.0];
    let policy = SnapPolicy::Points(points);

    assert_eq!(policy.resolve(-50.0), 0.0);
    assert_eq!(policy.resolve(49.0), 0.0);
    assert_eq!(policy.resolve(51.0), 100.0);
    assert_eq!(policy.resolve(170.0), 100.0);
    assert_eq!(policy.resolve(180.0), 250.0);
    assert_eq!(policy.resolve(400.0), 250.0);
    assert_eq!(policy.resolve(450.0), 600.0);
    assert_eq!(policy.resolve(1000.0), 600.0);
}

#[test]
fn test_snap_policy_points_empty() {
    let policy = SnapPolicy::Points(vec![]);
    assert_eq!(policy.resolve(77.7), 77.7);
}

fn snap_even_hundreds(x: f64) -> f64 {
    (x / 200.0).round() * 200.0
}

#[test]
fn test_snap_policy_custom_fn() {
    let policy = SnapPolicy::Custom(snap_even_hundreds);

    assert_eq!(policy.resolve(90.0), 0.0);
    assert_eq!(policy.resolve(110.0), 200.0);
    assert_eq!(policy.resolve(290.0), 200.0);
    assert_eq!(policy.resolve(310.0), 400.0);
}

#[test]
fn test_amplitude_recalculation_trajectory_continuity() {
    let x0 = 100.0;
    let v0 = 500.0;
    let tau = 0.4;
    let config = InertiaConfig::from_tau(tau);

    // Natural target = 100 + 500 * 0.4 = 300.0
    // Snap target to 350.0 (lengthened)
    let snapped_target = 350.0;
    let continuation = InertiaContinuation::with_target(x0, v0, snapped_target, config);

    // 1. Initial position continuity: at t = 0, exactly x0 (zero spatial jump!)
    let (pos_0, _) = continuation.sample_at(Duration::ZERO);
    assert_eq!(
        pos_0, x0,
        "Initial sampled position must exactly equal x0 with zero spatial discontinuity"
    );

    // 2. Terminal target accuracy: at settle duration, exactly snapped_target
    let (pos_end, vel_end) = continuation.sample_at(continuation.duration());
    assert_eq!(pos_end, snapped_target);
    assert_eq!(vel_end, 0.0);

    // 3. Monotonic progression from x0 to snapped_target
    let mut prev_pos = x0;
    let dt = Duration::from_millis(20);
    let mut t = Duration::from_millis(20);
    while t < continuation.duration() {
        let (pos, _) = continuation.sample_at(t);
        assert!(
            pos > prev_pos,
            "Trajectory must be strictly monotonic: pos={pos}, prev={prev_pos}"
        );
        assert!(pos <= snapped_target);
        prev_pos = pos;
        t += dt;
    }
}
