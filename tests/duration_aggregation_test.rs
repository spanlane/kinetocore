//! Integration tests for parent duration aggregation with speed scaling and repetition spans.

use kinetocore::ease::Ease;
use kinetocore::timeline::position::Position;
use kinetocore::timeline::tree::TimelineTreeBuilder;
use std::time::Duration;

#[test]
fn test_parent_duration_encompasses_scaled_children() {
    let mut builder = TimelineTreeBuilder::new();

    // Direct root track with 400ms duration
    builder.track("root_track", 0.0f64, |t| {
        t.tween(1.0, Duration::from_millis(400), Ease::Linear);
    });

    // Sub-timeline placed at 200ms with time_scale = 0.5 (dilated by 2x)
    // Local duration = 300ms -> Parent span = 300ms / 0.5 = 600ms
    // Termination in parent space = 200ms + 600ms = 800ms
    builder.sub_timeline(
        "sub_dilated",
        Position::Absolute(Duration::from_millis(200)),
        |sub| {
            sub.set_time_scale(0.5).unwrap();
            sub.track("child_track", 0.0f64, |t| {
                t.tween(1.0, Duration::from_millis(300), Ease::Linear);
            });
        },
    );

    let snapshot = builder.compile().expect("compilation succeeds");
    // Max of root track (400ms) and dilated sub-timeline (800ms) is 800ms
    assert_eq!(snapshot.duration(), Duration::from_millis(800));
}

#[test]
fn test_parent_duration_with_compressed_sub_timeline() {
    let mut builder = TimelineTreeBuilder::new();

    // Sub-timeline placed at 100ms with time_scale = 2.0 (compressed by 2x)
    // Local duration = 600ms -> Parent span = 600ms / 2.0 = 300ms
    // Termination in parent space = 100ms + 300ms = 400ms
    builder.sub_timeline(
        "sub_fast",
        Position::Absolute(Duration::from_millis(100)),
        |sub| {
            sub.set_time_scale(2.0).unwrap();
            sub.track("child_track", 0.0f64, |t| {
                t.tween(1.0, Duration::from_millis(600), Ease::Linear);
            });
        },
    );

    let snapshot = builder.compile().expect("compilation succeeds");
    assert_eq!(snapshot.duration(), Duration::from_millis(400));
}

#[test]
fn test_parent_duration_with_sub_timeline_repeat_and_delay() {
    let mut builder = TimelineTreeBuilder::new();

    // Sub-timeline placed at 150ms with:
    // time_scale = 1.5
    // repeat_count = 2 (total 3 cycles)
    // repeat_delay = 50ms
    // local clip duration = 200ms
    // Total local duration = D + R * (D + delta_r) = 200ms + 2 * (200ms + 50ms) = 700ms
    // Parent span = 700ms / 1.5 = 466.666666ms
    // Termination in parent = 150ms + 466.666666ms = 616.666666ms
    builder.sub_timeline(
        "repeated_sub",
        Position::Absolute(Duration::from_millis(150)),
        |sub| {
            sub.set_time_scale(1.5).unwrap();
            sub.set_repeat(2, Duration::from_millis(50));
            sub.track("loop_track", 0.0f64, |t| {
                t.tween(10.0, Duration::from_millis(200), Ease::Linear);
            });
        },
    );

    let snapshot = builder.compile().expect("compilation succeeds");
    let expected_dur = Duration::from_secs_f64(0.150 + (0.700 / 1.5));
    let diff = (snapshot.duration().as_secs_f64() - expected_dur.as_secs_f64()).abs();
    assert!(diff < 1e-6, "duration diff {diff} exceeds threshold");
}
