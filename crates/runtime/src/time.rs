//! Fixed-timestep scheduling.

/// Fixed-timestep accumulator: turns variable frame deltas into a bounded
/// number of fixed simulation steps plus an interpolation factor.
///
/// ```
/// use kengai_runtime::FixedStep;
///
/// let mut step = FixedStep::from_hz(60);
/// let mut ticks = 0;
/// for _ in 0..60 {
///     ticks += step.advance(1.0 / 60.0);
/// }
/// assert_eq!(ticks, 60);
/// assert!(step.alpha() < 1e-3);
/// ```
#[derive(Clone, Debug)]
pub struct FixedStep {
    step: f32,
    max_frame: f32,
    max_steps: u32,
    acc: f32,
    alpha: f32,
    ticks: u64,
    dropped: u64,
    last_steps: u32,
}

impl FixedStep {
    /// Longest frame delta accepted (seconds); longer hitches are clamped.
    pub const DEFAULT_MAX_FRAME: f32 = 0.25;
    /// Maximum fixed steps run for a single frame (spiral-of-death guard).
    pub const DEFAULT_MAX_STEPS: u32 = 8;

    /// Fixed step of `1 / hz` seconds (`hz` is clamped to `1..=1000`).
    pub fn from_hz(hz: u32) -> Self {
        Self::from_step(1.0 / hz.clamp(1, 1000) as f32)
    }

    /// Fixed step of `step` seconds. Invalid values (non-finite, `<= 0`) fall
    /// back to `1 / 60`; the step is clamped to `0.0001..=1.0` seconds.
    pub fn from_step(step: f32) -> Self {
        let step = if step.is_finite() && step > 0.0 {
            step.clamp(1.0 / 10_000.0, 1.0)
        } else {
            1.0 / 60.0
        };
        Self {
            step,
            max_frame: Self::DEFAULT_MAX_FRAME,
            max_steps: Self::DEFAULT_MAX_STEPS,
            acc: 0.0,
            alpha: 0.0,
            ticks: 0,
            dropped: 0,
            last_steps: 0,
        }
    }

    /// Override the hitch clamp (`max_frame` in seconds, finite `> 0`) and the
    /// per-frame step limit (`max_steps`, `1..=64`). Invalid values keep the
    /// defaults / clamp into range.
    pub fn with_limits(mut self, max_frame: f32, max_steps: u32) -> Self {
        if max_frame.is_finite() && max_frame > 0.0 {
            self.max_frame = max_frame.clamp(self.step, 10.0);
        }
        if max_steps > 0 {
            self.max_steps = max_steps.min(64);
        }
        self
    }

    /// Fixed simulation step in seconds.
    pub fn step_seconds(&self) -> f32 {
        self.step
    }

    /// Nominal step rate in Hz (`1 / step_seconds`).
    pub fn hz(&self) -> f32 {
        1.0 / self.step
    }

    /// Longest accepted frame delta in seconds.
    pub fn max_frame(&self) -> f32 {
        self.max_frame
    }

    /// Maximum fixed steps per frame.
    pub fn max_steps(&self) -> u32 {
        self.max_steps
    }

    /// Total fixed steps scheduled since creation / [`reset_all`](Self::reset_all).
    pub fn tick_count(&self) -> u64 {
        self.ticks
    }

    /// Fixed steps discarded because a frame asked for more than `max_steps`.
    pub fn dropped_ticks(&self) -> u64 {
        self.dropped
    }

    /// Steps returned by the last [`advance`](Self::advance) call.
    pub fn last_steps(&self) -> u32 {
        self.last_steps
    }

    /// Interpolation factor `0..1`: how far the render time lies between the
    /// last and the next fixed tick (`accumulator / step`).
    pub fn alpha(&self) -> f32 {
        self.alpha
    }

    /// Unconsumed time left in the accumulator, seconds (`< step`).
    pub fn accumulator(&self) -> f32 {
        self.acc
    }

    /// Simulated time: completed ticks plus the accumulator, seconds.
    pub fn time(&self) -> f32 {
        self.ticks as f32 * self.step + self.acc
    }

