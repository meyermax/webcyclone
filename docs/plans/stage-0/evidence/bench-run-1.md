# WebCyclone stage 0: bench summary

## Conditions

- date: 2026-11-24 01:22:43 +0500
- git_commit: ffc8072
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
| Start, `startup-warm`: first presented frame | ≤ 500 ms | median 327.1 ms, p90 374.7 ms, max 415.4 ms, 30 launches | pass |
| Start, `startup-warm`: ready window (tree and file shown) | ≤ 500 ms | median 363.2 ms, p90 387.3 ms, max 421.9 ms, 30 launches | pass |
| Memory, `memory`: phys_footprint | ≤ 300 MB | median 234.7 MB, max 244.3 MB, 3 launches | pass |
| Memory, `memory`: without graphics memory | ≤ 300 MB | 59.5 MB (graphics 175.6 MB, one launch) | pass |
| Memory, `memory-big`: phys_footprint | ≤ 300 MB | median 447.4 MB, max 447.4 MB, 1 launches | FAIL |
| Memory, `memory-big`: without graphics memory | ≤ 300 MB | 270.1 MB (graphics 177.6 MB, one launch) | pass |
| Typing, `typing-big`: keystroke to presented frame | p99 ≤ 16 ms | p50 9.0 ms, p95 14.0 ms, p99 15.0 ms, max 20.7 ms, 2000 keys | pass |
| Typing, `typing-empty`: keystroke to presented frame | p99 ≤ 16 ms | p50 8.2 ms, p95 12.9 ms, p99 13.6 ms, max 14.7 ms, 2000 keys | pass |
| Typing, `typing-medium`: keystroke to presented frame | p99 ≤ 16 ms | p50 11.9 ms, p95 20.2 ms, p99 21.3 ms, max 35.3 ms, 2000 keys | FAIL |
| Open, `open-big`: frame with text | ≤ 300 ms | median 926.6 ms, p90 946.0 ms, max 963.4 ms, 20 runs | FAIL |
| Open, `open-big`: frame with highlighting | ≤ 300 ms | median 1426.5 ms, p90 1444.2 ms, max 1464.8 ms, 20 runs | FAIL |

## Launches

| Scenario | Label | Launches | Used | Failed | Power mode | Refresh, Hz |
|---|---|---|---|---|---|---|
| startup | `startup-warm` | 30 | 30 | 0 | Unknown | 120.0 |
| memory | `memory` | 5 | 3 | 0 | Unknown | 120.0 |
| memory | `memory-big` | 1 | 1 | 0 | Unknown | 120.0 |
| typing | `typing-big` | 1 | 1 | 0 | Unknown | 120.0 |
| typing | `typing-empty` | 1 | 1 | 0 | Unknown | 120.0 |
| typing | `typing-medium` | 1 | 1 | 0 | Unknown | 120.0 |
| open | `open-big` | 1 | 1 | 0 | Unknown | 120.0 |

## Startup, milliseconds from the start mark (median)

| Label | main | app run | kit init | window opened | first frame draw | first frame | tree scanned | file opened | ready frame | highlighted |
|---|---|---|---|---|---|---|---|---|---|---|
| `startup-warm` | 6.7 | 67.8 | 124.2 | 189.3 | 93.0 | 327.1 | 342.2 | 251.6 | 363.2 | 525.0 |

## Typing, milliseconds

| Label | Keys | Latency p50 | p95 | p99 | max | Key handling p50 | p99 | Wait for frame signal p50 | p99 | Draw p50 | p99 | max | GPUI dirty-to-present p99 | GPUI input histogram: samples, p99 |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| `typing-big` | 2000 | 9.0 | 14.0 | 15.0 | 20.7 | n/a | n/a | 4.8 | 10.3 | 3.8 | 6.5 | 7.1 | 14.6 | 87, 20.7 |
| `typing-empty` | 2000 | 8.2 | 12.9 | 13.6 | 14.7 | n/a | n/a | 4.4 | 8.4 | 2.9 | 5.7 | 6.3 | 13.5 | 87, 13.6 |
| `typing-medium` | 2000 | 11.9 | 20.2 | 21.3 | 35.3 | n/a | n/a | 9.9 | 17.4 | 1.9 | 4.6 | 8.0 | 21.0 | 87, 35.3 |

## Memory of `memory` by category (`footprint`), MB

| Category | Dirty | Graphics |
|---|---|---|
| Owned physical footprint (unmapped) (graphics) | 107.0 | yes |
| IOSurface | 61.0 | yes |
| MALLOC_SMALL | 39.0 |  |
| MALLOC_LARGE | 6.9 |  |
| IOAccelerator (graphics) | 6.4 | yes |
| Owned physical footprint (unmapped) | 5.0 |  |
| __DATA_DIRTY | 1.6 |  |
| MALLOC metadata | 1.1 |  |
| __DATA_CONST | 1.1 |  |
| __DATA | 1.0 |  |

## Memory of `memory-big` by category (`footprint`), MB

| Category | Dirty | Graphics |
|---|---|---|
| MALLOC_SMALL | 248.0 |  |
| Owned physical footprint (unmapped) (graphics) | 107.0 | yes |
| IOSurface | 61.0 | yes |
| IOAccelerator (graphics) | 8.5 | yes |
| MALLOC_LARGE | 6.9 |  |
| Owned physical footprint (unmapped) | 5.0 |  |
| MALLOC metadata | 2.5 |  |
| __DATA_DIRTY | 1.6 |  |
| __DATA_CONST | 1.1 |  |
| __DATA | 1.0 |  |
