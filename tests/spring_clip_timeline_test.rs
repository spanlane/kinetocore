use kinetocore::prelude::*;
use std::time::Duration;

#[test]
fn test_spring_clip_compilation_and_positioning() {
    let mut builder = TimelineBuilder::new();
    let config = SpringConfig::DEFAULT;
    let end_policy = SpringClipEnd::default(); // Settled { eps_p: 1e-3, eps_v: 1e-2 }

    builder.track::<f64>("x", |track| {
        track.initial_value(0.0);
        track.spring(100.0, config, end_policy);
    });

    let timeline = builder.compile().expect("timeline compile");
    let dur = timeline.duration();
    assert!(dur > Duration::ZERO);

    // Expected duration matches estimate_settle_duration
    let expected_d = estimate_settle_duration(&config, -100.0, 0.0, 1e-3, 1e-2);
    assert_eq!(dur, expected_d);

    // Pre-roll (t = 0): initial value 0.0
    let v_start = timeline.sample_track::<f64>("x", Duration::ZERO).unwrap();
    assert!((v_start - 0.0).abs() < 1e-12);

    // Mid-span (e.g. at 20% and 50% of duration): moving towards 100.0
    let v_mid = timeline.sample_track::<f64>("x", dur / 2).unwrap();
    assert!(v_mid > 20.0);

    // At completion: deterministically clamped to target 100.0
    let v_end = timeline.sample_track::<f64>("x", dur).unwrap();
    assert_eq!(v_end, 100.0);

    // Post-roll boundary forward-fill: holds 100.0 for any t > dur
    for extra_secs in [1, 5, 60] {
        let v_post = timeline
            .sample_track::<f64>("x", dur + Duration::from_secs(extra_secs))
            .unwrap();
        assert_eq!(v_post, 100.0);
    }
}

#[test]
fn test_spring_clip_fixed_duration() {
    let mut builder = TimelineBuilder::new();
    let config = SpringConfig::BOUNCY;
    let fixed_dur = Duration::from_millis(750);

    builder.track::<f64>("pos", |track| {
        track.initial_value(10.0);
        track.spring(50.0, config, SpringClipEnd::Fixed(fixed_dur));
    });

    let timeline = builder.compile().expect("compile with fixed duration");
    assert_eq!(timeline.duration(), fixed_dur);

    // Clamped at end
    assert_eq!(
        timeline.sample_track::<f64>("pos", fixed_dur).unwrap(),
        50.0
    );
    assert_eq!(
        timeline
            .sample_track::<f64>("pos", fixed_dur + Duration::from_secs(1))
            .unwrap(),
        50.0
    );
}

#[test]
fn test_chained_spring_clips_and_relative_offsets() {
    let mut builder = TimelineBuilder::new();
    let config = SpringConfig::DEFAULT;

    builder.track::<f64>("val", |track| {
        track.initial_value(0.0);
        track.spring_with_config(100.0, config);
        track.spring_with_config(20.0, config);
    });

    let timeline = builder.compile().expect("multi-clip spring compile");
    let total_dur = timeline.duration();

    let d1 = estimate_settle_duration(&config, -100.0, 0.0, 1e-3, 1e-2);
    let d2 = estimate_settle_duration(&config, 80.0, 0.0, 1e-3, 1e-2);
    assert_eq!(total_dur, d1 + d2);

    // Mid clip 1
    assert!(timeline.sample_track::<f64>("val", d1 / 2).unwrap() > 0.0);
    // Boundary transition between clip 1 and clip 2: exactly 100.0
    assert_eq!(timeline.sample_track::<f64>("val", d1).unwrap(), 100.0);
    // End of clip 2: exactly 20.0
    assert_eq!(
        timeline.sample_track::<f64>("val", total_dur).unwrap(),
        20.0
    );
    // Post-roll
    assert_eq!(
        timeline
            .sample_track::<f64>("val", total_dur + Duration::from_secs(10))
            .unwrap(),
        20.0
    );
}

