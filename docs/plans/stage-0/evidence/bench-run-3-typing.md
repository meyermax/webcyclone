# WebCyclone stage 0: bench summary

## Conditions

- date: 2026-11-24 01:38:34 +0500
- git_commit: e971cb6
- git_uncommitted_files: 3
- machine: Mac16,8, Apple M4 Pro
- os: macOS 26.2 (25C56)
- display: Built-in Liquid Retina XDR Display; 3024 x 1964 Retina
- power_source: Battery Power
- pmset_powermode: 2 (0 automatic, 1 low power, 2 high power)
- rustc: rustc 1.100.0 (0ef1bc386 2026-11-09)
- build: cargo build --release, default profile: opt-level 3, no LTO, codegen-units 16
- features: tree-sitter highlighting, gpui profiler compiled in, runtime_shaders
- window: 1440x900 points, built-in display
- cold_start: not measured: sudo needs a password, so the file cache could not be purged
- counts: parts: typing; warm launches 30, memory launches 5, keystrokes 2000, open runs 20

## Against the targets of the specification

| Metric | Target | Measured | Verdict |
|---|---|---|---|
| Typing, `typing-big`: keystroke to presented frame | p99 ≤ 16 ms | p50 9.4 ms, p95 14.0 ms, p99 16.1 ms, max 19.6 ms, 2000 keys | FAIL |
| Typing, `typing-empty`: keystroke to presented frame | p99 ≤ 16 ms | p50 8.8 ms, p95 13.2 ms, p99 13.8 ms, max 15.8 ms, 2000 keys | pass |
| Typing, `typing-medium`: keystroke to presented frame | p99 ≤ 16 ms | p50 16.4 ms, p95 21.2 ms, p99 23.1 ms, max 32.1 ms, 2000 keys | FAIL |

## Launches

| Scenario | Label | Launches | Used | Failed | Power mode | Refresh, Hz |
|---|---|---|---|---|---|---|
| typing | `typing-big` | 1 | 1 | 0 | Unknown | 120.0 |
| typing | `typing-empty` | 1 | 1 | 0 | Unknown | 120.0 |
| typing | `typing-medium` | 1 | 1 | 0 | Unknown | 120.0 |

## Typing, milliseconds

| Label | Keys | Latency p50 | p95 | p99 | max | Key handling p50 | p99 | Wait for frame signal p50 | p99 | Draw p50 | p99 | max | GPUI dirty-to-present p99 | GPUI input histogram: samples, p99 |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| `typing-big` | 2000 | 9.4 | 14.0 | 16.1 | 19.6 | 1.5 | 9.3 | 4.8 | 11.2 | 4.2 | 6.4 | 6.9 | 14.4 | 87, 19.6 |
| `typing-empty` | 2000 | 8.8 | 13.2 | 13.8 | 15.8 | 0.7 | 1.8 | 4.4 | 8.4 | 3.3 | 5.6 | 6.0 | 13.7 | 87, 13.5 |
| `typing-medium` | 2000 | 16.4 | 21.2 | 23.1 | 32.1 | 12.6 | 18.8 | 13.4 | 19.1 | 2.7 | 4.9 | 9.0 | 22.6 | 87, 32.1 |
