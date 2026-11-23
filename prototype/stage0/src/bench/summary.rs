//! Merges the result files of one bench run into `summary.json` and
//! `summary.md` (`--bench-summarize DIR`). No UI types.
//!
//! The directory is filled by `scripts/bench.sh`:
//!
//! - `*.json` with the envelope of [`super::report`]: one file per launch;
//! - `env.json`: facts about the machine and the build, written by the script;
//! - `vmmap-<label>.txt`, `footprint-<label>.txt`: output of the macOS tools
//!   for the last launch of a memory scenario; `footprint-<label>-server.txt`:
//!   the same for the language server of that launch.
//!
//! Launches whose window was hidden or inactive are counted but kept out of
//! the numbers.

use std::{collections::BTreeMap, fs, path::Path};

use serde_json::{Map, Value, json};

use super::{
    report::{round3, summary_json},
    stats::summarize,
};

/// The targets of the specification, section "Нефункциональные требования".
const TARGET_STARTUP_MS: f64 = 500.0;
const TARGET_MEMORY_MB: f64 = 300.0;
const TARGET_TYPING_P99_MS: f64 = 16.0;
const TARGET_OPEN_MS: f64 = 300.0;

const MB: f64 = 1024.0 * 1024.0;

/// Reads every result file in `dir` and writes `summary.json` and
/// `summary.md` next to them.
pub fn summarize_dir(dir: &Path) -> Result<(), String> {
    let mut names: Vec<String> = fs::read_dir(dir)
        .map_err(|error| format!("cannot read {}: {error}", dir.display()))?
        .filter_map(|entry| Some(entry.ok()?.file_name().to_string_lossy().into_owned()))
        .collect();
    names.sort();

    let read = |name: &str| fs::read_to_string(dir.join(name)).ok();
    let mut results = Vec::new();
    let mut env = Value::Null;
    for name in names.iter().filter(|name| name.ends_with(".json")) {
        if name == "summary.json" {
            continue;
        }
        let text = read(name).ok_or_else(|| format!("cannot read {name}"))?;
        let value: Value =
            serde_json::from_str(&text).map_err(|error| format!("{name} is not JSON: {error}"))?;
        if name == "env.json" {
            env = value;
        } else if value.get("scenario").is_some() {
            results.push(value);
        }
    }
    if results.is_empty() {
        return Err(format!("no bench results in {}", dir.display()));
    }

    let mut tool_output = BTreeMap::new();
    for name in names.iter().filter(|name| name.ends_with(".txt")) {
        if let Some(text) = read(name) {
            tool_output.insert(name.clone(), text);
        }
    }

    let summary = build_summary(&results, env, &tool_output);
    let markdown = render_markdown(&summary);
    let json = serde_json::to_string_pretty(&summary).map_err(|error| error.to_string())?;
    fs::write(dir.join("summary.json"), json + "\n")
        .and_then(|()| fs::write(dir.join("summary.md"), &markdown))
        .map_err(|error| format!("cannot write the summary: {error}"))?;
    print!("{markdown}");
    Ok(())
}

// ---- reading results ------------------------------------------------------

fn at<'a>(value: &'a Value, path: &[&str]) -> &'a Value {
    path.iter().fold(value, |value, key| &value[*key])
}

fn number(value: &Value, path: &[&str]) -> Option<f64> {
    at(value, path).as_f64()
}

/// A launch counts when it finished and its window stayed visible and active.
fn usable(result: &Value) -> bool {
    result["ok"] == json!(true)
        && at(result, &["env", "window_checks", "disturbed"]) != &json!(true)
}

/// Summarizes one number over the launches of a group.
fn series(group: &[&Value], path: &[&str]) -> Value {
    let values: Vec<f64> = group
        .iter()
        .filter_map(|result| number(result, path))
        .collect();
    summary_json(summarize(&values))
}

fn build_summary(results: &[Value], env: Value, tool_output: &BTreeMap<String, String>) -> Value {
    // scenario -> label -> launches, in file-name order.
    let mut groups: BTreeMap<&str, BTreeMap<&str, Vec<&Value>>> = BTreeMap::new();
    for result in results {
        let scenario = result["scenario"].as_str().unwrap_or("unknown");
        let label = result["label"].as_str().unwrap_or(scenario);
        groups
            .entry(scenario)
            .or_default()
            .entry(label)
            .or_default()
            .push(result);
    }

    let mut summary = Map::new();
    summary.insert("schema".into(), json!(super::report::SCHEMA));
    summary.insert("env".into(), env);
    summary.insert(
        "targets".into(),
        json!({
            "startup_ms": TARGET_STARTUP_MS,
            "memory_mb": TARGET_MEMORY_MB,
            "typing_p99_ms": TARGET_TYPING_P99_MS,
            "open_ms": TARGET_OPEN_MS,
        }),
    );

    for (scenario, labels) in &groups {
        let mut section = Map::new();
        for (label, launches) in labels {
            let good: Vec<&Value> = launches.iter().copied().filter(|r| usable(r)).collect();
            let mut entry = Map::new();
            entry.insert("launches".into(), json!(launches.len()));
            entry.insert("launches_used".into(), json!(good.len()));
            entry.insert(
                "launches_failed".into(),
                json!(launches.iter().filter(|r| r["ok"] != json!(true)).count()),
            );
            if let Some(first) = good.first().or(launches.first()) {
                entry.insert("power".into(), at(first, &["env", "power"]).clone());
                entry.insert("window".into(), at(first, &["env", "window"]).clone());
            }
            match *scenario {
                "startup" => summarize_startup(&good, &mut entry),
                "memory" => summarize_memory(&good, label, tool_output, &mut entry),
                // One launch holds the whole measurement: take the last good one.
                "typing" | "open" => {
                    if let Some(last) = good.last() {
                        entry.insert("result".into(), last["result"].clone());
                    }
                }
                _ => {}
            }
            section.insert((*label).into(), Value::Object(entry));
        }
        summary.insert((*scenario).into(), Value::Object(section));
    }
    if let Some(ar_4) = summary.get("typing").and_then(summarize_ar_4) {
        summary.insert("ar_4".into(), ar_4);
    }
    Value::Object(summary)
}

