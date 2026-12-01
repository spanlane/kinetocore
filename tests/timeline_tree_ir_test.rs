//! Integration tests for hierarchical authoring intermediate representation (TimelineTreeIr).

use kinetocore::ease::Ease;
use kinetocore::timeline::error::TimelineError;
use kinetocore::timeline::position::Position;
use kinetocore::timeline::tree::{TimelineNode, TimelineTreeBuilder};
use std::time::Duration;

#[test]
fn test_tree_ir_construction_and_structural_integrity() {
    let mut builder = TimelineTreeBuilder::new();

    builder.add_label("root_cue", Position::Absolute(Duration::from_millis(150)));

    builder.track("root_track", 0.0f32, |t| {
        t.tween(1.0, Duration::from_millis(500), Ease::Linear);
    });

    builder.sub_timeline(
        "nested_1",
        Position::Absolute(Duration::from_millis(200)),
        |sub1| {
            sub1.set_time_scale(1.25).unwrap();
            sub1.add_label("cue_1", Position::Absolute(Duration::from_millis(80)));

            sub1.track("sub_track_1", 10.0f64, |t| {
                t.tween(20.0, Duration::from_millis(400), Ease::Linear);
            });

            sub1.sub_timeline(
                "nested_2",
                Position::Absolute(Duration::from_millis(100)),
                |sub2| {
                    sub2.set_time_scale(2.0).unwrap();
                    sub2.track("deep_track", [1.0f32, 0.0, 0.0], |t| {
                        t.tween([0.0, 1.0, 0.0], Duration::from_millis(200), Ease::Linear);
                    });
                },
            );
        },
    );

    let ir = builder.build_ir().expect("IR build succeeds");

    assert_eq!(ir.root_nodes.len(), 2);
    assert_eq!(ir.root_labels.len(), 1);

    // Verify root track
    match &ir.root_nodes[0] {
        TimelineNode::Track(track) => {
            assert_eq!(track.name(), "root_track");
        }
        _ => panic!("expected root track"),
    }

    // Verify sub-timeline
    match &ir.root_nodes[1] {
        TimelineNode::SubTimeline(sub1) => {
            assert_eq!(sub1.name, "nested_1");
            assert_eq!(sub1.time_scale, 1.25);
            assert_eq!(sub1.children.len(), 2);
            assert_eq!(sub1.labels.len(), 1);

            match &sub1.children[1] {
                TimelineNode::SubTimeline(sub2) => {
                    assert_eq!(sub2.name, "nested_2");
                    assert_eq!(sub2.time_scale, 2.0);
                    assert_eq!(sub2.children.len(), 1);
                }
                _ => panic!("expected nested_2 sub-timeline"),
            }
        }
        _ => panic!("expected sub-timeline"),
    }
}

#[test]
fn test_tree_ir_rejects_invalid_time_scale_deep_in_hierarchy() {
    let mut builder = TimelineTreeBuilder::new();

    builder.sub_timeline("parent", Position::Absolute(Duration::ZERO), |p| {
        p.sub_timeline("child", Position::Absolute(Duration::ZERO), |c| {
            // Force invalid time_scale directly on node
            let sub = c.sub_timeline("deep", Position::Absolute(Duration::ZERO), |_| {});
            // Verify that set_time_scale rejects <= 0.0
            assert!(matches!(
                sub.set_time_scale(0.0),
                Err(TimelineError::InvalidTimeScale(_))
            ));
        });
    });
}
