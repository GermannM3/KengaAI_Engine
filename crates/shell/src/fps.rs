//! Frame pacing statistics: FPS averaged over a window, worst frame time, frame count.

/// Sliding-window FPS counter. Feed it the wall-clock delta of every frame.
#[derive(Clone, Debug)]
pub struct FpsCounter {
    period: f32,
    frames_window: u32,
    time_window: f32,
    fps: f32,
    worst_dt: f32,
    last_report: Option<FpsReport>,
    total_frames: u64,
    total_time: f32,
}

/// Snapshot produced once per accumulated window.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FpsReport {
    /// Frames per second in the finished window.
    pub fps: f32,
    /// Worst frame delta in the finished window (seconds).
    pub worst_dt: f32,
    /// Frames rendered in the finished window.
    pub frames: u32,
    /// Total frames since the counter was created.
    pub total_frames: u64,
}

impl FpsCounter {
    /// `period` is the averaging window in seconds (e.g. 1.0).
    pub fn new(period: f32) -> Self {
        FpsCounter {
            period: period.max(0.05),
            frames_window: 0,
            time_window: 0.0,
            fps: 0.0,
            worst_dt: 0.0,
            last_report: None,
            total_frames: 0,
            total_time: 0.0,
        }
    }

    /// Register one frame of duration `dt` seconds. Returns a report when the
    /// averaging window has been filled.
    pub fn tick(&mut self, dt: f32) -> Option<FpsReport> {
        let dt = dt.clamp(0.0, 10.0);
        self.frames_window += 1;
        self.time_window += dt;
        self.worst_dt = self.worst_dt.max(dt);
        self.total_frames += 1;
        self.total_time += dt;
        // Small epsilon: 60 frames of 1/60 s must fill a 1.0 s window despite f32 rounding.
        if self.time_window + 1e-4 >= self.period {
            let fps = self.frames_window as f32 / self.time_window.max(1e-6);
            self.fps = fps;
            let rep = FpsReport {
                fps,
                worst_dt: self.worst_dt,
                frames: self.frames_window,
                total_frames: self.total_frames,
            };
            self.frames_window = 0;
            self.time_window = 0.0;
            self.worst_dt = 0.0;
            self.last_report = Some(rep);
            Some(rep)
        } else {
            None
        }
    }

    /// Last reported FPS (0 before the first full window).
    pub fn fps(&self) -> f32 {
        self.fps
    }

    pub fn total_frames(&self) -> u64 {
        self.total_frames
    }

    pub fn total_time(&self) -> f32 {
        self.total_time
    }

    pub fn last_report(&self) -> Option<FpsReport> {
        self.last_report
    }

    /// Average FPS over the whole lifetime.
    pub fn average_fps(&self) -> f32 {
        if self.total_time > 0.0 {
            self.total_frames as f32 / self.total_time
        } else {
            0.0
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reports_once_per_window_with_average() {
        let mut c = FpsCounter::new(1.0);
        // 60 frames at 1/60 s -> report at frame 60.
        let mut rep = None;
        for i in 0..60 {
            let r = c.tick(1.0 / 60.0);
            if i < 59 {
                assert!(r.is_none(), "no report before window is full");
            } else {
                rep = r;
            }
        }
        let rep = rep.expect("report at 60 frames");
        assert!((rep.fps - 60.0).abs() < 0.01, "fps {}", rep.fps);
        assert_eq!(rep.frames, 60);
        assert_eq!(rep.total_frames, 60);
        assert!((rep.worst_dt - 1.0 / 60.0).abs() < 1e-6);
        assert!((c.average_fps() - 60.0).abs() < 0.01);
        // Next frame belongs to the next window.
        assert!(c.tick(1.0 / 60.0).is_none());
    }

    #[test]
    fn tracks_worst_frame_and_30fps() {
        let mut c = FpsCounter::new(1.0);
        let mut rep = None;
        for i in 0..30 {
            // one long frame in the middle
            // 29 normal frames + one 0.1 s hitch = 1.0 s total, 30 frames -> 30 FPS
            let dt = if i == 10 { 0.1 } else { 0.9 / 29.0 };
            rep = c.tick(dt).or(rep);
        }
        let rep = rep.expect("report");
        assert!((rep.fps - 30.0).abs() < 0.2, "fps {}", rep.fps);
        assert!((rep.worst_dt - 0.1).abs() < 1e-6);
        assert!((c.fps() - rep.fps).abs() < 1e-6);
    }

    #[test]
    fn clamps_absurd_deltas_and_handles_zero() {
        let mut c = FpsCounter::new(0.5);
        // One huge dt is clamped to 10 s and immediately fills the window.
        let r = c.tick(999.0).expect("window filled");
        assert_eq!(r.frames, 1);
        assert!(r.fps > 0.09 && r.fps < 0.11, "fps {}", r.fps);
        let mut z = FpsCounter::new(1.0);
        for _ in 0..1000 {
            assert!(z.tick(0.0).is_none());
        }
        assert_eq!(z.fps(), 0.0);
    }
}
