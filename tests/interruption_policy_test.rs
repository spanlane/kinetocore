//! Tests for formal InterruptionPolicy semantics (Pause, Retarget, Cancel).

use std::time::Duration;

use kinetocore::ease::Ease;
use kinetocore::physics::{
    InertiaConfig, InterruptionOutcome, InterruptionPolicy, KinematicState, interrupt_inertia,
    interrupt_spring,
};
use kinetocore::spring::SpringConfig;
use kinetocore::timeline::{Timeline, TimelineBuilder};

#[test]
fn test_interruption_policy_default_and_predicates() {
    let default_policy = InterruptionPolicy::default();
    assert_eq!(default_policy, InterruptionPolicy::Pause);
    assert!(default_policy.is_pause());
    assert!(!default_policy.is_retarget());
    assert!(!default_policy.is_cancel());

    let retarget = InterruptionPolicy::Retarget;
    assert!(!retarget.is_pause());
    assert!(retarget.is_retarget());
    assert!(!retarget.is_cancel());

    let cancel = InterruptionPolicy::Cancel;
    assert!(!cancel.is_pause());
    assert!(!cancel.is_retarget());
    assert!(cancel.is_cancel());
}

#[test]
fn test_timeline_pause_interruption() {
    let mut builder = TimelineBuilder::new();
    builder.track::<f64>("x", |t| {
        t.set(
            0.0,
            kinetocore::timeline::Position::Absolute(Duration::ZERO),
        )
        .from_to(
            0.0,
            200.0,
            Duration::from_secs(2),
            Ease::Linear,
            kinetocore::timeline::Position::RecentEnd,
        );
    });

    let mut timeline = Timeline::new(builder.compile().unwrap());
    assert!(timeline.is_playing());

    // Advance 500ms
    timeline.step(Duration::from_millis(500));
    assert_eq!(timeline.time(), Duration::from_millis(500));

    // Mid-flight Pause interruption
    let captured = timeline
        .apply_interruption(InterruptionPolicy::Pause, "x")
        .expect("track 'x' should be present");

    assert!((captured.position - 50.0).abs() < 1e-4);
    assert!((captured.velocity - 100.0).abs() < 1e-4);
    assert_eq!(captured.timestamp, Duration::from_millis(500));

    // Evaluation is paused
    assert!(timeline.is_paused());
    assert!(!timeline.is_playing());

    // Stepping further must NOT advance the paused transport
    timeline.step(Duration::from_millis(500));
    assert_eq!(timeline.time(), Duration::from_millis(500));

    // Position remains frozen at the paused state
    let post_step_pos: f64 = timeline.sample("x").unwrap();
    assert!((post_step_pos - 50.0).abs() < 1e-4);
}

#[test]
fn test_timeline_retarget_interruption() {
    let mut builder = TimelineBuilder::new();
    builder.track::<f64>("x", |t| {
        t.set(
            0.0,
            kinetocore::timeline::Position::Absolute(Duration::ZERO),
        )
        .from_to(
            0.0,
            100.0,
            Duration::from_secs(1),
            Ease::Linear,
            kinetocore::timeline::Position::RecentEnd,
        );
    });

    let mut timeline = Timeline::new(builder.compile().unwrap());

    // Advance 600ms (pos = 60.0, vel = 100.0 px/s)
    timeline.step(Duration::from_millis(600));

    // Apply Retarget interruption
    let captured = timeline
        .apply_interruption(InterruptionPolicy::Retarget, "x")
        .unwrap();

    assert!((captured.position - 60.0).abs() < 1e-4);
    assert!((captured.velocity - 100.0).abs() < 1e-4);

    // Timeline is paused so the old animation stops evaluating
    assert!(timeline.is_paused());

    // Successfully hand off to new spring with new target 300.0
    let spring_outcome = interrupt_spring(
        InterruptionPolicy::Retarget,
        &captured,
        300.0,
        SpringConfig::DEFAULT,
    )
    .unwrap();

    match spring_outcome {
        InterruptionOutcome::RetargetedSpring(spring) => {
            assert_eq!(spring.initial_position(), captured.position);
            assert_eq!(spring.initial_velocity(), captured.velocity);
            assert_eq!(spring.target_position(), 300.0);
        }
        other => panic!("expected RetargetedSpring, got {:?}", other),
    }
}

