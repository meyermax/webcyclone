# WebCyclone stage 0: bench summary

## Conditions

- date: 2026-11-24 01:30:45 +0500
- git_commit: e971cb6
- git_uncommitted_files: 0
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
- counts: warm launches 30, memory launches 5, keystrokes 2000, open runs 20

## Against the targets of the specification

| Metric | Target | Measured | Verdict |
|---|---|---|---|
| Start, `startup-warm`: first presented frame | ≤ 500 ms | median 340.8 ms, p90 354.4 ms, max 366.0 ms, 30 launches | pass |
| Start, `startup-warm`: ready window (tree and file shown) | ≤ 500 ms | median 349.2 ms, p90 364.4 ms, max 367.9 ms, 30 launches | pass |
| Memory, `memory`: phys_footprint | ≤ 300 MB | median 236.2 MB, max 245.3 MB, 5 launches | pass |
| Memory, `memory`: without graphics memory | ≤ 300 MB | 64.5 MB (graphics 181.7 MB, one launch) | pass |
| Memory, `memory-big`: phys_footprint | ≤ 300 MB | median 442.1 MB, max 442.1 MB, 1 launches | FAIL |
| Memory, `memory-big`: without graphics memory | ≤ 300 MB | 267.0 MB (graphics 175.6 MB, one launch) | pass |
| Typing, `typing-big`: keystroke to presented frame | p99 ≤ 16 ms | p50 9.2 ms, p95 14.0 ms, p99 15.7 ms, max 19.9 ms, 2000 keys | pass |
| Typing, `typing-empty`: keystroke to presented frame | p99 ≤ 16 ms | p50 8.6 ms, p95 13.3 ms, p99 13.9 ms, max 14.5 ms, 2000 keys | pass |
| Typing, `typing-medium`: keystroke to presented frame | p99 ≤ 16 ms | p50 16.6 ms, p95 21.4 ms, p99 23.4 ms, max 27.0 ms, 2000 keys | FAIL |
| Open, `open-big`: frame with text | ≤ 300 ms | median 924.7 ms, p90 952.6 ms, max 960.1 ms, 20 runs | FAIL |
| Open, `open-big`: frame with highlighting | ≤ 300 ms | median 1418.5 ms, p90 1452.5 ms, max 1460.0 ms, 20 runs | FAIL |

## Launches

| Scenario | Label | Launches | Used | Failed | Power mode | Refresh, Hz |
|---|---|---|---|---|---|---|
| startup | `startup-warm` | 30 | 30 | 0 | Unknown | 120.0 |
| memory | `memory` | 5 | 5 | 0 | Unknown | 120.0 |
| memory | `memory-big` | 1 | 1 | 0 | Unknown | 120.0 |
| typing | `typing-big` | 1 | 1 | 0 | Unknown | 120.0 |
| typing | `typing-empty` | 1 | 1 | 0 | Unknown | 120.0 |
| typing | `typing-medium` | 1 | 1 | 0 | Unknown | 120.0 |
| open | `open-big` | 1 | 1 | 0 | Unknown | 120.0 |

## Startup, milliseconds from the start mark (median)

| Label | main | app run | kit init | window opened | first frame draw | first frame | tree scanned | file opened | ready frame | highlighted |
|---|---|---|---|---|---|---|---|---|---|---|
| `startup-warm` | 8.0 | 68.3 | 123.5 | 192.4 | 94.1 | 340.8 | 263.2 | 246.4 | 349.2 | 516.0 |

## Typing, milliseconds

| Label | Keys | Latency p50 | p95 | p99 | max | Key handling p50 | p99 | Wait for frame signal p50 | p99 | Draw p50 | p99 | max | GPUI dirty-to-present p99 | GPUI input histogram: samples, p99 |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| `typing-big` | 2000 | 9.2 | 14.0 | 15.7 | 19.9 | n/a | n/a | 4.8 | 11.5 | 4.1 | 6.4 | 6.9 | 14.4 | 87, 19.9 |
| `typing-empty` | 2000 | 8.6 | 13.3 | 13.9 | 14.5 | n/a | n/a | 4.2 | 8.4 | 3.5 | 5.7 | 6.0 | 13.8 | 87, 14.0 |
| `typing-medium` | 2000 | 16.6 | 21.4 | 23.4 | 27.0 | n/a | n/a | 13.5 | 19.6 | 2.7 | 5.0 | 8.3 | 22.7 | 87, 25.2 |

## Memory of `memory` by category (`footprint`), MB

| Category | Dirty | Graphics |
|---|---|---|
| Owned physical footprint (unmapped) (graphics) | 111.0 | yes |
| IOSurface | 61.0 | yes |
| MALLOC_SMALL | 39.0 |  |
| Owned physical footprint (unmapped) | 10.0 |  |
| IOAccelerator (graphics) | 8.5 | yes |
| MALLOC_LARGE | 6.9 |  |
| __DATA_DIRTY | 1.6 |  |
| MALLOC metadata | 1.1 |  |
| __DATA_CONST | 1.1 |  |
| __DATA | 1.0 |  |

## Memory of `memory-big` by category (`footprint`), MB

| Category | Dirty | Graphics |
|---|---|---|
| MALLOC_SMALL | 245.0 |  |
| Owned physical footprint (unmapped) (graphics) | 107.0 | yes |
| IOSurface | 61.0 | yes |
| MALLOC_LARGE | 6.9 |  |
| IOAccelerator (graphics) | 6.4 | yes |
| Owned physical footprint (unmapped) | 5.0 |  |
| MALLOC metadata | 2.5 |  |
| __DATA_DIRTY | 1.6 |  |
| __DATA_CONST | 1.1 |  |
| __DATA | 1.0 |  |
