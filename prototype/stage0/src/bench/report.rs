//! The JSON written by one bench launch. Pure code, no UI types.
//!
//! Every result file has the same envelope, so `--bench-summarize` and later
//! stations (the language-server measurements) can read all of them the same
//! way:
//!
//! ```json
//! { "schema": 1, "scenario": "typing", "label": "typing-big",
//!   "ok": true, "error": null, "env": { ... }, "result": { ... } }
//! ```
//!
//! All times are milliseconds unless the key says otherwise.

use serde_json::{Value, json};

use super::stats::Summary;

/// Bumped when the layout of the result files changes incompatibly.
pub const SCHEMA: u32 = 1;

/// Wraps the outcome of a scenario into the common envelope.
pub fn envelope(scenario: &str, label: &str, env: Value, outcome: Result<Value, String>) -> Value {
    let (ok, error, result) = match outcome {
        Ok(result) => (true, Value::Null, result),
        Err(error) => (false, Value::String(error), Value::Null),
    };
    json!({
        "schema": SCHEMA,
        "scenario": scenario,
        "label": label,
        "ok": ok,
        "error": error,
        "env": env,
        "result": result,
    })
}

/// A summary of samples as JSON; `null` when there were no samples.
pub fn summary_json(summary: Option<Summary>) -> Value {
    match summary {
        Some(summary) => json!({
            "count": summary.count,
            "min": round3(summary.min),
            "median": round3(summary.median),
            "p90": round3(summary.p90),
            "p95": round3(summary.p95),
            "p99": round3(summary.p99),
            "max": round3(summary.max),
            "mean": round3(summary.mean),
        }),
        None => Value::Null,
    }
}

/// Percentiles read from one of GPUI's own histograms. The values are in the
/// unit the histogram records: nanoseconds for durations, plain counts for
/// events per frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HistogramStats {
    pub count: u64,
    pub min: u64,
    pub p50: u64,
    pub p90: u64,
    pub p95: u64,
    pub p99: u64,
    pub max: u64,
    pub mean: f64,
}

/// Reads [`HistogramStats`] from an `hdrhistogram::Histogram<u64>`. A macro,
/// because the type comes from a dependency of GPUI that this crate does not
/// name: only its methods are called.
macro_rules! histogram_stats {
    ($histogram:expr) => {{
        let histogram = &$histogram;
        $crate::bench::report::HistogramStats {
            count: histogram.len(),
            min: histogram.min(),
            p50: histogram.value_at_quantile(0.50),
            p90: histogram.value_at_quantile(0.90),
            p95: histogram.value_at_quantile(0.95),
            p99: histogram.value_at_quantile(0.99),
            max: histogram.max(),
            mean: histogram.mean(),
        }
    }};
}
pub(crate) use histogram_stats;

impl HistogramStats {
    /// For histograms of nanoseconds: the same percentiles in milliseconds.
    /// `null` when the histogram is empty.
    pub fn millis_json(&self) -> Value {
        if self.count == 0 {
            return Value::Null;
        }
        let ms = |nanos: u64| round3(nanos as f64 / 1_000_000.0);
        json!({
            "count": self.count,
            "min": ms(self.min),
            "p50": ms(self.p50),
            "p90": ms(self.p90),
            "p95": ms(self.p95),
            "p99": ms(self.p99),
            "max": ms(self.max),
            "mean": round3(self.mean / 1_000_000.0),
        })
    }

    /// For histograms of plain counts. `null` when the histogram is empty.
    pub fn count_json(&self) -> Value {
        if self.count == 0 {
            return Value::Null;
        }
        json!({
            "count": self.count,
            "min": self.min,
            "p50": self.p50,
            "p99": self.p99,
            "max": self.max,
            "mean": round3(self.mean),
        })
    }
}

pub fn round3(value: f64) -> f64 {
    (value * 1_000.0).round() / 1_000.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn qa_1_bench_json_envelope_of_a_successful_scenario() {
        let document = envelope(
            "typing",
            "typing-big",
            json!({ "power_mode": "Balanced" }),
            Ok(json!({ "keystrokes_sent": 2000 })),
        );

        assert_eq!(
            document,
            json!({
                "schema": 1,
                "scenario": "typing",
                "label": "typing-big",
                "ok": true,
                "error": null,
                "env": { "power_mode": "Balanced" },
                "result": { "keystrokes_sent": 2000 },
            })
        );
        // The file must be readable back as it was written.
        let text = serde_json::to_string_pretty(&document).unwrap();
        assert_eq!(serde_json::from_str::<Value>(&text).unwrap(), document);
    }

    #[test]
    fn qa_1_bench_json_envelope_of_a_failed_scenario_carries_the_reason() {
        let document = envelope(
            "open",
            "open",
            Value::Null,
            Err("no frame within 60s".into()),
        );
        assert_eq!(document["ok"], json!(false));
        assert_eq!(document["error"], json!("no frame within 60s"));
        assert_eq!(document["result"], Value::Null);
    }

    #[test]
    fn qa_1_bench_json_summary_has_every_percentile_and_null_for_no_samples() {
        let summary = Summary {
            count: 20,
            min: 100.0,
            median: 120.4567,
            p90: 150.0,
            p95: 160.0,
            p99: 170.0,
            max: 180.0,
            mean: 125.0,
        };
        assert_eq!(
            summary_json(Some(summary)),
            json!({
                "count": 20, "min": 100.0, "median": 120.457, "p90": 150.0,
                "p95": 160.0, "p99": 170.0, "max": 180.0, "mean": 125.0,
            })
        );
        assert_eq!(summary_json(None), Value::Null);
    }

    #[test]
    fn qa_1_bench_json_histogram_converts_nanoseconds_to_milliseconds() {
        let stats = HistogramStats {
            count: 2000,
            min: 1_500_000,
            p50: 4_000_000,
            p90: 8_000_000,
            p95: 9_000_000,
            p99: 15_999_999,
            max: 33_400_000,
            mean: 4_500_000.0,
        };
        assert_eq!(
            stats.millis_json(),
            json!({
                "count": 2000, "min": 1.5, "p50": 4.0, "p90": 8.0, "p95": 9.0,
                "p99": 16.0, "max": 33.4, "mean": 4.5,
            })
        );
        assert_eq!(
            stats.count_json(),
            json!({
                "count": 2000, "min": 1_500_000, "p50": 4_000_000,
                "p99": 15_999_999, "max": 33_400_000, "mean": 4_500_000.0,
            })
        );

        let empty = HistogramStats { count: 0, ..stats };
        assert_eq!(empty.millis_json(), Value::Null);
        assert_eq!(empty.count_json(), Value::Null);
    }
}