    /// Feed the frame delta in seconds. Non-finite or negative deltas count as
    /// zero; deltas above `max_frame` are clamped. Returns how many fixed steps
    /// to run for this frame (`0..=max_steps`).
    pub fn advance(&mut self, frame_dt: f32) -> u32 {
        let mut dt = if frame_dt.is_finite() && frame_dt > 0.0 { frame_dt } else { 0.0 };
        if dt > self.max_frame {
            dt = self.max_frame;
        }
        self.acc += dt;
        // The 1e-4 epsilon makes exact boundaries (e.g. 0.25 s at 60 Hz = 15
        // steps) robust against f32 rounding; the small overshoot is clipped
        // from the accumulator below.
        let mut n = (self.acc / self.step + 1e-4).floor() as u32;
        if n > self.max_steps {
            self.dropped += (n - self.max_steps) as u64;
            n = self.max_steps;
            // Drop the unserved backlog so the simulation does not spiral.
            self.acc = self.step * n as f32;
        }
        self.acc -= self.step * n as f32;
        if self.acc < 0.0 || !self.acc.is_finite() {
            self.acc = 0.0;
        }
        self.ticks += n as u64;
        self.last_steps = n;
        self.alpha = (self.acc / self.step).clamp(0.0, 1.0);
        n
    }

    /// Advance and call `f(step_seconds, tick_index)` once per fixed step; the
    /// index starts at 0 for the first tick after creation / [`reset_all`].
    pub fn run<F: FnMut(f32, u64)>(&mut self, frame_dt: f32, mut f: F) -> u32 {
        let n = self.advance(frame_dt);
        let first = self.ticks - n as u64;
        for i in 0..n {
            f(self.step, first + i as u64);
        }
        n
    }

    /// Discard accumulated time and the last alpha (for example after a pause
    /// menu or a teleport); tick and drop counters are kept.
    pub fn reset(&mut self) {
        self.acc = 0.0;
        self.alpha = 0.0;
        self.last_steps = 0;
    }

