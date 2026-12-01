use std::time::Duration;

use kinetocore::ease::Ease;
use kinetocore::timeline::error::TimelineError;
use kinetocore::timeline::mutation::{
    ActiveOverlapPolicy, DynamicTimeline, InsertClipMutation, RemoveClipMutation,
    RetargetClipMutation, TimelineMutation,
};
use kinetocore::timeline::position::Position;
use kinetocore::timeline::tree::TimelineTreeBuilder;

#[test]
fn test_reject_if_active_overlap_returns_error() {
    let mut builder = TimelineTreeBuilder::new();
    // Clip 0 on "x": [0.0s, 2.0s] tween from 0 to 100
    builder.track::<f64>("x", 0.0, |t| {
        t.tween(100.0, Duration::from_secs(2), Ease::Linear);
    });

    let mut timeline = DynamicTimeline::new(builder).expect("creation");
    // Playhead is at t = 1.0s (active within [0s, 2s])
    timeline.seek(Duration::from_secs(1));

    // Attempt to insert a conflicting clip in [0.5s, 1.5s] with RejectIfActiveOverlap
    let collision_mutation = TimelineMutation::InsertClip(InsertClipMutation::tween(
        "x",
        50.0,
        150.0,
        Duration::from_secs(1),
        Ease::Linear,
        Position::Absolute(Duration::from_millis(500)),
        ActiveOverlapPolicy::RejectIfActiveOverlap,
    ));

    let err = timeline.mutate(collision_mutation).unwrap_err();
    assert_eq!(err, TimelineError::ActiveIntervalOverlapConflict);

    // Assert epoch did not increment on rejected mutation
    assert_eq!(timeline.epoch(), 1);
}

#[test]
fn test_apply_at_current_time_guarantees_c0_continuity() {
    let mut builder = TimelineTreeBuilder::new();
    // Clip on "pos": [0s, 4s] linear from 0 to 100
    builder.track::<f64>("pos", 0.0, |t| {
        t.tween(100.0, Duration::from_secs(4), Ease::Linear);
    });

    let mut timeline = DynamicTimeline::new(builder).expect("creation");
    timeline.seek(Duration::from_secs(2)); // t = 2.0s

    let val_before: f64 = timeline.sample("pos").unwrap();
    // At t = 2.0s in [0s, 4s] 0..100 -> 50.0
    assert!((val_before - 50.0).abs() < 1e-6);

    // Dynamic retargeting with ApplyAtCurrentTime:
    // Insert a new tween targeting 200.0 over 2.0s, starting at current playhead
    let c0_mutation = TimelineMutation::InsertClip(InsertClipMutation::tween(
        "pos",
        999.0, // Initial dummy value that should be adapted to x(t_current) = 50.0
        200.0,
        Duration::from_secs(2),
        Ease::QuadOut,
        Position::Absolute(Duration::from_secs(2)),
        ActiveOverlapPolicy::ApplyAtCurrentTime,
    ));

    let (new_snap, _) = timeline.mutate(c0_mutation).expect("apply at current time");
    assert_eq!(new_snap.epoch(), 2);

    // C0 continuity assertion:
    // Value immediately after mutation at t = 2.0s must be IDENTICAL to value before mutation
    let val_after: f64 = timeline.sample("pos").unwrap();
    let spatial_delta = (val_after - val_before).abs();
    assert!(
        spatial_delta < 1e-6,
        "C0 continuity violated: spatial delta was {spatial_delta}"
    );

    // Advance forward by 1s (t = 3.0s)
    timeline.step(Duration::from_secs(1));
    let val_3s: f64 = timeline.sample("pos").unwrap();
    // Interpolating from 50.0 to 200.0 with QuadOut, value increases monotonically
    assert!(val_3s > 50.0 && val_3s < 200.0);
}

#[test]
fn test_target_ownership_handoff_on_clip_removal() {
    let mut builder = TimelineTreeBuilder::new();
    builder.track::<f64>("rot", 0.0, |t| {
        t.tween(180.0, Duration::from_secs(2), Ease::Linear);
        t.tween(360.0, Duration::from_secs(2), Ease::Linear);
    });

    let mut timeline = DynamicTimeline::new(builder).expect("creation");
    timeline.seek(Duration::from_secs(1)); // t = 1.0s, rot = 90.0

    let val_before: f64 = timeline.sample("rot").unwrap();
    assert!((val_before - 90.0).abs() < 1e-6);

    // Remove the clip
    let remove_mutation = TimelineMutation::RemoveClip(RemoveClipMutation::by_index("rot", 0));
    let (_, handoff_opt) = timeline.mutate(remove_mutation).expect("remove clip");

    // Assert explicit target ownership handoff was packaged
    let handoff = handoff_opt.expect("handoff must be returned");
    assert_eq!(handoff.track, "rot");
    assert_eq!(handoff.handed_off_at, Duration::from_secs(1));
    let handed_val: f64 = *handoff.downcast_value::<f64>().expect("downcast f64");
    assert!((handed_val - 90.0).abs() < 1e-6);
}

