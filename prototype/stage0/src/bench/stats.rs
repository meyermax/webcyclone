//! Percentiles and summaries of measured samples, and the pseudo-random
//! jitter of the synthetic typing. Pure code, no UI types.

use std::time::Duration;

/// The `q` quantile (0.0..=1.0) of `sorted`, which must be in ascending
/// order. Uses linear interpolation between the two closest ranks, so the
/// median of an even number of samples is the mean of the middle two.
pub fn percentile(sorted: &[f64], q: f64) -> Option<f64> {
    let last = sorted.len().checked_sub(1)?;
    let position = q.clamp(0.0, 1.0) * last as f64;
    let below = position.floor() as usize;
    let above = position.ceil() as usize;
    let fraction = position - below as f64;
    Some(sorted[below] + (sorted[above] - sorted[below]) * fraction)
}

/// Summary of one series of samples. The unit is the unit of the samples.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Summary {
    pub count: usize,
    pub min: f64,
    pub median: f64,
    pub p90: f64,
    pub p95: f64,
    pub p99: f64,
    pub max: f64,
    pub mean: f64,
}

/// Summarizes `samples` in any order. `None` when there are no samples.
pub fn summarize(samples: &[f64]) -> Option<Summary> {
    let mut sorted = samples.to_vec();
    sorted.sort_by(f64::total_cmp);
    Some(Summary {
        count: sorted.len(),
        min: *sorted.first()?,
        median: percentile(&sorted, 0.50)?,
        p90: percentile(&sorted, 0.90)?,
        p95: percentile(&sorted, 0.95)?,
        p99: percentile(&sorted, 0.99)?,
        max: *sorted.last()?,
        mean: sorted.iter().sum::<f64>() / sorted.len() as f64,
    })
}

/// Milliseconds with microsecond resolution, for JSON output.
pub fn millis(duration: Duration) -> f64 {
    (duration.as_secs_f64() * 1_000_000.0).round() / 1_000.0
}

/// Deterministic xorshift64* generator: the pauses between synthetic
/// keystrokes must not lock onto the display refresh, and a fixed seed keeps
/// two runs comparable.
#[derive(Debug, Clone)]
pub struct Jitter(u64);

impl Jitter {
    pub fn new(seed: u64) -> Self {
        // The generator must not start at zero: zero is its fixed point.
        Self(seed.max(1))
    }

    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    /// A duration picked uniformly from `min..=max`, in whole microseconds.
    pub fn between(&mut self, min: Duration, max: Duration) -> Duration {
        let min_micros = min.as_micros() as u64;
        let span = (max.as_micros() as u64).saturating_sub(min_micros) + 1;
        Duration::from_micros(min_micros + self.next() % span)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn qa_1_bench_percentile_interpolates_between_ranks() {
        let samples = [1.0, 2.0, 3.0, 4.0];
        assert_eq!(percentile(&samples, 0.0), Some(1.0));
        assert_eq!(percentile(&samples, 0.5), Some(2.5));
        assert_eq!(percentile(&samples, 1.0), Some(4.0));

        let one_to_ten: Vec<f64> = (1..=10).map(f64::from).collect();
        let p90 = percentile(&one_to_ten, 0.90).unwrap();
        assert!((p90 - 9.1).abs() < 1e-9, "p90 = {p90}");
    }

    #[test]
    fn qa_1_bench_percentile_handles_empty_single_and_out_of_range_input() {
        assert_eq!(percentile(&[], 0.5), None);
        assert_eq!(percentile(&[7.0], 0.99), Some(7.0));
        assert_eq!(percentile(&[1.0, 9.0], 2.0), Some(9.0));
        assert_eq!(percentile(&[1.0, 9.0], -1.0), Some(1.0));
    }

    #[test]
    fn qa_1_bench_p99_of_two_thousand_samples_ignores_the_slowest_one_percent() {
        // 1980 fast keystrokes and 20 slow ones: p99 sits at the boundary,
        // the maximum shows the outlier.
        let mut samples = vec![5.0; 1980];
        samples.extend(std::iter::repeat_n(40.0, 20));
        let summary = summarize(&samples).unwrap();
        assert_eq!(summary.count, 2000);
        assert_eq!(summary.median, 5.0);
        assert_eq!(summary.p95, 5.0);
        assert!(summary.p99 < 40.0, "p99 = {}", summary.p99);
        assert_eq!(summary.max, 40.0);
    }

    #[test]
    fn qa_1_bench_summary_sorts_its_input_and_reports_the_mean() {
        let summary = summarize(&[30.0, 10.0, 20.0]).unwrap();
        assert_eq!(
            summary,
            Summary {
                count: 3,
                min: 10.0,
                median: 20.0,
                p90: 28.0,
                p95: 29.0,
                p99: 29.8,
                max: 30.0,
                mean: 20.0,
            }
        );
        assert_eq!(summarize(&[]), None);
    }

    #[test]
    fn qa_1_bench_millis_keeps_microsecond_resolution() {
        assert_eq!(millis(Duration::from_nanos(1_234_567)), 1.235);
        assert_eq!(millis(Duration::from_millis(16)), 16.0);
    }

    #[test]
    fn qa_1_bench_jitter_stays_in_range_and_is_reproducible() {
        let min = Duration::from_millis(30);
        let max = Duration::from_millis(50);
        let mut first = Jitter::new(42);
        let mut second = Jitter::new(42);
        let mut distinct = std::collections::HashSet::new();
        for _ in 0..2000 {
            let pause = first.between(min, max);
            assert_eq!(pause, second.between(min, max));
            assert!((min..=max).contains(&pause), "{pause:?}");
            distinct.insert(pause);
        }
        assert!(distinct.len() > 1000, "pauses must be spread out");
        assert_eq!(Jitter::new(0).between(min, min), min);
    }
}