    /// [`reset`](Self::reset) plus zeroing the tick and drop counters.
    pub fn reset_all(&mut self) {
        self.reset();
        self.ticks = 0;
        self.dropped = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steady_frames_produce_exact_tick_count() {
        let mut s = FixedStep::from_hz(60);
        assert!((s.step_seconds() - 1.0 / 60.0).abs() < 1e-7);
        let mut total = 0u32;
        for _ in 0..600 {
            let n = s.advance(1.0 / 60.0);
            assert!(n <= 1, "one frame of 1/60 s should need at most one tick, got {}", n);
            total += n;
        }
        assert_eq!(total, 600, "10 seconds at 60 Hz = 600 ticks");
        assert_eq!(s.tick_count(), 600);
        assert_eq!(s.dropped_ticks(), 0);
        assert!(s.alpha() < 1e-2, "alpha must stay near zero: {}", s.alpha());
        assert!((s.time() - 10.0).abs() < 0.02, "simulated time: {}", s.time());
    }

    #[test]
    fn variable_deltas_accumulate_and_alpha_interpolates() {
        let mut s = FixedStep::from_hz(100); // step = 0.01 s
        assert_eq!(s.advance(0.004), 0, "not enough time for a tick");
        assert!((s.alpha() - 0.4).abs() < 1e-4, "alpha after 4 ms: {}", s.alpha());
        assert_eq!(s.advance(0.004), 0);
        assert!((s.alpha() - 0.8).abs() < 1e-4, "alpha after 8 ms: {}", s.alpha());
        assert_eq!(s.advance(0.004), 1, "12 ms contains one 10 ms tick");
        assert!((s.alpha() - 0.2).abs() < 1e-3, "alpha after one tick: {}", s.alpha());
        assert!((s.accumulator() - 0.002).abs() < 1e-3);
        // 0.033 s at 100 Hz (plus the 2 ms left above = 35 ms) = 3 ticks, 5 ms left.
        let n = s.advance(0.033);
        assert_eq!(n, 3);
        assert!((s.alpha() - 0.5).abs() < 1e-3, "alpha: {}", s.alpha());
        assert!((s.accumulator() - 0.005).abs() < 1e-3, "accumulator: {}", s.accumulator());
        assert_eq!(s.last_steps(), 3);
        assert_eq!(s.tick_count(), 4);
        // Many tiny deltas of 1/1000 s add up to one tick per 10 frames.
        let mut tiny = FixedStep::from_hz(100);
        let mut ticks = 0;
        for _ in 0..100 {
            ticks += tiny.advance(0.001);
        }
        assert_eq!(ticks, 10, "100 x 1 ms should schedule 10 ticks of 10 ms");
    }

    #[test]
    fn long_hitch_is_clamped_and_drops_backlog() {
        let mut s = FixedStep::from_hz(60).with_limits(0.25, 8);
        assert_eq!(s.max_frame(), 0.25);
        assert_eq!(s.max_steps(), 8);
        // One second hitch: 60 ticks fit, 0.25 s clamp leaves 15, capped at 8.
        let n = s.advance(1.0);
        assert_eq!(n, 8);
        assert_eq!(s.dropped_ticks(), 7);
        assert_eq!(s.tick_count(), 8);
        assert!(s.accumulator() < 1e-5, "backlog must be dropped: {}", s.accumulator());
        assert!(s.alpha() < 1e-5);
        // The next normal frame is processed normally again.
        assert_eq!(s.advance(1.0 / 60.0), 1);
        // Non-finite and negative deltas are ignored.
        let ticks = s.tick_count();
        assert_eq!(s.advance(f32::NAN), 0);
        assert_eq!(s.advance(f32::INFINITY), 0);
        assert_eq!(s.advance(-5.0), 0);
        assert_eq!(s.tick_count(), ticks);
        assert!(s.alpha().is_finite() && s.accumulator().is_finite());
        // A tiny max_steps clamp is respected.
        let mut tight = FixedStep::from_hz(30).with_limits(1.0, 2);
        assert_eq!(tight.advance(1.0), 2);
        assert_eq!(tight.dropped_ticks(), 28, "30 Hz for 1 s = 30 ticks, 2 kept");
    }

    #[test]
    fn run_callback_indices_and_reset() {
        let mut s = FixedStep::from_hz(50); // 0.02 s step
        let mut seen = Vec::new();
        let n = s.run(0.05, |dt, idx| seen.push((dt, idx)));
        assert_eq!(n, 2);
        assert_eq!(seen.len(), 2);
        assert!((seen[0].0 - 0.02).abs() < 1e-6);
        assert_eq!(seen[0].1, 0);
        assert_eq!(seen[1].1, 1);
        let mut again = Vec::new();
        s.run(0.03, |_, idx| again.push(idx));
        assert_eq!(again, vec![2, 3], "indices continue from previous ticks (0.03 + 0.01 left = 2 ticks)");
        assert_eq!(s.tick_count(), 4);
        // reset keeps counters, drops accumulated time.
        s.advance(0.015);
        assert!(s.alpha() > 0.0);
        s.reset();
        assert_eq!(s.alpha(), 0.0);
        assert_eq!(s.accumulator(), 0.0);
        assert_eq!(s.last_steps(), 0);
        assert_eq!(s.tick_count(), 4, "reset keeps the tick counter");
        s.reset_all();
        assert_eq!(s.tick_count(), 0);
        assert_eq!(s.dropped_ticks(), 0);
        // Sanitising constructors.
        let a = FixedStep::from_hz(0);
        assert!(a.step_seconds() > 0.0 && a.step_seconds().is_finite());
        let b = FixedStep::from_step(f32::NAN);
        assert!((b.step_seconds() - 1.0 / 60.0).abs() < 1e-7);
        let c = FixedStep::from_hz(60).with_limits(f32::NAN, 0);
        assert_eq!(c.max_frame(), FixedStep::DEFAULT_MAX_FRAME);
        assert_eq!(c.max_steps(), FixedStep::DEFAULT_MAX_STEPS);
    }
}