/// Rule AR-4 in numbers: typing next to a language server stopped with
/// `kill -STOP` against typing in the same file without a server (the
/// control launches of the same run). The spread of the control launches is
/// the noise of the measurement; `None` when the run has no stopped launch.
fn summarize_ar_4(typing: &Value) -> Option<Value> {
    let mode = |entry: &Value| entry["result"]["lsp"]["mode"].as_str().map(str::to_string);
    let p99 = |entry: &Value| number(entry, &["result", "trace", "latency_ms", "p99"]);
    let place = |entry: &Value| {
        (
            entry["result"]["file_before"].clone(),
            entry["result"]["cursor_line"].clone(),
        )
    };

    let (stopped_label, stopped) =
        objects(typing).find(|(_, entry)| mode(entry).as_deref() == Some("stopped"))?;
    let stopped_p99 = p99(stopped)?;
    let controls: Vec<(&String, f64)> = objects(typing)
        .filter(|(_, entry)| mode(entry).is_none() && place(entry) == place(stopped))
        .filter_map(|(label, entry)| Some((label, p99(entry)?)))
        .collect();

    let worst = controls.iter().map(|(_, p99)| *p99).reduce(f64::max);
    let best = controls.iter().map(|(_, p99)| *p99).reduce(f64::min);
    let spread = worst.zip(best).map(|(worst, best)| worst - best);
    let excess = worst.map(|worst| stopped_p99 - worst);
    let verdict = match (excess, spread, controls.len()) {
        (None, _, _) => "not measured: no control launch without a server",
        (Some(excess), _, _) if excess <= 0.0 => "pass",
        (Some(_), _, 1) => "undecided: one control launch gives no noise estimate",
        (Some(excess), Some(spread), _) if excess <= spread => "pass",
        _ => "FAIL",
    };
    Some(json!({
        "stopped_label": stopped_label,
        "stopped_p99_ms": stopped_p99,
        "server_process_at_start": stopped["result"]["lsp"]["server_process_at_start"],
        "server_process_at_end": stopped["result"]["lsp"]["server_process_at_end"],
        "controls": controls
            .iter()
            .map(|(label, p99)| json!({ "label": label, "p99_ms": p99 }))
            .collect::<Vec<_>>(),
        "control_p99_max_ms": worst.map(round3),
        "control_p99_spread_ms": spread.map(round3),
        "excess_over_worst_control_ms": excess.map(round3),
        "verdict": verdict,
    }))
}

fn summarize_startup(good: &[&Value], entry: &mut Map<String, Value>) {
    for key in [
        "first_frame_ms",
        "ready_frame_ms",
        "highlight_frame_ms",
        "project_scanned_ms",
        "file_opened_ms",
    ] {
        entry.insert(key.into(), series(good, &["result", key]));
    }
    entry.insert(
        "first_frame_draw_ms".into(),
        series(good, &["result", "first_frame", "draw_ms"]),
    );
    let mut marks = Map::new();
    for mark in ["main", "app_run", "kit_init", "window_opened"] {
        marks.insert(mark.into(), series(good, &["result", "marks_ms", mark]));
    }
    entry.insert("marks_ms".into(), Value::Object(marks));
    if let Some(first) = good.first() {
        entry.insert("origin".into(), at(first, &["result", "origin"]).clone());
    }
}

fn summarize_memory(
    good: &[&Value],
    label: &str,
    tool_output: &BTreeMap<String, String>,
    entry: &mut Map<String, Value>,
) {
    entry.insert(
        "footprint_mb".into(),
        series(good, &["result", "footprint_mb"]),
    );
    entry.insert(
        "lifetime_max_mb".into(),
        series(good, &["result", "lifetime_max_mb"]),
    );
    if let Some(first) = good.first() {
        entry.insert("file".into(), at(first, &["result", "file"]).clone());
    }
    // Launches with `--bench-lsp`: the language server is a second process.
    if good
        .iter()
        .any(|result| result["result"]["lsp"].is_object())
    {
        for key in ["server_footprint_mb", "total_footprint_mb"] {
            entry.insert(key.into(), series(good, &["result", "lsp", key]));
        }
        entry.insert(
            "server_first_completion_ms".into(),
            series(good, &["result", "lsp", "ready", "first_completion_ms"]),
        );
        if let Some(text) = tool_output.get(&format!("footprint-{label}-server.txt")) {
            let categories = parse_footprint_categories(text);
            entry.insert(
                "server_footprint_tool".into(),
                json!(
                    categories
                        .iter()
                        .take(6)
                        .map(|category| json!({
                            "category": category.name,
                            "dirty_mb": megabytes(category.dirty),
                        }))
                        .collect::<Vec<_>>()
                ),
            );
        }
    }

    if let Some(text) = tool_output.get(&format!("vmmap-{label}.txt")) {
        let vmmap = parse_vmmap_summary(text);
        let mut regions = vmmap.regions;
        regions.sort_by_key(|region| std::cmp::Reverse(region.dirty + region.swapped));
        entry.insert(
            "vmmap".into(),
            json!({
                "physical_footprint_mb": vmmap.physical_footprint.map(megabytes),
                "physical_footprint_peak_mb": vmmap.physical_footprint_peak.map(megabytes),
                "regions": regions.iter().take(12).map(|region| json!({
                    "type": region.name,
                    "virtual_mb": megabytes(region.virtual_size),
                    "resident_mb": megabytes(region.resident),
                    "dirty_mb": megabytes(region.dirty),
                    "swapped_mb": megabytes(region.swapped),
                })).collect::<Vec<_>>(),
            }),
        );
    }
    if let Some(text) = tool_output.get(&format!("footprint-{label}.txt")) {
        let categories = parse_footprint_categories(text);
        let total: u64 = categories.iter().map(|category| category.dirty).sum();
        let graphics: u64 = categories
            .iter()
            .filter(|category| is_graphics(&category.name))
            .map(|category| category.dirty)
            .sum();
        entry.insert(
            "footprint_tool".into(),
            json!({
                "total_mb": megabytes(total),
                "graphics_mb": megabytes(graphics),
                "without_graphics_mb": megabytes(total - graphics),
                "categories": categories.iter().take(10).map(|category| json!({
                    "category": category.name,
                    "dirty_mb": megabytes(category.dirty),
                    "graphics": is_graphics(&category.name),
                })).collect::<Vec<_>>(),
            }),
        );
    }
}

