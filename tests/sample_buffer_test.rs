use std::time::Duration;

use kinetocore::prelude::*;

#[test]
fn test_ring_buffer_push_and_clear() {
    let mut buffer = KinematicSampleBuffer::<16>::new();
    assert!(buffer.is_empty());
    assert_eq!(buffer.len(), 0);
    assert_eq!(buffer.capacity(), 16);

    buffer.push(10.0, Duration::from_millis(50));
    buffer.push(20.0, Duration::from_millis(100));

    assert_eq!(buffer.len(), 2);
    assert!(!buffer.is_empty());
    assert_eq!(buffer.newest(), Some((20.0, Duration::from_millis(100))));
    assert_eq!(buffer.oldest(), Some((10.0, Duration::from_millis(50))));

    buffer.clear();
    assert!(buffer.is_empty());
    assert_eq!(buffer.len(), 0);
    assert_eq!(buffer.newest(), None);
    assert_eq!(buffer.oldest(), None);
}

#[test]
fn test_ring_buffer_circular_overwrite() {
    let mut buffer = KinematicSampleBuffer::<4>::new();
    assert_eq!(buffer.capacity(), 4);

    buffer.push(0.0, Duration::from_millis(0));
    buffer.push(10.0, Duration::from_millis(10));
    buffer.push(20.0, Duration::from_millis(20));
    buffer.push(30.0, Duration::from_millis(30));

    assert_eq!(buffer.len(), 4);
    assert_eq!(buffer.oldest(), Some((0.0, Duration::from_millis(0))));
    assert_eq!(buffer.newest(), Some((30.0, Duration::from_millis(30))));

    // Overwrite oldest with 5th sample
    buffer.push(40.0, Duration::from_millis(40));
    assert_eq!(buffer.len(), 4);
    assert_eq!(buffer.oldest(), Some((10.0, Duration::from_millis(10))));
    assert_eq!(buffer.newest(), Some((40.0, Duration::from_millis(40))));

    // Overwrite with 6th sample
    buffer.push(50.0, Duration::from_millis(50));
    assert_eq!(buffer.len(), 4);
    assert_eq!(buffer.oldest(), Some((20.0, Duration::from_millis(20))));
    assert_eq!(buffer.newest(), Some((50.0, Duration::from_millis(50))));

    // Verify indexing from newest: 0=50, 1=40, 2=30, 3=20
    assert_eq!(
        buffer.sample_from_newest(0),
        Some((50.0, Duration::from_millis(50)))
    );
    assert_eq!(
        buffer.sample_from_newest(1),
        Some((40.0, Duration::from_millis(40)))
    );
    assert_eq!(
        buffer.sample_from_newest(2),
        Some((30.0, Duration::from_millis(30)))
    );
    assert_eq!(
        buffer.sample_from_newest(3),
        Some((20.0, Duration::from_millis(20)))
    );
    assert_eq!(buffer.sample_from_newest(4), None);
}

#[test]
fn test_moving_window_velocity_estimation() {
    let mut buffer = KinematicSampleBuffer::<16>::new();

    // Positive constant velocity: 1000 px/s
    buffer.push(0.0, Duration::from_millis(0));
    buffer.push(50.0, Duration::from_millis(50));
    buffer.push(100.0, Duration::from_millis(100));
    buffer.push(150.0, Duration::from_millis(150));

    let lookback = Duration::from_millis(100);
    let stale_threshold = Duration::from_millis(200);
    let min_distance = 3.0;

    let vel = buffer.estimate_velocity(lookback, stale_threshold, min_distance);
    assert!(
        (vel - 1000.0).abs() < 1e-4,
        "Estimated velocity {vel} must be ~1000.0 px/s"
    );

    // Negative constant velocity: -800 px/s
    let mut neg_buffer = KinematicSampleBuffer::<16>::new();
    neg_buffer.push(200.0, Duration::from_millis(0));
    neg_buffer.push(160.0, Duration::from_millis(50));
    neg_buffer.push(120.0, Duration::from_millis(100));
    neg_buffer.push(80.0, Duration::from_millis(150));

    let neg_vel = neg_buffer.estimate_velocity(lookback, stale_threshold, min_distance);
    assert!(
        (neg_vel - (-800.0)).abs() < 1e-4,
        "Estimated velocity {neg_vel} must be ~ -800.0 px/s"
    );
}

#[test]
fn test_stale_sample_reset_to_zero() {
    let mut buffer = KinematicSampleBuffer::<16>::new();
    let lookback = Duration::from_millis(100);
    let stale_threshold = Duration::from_millis(200);
    let min_distance = 3.0;

    buffer.push(0.0, Duration::from_millis(0));
    buffer.push(100.0, Duration::from_millis(100));

    // Case 1: Release occurs at 400ms (300ms idle gap > 200ms stale threshold)
    let vel_stale_at = buffer.estimate_velocity_at(
        Duration::from_millis(400),
        lookback,
        stale_threshold,
        min_distance,
    );
    assert_eq!(
        vel_stale_at, 0.0,
        "Velocity must reset to 0.0 when idle hold exceeds stale threshold"
    );

    // Case 2: Stationary hold sample pushed into buffer after 300ms gap
    buffer.push(100.0, Duration::from_millis(400));
    let vel_stale = buffer.estimate_velocity(lookback, stale_threshold, min_distance);
    assert_eq!(
        vel_stale, 0.0,
        "Velocity must reset to 0.0 when newest sample gap exceeds stale threshold"
    );
}

#[test]
fn test_noise_gate_suppression() {
    let mut buffer = KinematicSampleBuffer::<16>::new();
    let lookback = Duration::from_millis(100);
    let stale_threshold = Duration::from_millis(200);
    let min_distance = 3.0;

    // Displacement = 2.0px (< 3.0px noise threshold)
    buffer.push(0.0, Duration::from_millis(0));
    buffer.push(2.0, Duration::from_millis(100));

    let vel_noise = buffer.estimate_velocity(lookback, stale_threshold, min_distance);
    assert_eq!(
        vel_noise, 0.0,
        "Sub-threshold displacement must be zeroed by noise gate"
    );

    // Displacement = 4.0px (>= 3.0px noise threshold)
    let mut active_buffer = KinematicSampleBuffer::<16>::new();
    active_buffer.push(0.0, Duration::from_millis(0));
    active_buffer.push(4.0, Duration::from_millis(100));

    let vel_active = active_buffer.estimate_velocity(lookback, stale_threshold, min_distance);
    assert!(
        (vel_active - 40.0).abs() < 1e-4,
        "Displacement passing noise gate must yield calculated velocity: {vel_active}"
    );
}
