//! Integration tests for affine time transforms, multi-level timeScale folding, and speed scaling validation.

use kinetocore::ease::Ease;
use kinetocore::timeline::error::TimelineError;
use kinetocore::timeline::position::Position;
use kinetocore::timeline::tree::{SubTimelineBuilder, TimelineTreeBuilder};
use std::time::Duration;

#[test]
fn test_affine_time_transform_mathematical_roundtrip() {
    // Local transform law: t_local = (t_parent - t_offset) * s
    // Inverse transform law: t_parent = t_offset + t_local / s
    let t_offset = 0.350f64;
    let s = 2.5f64;

    for &t_parent in &[0.350, 0.400, 0.600, 1.250, 2.000] {
        let t_local = (t_parent - t_offset) * s;
        let t_parent_reconstructed = t_offset + (t_local / s);
        let diff = (t_parent - t_parent_reconstructed).abs();
        assert!(
            diff < 1e-12,
            "round-trip error exceeds 1e-12: parent={t_parent}, diff={diff}"
        );
    }
}

#[test]
fn test_strictly_positive_time_scale_invariant() {
    let mut sub_builder = SubTimelineBuilder::new("test", Position::Absolute(Duration::ZERO));

    // Zero rejected
    assert!(matches!(
        sub_builder.set_time_scale(0.0),
        Err(TimelineError::InvalidTimeScale(_))
    ));

    // Negative rejected
    assert!(matches!(
        sub_builder.set_time_scale(-0.5),
        Err(TimelineError::InvalidTimeScale(_))
    ));
    assert!(matches!(
        sub_builder.set_time_scale(-10.0),
        Err(TimelineError::InvalidTimeScale(_))
    ));

    // NaN rejected
    assert!(matches!(
        sub_builder.set_time_scale(f64::NAN),
        Err(TimelineError::InvalidTimeScale(_))
    ));

    // Positive accepted
    assert!(sub_builder.set_time_scale(0.001).is_ok());
    assert!(sub_builder.set_time_scale(1.0).is_ok());
    assert!(sub_builder.set_time_scale(4.0).is_ok());
}

#[test]
fn test_multi_level_affine_time_scale_folding() {
    // 3-level hierarchy:
    // Root -> L1 (t0 = 200ms, s1 = 2.0)
    //         -> L2 (t1 = 150ms local to L1, s2 = 1.5)
    //            -> L3 (t2 = 50ms local to L2, s3 = 0.5)
    // S_eff = s1 * s2 * s3 = 2.0 * 1.5 * 0.5 = 1.5
    // T_eff = t0 + t1 / s1 + t2 / (s1 * s2)
    //       = 0.200 + 0.150 / 2.0 + 0.050 / (2.0 * 1.5)
    //       = 0.200 + 0.075 + 0.050 / 3.0
    //       = 0.275 + 0.016666666666666666 = 0.2916666666666667
    let mut builder = TimelineTreeBuilder::new();

    builder.sub_timeline("l1", Position::Absolute(Duration::from_millis(200)), |l1| {
        l1.set_time_scale(2.0).unwrap();
        l1.sub_timeline("l2", Position::Absolute(Duration::from_millis(150)), |l2| {
            l2.set_time_scale(1.5).unwrap();
            l2.sub_timeline("l3", Position::Absolute(Duration::from_millis(50)), |l3| {
                l3.set_time_scale(0.5).unwrap();
                l3.track("val", 0.0f64, |t| {
                    t.from_to(
                        0.0,
                        100.0,
                        Duration::from_millis(300),
                        Ease::Linear,
                        Position::Absolute(Duration::ZERO),
                    );
                });
            });
        });
    });

    let snapshot = builder.compile().expect("compilation succeeds");
    assert!(snapshot.has_track("l1::l2::l3::val"));

    let track = snapshot.track::<f64>("l1::l2::l3::val").unwrap();
    let clip = &track.clips()[0];

    let expected_s_eff = 2.0 * 1.5 * 0.5; // 1.5
    let expected_t_eff = 0.200 + (0.150 / 2.0) + (0.050 / 3.0);
    let expected_duration = 0.300 / expected_s_eff; // 0.200s = 200ms

    let start_secs = clip.start_time.as_secs_f64();
    let dur_secs = clip.duration.as_secs_f64();

    assert!(
        (start_secs - expected_t_eff).abs() < 1e-9,
        "start time {start_secs} differs from expected {expected_t_eff}"
    );
    assert!(
        (dur_secs - expected_duration).abs() < 1e-9,
        "duration {dur_secs} differs from expected {expected_duration}"
    );
}
