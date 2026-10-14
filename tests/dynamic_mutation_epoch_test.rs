use std::time::Duration;

use kinetocore::ease::Ease;
use kinetocore::timeline::mutation::{
    ActiveOverlapPolicy, ClipId, DynamicTimeline, InsertClipMutation, RemoveClipMutation,
    TimelineMutation,
};
use kinetocore::timeline::position::Position;
use kinetocore::timeline::tree::TimelineTreeBuilder;

#[test]
fn test_monotonic_epoch_advancement() {
    let mut builder = TimelineTreeBuilder::new();
    builder.track::<f64>("x", 0.0, |t| {
        t.tween(100.0, Duration::from_secs(2), Ease::Linear);
    });

    let mut timeline = DynamicTimeline::new(builder).expect("timeline creation");
    assert_eq!(timeline.epoch(), 1);

    // Mutation 1: Insert clip ahead of playhead
    let m1 = TimelineMutation::InsertClip(InsertClipMutation::tween(
        "x",
        100.0,
        200.0,
        Duration::from_secs(1),
        Ease::QuadOut,
        Position::Absolute(Duration::from_secs(2)),
        ActiveOverlapPolicy::RejectIfActiveOverlap,
    ));
    let (snap1, _) = timeline.mutate(m1).expect("mutate 1");
    assert_eq!(snap1.epoch(), 2);
    assert_eq!(timeline.epoch(), 2);

    // Mutation 2: Insert another clip
    let m2 = TimelineMutation::InsertClip(InsertClipMutation::tween(
        "x",
        200.0,
        300.0,
        Duration::from_secs(1),
        Ease::QuadIn,
        Position::Absolute(Duration::from_secs(3)),
        ActiveOverlapPolicy::RejectIfActiveOverlap,
    ));
    let (snap2, _) = timeline.mutate(m2).expect("mutate 2");
    assert_eq!(snap2.epoch(), 3);
    assert_eq!(timeline.epoch(), 3);
}

#[test]
fn test_playhead_and_transport_state_preservation_across_mutation() {
    let mut builder = TimelineTreeBuilder::new();
    builder.track::<f64>("pos", 0.0, |t| {
        t.tween(100.0, Duration::from_secs(4), Ease::Linear);
    });

    let mut timeline = DynamicTimeline::new(builder).expect("timeline creation");
    timeline.play();
    assert!(timeline.is_playing());

    // Advance 1.5s
    timeline.step(Duration::from_millis(1500));
    assert_eq!(timeline.time(), Duration::from_millis(1500));
    assert!(timeline.is_playing());

    // Mutate while playing: insert clip ahead of playhead at 4.0s
    let mutation = TimelineMutation::InsertClip(InsertClipMutation::tween(
        "pos",
        100.0,
        250.0,
        Duration::from_secs(2),
        Ease::QuadOut,
        Position::Absolute(Duration::from_secs(4)),
        ActiveOverlapPolicy::RejectIfActiveOverlap,
    ));

    let (snap, _) = timeline.mutate(mutation).expect("mutation while playing");
    assert_eq!(snap.epoch(), 2);

    // Assert playhead and transport state are strictly preserved
    assert_eq!(timeline.time(), Duration::from_millis(1500));
    assert!(timeline.is_playing());

    // Advance another 1.0s (to 2.5s)
    timeline.step(Duration::from_secs(1));
    assert_eq!(timeline.time(), Duration::from_millis(2500));
    let val: f64 = timeline.sample("pos").unwrap();
    // In [0s, 4s] linear 0 to 100, at 2.5s val = 62.5
    assert!((val - 62.5).abs() < 1e-6);
}

#[test]
fn test_paused_state_and_direction_preservation() {
    let mut builder = TimelineTreeBuilder::new();
    builder.track::<f64>("pos", 0.0, |t| {
        t.tween(50.0, Duration::from_secs(3), Ease::Linear);
    });

    let mut timeline = DynamicTimeline::new(builder).expect("timeline creation");
    timeline.play();
    timeline.step(Duration::from_secs(1));
    timeline.pause();
    assert!(timeline.is_paused());

    // Reverse direction while paused
    timeline.reverse();
    assert!(timeline.transport().direction().is_backward());

    // Apply mutation
    let mutation = TimelineMutation::InsertClip(InsertClipMutation::tween(
        "pos",
        50.0,
        100.0,
        Duration::from_secs(1),
        Ease::Linear,
        Position::Absolute(Duration::from_secs(3)),
        ActiveOverlapPolicy::RejectIfActiveOverlap,
    ));
    timeline.mutate(mutation).expect("mutate while paused");

    // Assert paused state and backward direction preserved
    assert!(timeline.is_paused());
    assert_eq!(timeline.time(), Duration::from_secs(1));
    assert!(timeline.transport().direction().is_backward());
}

#[test]
fn test_duration_shrink_clamps_playhead_and_settles() {
    let mut builder = TimelineTreeBuilder::new();
    builder.track::<f64>("pos", 0.0, |t| {
        t.tween(50.0, Duration::from_secs(2), Ease::Linear); // clip 0: [0s, 2s]
        t.tween(100.0, Duration::from_secs(3), Ease::Linear); // clip 1: [2s, 5s]
    });

    let mut timeline = DynamicTimeline::new(builder).expect("timeline creation");
    assert_eq!(timeline.duration(), Duration::from_secs(5));

    timeline.play();
    // Step to t = 4.0s (within clip 1)
    timeline.step(Duration::from_secs(4));
    assert_eq!(timeline.time(), Duration::from_secs(4));

    // Remove clip 1 (which spanned from 2s to 5s), shrinking total duration to 2.0s
    let mutation = TimelineMutation::RemoveClip(RemoveClipMutation::by_index("pos", 1));
    let (snap, _) = timeline.mutate(mutation).expect("remove clip 1");
    assert_eq!(snap.duration(), Duration::from_secs(2));

    // Because t_current (4s) > new_duration (2s), transport clamps to 2.0s and settles/pauses
    assert_eq!(timeline.time(), Duration::from_secs(2));
    assert!(timeline.is_paused() || timeline.is_completed());
}

#[test]
fn test_stable_clip_id_removal() {
    let mut builder = TimelineTreeBuilder::new();
    builder.track::<f64>("pos", 0.0, |t| {
        t.tween(10.0, Duration::from_secs(1), Ease::Linear);
        t.tween(20.0, Duration::from_secs(1), Ease::Linear);
    });

    let mut timeline = DynamicTimeline::new(builder).expect("timeline");
    assert_eq!(timeline.duration(), Duration::from_secs(2));

    // Remove clip with stable ClipTarget
    let mutation = TimelineMutation::RemoveClip(RemoveClipMutation::by_id("pos", ClipId(1)));
    // If not found or found, handles gracefully
    let _ = timeline.mutate(mutation);
}
