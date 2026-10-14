use std::time::Duration;

use kinetocore::ease::Ease;
use kinetocore::timeline::mutation::{
    ActiveOverlapPolicy, DynamicTimeline, InsertClipMutation, TimelineMutation,
};
use kinetocore::timeline::position::Position;
use kinetocore::timeline::tree::TimelineTreeBuilder;

#[test]
fn test_past_insertion_does_not_affect_current_playhead() {
    let mut builder = TimelineTreeBuilder::new();
    // Track "x" starts with initial value 0.0, and has a clip from 2.0s to 3.0s
    builder.track::<f64>("x", 0.0, |t| {
        t.from_to(
            10.0,
            20.0,
            Duration::from_secs(1),
            Ease::Linear,
            Position::Absolute(Duration::from_secs(2)),
        );
    });

    let mut timeline = DynamicTimeline::new(builder).expect("creation");
    timeline.seek(Duration::from_millis(2500)); // t = 2.5s, within [2s, 3s]

    let val_before: f64 = timeline.sample("x").unwrap();
    // At t = 2.5s, half-way through [10, 20] -> 15.0
    assert!((val_before - 15.0).abs() < 1e-6);

    // Dynamically insert a past clip in [0.5s, 1.5s] (strictly behind playhead t = 2.5s)
    let past_mutation = TimelineMutation::InsertClip(InsertClipMutation::tween(
        "x",
        1.0,
        5.0,
        Duration::from_secs(1),
        Ease::Linear,
        Position::Absolute(Duration::from_millis(500)),
        ActiveOverlapPolicy::RejectIfActiveOverlap,
    ));

    let (new_snap, _) = timeline.mutate(past_mutation).expect("past insertion");
    assert_eq!(new_snap.epoch(), 2);

    // Non-retroactive invariant: sampling at current playhead position (2.5s)
    // is completely unchanged
    let val_after: f64 = timeline.sample("x").unwrap();
    assert_eq!(val_before, val_after);

    // However, if we rewind/seek into the past interval [0.5s, 1.5s]:
    timeline.seek(Duration::from_secs(1)); // midpoint of inserted past clip [0.5s, 1.5s]
    let past_sample: f64 = timeline.sample("x").unwrap();
    // Midpoint of 1.0 to 5.0 is 3.0
    assert!((past_sample - 3.0).abs() < 1e-6);
}

#[test]
fn test_future_insertion_does_not_affect_current_playhead_and_executes_on_arrival() {
    let mut builder = TimelineTreeBuilder::new();
    builder.track::<f64>("pos", 0.0, |t| {
        t.tween(50.0, Duration::from_secs(1), Ease::Linear); // [0s, 1s]
    });

    let mut timeline = DynamicTimeline::new(builder).expect("creation");
    timeline.play();
    timeline.step(Duration::from_millis(500)); // t = 0.5s, val = 25.0
    let val_500ms: f64 = timeline.sample("pos").unwrap();
    assert!((val_500ms - 25.0).abs() < 1e-6);

    // Dynamically insert a future clip at [2.0s, 3.0s]
    let future_mutation = TimelineMutation::InsertClip(InsertClipMutation::tween(
        "pos",
        50.0,
        150.0,
        Duration::from_secs(1),
        Ease::Linear,
        Position::Absolute(Duration::from_secs(2)),
        ActiveOverlapPolicy::RejectIfActiveOverlap,
    ));
    timeline.mutate(future_mutation).expect("future insertion");

    // At t = 0.5s, value remains exactly 25.0
    let val_after_mutate: f64 = timeline.sample("pos").unwrap();
    assert_eq!(val_500ms, val_after_mutate);

    // Advance across gap to t = 2.5s
    timeline.step(Duration::from_secs(2)); // now t = 2.5s
    let future_val: f64 = timeline.sample("pos").unwrap();
    // Midpoint of [50.0, 150.0] in [2s, 3s] is 100.0
    assert!((future_val - 100.0).abs() < 1e-6);
}
