use kinetocore::spring::{DampingRegime, Spring, SpringConfig, estimate_settle_duration};
use std::time::Duration;

#[test]
fn test_estimate_settle_duration_underdamped() {
    let configs = [
        SpringConfig::DEFAULT, // zeta = 0.5
        SpringConfig::BOUNCY,  // zeta = 0.23
        SpringConfig::WOBBLY,  // zeta = 0.45
        SpringConfig::GENTLE,  // zeta = 0.64
    ];

    let displacements = [100.0, -100.0, 50.0, -25.0, 5.0, 0.0];
    let velocities = [0.0, 50.0, -50.0, 200.0, -200.0];
    let eps_p = 1e-3;
    let eps_v = 1e-2;

    for config in configs {
        for &y0 in &displacements {
            for &v0 in &velocities {
                if y0 == 0.0 && v0 == 0.0 {
                    let d = estimate_settle_duration(&config, y0, v0, eps_p, eps_v);
                    assert_eq!(d, Duration::ZERO);
                    continue;
                }

                let d = estimate_settle_duration(&config, y0, v0, eps_p, eps_v);
                let spring = Spring::new(config, y0, 0.0, v0).expect("valid spring");
                assert_eq!(spring.regime(), DampingRegime::Underdamped);

                // At t = settle duration, position and velocity must be within eps
                let state_at_settle = spring.sample(d);
                assert!(
                    state_at_settle.position.abs() <= eps_p + 1e-9,
                    "underdamped config {:?}, y0={}, v0={} at d={:?}: position {} > eps_p {}",
                    config,
                    y0,
                    v0,
                    d,
                    state_at_settle.position.abs(),
                    eps_p
                );
                assert!(
                    state_at_settle.velocity.abs() <= eps_v + 1e-9,
                    "underdamped config {:?}, y0={}, v0={} at d={:?}: velocity {} > eps_v {}",
                    config,
                    y0,
                    v0,
                    d,
                    state_at_settle.velocity.abs(),
                    eps_v
                );

                // Ensure it remains settled after settle duration
                for extra_ms in [10, 50, 200, 1000] {
                    let t_future = d + Duration::from_millis(extra_ms);
                    let state_future = spring.sample(t_future);
                    assert!(
                        state_future.position.abs() <= eps_p + 1e-9,
                        "underdamped config {:?}, y0={}, v0={} at future {:?}: position {} > eps_p {}",
                        config,
                        y0,
                        v0,
                        t_future,
                        state_future.position.abs(),
                        eps_p
                    );
                    assert!(
                        state_future.velocity.abs() <= eps_v + 1e-9,
                        "underdamped config {:?}, y0={}, v0={} at future {:?}: velocity {} > eps_v {}",
                        config,
                        y0,
                        v0,
                        t_future,
                        state_future.velocity.abs(),
                        eps_v
                    );
                }
            }
        }
    }
}

#[test]
fn test_estimate_settle_duration_critically_damped() {
    // Critically damped: c = 2 * sqrt(m * k) = 20 for m = 1, k = 100
    let config_crit = SpringConfig::new(1.0, 100.0, 20.0).expect("valid config");
    // Near critical boundary: zeta = 1.0 + 1e-6 (within 1e-5 near critical boundary)
    let w0 = 10.0;
    let m = 1.0;
    let k = 100.0;
    let c_near = 2.0 * m * w0 * (1.0 + 1e-6);
    let config_near_crit = SpringConfig::new(m, k, c_near).expect("valid config");

    let configs = [config_crit, config_near_crit];
    let displacements = [100.0, -75.0, 30.0, 2.0, 0.0];
    let velocities = [0.0, 40.0, -40.0, 150.0, -150.0];
    let eps_p = 1e-3;
    let eps_v = 1e-2;

    for config in configs {
        for &y0 in &displacements {
            for &v0 in &velocities {
                if y0 == 0.0 && v0 == 0.0 {
                    let d = estimate_settle_duration(&config, y0, v0, eps_p, eps_v);
                    assert_eq!(d, Duration::ZERO);
                    continue;
                }

                let d = estimate_settle_duration(&config, y0, v0, eps_p, eps_v);
                let spring = Spring::new(config, y0, 0.0, v0).expect("valid spring");
                assert_eq!(spring.regime(), DampingRegime::CriticallyDamped);

                let state_at_settle = spring.sample(d);
                assert!(
                    state_at_settle.position.abs() <= eps_p + 1e-9,
                    "critically damped y0={}, v0={} at d={:?}: pos {} > eps_p {}",
                    y0,
                    v0,
                    d,
                    state_at_settle.position.abs(),
                    eps_p
                );
                assert!(
                    state_at_settle.velocity.abs() <= eps_v + 1e-9,
                    "critically damped y0={}, v0={} at d={:?}: vel {} > eps_v {}",
                    y0,
                    v0,
                    d,
                    state_at_settle.velocity.abs(),
                    eps_v
                );

                for extra_ms in [20, 100, 500] {
                    let t_future = d + Duration::from_millis(extra_ms);
                    let state_future = spring.sample(t_future);
                    assert!(
                        state_future.position.abs() <= eps_p + 1e-9,
                        "critically damped y0={}, v0={} at future {:?}: pos {} > eps_p",
                        y0,
                        v0,
                        t_future,
                        state_future.position.abs()
                    );
                    assert!(
                        state_future.velocity.abs() <= eps_v + 1e-9,
                        "critically damped y0={}, v0={} at future {:?}: vel {} > eps_v",
                        y0,
                        v0,
                        t_future,
                        state_future.velocity.abs()
                    );
                }
            }
        }
    }
}

