//! Integration tests for CompiledTimelineSnapshot flattening compilation and zero-allocation sampling sweeps.

use kinetocore::ease::Ease;
use kinetocore::timeline::position::Position;
use kinetocore::timeline::tree::TimelineTreeBuilder;
use std::time::Duration;

#[test]
fn test_flattening_compiler_produces_flat_tracks_and_labels() {
    let mut builder = TimelineTreeBuilder::new();

    builder.add_label("root_start", Position::Absolute(Duration::ZERO));
    builder.track("bg_opacity", 0.0f32, |t| {
        t.tween(1.0, Duration::from_millis(300), Ease::Linear);
    });

    builder.sub_timeline(
        "card",
        Position::Absolute(Duration::from_millis(200)),
        |sub| {
            sub.add_label("flip_start", Position::Absolute(Duration::from_millis(50)));
            sub.track("rotation", 0.0f64, |t| {
                t.tween(180.0, Duration::from_millis(400), Ease::Linear);
            });
            sub.sub_timeline(
                "badge",
                Position::Absolute(Duration::from_millis(100)),
                |badge| {
                    badge.track("scale", 1.0f32, |t| {
                        t.tween(1.5, Duration::from_millis(200), Ease::Linear);
                    });
                },
            );
        },
    );

    let snapshot = builder.compile().expect("compilation succeeds");

    // All tracks flattened to root with qualified names
    assert!(snapshot.has_track("bg_opacity"));
    assert!(snapshot.has_track("card::rotation"));
    assert!(snapshot.has_track("card::badge::scale"));
    assert_eq!(snapshot.track_count(), 3);

    // Labels flattened with qualified paths
    assert!(snapshot.label_str("root_start").is_some());
    assert!(snapshot.label_str("card::flip_start").is_some());
    assert_eq!(
        snapshot.label_str("card::flip_start"),
        Some(Duration::from_millis(250))
    );
}

#[test]
fn test_thousand_frame_sampling_sweep_matches_analytical_targets() {
    let mut builder = TimelineTreeBuilder::new();

    builder.sub_timeline(
        "motion",
        Position::Absolute(Duration::from_millis(100)),
        |sub| {
            sub.set_time_scale(2.0).unwrap(); // 2x speed: 1.0s clip completes in 0.5s root time
            sub.track("pos", 0.0f64, |t| {
                t.from_to(
                    0.0,
                    1000.0,
                    Duration::from_secs(1),
                    Ease::Linear,
                    Position::Absolute(Duration::ZERO),
                );
            });
        },
    );

    let snapshot = builder.compile().expect("compilation succeeds");
    assert_eq!(snapshot.duration(), Duration::from_millis(600)); // 100ms offset + 500ms span

    // 1000-frame sampling sweep across [0.0s, 0.7s]
    let total_steps = 1000;
    for i in 0..=total_steps {
        let t_norm = i as f64 / total_steps as f64;
        let t_query = Duration::from_secs_f64(t_norm * 0.700);

        let val = snapshot
            .sample_track::<f64>("motion::pos", t_query)
            .expect("track exists and type matches");

        let t_secs = t_query.as_secs_f64();
        let expected = if t_secs <= 0.100 {
            0.0
        } else if t_secs >= 0.600 {
            1000.0
        } else {
            // Root interval [0.100, 0.600], elapsed / 0.500 * 1000.0
            let elapsed = t_secs - 0.100;
            (elapsed / 0.500) * 1000.0
        };

        let diff = (val - expected).abs();
        assert!(
            diff < 1e-3,
            "sample mismatch at t={t_secs:.4}s: observed={val}, expected={expected}, diff={diff}"
        );
    }
}