#[test]
fn test_vector_track_spring_clip() {
    let mut builder = TimelineBuilder::new();
    let config = SpringConfig::STIFF;

    builder.track::<[f64; 3]>("transform", |track| {
        track.initial_value([0.0, 10.0, -20.0]);
        track.spring([100.0, 50.0, 0.0], config, SpringClipEnd::default());
    });

    let timeline = builder.compile().expect("vector spring compile");
    let dur = timeline.duration();

    // Max displacement is max(|100-0|, |50-10|, |0-(-20)|) = 100.0
    let expected_d = estimate_settle_duration(&config, 100.0, 0.0, 1e-3, 1e-2);
    assert_eq!(dur, expected_d);

    // Initial value
    assert_eq!(
        timeline
            .sample_track::<[f64; 3]>("transform", Duration::ZERO)
            .unwrap(),
        [0.0, 10.0, -20.0]
    );

    // Terminal value
    assert_eq!(
        timeline.sample_track::<[f64; 3]>("transform", dur).unwrap(),
        [100.0, 50.0, 0.0]
    );

    // Forward fill
    assert_eq!(
        timeline
            .sample_track::<[f64; 3]>("transform", dur + Duration::from_secs(2))
            .unwrap(),
        [100.0, 50.0, 0.0]
    );
}

#[test]
fn test_scrubber_seek_determinism_delta_precision() {
    let mut builder = TimelineBuilder::new();
    let config = SpringConfig::BOUNCY;

    builder.track::<f64>("signal", |track| {
        track.initial_value(0.0);
        track.spring(250.0, config, SpringClipEnd::default());
    });

    let compiled = builder.compile().expect("compile");
    let total_dur = compiled.duration();

    let mut timeline_stepped = Timeline::new(compiled.clone());
    let mut timeline_seeked = Timeline::new(compiled);

    timeline_stepped.play();

    // Compare continuous stepping vs absolute seeking across 100 sample intervals
    let num_steps = 100;
    let dt = total_dur / num_steps;

    for i in 0..=num_steps {
        let t_target = (dt * i).min(total_dur);

        // Seek timeline directly
        timeline_seeked.seek(t_target);
        let val_seek = timeline_seeked.sample::<f64>("signal").unwrap();

        // Sample stateless compiled directly
        let val_stateless = timeline_stepped
            .sample_at::<f64>("signal", t_target)
            .unwrap();

        let delta = (val_seek - val_stateless).abs();
        assert!(
            delta < 1e-12,
            "step vs seek determinism failure at t={:?}: delta {} >= 1e-12",
            t_target,
            delta
        );
    }
}

#[test]
fn test_spring_clip_reverse_playback() {
    let mut builder = TimelineBuilder::new();
    let config = SpringConfig::GENTLE;

    builder.track::<f64>("reverse_pos", |track| {
        track.initial_value(10.0);
        track.spring(90.0, config, SpringClipEnd::default());
    });

    let compiled = builder.compile().expect("compile");
    let dur = compiled.duration();
    let mut timeline = Timeline::new(compiled);

    // Play forward to completion
    timeline.play();
    timeline.step(dur);
    assert_eq!(timeline.sample::<f64>("reverse_pos").unwrap(), 90.0);
    assert_eq!(timeline.progress(), 1.0);

    // Reverse direction and step backward
    timeline.reverse();
    timeline.play();
    let step_dur = dur / 4;
    timeline.step(step_dur);

    let t_backward = dur - step_dur;
    let expected = timeline
        .sample_at::<f64>("reverse_pos", t_backward)
        .unwrap();
    let actual = timeline.sample::<f64>("reverse_pos").unwrap();

    assert!(
        (actual - expected).abs() < 1e-12,
        "reverse playback symmetry at t={:?}: actual {}, expected {}",
        t_backward,
        actual,
        expected
    );

    // Step back to beginning
    timeline.step(dur);
    assert_eq!(timeline.sample::<f64>("reverse_pos").unwrap(), 10.0);
    assert_eq!(timeline.progress(), 0.0);
}
