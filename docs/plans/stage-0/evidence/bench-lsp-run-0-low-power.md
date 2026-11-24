# WebCyclone stage 0: bench summary

## Conditions

- date: 2026-11-24 02:58:19 +0500
- git_commit: 5acfb0f
- git_uncommitted_files: 0
- machine: Mac16,8, Apple M4 Pro
- os: macOS 26.2 (25C56)
- display: Built-in Liquid Retina XDR Display; 3024 x 1964 Retina
- power_source: Battery Power
- pmset_powermode: 1 (0 automatic, 1 low power, 2 high power)
- rustc: rustc 1.100.0 (0ef1bc386 2026-11-09)
- build: cargo build --release, default profile: opt-level 3, no LTO, codegen-units 16
- features: tree-sitter highlighting, gpui profiler compiled in, runtime_shaders, LSP client
- window: 1440x900 points, built-in display
- cold_start: not measured: sudo needs a password, so the file cache could not be purged
- language_server: Version 7.0.2 (/Users/max/Library/Caches/webcyclone-stage0/ts-lsp/node_modules/@typescript/typescript-darwin-arm64/lib/tsc)
- counts: parts: memory-lsp typing-lsp; warm launches 30, memory launches 5, keystrokes 2000, open runs 20

## Against the targets of the specification

| Metric | Target | Measured | Verdict |
|---|---|---|---|
| Memory, `memory-lsp`: phys_footprint | ≤ 300 MB | median 225.5 MB, max 235.9 MB, 5 launches | pass |
| Memory, `memory-lsp`: without graphics memory | ≤ 300 MB | 49.7 MB (graphics 175.6 MB, one launch) | pass |
| Memory, `memory-lsp`: language server process | none | median 167.2 MB, max 168.8 MB, 5 launches | no target |
| Memory, `memory-lsp`: application and language server | none | median 394.3 MB, max 403.1 MB, 5 launches | no target |
| Typing, `typing-lsp`: keystroke to presented frame | p99 ≤ 16 ms | p50 19.5 ms, p95 34.3 ms, p99 35.5 ms, max 38.2 ms, 2000 keys | FAIL |
| Typing, `typing-lsp-popup`: keystroke to presented frame | p99 ≤ 16 ms | p50 18.7 ms, p95 33.3 ms, p99 35.1 ms, max 36.3 ms, 2000 keys | FAIL |
| Typing, `typing-lsp-stopped`: keystroke to presented frame | p99 ≤ 16 ms | p50 22.5 ms, p95 37.8 ms, p99 38.7 ms, max 39.5 ms, 2000 keys | FAIL |
| Typing, `typing-nolsp-a`: keystroke to presented frame | p99 ≤ 16 ms | p50 22.6 ms, p95 38.0 ms, p99 38.9 ms, max 40.3 ms, 2000 keys | FAIL |
| Typing, `typing-nolsp-b`: keystroke to presented frame | p99 ≤ 16 ms | p50 22.6 ms, p95 37.7 ms, p99 38.8 ms, max 45.5 ms, 2000 keys | FAIL |

## Launches

| Scenario | Label | Launches | Used | Failed | Power mode | Refresh, Hz |
|---|---|---|---|---|---|---|
| memory | `memory-lsp` | 5 | 5 | 0 | LowPower | 120.0 |
| typing | `typing-lsp` | 1 | 1 | 0 | LowPower | 120.0 |
| typing | `typing-lsp-popup` | 1 | 1 | 0 | LowPower | 120.0 |
| typing | `typing-lsp-stopped` | 1 | 1 | 0 | LowPower | 120.0 |
| typing | `typing-nolsp-a` | 1 | 1 | 0 | LowPower | 120.0 |
| typing | `typing-nolsp-b` | 1 | 1 | 0 | LowPower | 120.0 |

## Typing, milliseconds

| Label | Keys | Latency p50 | p95 | p99 | max | Key handling p50 | p99 | Wait for frame signal p50 | p99 | Draw p50 | p99 | max | GPUI dirty-to-present p99 | GPUI input histogram: samples, p99 |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| `typing-lsp` | 2000 | 19.5 | 34.3 | 35.5 | 38.2 | 5.6 | 14.6 | 17.6 | 33.3 | 1.6 | 4.2 | 5.7 | 35.3 | 278, 35.1 |
| `typing-lsp-popup` | 2445 | 18.7 | 33.3 | 35.1 | 36.3 | 3.3 | 8.3 | 16.7 | 32.8 | 1.8 | 2.5 | 7.9 | 34.8 | 439, 34.5 |
| `typing-lsp-stopped` | 2000 | 22.5 | 37.8 | 38.7 | 39.5 | 13.4 | 20.0 | 19.0 | 33.3 | 3.9 | 5.7 | 9.0 | 38.6 | 87, 38.5 |
| `typing-nolsp-a` | 2000 | 22.6 | 38.0 | 38.9 | 40.3 | 13.7 | 20.5 | 19.3 | 33.3 | 3.8 | 5.9 | 7.9 | 38.8 | 87, 38.4 |
| `typing-nolsp-b` | 2000 | 22.6 | 37.7 | 38.8 | 45.5 | 13.5 | 20.3 | 19.5 | 33.3 | 3.8 | 5.8 | 7.3 | 38.7 | 87, 39.2 |

## Typing with the language server

| Label | Server | Server process before, after | Restarted | Keys sent | Measured | With the menu open | Key to menu frame p50, ms | p99, ms | First completion, ms | Server memory after, MB |
|---|---|---|---|---|---|---|---|---|---|---|
| `typing-lsp` | running | alive, alive | false | 2000 | 2000 | 692 | 43.0 | 70.6 | 50.9 | 294.2 |
| `typing-lsp-popup` | popup | alive, alive | false | 2445 | 2000 | 2000 | 35.5 | 59.0 | 38.1 | 298.9 |
| `typing-lsp-stopped` | stopped | stopped, stopped | false | 2000 | 2000 | 0 | n/a | n/a | 42.3 | 174.8 |

## AR-4: typing next to a server stopped with kill -STOP

| Launch | Server | Latency p99, ms |
|---|---|---|
| `typing-nolsp-a` | none (control) | 38.9 |
| `typing-nolsp-b` | none (control) | 38.8 |
| `typing-lsp-stopped` | stopped (process stopped before, stopped after) | 38.7 |

- worst control p99: 38.9 ms; spread of the controls (noise): 0.1 ms
- stopped minus worst control: -0.2 ms
- verdict (stopped is not above the worst control by more than the spread): pass

## Memory of `memory-lsp` by category (`footprint`), MB

| Category | Dirty | Graphics |
|---|---|---|
| Owned physical footprint (unmapped) (graphics) | 107.0 | yes |
| IOSurface | 61.0 | yes |
| MALLOC_SMALL | 32.0 |  |
| IOAccelerator (graphics) | 6.4 | yes |
| Owned physical footprint (unmapped) | 5.0 |  |
| MALLOC_LARGE | 4.0 |  |
| __DATA_DIRTY | 1.6 |  |
| MALLOC metadata | 1.1 |  |
| __DATA_CONST | 1.1 |  |
| __DATA | 1.0 |  |
