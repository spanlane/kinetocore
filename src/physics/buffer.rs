//! Fixed-capacity circular kinematic sample buffer and moving-window velocity estimation.

use std::time::Duration;

/// Fixed-capacity stack circular ring buffer of `(f64, Duration)` kinematic samples.
///
/// Operates with **zero heap allocations** (`0` `malloc` calls) during active sample tracking,
/// maintaining fixed stack memory suitable for high-frequency pointer event tracking.
#[derive(Debug, Clone, PartialEq)]
pub struct KinematicSampleBuffer<const N: usize = 16> {
    samples: [(f64, Duration); N],
    head: usize,
    count: usize,
}

impl<const N: usize> Default for KinematicSampleBuffer<N> {
    fn default() -> Self {
        Self::new()
    }
}

impl<const N: usize> KinematicSampleBuffer<N> {
    /// Create a new empty kinematic sample buffer with capacity `N`.
    pub fn new() -> Self {
        Self {
            samples: [(0.0, Duration::ZERO); N],
            head: 0,
            count: 0,
        }
    }

    /// Return the number of active samples stored in the buffer.
    #[inline]
    pub fn len(&self) -> usize {
        self.count
    }

    /// Return `true` if the buffer contains no samples.
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.count == 0
    }

    /// Return the maximum sample capacity of this fixed ring buffer.
    #[inline]
    pub fn capacity(&self) -> usize {
        N
    }

    /// Reset and clear all samples in the buffer.
    pub fn clear(&mut self) {
        self.head = 0;
        self.count = 0;
    }

    /// Push a new kinematic sample `(position, timestamp)` into the ring buffer.
    ///
    /// When capacity `N` is reached, older samples are overwritten in circular FIFO order.
    pub fn push(&mut self, pos: f64, time: Duration) {
        if N == 0 {
            return;
        }
        self.samples[self.head] = (pos, time);
        self.head = (self.head + 1) % N;
        if self.count < N {
            self.count += 1;
        }
    }

    /// Access the newest (most recently pushed) sample.
    pub fn newest(&self) -> Option<(f64, Duration)> {
        if self.count == 0 || N == 0 {
            None
        } else {
            let idx = (self.head + N - 1) % N;
            Some(self.samples[idx])
        }
    }

    /// Access the oldest sample currently retained in the buffer.
    pub fn oldest(&self) -> Option<(f64, Duration)> {
        if self.count == 0 || N == 0 {
            None
        } else {
            let idx = (self.head + N - self.count) % N;
            Some(self.samples[idx])
        }
    }

    /// Access the sample at `offset_from_newest` (0 is newest, 1 is previous, etc.).
    pub fn sample_from_newest(&self, offset_from_newest: usize) -> Option<(f64, Duration)> {
        if offset_from_newest >= self.count || N == 0 {
            None
        } else {
            let idx = (self.head + N * 2 - 1 - offset_from_newest) % N;
            Some(self.samples[idx])
        }
    }

    /// Estimate moving-window velocity $\Delta x / \Delta t$ over a historical lookback window.
    ///
    /// - Evaluates against the newest sample in the buffer.
    /// - If the time delta preceding the newest sample exceeds `stale_threshold` (default 200ms),
    ///   velocity decays to `0.0` (stale hold suppression).
    /// - If total displacement across the window is less than `min_distance` (default 3.0px),
    ///   velocity decays to `0.0` (noise gate).
    pub fn estimate_velocity(
        &self,
        lookback: Duration,
        stale_threshold: Duration,
        min_distance: f64,
    ) -> f64 {
        match self.newest() {
            Some((_, latest_time)) => {
                self.estimate_velocity_at(latest_time, lookback, stale_threshold, min_distance)
            }
            None => 0.0,
        }
    }

    /// Estimate moving-window velocity evaluated at an explicit query timestamp `current_time`.
    ///
    /// If `current_time` is more than `stale_threshold` ahead of the newest sample, velocity
    /// returns `0.0` to suppress unwanted inertia flings after holding stationary before release.
    pub fn estimate_velocity_at(
        &self,
        current_time: Duration,
        lookback: Duration,
        stale_threshold: Duration,
        min_distance: f64,
    ) -> f64 {
        if self.count < 2 {
            return 0.0;
        }

        let (latest_pos, latest_time) = match self.newest() {
            Some(sample) => sample,
            None => return 0.0,
        };

        // 1. Stale hold suppression: idle time between latest sample and release timestamp
        if current_time > latest_time && (current_time - latest_time) > stale_threshold {
            return 0.0;
        }

        // 2. Stale hold suppression: idle gap between newest sample and preceding sample
        let (_, prev_time) = match self.sample_from_newest(1) {
            Some(sample) => sample,
            None => return 0.0,
        };
        if latest_time > prev_time && (latest_time - prev_time) > stale_threshold {
            return 0.0;
        }

        // 3. Find window start baseline sample within lookback window
        let window_min = latest_time.saturating_sub(lookback);
        let mut baseline_sample = self.sample_from_newest(self.count - 1).unwrap();

        for i in 0..self.count {
            if let Some(s) = self.sample_from_newest(i) {
                if s.1 <= window_min {
                    baseline_sample = s;
                    break;
                }
                baseline_sample = s;
            }
        }

        let (start_pos, start_time) = baseline_sample;
        let delta_t = (latest_time.saturating_sub(start_time)).as_secs_f64();
        if delta_t <= 0.0 {
            return 0.0;
        }

        let delta_x = latest_pos - start_pos;

        // 4. Noise gate: ignore sub-threshold displacement
        if delta_x.abs() < min_distance {
            return 0.0;
        }

        delta_x / delta_t
    }

    /// Estimate instantaneous kinematic state from the newest sample and recent window history.
    ///
    /// Returns `None` if the buffer is empty.
    pub fn estimate_kinematic_state(
        &self,
        lookback: Duration,
        stale_threshold: Duration,
        min_distance: f64,
    ) -> Option<crate::physics::state::KinematicState> {
        let (pos, latest_time) = self.newest()?;
        let vel = self.estimate_velocity(lookback, stale_threshold, min_distance);
        Some(crate::physics::state::KinematicState::new(
            pos,
            vel,
            latest_time,
        ))
    }

    /// Estimate instantaneous kinematic state evaluated at an explicit query timestamp `current_time`.
    ///
    /// Returns `None` if the buffer is empty.
    pub fn estimate_kinematic_state_at(
        &self,
        current_time: Duration,
        lookback: Duration,
        stale_threshold: Duration,
        min_distance: f64,
    ) -> Option<crate::physics::state::KinematicState> {
        let (pos, _) = self.newest()?;
        let vel = self.estimate_velocity_at(current_time, lookback, stale_threshold, min_distance);
        Some(crate::physics::state::KinematicState::new(
            pos,
            vel,
            current_time,
        ))
    }
}
