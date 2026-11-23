//! Frames as the GPUI profiler reported them, and the maths that ties an
//! event (a keystroke, an opened file) to the frame that showed it.
//! Pure code, no UI types.

use std::time::{Duration, Instant};

/// One drawn and presented frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Frame {
    /// When the window first became dirty for this frame.
    pub dirty_at: Option<Instant>,
    /// When the platform frame signal (the display link callback) fired.
    pub signal_at: Option<Instant>,
    pub draw_start: Instant,
    pub draw_end: Instant,
    pub present_start: Instant,
    pub present_end: Instant,
    /// Refresh interval of the display at draw time.
    pub refresh_interval: Option<Duration>,
}

impl Frame {
    pub fn draw_duration(&self) -> Duration {
        self.draw_end.saturating_duration_since(self.draw_start)
    }

    pub fn present_duration(&self) -> Duration {
        self.present_end
            .saturating_duration_since(self.present_start)
    }
}

/// The draw half of a frame, waiting for its present event.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Draw {
    pub dirty_at: Option<Instant>,
    pub signal_at: Option<Instant>,
    pub draw_start: Instant,
    pub draw_end: Instant,
    pub refresh_interval: Option<Duration>,
}

/// Pairs the profiler's draw events with the present events that follow them.
#[derive(Debug, Default)]
pub struct FrameLog {
    pending: Option<Draw>,
    frames: Vec<Frame>,
}

impl FrameLog {
    pub fn push_draw(&mut self, draw: Draw) {
        // A draw that was never presented is replaced by the next one.
        self.pending = Some(draw);
    }

    pub fn push_present(&mut self, present_start: Instant, present_end: Instant) {
        if let Some(draw) = self.pending.take() {
            self.frames.push(Frame {
                dirty_at: draw.dirty_at,
                signal_at: draw.signal_at,
                draw_start: draw.draw_start,
                draw_end: draw.draw_end,
                present_start,
                present_end,
                refresh_interval: draw.refresh_interval,
            });
        }
    }

    pub fn frames(&self) -> &[Frame] {
        &self.frames
    }
}

/// The first frame whose draw started at or after `at`: the earliest frame
/// that can show a change made at `at`. `frames` must be in time order.
pub fn first_frame_drawn_after(frames: &[Frame], at: Instant) -> Option<&Frame> {
    let index = frames.partition_point(|frame| frame.draw_start < at);
    frames.get(index)
}

/// How one keystroke travelled to the screen.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct KeySample {
    /// Keystroke dispatch to the end of the present call.
    pub latency: Duration,
    /// Keystroke dispatch to the start of the draw: handling the key plus
    /// waiting for the frame signal.
    pub wait_for_draw: Duration,
    /// Keystroke dispatch to the frame signal that started the draw.
    /// `None` when the signal fired before the keystroke or was not reported.
    pub wait_for_signal: Option<Duration>,
    pub draw: Duration,
    pub present: Duration,
}

/// Ties every keystroke to the frame that showed it. Keystrokes without a
/// later frame (the tail of a run) give `None`.
pub fn key_samples(keys: &[Instant], frames: &[Frame]) -> Vec<Option<KeySample>> {
    keys.iter()
        .map(|&key| {
            let frame = first_frame_drawn_after(frames, key)?;
            Some(KeySample {
                latency: frame.present_end.saturating_duration_since(key),
                wait_for_draw: frame.draw_start.saturating_duration_since(key),
                wait_for_signal: frame
                    .signal_at
                    .and_then(|signal| signal.checked_duration_since(key)),
                draw: frame.draw_duration(),
                present: frame.present_duration(),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(base: Instant, millis: u64) -> Instant {
        base + Duration::from_millis(millis)
    }

    fn frame(base: Instant, signal: u64, draw: u64, drawn: u64, presented: u64) -> Frame {
        Frame {
            dirty_at: None,
            signal_at: Some(at(base, signal)),
            draw_start: at(base, draw),
            draw_end: at(base, drawn),
            present_start: at(base, drawn),
            present_end: at(base, presented),
            refresh_interval: Some(Duration::from_micros(8_333)),
        }
    }

    #[test]
    fn qa_1_bench_frame_log_pairs_draws_with_presents_and_drops_unpresented_draws() {
        let base = Instant::now();
        let draw = |start, end| Draw {
            dirty_at: None,
            signal_at: None,
            draw_start: at(base, start),
            draw_end: at(base, end),
            refresh_interval: None,
        };
        let mut log = FrameLog::default();

        // A present without a draw is a repeat of the old frame: not a frame.
        log.push_present(at(base, 1), at(base, 2));
        log.push_draw(draw(10, 12));
        log.push_draw(draw(20, 23));
        log.push_present(at(base, 23), at(base, 24));
        log.push_present(at(base, 30), at(base, 31));

        assert_eq!(log.frames().len(), 1);
        assert_eq!(log.frames()[0].draw_start, at(base, 20));
        assert_eq!(log.frames()[0].present_end, at(base, 24));
        assert_eq!(log.frames()[0].draw_duration(), Duration::from_millis(3));
    }

    #[test]
    fn qa_1_bench_an_event_is_shown_by_the_first_frame_drawn_after_it() {
        let base = Instant::now();
        let frames = [
            frame(base, 0, 1, 3, 4),
            frame(base, 8, 9, 11, 12),
            frame(base, 16, 17, 19, 20),
        ];

        // A frame already being drawn when the event happens cannot show it.
        let shown = first_frame_drawn_after(&frames, at(base, 2)).unwrap();
        assert_eq!(shown.present_end, at(base, 12));
        // A frame whose draw starts exactly at the event does show it.
        let shown = first_frame_drawn_after(&frames, at(base, 17)).unwrap();
        assert_eq!(shown.present_end, at(base, 20));
        assert_eq!(first_frame_drawn_after(&frames, at(base, 18)), None);
        assert_eq!(first_frame_drawn_after(&[], base), None);
    }

    #[test]
    fn qa_1_bench_key_latency_splits_into_waiting_drawing_and_presenting() {
        let base = Instant::now();
        let frames = [frame(base, 8, 9, 11, 12), frame(base, 16, 17, 20, 22)];
        let keys = [at(base, 5), at(base, 10), at(base, 30)];

        let samples = key_samples(&keys, &frames);

        assert_eq!(
            samples[0],
            Some(KeySample {
                latency: Duration::from_millis(7),
                wait_for_draw: Duration::from_millis(4),
                wait_for_signal: Some(Duration::from_millis(3)),
                draw: Duration::from_millis(2),
                present: Duration::from_millis(1),
            })
        );
        // The second key arrived while the first frame was being drawn, so it
        // waits for the next frame signal.
        let second = samples[1].unwrap();
        assert_eq!(second.latency, Duration::from_millis(12));
        assert_eq!(second.wait_for_signal, Some(Duration::from_millis(6)));
        assert_eq!(second.draw, Duration::from_millis(3));
        // No frame after the last key: no sample rather than a made-up one.
        assert_eq!(samples[2], None);
    }

    #[test]
    fn qa_1_bench_a_signal_that_fired_before_the_key_gives_no_signal_wait() {
        let base = Instant::now();
        let frames = [frame(base, 2, 9, 11, 12)];
        let sample = key_samples(&[at(base, 5)], &frames)[0].unwrap();
        assert_eq!(sample.wait_for_signal, None);
        assert_eq!(sample.wait_for_draw, Duration::from_millis(4));
    }
}
