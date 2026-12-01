//! Integration tests for structured label paths (LabelPath), namespace isolation, and scoped label position grammar.

use kinetocore::ease::Ease;
use kinetocore::timeline::error::TimelineError;
use kinetocore::timeline::position::{Position, SignedDuration};
use kinetocore::timeline::tree::{LabelPath, TimelineTreeBuilder};
use std::time::Duration;

#[test]
fn test_label_path_parsing_and_error_handling() {
    // Valid cases
    let path = LabelPath::parse("scene1::card::flip").expect("valid multi-segment path");
    assert_eq!(path.as_str(), "scene1::card::flip");
    assert_eq!(path.segments(), &["scene1", "card", "flip"]);

    let child = path.join("apex").expect("valid child join");
    assert_eq!(child.as_str(), "scene1::card::flip::apex");

    // Invalid cases fail-closed
    assert!(matches!(
        LabelPath::parse(""),
        Err(TimelineError::InvalidLabelPath(_))
    ));
    assert!(matches!(
        LabelPath::parse("   "),
        Err(TimelineError::InvalidLabelPath(_))
    ));
    assert!(matches!(
        LabelPath::parse("::intro"),
        Err(TimelineError::InvalidLabelPath(_))
    ));
    assert!(matches!(
        LabelPath::parse("intro::"),
        Err(TimelineError::InvalidLabelPath(_))
    ));
    assert!(matches!(
        LabelPath::parse("intro:card"),
        Err(TimelineError::InvalidLabelPath(_))
    ));
    assert!(matches!(
        LabelPath::parse("intro:::card"),
        Err(TimelineError::InvalidLabelPath(_))
    ));
    assert!(matches!(
        LabelPath::parse("intro::::card"),
        Err(TimelineError::InvalidLabelPath(_))
    ));

    // Invalid join
    assert!(matches!(
        path.join(""),
        Err(TimelineError::InvalidLabelPath(_))
    ));
    assert!(matches!(
        path.join("sub::segment"),
        Err(TimelineError::InvalidLabelPath(_))
    ));
    assert!(matches!(
        path.join("sub:segment"),
        Err(TimelineError::InvalidLabelPath(_))
    ));
}

#[test]
fn test_label_namespace_isolation_across_sibling_sub_timelines() {
    let mut builder = TimelineTreeBuilder::new();

    builder.sub_timeline(
        "card_left",
        Position::Absolute(Duration::from_millis(100)),
        |sub| {
            sub.add_label("apex", Position::Absolute(Duration::from_millis(200)));
            sub.track("rot", 0.0f64, |t| {
                t.tween(90.0, Duration::from_millis(400), Ease::Linear);
            });
        },
    );

    builder.sub_timeline(
        "card_right",
        Position::Absolute(Duration::from_millis(300)),
        |sub| {
            sub.add_label("apex", Position::Absolute(Duration::from_millis(150)));
            sub.track("rot", 0.0f64, |t| {
                t.tween(-90.0, Duration::from_millis(400), Ease::Linear);
            });
        },
    );

    let snapshot = builder.compile().expect("compilation succeeds");

    let path_left = LabelPath::parse("card_left::apex").unwrap();
    let path_right = LabelPath::parse("card_right::apex").unwrap();

    // 100ms offset + 200ms local = 300ms
    assert_eq!(snapshot.label(&path_left), Some(Duration::from_millis(300)));
    // 300ms offset + 150ms local = 450ms
    assert_eq!(
        snapshot.label(&path_right),
        Some(Duration::from_millis(450))
    );

    // String lookup parity
    assert_eq!(
        snapshot.label_str("card_left::apex"),
        Some(Duration::from_millis(300))
    );
    assert_eq!(
        snapshot.label_str("card_right::apex"),
        Some(Duration::from_millis(450))
    );
}

#[test]
fn test_scoped_label_position_grammar() {
    let mut builder = TimelineTreeBuilder::new();

    builder.add_label("marker", Position::Absolute(Duration::from_millis(250)));

    let path = LabelPath::parse("marker").unwrap();
    let scoped_pos = Position::ScopedLabel(path.clone());
    let scoped_offset_pos =
        Position::ScopedLabelOffset(path, SignedDuration::positive(Duration::from_millis(100)));

    builder.track("a", 0.0f64, |t| {
        t.from_to(
            0.0,
            1.0,
            Duration::from_millis(200),
            Ease::Linear,
            scoped_pos,
        );
    });

    builder.track("b", 0.0f64, |t| {
        t.from_to(
            0.0,
            1.0,
            Duration::from_millis(200),
            Ease::Linear,
            scoped_offset_pos,
        );
    });

    let snapshot = builder.compile().expect("compilation succeeds");

    // Track "a" starts at 250ms
    let track_a = snapshot.track::<f64>("a").unwrap();
    assert_eq!(track_a.clips()[0].start_time, Duration::from_millis(250));

    // Track "b" starts at 250ms + 100ms = 350ms
    let track_b = snapshot.track::<f64>("b").unwrap();
    assert_eq!(track_b.clips()[0].start_time, Duration::from_millis(350));
}

#[test]
fn test_position_grammar_parse_scoped_label() {
    let p = Position::parse("modal::card::apex").unwrap();
    assert_eq!(
        p,
        Position::ScopedLabel(LabelPath::parse("modal::card::apex").unwrap())
    );

    let p_offset = Position::parse("modal::card::apex+=0.4s").unwrap();
    assert_eq!(
        p_offset,
        Position::ScopedLabelOffset(
            LabelPath::parse("modal::card::apex").unwrap(),
            SignedDuration::positive(Duration::from_millis(400)),
        )
    );
}