#[test]
fn test_timeline_cancel_interruption() {
    let mut builder = TimelineBuilder::new();
    builder.track::<f64>("x", |t| {
        t.set(
            0.0,
            kinetocore::timeline::Position::Absolute(Duration::ZERO),
        )
        .from_to(
            0.0,
            100.0,
            Duration::from_secs(1),
            Ease::Linear,
            kinetocore::timeline::Position::RecentEnd,
        );
    });

    let mut timeline = Timeline::new(builder.compile().unwrap());

    // Advance 700ms (pos = 70.0, vel = 100.0 px/s)
    timeline.step(Duration::from_millis(700));
    assert_eq!(timeline.time(), Duration::from_millis(700));

    // Apply Cancel interruption
    let captured = timeline
        .apply_interruption(InterruptionPolicy::Cancel, "x")
        .unwrap();

    assert!((captured.position - 70.0).abs() < 1e-4);
    assert!((captured.velocity - 100.0).abs() < 1e-4);

    // Transport must be paused AND playhead reset to ZERO
    assert!(timeline.is_paused());
    assert_eq!(timeline.time(), Duration::ZERO);

    // Initial value is restored at time 0
    let pos_at_zero: f64 = timeline.sample("x").unwrap();
    assert_eq!(pos_at_zero, 0.0);
}

#[test]
fn test_interrupt_spring_and_inertia_outcomes() {
    let state = KinematicState::new(50.0, 200.0, Duration::from_millis(250));
    let spring_config = SpringConfig::DEFAULT;
    let inertia_config = InertiaConfig::from_tau(0.35);

    // 1. Spring Pause
    let outcome =
        interrupt_spring(InterruptionPolicy::Pause, &state, 100.0, spring_config).unwrap();
    assert_eq!(outcome, InterruptionOutcome::Paused(state));

    // 2. Spring Cancel
    let outcome =
        interrupt_spring(InterruptionPolicy::Cancel, &state, 100.0, spring_config).unwrap();
    assert_eq!(outcome, InterruptionOutcome::Canceled(state));

    // 3. Spring Retarget
    let outcome =
        interrupt_spring(InterruptionPolicy::Retarget, &state, 100.0, spring_config).unwrap();
    match outcome {
        InterruptionOutcome::RetargetedSpring(s) => {
            assert_eq!(s.initial_position(), 50.0);
            assert_eq!(s.initial_velocity(), 200.0);
            assert_eq!(s.target_position(), 100.0);
        }
        _ => panic!("expected RetargetedSpring"),
    }

    // 4. Inertia Pause & Cancel & Retarget
    let out_pause = interrupt_inertia(InterruptionPolicy::Pause, &state, inertia_config);
    assert_eq!(out_pause, InterruptionOutcome::Paused(state));

    let out_cancel = interrupt_inertia(InterruptionPolicy::Cancel, &state, inertia_config);
    assert_eq!(out_cancel, InterruptionOutcome::Canceled(state));

    let out_retarget = interrupt_inertia(InterruptionPolicy::Retarget, &state, inertia_config);
    match out_retarget {
        InterruptionOutcome::RetargetedInertia(continuation) => {
            assert_eq!(continuation.initial_position(), 50.0);
            assert_eq!(continuation.initial_velocity(), 200.0);
            assert!((continuation.natural_target() - (50.0 + 200.0 * 0.35)).abs() < 1e-6);
        }
        _ => panic!("expected RetargetedInertia"),
    }
}