#[test]
fn test_retarget_active_clip_continuity() {
    let mut builder = TimelineTreeBuilder::new();
    builder.track::<f64>("scale", 1.0, |t| {
        t.tween(2.0, Duration::from_secs(2), Ease::Linear);
    });

    let mut timeline = DynamicTimeline::new(builder).expect("creation");
    timeline.seek(Duration::from_secs(1)); // midpoint: scale = 1.5

    let val_before: f64 = timeline.sample("scale").unwrap();
    assert!((val_before - 1.5).abs() < 1e-6);

    // Retarget active clip with ApplyAtCurrentTime
    let retarget = TimelineMutation::RetargetClip(RetargetClipMutation::tween_target(
        "scale",
        0usize,
        3.0,
        Duration::from_secs(1),
        Ease::QuadOut,
        ActiveOverlapPolicy::ApplyAtCurrentTime,
    ));

    timeline.mutate(retarget).expect("retarget active clip");

    // Assert C0 continuity
    let val_after: f64 = timeline.sample("scale").unwrap();
    assert!((val_after - 1.5).abs() < 1e-6);
}

#[test]
fn test_apply_at_current_time_at_t0_excises_existing_clip() {
    let mut builder = TimelineTreeBuilder::new();
    // Clip 0 on "opacity": [0s, 1s] from 0.0 to 1.0
    builder.track::<f64>("opacity", 0.0, |t| {
        t.tween(1.0, Duration::from_secs(1), Ease::Linear);
    });

    let mut timeline = DynamicTimeline::new(builder).expect("creation");
    // Playhead is at t = 0.0s
    assert_eq!(timeline.time(), Duration::ZERO);

    // Apply mutation at t = 0 with ApplyAtCurrentTime
    let splice_mutation = TimelineMutation::InsertClip(InsertClipMutation::tween(
        "opacity",
        0.5,
        0.8,
        Duration::from_millis(400),
        Ease::CubicOut,
        Position::Absolute(Duration::ZERO),
        ActiveOverlapPolicy::ApplyAtCurrentTime,
    ));

    let (new_snap, _) = timeline.mutate(splice_mutation).expect("splice at t=0");
    assert_eq!(new_snap.epoch(), 2);
    assert_eq!(timeline.epoch(), 2);
    assert_eq!(timeline.time(), Duration::ZERO);

    // Initial value at t = 0 should be 0.0 (sampled from instantaneous value)
    let val_0: f64 = timeline.sample("opacity").unwrap();
    assert!((val_0 - 0.0).abs() < 1e-6);

    // At t = 400ms, should reach target 0.8
    timeline.step(Duration::from_millis(400));
    let val_end: f64 = timeline.sample("opacity").unwrap();
    assert!((val_end - 0.8).abs() < 1e-6);
}

#[test]
fn test_apply_at_current_time_splicing_into_relative_track_sequence() {
    let mut builder = TimelineTreeBuilder::new();
    // Multi-clip track with relative chained tweens:
    // Clip 0: [0ms, 1000ms] 0 -> 100
    // Clip 1: [1000ms, 2000ms] 100 -> 200
    // Clip 2: [2000ms, 2500ms] 200 -> 0
    builder.track::<f64>("pos", 0.0, |t| {
        t.tween(100.0, Duration::from_millis(1000), Ease::Linear)
            .tween(200.0, Duration::from_millis(1000), Ease::Linear)
            .tween(0.0, Duration::from_millis(500), Ease::Linear);
    });

    let mut timeline = DynamicTimeline::new(builder).expect("creation");
    // Playhead is at t = 800ms (inside Clip 0)
    timeline.seek(Duration::from_millis(800));
    let val_before: f64 = timeline.sample("pos").unwrap();
    assert!((val_before - 80.0).abs() < 1e-5);

    // Splice a 400ms clip at t = 800ms targeting 150.0
    let splice_mutation = TimelineMutation::InsertClip(InsertClipMutation::tween(
        "pos",
        999.0, // Should adapt to 80.0
        150.0,
        Duration::from_millis(400),
        Ease::Linear,
        Position::Absolute(Duration::from_millis(800)),
        ActiveOverlapPolicy::ApplyAtCurrentTime,
    ));

    let (new_snap, _) = timeline
        .mutate(splice_mutation)
        .expect("splice into sequence");
    assert_eq!(new_snap.epoch(), 2);

    // C0 continuity at t = 800ms
    let val_at_800: f64 = timeline.sample("pos").unwrap();
    assert!((val_at_800 - 80.0).abs() < 1e-5);

    // Advance 400ms to t = 1200ms (end of spliced clip)
    timeline.step(Duration::from_millis(400));
    let val_at_1200: f64 = timeline.sample("pos").unwrap();
    assert!((val_at_1200 - 150.0).abs() < 1e-5);

    // Advance 500ms into subsequent relative clip to t = 1700ms (end of Clip 2)
    // Clip 2 interpolates from 150.0 down to 0.0 over 500ms
    timeline.step(Duration::from_millis(500));
    let val_at_1700: f64 = timeline.sample("pos").unwrap();
    assert!((val_at_1700 - 0.0).abs() < 1e-5);
}