#[test]
fn test_estimate_settle_duration_overdamped() {
    // Overdamped configs
    let config_over1 = SpringConfig::new(1.0, 100.0, 40.0).expect("valid config"); // zeta = 2.0
    let config_over2 = SpringConfig::new(1.0, 100.0, 100.0).expect("valid config"); // zeta = 5.0

    let configs = [config_over1, config_over2];
    let displacements = [100.0, -100.0, 50.0, 0.0];
    let velocities = [0.0, 60.0, -60.0, 200.0, -200.0];
    let eps_p = 1e-3;
    let eps_v = 1e-2;

    for config in configs {
        for &y0 in &displacements {
            for &v0 in &velocities {
                if y0 == 0.0 && v0 == 0.0 {
                    let d = estimate_settle_duration(&config, y0, v0, eps_p, eps_v);
                    assert_eq!(d, Duration::ZERO);
                    continue;
                }

                let d = estimate_settle_duration(&config, y0, v0, eps_p, eps_v);
                let spring = Spring::new(config, y0, 0.0, v0).expect("valid spring");
                assert_eq!(spring.regime(), DampingRegime::Overdamped);

                let state_at_settle = spring.sample(d);
                assert!(
                    state_at_settle.position.abs() <= eps_p + 1e-9,
                    "overdamped y0={}, v0={} at d={:?}: pos {} > eps_p {}",
                    y0,
                    v0,
                    d,
                    state_at_settle.position.abs(),
                    eps_p
                );
                assert!(
                    state_at_settle.velocity.abs() <= eps_v + 1e-9,
                    "overdamped y0={}, v0={} at d={:?}: vel {} > eps_v {}",
                    y0,
                    v0,
                    d,
                    state_at_settle.velocity.abs(),
                    eps_v
                );

                for extra_ms in [20, 100, 500] {
                    let t_future = d + Duration::from_millis(extra_ms);
                    let state_future = spring.sample(t_future);
                    assert!(
                        state_future.position.abs() <= eps_p + 1e-9,
                        "overdamped y0={}, v0={} at future {:?}: pos {} > eps_p",
                        y0,
                        v0,
                        t_future,
                        state_future.position.abs()
                    );
                    assert!(
                        state_future.velocity.abs() <= eps_v + 1e-9,
                        "overdamped y0={}, v0={} at future {:?}: vel {} > eps_v",
                        y0,
                        v0,
                        t_future,
                        state_future.velocity.abs()
                    );
                }
            }
        }
    }
}

#[test]
fn test_estimate_settle_duration_custom_epsilons() {
    let config = SpringConfig::DEFAULT;
    let y0 = 50.0;
    let v0 = 0.0;

    // Strict thresholds: settle duration should be longer
    let d_strict = estimate_settle_duration(&config, y0, v0, 1e-5, 1e-4);
    // Relaxed thresholds: settle duration should be shorter
    let d_relaxed = estimate_settle_duration(&config, y0, v0, 1e-1, 1e-1);

    assert!(d_strict > d_relaxed);

    let spring = Spring::new(config, y0, 0.0, v0).unwrap();
    let s_strict = spring.sample(d_strict);
    assert!(s_strict.position.abs() <= 1e-5 + 1e-9);
    assert!(s_strict.velocity.abs() <= 1e-4 + 1e-9);

    let s_relaxed = spring.sample(d_relaxed);
    assert!(s_relaxed.position.abs() <= 1e-1 + 1e-9);
    assert!(s_relaxed.velocity.abs() <= 1e-1 + 1e-9);
}