fn megabytes(bytes: u64) -> f64 {
    round3(bytes as f64 / MB)
}

// ---- macOS tool output ----------------------------------------------------

/// A size as `vmmap` and `footprint` print it: `128K`, `96.0M`, `2.3G`,
/// `824` (bytes), or with the unit as a separate word: `107 MB`, `0 B`.
fn parse_size(number: &str, unit: &str) -> Option<u64> {
    let scale = match unit {
        "" | "B" => 1.0,
        "K" | "KB" => 1024.0,
        "M" | "MB" => MB,
        "G" | "GB" => 1024.0 * MB,
        _ => return None,
    };
    let value: f64 = number.parse().ok()?;
    (value >= 0.0).then_some((value * scale).round() as u64)
}

/// A size written as one word: `128K`, `96.0M`, `824`.
fn parse_packed_size(word: &str) -> Option<u64> {
    let split = word
        .find(|c: char| !(c.is_ascii_digit() || c == '.'))
        .unwrap_or(word.len());
    if split == 0 {
        return None;
    }
    parse_size(&word[..split], &word[split..])
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Region {
    name: String,
    virtual_size: u64,
    resident: u64,
    dirty: u64,
    swapped: u64,
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
struct VmmapSummary {
    physical_footprint: Option<u64>,
    physical_footprint_peak: Option<u64>,
    regions: Vec<Region>,
}

/// Parses the output of `vmmap --summary <pid>`: the two footprint lines and
/// the region table. Lines it does not understand are skipped.
fn parse_vmmap_summary(text: &str) -> VmmapSummary {
    let mut summary = VmmapSummary::default();
    let mut in_regions = false;
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("Physical footprint (peak):") {
            summary.physical_footprint_peak = parse_packed_size(rest.trim());
        } else if let Some(rest) = line.strip_prefix("Physical footprint:") {
            summary.physical_footprint = parse_packed_size(rest.trim());
        } else if line.starts_with("REGION TYPE") {
            in_regions = true;
        } else if in_regions && line.starts_with("TOTAL") {
            break;
        } else if in_regions && let Some(region) = parse_region(line) {
            summary.regions.push(region);
        }
    }
    summary
}

/// One row of the region table: a name of one or more words, seven sizes, a
/// region count, and sometimes a trailing remark.
fn parse_region(line: &str) -> Option<Region> {
    let words: Vec<&str> = line.split_whitespace().collect();
    let sizes_at = (1..words.len()).find(|&start| {
        words.len() >= start + 8
            && words[start..start + 7]
                .iter()
                .all(|word| parse_packed_size(word).is_some())
            && words[start + 7].parse::<u64>().is_ok()
    })?;
    let size = |index: usize| parse_packed_size(words[sizes_at + index]);
    Some(Region {
        name: words[..sizes_at].join(" "),
        virtual_size: size(0)?,
        resident: size(1)?,
        dirty: size(2)?,
        swapped: size(3)?,
    })
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct FootprintCategory {
    name: String,
    dirty: u64,
}

/// Parses the category table of `footprint -p <pid>`: rows of
/// `<dirty> <clean> <reclaimable> <regions> <category>`, each size being a
/// number and a unit. The table is already sorted by dirty size.
fn parse_footprint_categories(text: &str) -> Vec<FootprintCategory> {
    text.lines()
        .filter_map(|line| {
            let words: Vec<&str> = line.split_whitespace().collect();
            if words.len() < 8 {
                return None;
            }
            let dirty = parse_size(words[0], words[1])?;
            parse_size(words[2], words[3])?;
            parse_size(words[4], words[5])?;
            words[6].parse::<u64>().ok()?;
            let name = words[7..].join(" ");
            // The last row of the table is the sum of the others.
            (name != "TOTAL").then_some(FootprintCategory { name, dirty })
        })
        .collect()
}

/// Whether a `footprint` category is memory of the window surfaces and the
/// GPU rather than of the application's own data.
fn is_graphics(category: &str) -> bool {
    category.contains("(graphics)")
        || ["IOSurface", "IOAccelerator", "CoreAnimation", "CG image"]
            .iter()
            .any(|prefix| category.starts_with(prefix))
}

// ---- Markdown -------------------------------------------------------------

fn verdict(measured: Option<f64>, target: f64) -> &'static str {
    match measured {
        Some(value) if value <= target => "pass",
        Some(_) => "FAIL",
        None => "not measured",
    }
}

fn show(value: Option<f64>) -> String {
    value.map_or_else(|| "n/a".to_string(), |value| format!("{value:.1}"))
}

fn objects(value: &Value) -> impl Iterator<Item = (&String, &Value)> {
    value.as_object().into_iter().flatten()
}

fn render_markdown(summary: &Value) -> String {
    let mut out = String::from("# WebCyclone stage 0: bench summary\n\n");

    if let Some(env) = summary["env"].as_object() {
        out.push_str("## Conditions\n\n");
        for (key, value) in env {
            let text = match value {
                Value::String(text) => text.clone(),
                other => other.to_string(),
            };
            out.push_str(&format!("- {key}: {text}\n"));
        }
        out.push('\n');
    }

    out.push_str("## Against the targets of the specification\n\n");
    out.push_str("| Metric | Target | Measured | Verdict |\n|---|---|---|---|\n");
    let mut row = |metric: String, target: String, measured: String, verdict: &str| {
        out.push_str(&format!(
            "| {metric} | {target} | {measured} | {verdict} |\n"
        ));
    };

    for (label, entry) in objects(&summary["startup"]) {
        for (key, name) in [
            ("first_frame_ms", "first presented frame"),
            ("ready_frame_ms", "ready window (tree and file shown)"),
        ] {
            let median = number(entry, &[key, "median"]);
            row(
                format!("Start, `{label}`: {name}"),
                format!("≤ {TARGET_STARTUP_MS:.0} ms"),
                format!(
                    "median {} ms, p90 {} ms, max {} ms, {} launches",
                    show(median),
                    show(number(entry, &[key, "p90"])),
                    show(number(entry, &[key, "max"])),
                    entry["launches_used"],
                ),
                verdict(median, TARGET_STARTUP_MS),
            );
        }
    }
    for (label, entry) in objects(&summary["memory"]) {
        let median = number(entry, &["footprint_mb", "median"]);
        row(
            format!("Memory, `{label}`: phys_footprint"),
            format!("≤ {TARGET_MEMORY_MB:.0} MB"),
            format!(
                "median {} MB, max {} MB, {} launches",
                show(median),
                show(number(entry, &["footprint_mb", "max"])),
                entry["launches_used"],
            ),
            verdict(median, TARGET_MEMORY_MB),
        );
        let without = number(entry, &["footprint_tool", "without_graphics_mb"]);
        row(
            format!("Memory, `{label}`: without graphics memory"),
            format!("≤ {TARGET_MEMORY_MB:.0} MB"),
            format!(
                "{} MB (graphics {} MB, one launch)",
                show(without),
                show(number(entry, &["footprint_tool", "graphics_mb"])),
            ),
            verdict(without, TARGET_MEMORY_MB),
        );
        // The specification sets no target for the server or for the sum.
        for (key, name) in [
            ("server_footprint_mb", "language server process"),
            ("total_footprint_mb", "application and language server"),
        ] {
            if entry[key].is_object() {
                row(
                    format!("Memory, `{label}`: {name}"),
                    "none".to_string(),
                    format!(
                        "median {} MB, max {} MB, {} launches",
                        show(number(entry, &[key, "median"])),
                        show(number(entry, &[key, "max"])),
                        entry["launches_used"],
                    ),
                    "no target",
                );
            }
        }
    }
    for (label, entry) in objects(&summary["typing"]) {
        let latency = &entry["result"]["trace"]["latency_ms"];
        let p99 = number(latency, &["p99"]);
        row(
            format!("Typing, `{label}`: keystroke to presented frame"),
            format!("p99 ≤ {TARGET_TYPING_P99_MS:.0} ms"),
            format!(
                "p50 {} ms, p95 {} ms, p99 {} ms, max {} ms, {} keys",
                show(number(latency, &["median"])),
                show(number(latency, &["p95"])),
                show(p99),
                show(number(latency, &["max"])),
                latency["count"],
            ),
            verdict(p99, TARGET_TYPING_P99_MS),
        );
    }
    for (label, entry) in objects(&summary["open"]) {
        for (key, name) in [
            ("text_frame_ms", "frame with text"),
            ("highlight_frame_ms", "frame with highlighting"),
        ] {
            let median = number(entry, &["result", key, "median"]);
            row(
                format!("Open, `{label}`: {name}"),
                format!("≤ {TARGET_OPEN_MS:.0} ms"),
                format!(
                    "median {} ms, p90 {} ms, max {} ms, {} runs",
                    show(median),
                    show(number(entry, &["result", key, "p90"])),
                    show(number(entry, &["result", key, "max"])),
                    entry["result"]["runs_count"],
                ),
                verdict(median, TARGET_OPEN_MS),
            );
        }
    }

    out.push_str("\n## Launches\n\n");
    out.push_str("| Scenario | Label | Launches | Used | Failed | Power mode | Refresh, Hz |\n");
    out.push_str("|---|---|---|---|---|---|---|\n");
    for scenario in ["startup", "memory", "typing", "open"] {
        for (label, entry) in objects(&summary[scenario]) {
            out.push_str(&format!(
                "| {scenario} | `{label}` | {} | {} | {} | {} | {} |\n",
                entry["launches"],
                entry["launches_used"],
                entry["launches_failed"],
                entry["power"]["power_mode"].as_str().unwrap_or("n/a"),
                show(number(entry, &["window", "refresh_hz"])),
            ));
        }
    }

    if summary["startup"].is_object() {
        out.push_str("\n## Startup, milliseconds from the start mark (median)\n\n");
        out.push_str(
            "| Label | main | app run | kit init | window opened | first frame draw | \
             first frame | tree scanned | file opened | ready frame | highlighted |\n\
             |---|---|---|---|---|---|---|---|---|---|---|\n",
        );
        for (label, entry) in objects(&summary["startup"]) {
            let median = |path: &[&str]| show(number(entry, &[path, &["median"]].concat()));
            out.push_str(&format!(
                "| `{label}` | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} |\n",
                median(&["marks_ms", "main"]),
                median(&["marks_ms", "app_run"]),
                median(&["marks_ms", "kit_init"]),
                median(&["marks_ms", "window_opened"]),
                median(&["first_frame_draw_ms"]),
                median(&["first_frame_ms"]),
                median(&["project_scanned_ms"]),
                median(&["file_opened_ms"]),
                median(&["ready_frame_ms"]),
                median(&["highlight_frame_ms"]),
            ));
        }
    }

    if summary["typing"].is_object() {
        out.push_str("\n## Typing, milliseconds\n\n");
        out.push_str(
            "| Label | Keys | Latency p50 | p95 | p99 | max | Key handling p50 | p99 | \
             Wait for frame signal p50 | p99 | \
             Draw p50 | p99 | max | GPUI dirty-to-present p99 | GPUI input histogram: samples, p99 |\n\
             |---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|\n",
        );
        for (label, entry) in objects(&summary["typing"]) {
            let result = &entry["result"];
            let pick = |path: &[&str]| show(number(result, path));
            out.push_str(&format!(
                "| `{label}` | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {}, {} |\n",
                result["keystrokes_sent"],
                pick(&["trace", "latency_ms", "median"]),
                pick(&["trace", "latency_ms", "p95"]),
                pick(&["trace", "latency_ms", "p99"]),
                pick(&["trace", "latency_ms", "max"]),
                pick(&["trace", "key_handling_ms", "median"]),
                pick(&["trace", "key_handling_ms", "p99"]),
                pick(&["trace", "wait_for_signal_ms", "median"]),
                pick(&["trace", "wait_for_signal_ms", "p99"]),
                pick(&["gpui", "draw_duration_ms", "p50"]),
                pick(&["gpui", "draw_duration_ms", "p99"]),
                pick(&["gpui", "draw_duration_ms", "max"]),
                pick(&["gpui", "dirty_to_present_ms", "p99"]),
                result["gpui"]["input_latency_ms"]["count"],
                pick(&["gpui", "input_latency_ms", "p99"]),
            ));
        }
    }

    let with_server: Vec<_> = objects(&summary["typing"])
        .filter(|(_, entry)| entry["result"]["lsp"].is_object())
        .collect();
    if !with_server.is_empty() {
        out.push_str("\n## Typing with the language server\n\n");
        out.push_str(
            "| Label | Server | Server process before, after | Restarted | Keys sent | Measured | \
             With the menu open | Key to menu frame p50, ms | p99, ms | \
             First completion, ms | Server memory after, MB |\n\
             |---|---|---|---|---|---|---|---|---|---|---|\n",
        );
        for (label, entry) in with_server {
            let result = &entry["result"];
            let lsp = &result["lsp"];
            out.push_str(&format!(
                "| `{label}` | {} | {}, {} | {} | {} | {} | {} | {} | {} | {} | {} |\n",
                lsp["mode"].as_str().unwrap_or("?"),
                lsp["server_process_at_start"].as_str().unwrap_or("?"),
                lsp["server_process_at_end"].as_str().unwrap_or("?"),
                lsp["server_restarted"],
                result["keystrokes_sent"],
                result["keystrokes_measured"],
                lsp["keystrokes_with_menu_open"],
                show(number(lsp, &["key_to_menu_frame_ms", "median"])),
                show(number(lsp, &["key_to_menu_frame_ms", "p99"])),
                show(number(lsp, &["ready", "first_completion_ms"])),
                show(number(lsp, &["server_footprint_mb"])),
            ));
        }
    }

    if let Some(ar_4) = summary["ar_4"].as_object() {
        out.push_str("\n## AR-4: typing next to a server stopped with kill -STOP\n\n");
        out.push_str("| Launch | Server | Latency p99, ms |\n|---|---|---|\n");
        for control in ar_4["controls"].as_array().into_iter().flatten() {
            out.push_str(&format!(
                "| `{}` | none (control) | {} |\n",
                control["label"].as_str().unwrap_or("?"),
                show(control["p99_ms"].as_f64()),
            ));
        }
        out.push_str(&format!(
            "| `{}` | stopped (process {} before, {} after) | {} |\n\n",
            ar_4["stopped_label"].as_str().unwrap_or("?"),
            ar_4["server_process_at_start"].as_str().unwrap_or("?"),
            ar_4["server_process_at_end"].as_str().unwrap_or("?"),
            show(ar_4["stopped_p99_ms"].as_f64()),
        ));
        out.push_str(&format!(
            "- worst control p99: {} ms; spread of the controls (noise): {} ms\n\
             - stopped minus worst control: {} ms\n\
             - verdict (stopped is not above the worst control by more than the spread): {}\n",
            show(ar_4["control_p99_max_ms"].as_f64()),
            show(ar_4["control_p99_spread_ms"].as_f64()),
            show(ar_4["excess_over_worst_control_ms"].as_f64()),
            ar_4["verdict"].as_str().unwrap_or("?"),
        ));
    }

    for (label, entry) in objects(&summary["memory"]) {
        let Some(categories) = entry["footprint_tool"]["categories"].as_array() else {
            continue;
        };
        out.push_str(&format!(
            "\n## Memory of `{label}` by category (`footprint`), MB\n\n\
             | Category | Dirty | Graphics |\n|---|---|---|\n"
        ));
        for category in categories {
            out.push_str(&format!(
                "| {} | {} | {} |\n",
                category["category"].as_str().unwrap_or("?"),
                show(category["dirty_mb"].as_f64()),
                if category["graphics"] == json!(true) {
                    "yes"
                } else {
                    ""
                },
            ));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const VMMAP: &str = "\
Process:         webcyclone-stage0 [96507]
Physical footprint:         234.8M
Physical footprint (peak):  240.1M
----

                                VIRTUAL RESIDENT    DIRTY  SWAPPED VOLATILE   NONVOL    EMPTY   REGION
REGION TYPE                        SIZE     SIZE     SIZE     SIZE     SIZE     SIZE     SIZE    COUNT (non-coalesced)
===========                     ======= ========    =====  ======= ========   ======    =====  =======
IOAccelerator (graphics)          6608K    6592K    6592K       0K       0K    6592K       0K       29
IOSurface                         60.5M    60.5M    60.5M       0K       0K    60.5M       0K        7
MALLOC_SMALL                      71.9M    37.7M    37.7M       0K       0K       0K     528K       61         see MALLOC ZONE table below
__CTF                               824      824       0K       0K       0K       0K       0K        1
owned unmapped memory             81.4M       0K   112.3M      16K       0K       0K       0K        1
===========                     ======= ========    =====  ======= ========   ======    =====  =======
TOTAL                              2.3G   480.5M   234.8M      16K       0K    67.6M     528K     4261

MALLOC ZONE                                  SIZE       SIZE       SIZE       SIZE      COUNT  ALLOCATED  FRAG SIZE  % FRAG   COUNT
DefaultMallocZone_0x106ac8000               91.2M      42.7M      42.7M         0K      94578      22.6M      20.1M     48%      49
";

    const FOOTPRINT: &str = "\
======================================================================
webcyclone-stage0 [96507]: 64-bit    Footprint: 235 MB (16384 bytes per page)
======================================================================

  Dirty      Clean  Reclaimable    Regions    Category
    ---        ---          ---        ---    ---
 107 MB        0 B          0 B         35    Owned physical footprint (unmapped) (graphics)
  61 MB        0 B          0 B          7    IOSurface
  39 MB        0 B          0 B         23    MALLOC_SMALL
6592 KB        0 B          0 B         29    IOAccelerator (graphics)
5120 KB        0 B          0 B         40    Owned physical footprint (unmapped)
 512 KB        0 B        32 KB         12    stack
    0 B      16 MB          0 B         34    mapped file
    ---        ---          ---        ---    ---
 219 MB      16 MB          0 B        180    TOTAL

Auxiliary data:
    phys_footprint: 235 MB
";

    fn mb(megabytes: f64) -> u64 {
        (megabytes * MB).round() as u64
    }

    fn launch(scenario: &str, label: &str, disturbed: bool, result: Value) -> Value {
        json!({
            "schema": 1, "scenario": scenario, "label": label, "ok": true, "error": null,
            "env": {
                "power": { "power_mode": "Balanced" },
                "window": { "refresh_hz": 120.0 },
                "window_checks": { "disturbed": disturbed },
            },
            "result": result,
        })
    }

    #[test]
    fn qa_1_bench_summary_reads_sizes_as_the_macos_tools_print_them() {
        assert_eq!(parse_packed_size("128K"), Some(128 * 1024));
        assert_eq!(parse_packed_size("96.0M"), Some(96 * 1024 * 1024));
        assert_eq!(parse_packed_size("824"), Some(824));
        assert_eq!(parse_packed_size("0K"), Some(0));
        assert_eq!(parse_packed_size("MALLOC"), None);
        assert_eq!(parse_packed_size("(graphics)"), None);
        assert_eq!(parse_size("107", "MB"), Some(107 * 1024 * 1024));
        assert_eq!(parse_size("0", "B"), Some(0));
        assert_eq!(parse_size("48", "%"), None);
    }

    #[test]
    fn qa_1_bench_summary_parses_the_vmmap_region_table() {
        let vmmap = parse_vmmap_summary(VMMAP);

        assert_eq!(vmmap.physical_footprint, Some(mb(234.8)));
        assert_eq!(vmmap.physical_footprint_peak, Some(mb(240.1)));
        let names: Vec<&str> = vmmap.regions.iter().map(|r| r.name.as_str()).collect();
        assert_eq!(
            names,
            [
                "IOAccelerator (graphics)",
                "IOSurface",
                "MALLOC_SMALL",
                "__CTF",
                "owned unmapped memory"
            ],
            "names keep their spaces; the TOTAL row and the zone table are not regions"
        );
        assert_eq!(vmmap.regions[2].resident, mb(37.7));
        assert_eq!(vmmap.regions[3].virtual_size, 824);
        let unmapped = &vmmap.regions[4];
        assert_eq!(unmapped.dirty, mb(112.3));
        assert_eq!(unmapped.swapped, 16 * 1024);
    }

    #[test]
    fn qa_1_bench_summary_splits_footprint_into_graphics_and_the_rest() {
        let categories = parse_footprint_categories(FOOTPRINT);

        assert_eq!(
            categories.len(),
            7,
            "the header lines and the TOTAL row are not categories"
        );
        assert_eq!(
            categories[0],
            FootprintCategory {
                name: "Owned physical footprint (unmapped) (graphics)".into(),
                dirty: 107 * 1024 * 1024,
            }
        );
        let graphics: Vec<&str> = categories
            .iter()
            .filter(|category| is_graphics(&category.name))
            .map(|category| category.name.as_str())
            .collect();
        assert_eq!(
            graphics,
            [
                "Owned physical footprint (unmapped) (graphics)",
                "IOSurface",
                "IOAccelerator (graphics)"
            ]
        );
        assert!(!is_graphics("Owned physical footprint (unmapped)"));
    }

    #[test]
    fn qa_1_bench_summary_json_aggregates_launches_and_skips_disturbed_ones() {
        let startup = |first: f64, disturbed: bool| {
            launch(
                "startup",
                "startup-warm",
                disturbed,
                json!({
                    "origin": "script", "first_frame_ms": first, "ready_frame_ms": first + 20.0,
                    "marks_ms": { "main": 10.0 }, "first_frame": { "draw_ms": 30.0 },
                }),
            )
        };
        let results = [
            startup(200.0, false),
            startup(220.0, false),
            startup(900.0, true),
            launch("memory", "memory", false, json!({ "footprint_mb": 240.0 })),
            launch("memory", "memory", false, json!({ "footprint_mb": 250.0 })),
            launch(
                "typing",
                "typing-big",
                false,
                json!({ "trace": { "latency_ms": { "p99": 12.5 } } }),
            ),
        ];
        let mut tools = BTreeMap::new();
        tools.insert("vmmap-memory.txt".to_string(), VMMAP.to_string());
        tools.insert("footprint-memory.txt".to_string(), FOOTPRINT.to_string());

        let summary = build_summary(&results, json!({ "machine": "test" }), &tools);

        assert_eq!(summary["schema"], json!(1));
        assert_eq!(summary["env"], json!({ "machine": "test" }));
        assert_eq!(
            summary["targets"],
            json!({ "startup_ms": 500.0, "memory_mb": 300.0, "typing_p99_ms": 16.0, "open_ms": 300.0 })
        );

        let warm = &summary["startup"]["startup-warm"];
        assert_eq!(warm["launches"], json!(3));
        assert_eq!(
            warm["launches_used"],
            json!(2),
            "the disturbed launch is left out"
        );
        assert_eq!(warm["first_frame_ms"]["median"], json!(210.0));
        assert_eq!(warm["first_frame_ms"]["max"], json!(220.0));
        assert_eq!(warm["ready_frame_ms"]["median"], json!(230.0));
        assert_eq!(warm["marks_ms"]["main"]["median"], json!(10.0));
        assert_eq!(
            warm["highlight_frame_ms"],
            Value::Null,
            "nothing measured, nothing claimed"
        );
        assert_eq!(warm["power"]["power_mode"], json!("Balanced"));

        let memory = &summary["memory"]["memory"];
        assert_eq!(memory["footprint_mb"]["median"], json!(245.0));
        assert_eq!(memory["vmmap"]["physical_footprint_mb"], json!(234.8));
        assert_eq!(
            memory["vmmap"]["regions"][0]["type"],
            json!("owned unmapped memory")
        );
        assert_eq!(memory["footprint_tool"]["graphics_mb"], json!(174.438));
        assert_eq!(memory["footprint_tool"]["without_graphics_mb"], json!(44.5));

        assert_eq!(
            summary["typing"]["typing-big"]["result"]["trace"]["latency_ms"]["p99"],
            json!(12.5)
        );
    }

    #[test]
    fn qa_1_bench_summary_markdown_compares_every_metric_with_its_target() {
        let results = [
            launch(
                "startup",
                "startup-warm",
                false,
                json!({ "first_frame_ms": 620.0, "ready_frame_ms": 700.0 }),
            ),
            launch("memory", "memory", false, json!({ "footprint_mb": 240.0 })),
            launch(
                "typing",
                "typing-big",
                false,
                json!({
                    "keystrokes_sent": 2000,
                    "trace": { "latency_ms": {
                        "count": 2000, "median": 6.0, "p95": 9.0, "p99": 12.5, "max": 30.0,
                    } },
                }),
            ),
            launch(
                "open",
                "open-big",
                false,
                json!({
                    "runs_count": 20,
                    "text_frame_ms": { "median": 150.0, "p90": 170.0, "max": 400.0 },
                    "highlight_frame_ms": { "median": 900.0, "p90": 950.0, "max": 990.0 },
                }),
            ),
        ];

        let markdown = render_markdown(&build_summary(&results, Value::Null, &BTreeMap::new()));

        for expected in [
            "| Start, `startup-warm`: first presented frame | ≤ 500 ms | median 620.0 ms, p90 620.0 ms, max 620.0 ms, 1 launches | FAIL |",
            "| Memory, `memory`: phys_footprint | ≤ 300 MB | median 240.0 MB, max 240.0 MB, 1 launches | pass |",
            "| Memory, `memory`: without graphics memory | ≤ 300 MB | n/a MB (graphics n/a MB, one launch) | not measured |",
            "| Typing, `typing-big`: keystroke to presented frame | p99 ≤ 16 ms | p50 6.0 ms, p95 9.0 ms, p99 12.5 ms, max 30.0 ms, 2000 keys | pass |",
            "| Open, `open-big`: frame with text | ≤ 300 ms | median 150.0 ms, p90 170.0 ms, max 400.0 ms, 20 runs | pass |",
            "| Open, `open-big`: frame with highlighting | ≤ 300 ms | median 900.0 ms, p90 950.0 ms, max 990.0 ms, 20 runs | FAIL |",
            "| typing | `typing-big` | 1 | 1 | 0 | Balanced | 120.0 |",
        ] {
            assert!(
                markdown.contains(expected),
                "missing line:\n{expected}\nin:\n{markdown}"
            );
        }
    }

    #[test]
    fn qa_1_bench_summary_writes_both_files_and_rejects_an_empty_directory() {
        let dir = tempfile::tempdir().unwrap();
        assert!(summarize_dir(dir.path()).is_err());

        let result = launch("memory", "memory", false, json!({ "footprint_mb": 240.0 }));
        fs::write(dir.path().join("memory-1.json"), result.to_string()).unwrap();
        fs::write(
            dir.path().join("env.json"),
            r#"{"power_source":"AC Power"}"#,
        )
        .unwrap();
        fs::write(dir.path().join("footprint-memory.txt"), FOOTPRINT).unwrap();

        summarize_dir(dir.path()).unwrap();
        // A second pass must not read its own output as a result.
        summarize_dir(dir.path()).unwrap();

        let summary: Value =
            serde_json::from_str(&fs::read_to_string(dir.path().join("summary.json")).unwrap())
                .unwrap();
        assert_eq!(summary["memory"]["memory"]["launches"], json!(1));
        assert_eq!(summary["env"]["power_source"], json!("AC Power"));
        let markdown = fs::read_to_string(dir.path().join("summary.md")).unwrap();
        assert!(markdown.contains("- power_source: AC Power"));
        assert!(
            markdown.contains("| Owned physical footprint (unmapped) (graphics) | 107.0 | yes |")
        );
    }

    /// A typing launch as `--bench-lsp` writes it; `mode` `None` is a launch
    /// without a server.
    fn typing(label: &str, mode: Option<&str>, p99: f64, line: u32) -> Value {
        let lsp = match mode {
            Some(mode) => json!({
                "mode": mode,
                "server_process_at_start": if mode == "stopped" { "stopped" } else { "alive" },
                "server_process_at_end": if mode == "stopped" { "stopped" } else { "alive" },
                "server_restarted": false,
                "keystrokes_with_menu_open": if mode == "popup" { 2000 } else { 0 },
                "key_to_menu_frame_ms": { "median": 41.0, "p99": 77.5 },
                "ready": { "first_completion_ms": 130.6 },
                "server_footprint_mb": 259.0,
            }),
            None => Value::Null,
        };
        launch(
            "typing",
            label,
            false,
            json!({
                "keystrokes_sent": 2444,
                "keystrokes_measured": 2000,
                "cursor_line": line,
                "file_before": { "bytes": 231365, "lines": 5066 },
                "lsp": lsp,
                "trace": { "latency_ms": {
                    "count": 2000, "median": 12.0, "p95": 20.0, "p99": p99, "max": 30.0,
                } },
            }),
        )
    }

    fn ar_4(results: &[Value]) -> Value {
        build_summary(results, Value::Null, &BTreeMap::new())["ar_4"].clone()
    }

    #[test]
    fn ar_4_bench_summary_compares_the_stopped_server_with_the_controls_of_the_run() {
        // Controls at 21.0 and 23.0: the noise is 2.0. Stopped at 24.5 is
        // 1.5 above the worst control, inside the noise.
        let mut results = vec![
            typing("typing-nolsp-a", None, 21.0, 2500),
            typing("typing-nolsp-b", None, 23.0, 2500),
            typing("typing-lsp", Some("running"), 22.0, 2500),
            typing("typing-lsp-popup", Some("popup"), 26.0, 2500),
            typing("typing-lsp-stopped", Some("stopped"), 24.5, 2500),
            // Another file or another line is not a control for this one.
            typing("typing-big", None, 15.0, 54500),
        ];
        let within = ar_4(&results);
        assert_eq!(within["stopped_label"], json!("typing-lsp-stopped"));
        assert_eq!(within["stopped_p99_ms"], json!(24.5));
        assert_eq!(within["server_process_at_end"], json!("stopped"));
        assert_eq!(
            within["controls"],
            json!([
                { "label": "typing-nolsp-a", "p99_ms": 21.0 },
                { "label": "typing-nolsp-b", "p99_ms": 23.0 },
            ])
        );
        assert_eq!(within["control_p99_max_ms"], json!(23.0));
        assert_eq!(within["control_p99_spread_ms"], json!(2.0));
        assert_eq!(within["excess_over_worst_control_ms"], json!(1.5));
        assert_eq!(within["verdict"], json!("pass"));

        // 3.0 above the worst control with a noise of 2.0.
        results[4] = typing("typing-lsp-stopped", Some("stopped"), 26.0, 2500);
        assert_eq!(ar_4(&results)["verdict"], json!("FAIL"));

        // Better than a control needs no noise estimate.
        results[4] = typing("typing-lsp-stopped", Some("stopped"), 22.9, 2500);
        assert_eq!(ar_4(&results)["verdict"], json!("pass"));
        assert_eq!(ar_4(&results)["excess_over_worst_control_ms"], json!(-0.1));
    }

    #[test]
    fn ar_4_bench_summary_claims_nothing_without_controls_or_without_a_stopped_launch() {
        let stopped = typing("typing-lsp-stopped", Some("stopped"), 24.5, 2500);
        let one_control = [typing("typing-nolsp-a", None, 23.0, 2500), stopped.clone()];
        assert_eq!(
            ar_4(&one_control)["verdict"],
            json!("undecided: one control launch gives no noise estimate")
        );
        assert_eq!(ar_4(&one_control)["control_p99_spread_ms"], json!(0.0));

        let no_control = [typing("typing-big", None, 15.0, 54500), stopped];
        assert_eq!(
            ar_4(&no_control)["verdict"],
            json!("not measured: no control launch without a server")
        );
        assert_eq!(ar_4(&no_control)["control_p99_max_ms"], Value::Null);

        let no_stopped = [
            typing("typing-nolsp-a", None, 23.0, 2500),
            typing("typing-lsp", Some("running"), 22.0, 2500),
        ];
        assert_eq!(ar_4(&no_stopped), Value::Null);
    }

    #[test]
    fn ar_4_bench_summary_markdown_shows_the_server_and_the_verdict() {
        let server = |megabytes: f64| {
            launch(
                "memory",
                "memory-lsp",
                false,
                json!({
                    "footprint_mb": 240.0,
                    "lsp": {
                        "mode": "running",
                        "server_footprint_mb": megabytes,
                        "total_footprint_mb": 240.0 + megabytes,
                        "ready": { "first_completion_ms": 120.0 },
                    },
                }),
            )
        };
        let results = [
            typing("typing-nolsp-a", None, 21.0, 2500),
            typing("typing-nolsp-b", None, 23.0, 2500),
            typing("typing-lsp-popup", Some("popup"), 26.0, 2500),
            typing("typing-lsp-stopped", Some("stopped"), 24.5, 2500),
            server(180.0),
            server(184.0),
            launch("memory", "memory", false, json!({ "footprint_mb": 236.0 })),
        ];
        let mut tools = BTreeMap::new();
        tools.insert(
            "footprint-memory-lsp-server.txt".to_string(),
            FOOTPRINT.to_string(),
        );
        let summary = build_summary(&results, Value::Null, &tools);

        let memory = &summary["memory"]["memory-lsp"];
        assert_eq!(memory["server_footprint_mb"]["median"], json!(182.0));
        assert_eq!(memory["total_footprint_mb"]["max"], json!(424.0));
        assert_eq!(memory["server_first_completion_ms"]["median"], json!(120.0));
        assert_eq!(
            memory["server_footprint_tool"][2],
            json!({ "category": "MALLOC_SMALL", "dirty_mb": 39.0 })
        );
        // A launch without `--bench-lsp` says nothing about a server.
        assert_eq!(
            summary["memory"]["memory"]["server_footprint_mb"],
            Value::Null
        );

        let markdown = render_markdown(&summary);
        for expected in [
            "| Memory, `memory-lsp`: language server process | none | median 182.0 MB, max 184.0 MB, 2 launches | no target |",
            "| Memory, `memory-lsp`: application and language server | none | median 422.0 MB, max 424.0 MB, 2 launches | no target |",
            "| `typing-lsp-popup` | popup | alive, alive | false | 2444 | 2000 | 2000 | 41.0 | 77.5 | 130.6 | 259.0 |",
            "| `typing-lsp-stopped` | stopped | stopped, stopped | false | 2444 | 2000 | 0 | 41.0 | 77.5 | 130.6 | 259.0 |",
            "| `typing-nolsp-b` | none (control) | 23.0 |",
            "| `typing-lsp-stopped` | stopped (process stopped before, stopped after) | 24.5 |",
            "- worst control p99: 23.0 ms; spread of the controls (noise): 2.0 ms",
            "- stopped minus worst control: 1.5 ms",
            "- verdict (stopped is not above the worst control by more than the spread): pass",
        ] {
            assert!(
                markdown.contains(expected),
                "missing line:\n{expected}\nin:\n{markdown}"
            );
        }
        assert!(!markdown.contains("| Memory, `memory`: language server process"));
    }
}
