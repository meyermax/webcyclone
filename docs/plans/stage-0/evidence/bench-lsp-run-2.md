# WebCyclone stage 0: bench summary

## Conditions

- date: 2026-11-24 11:56:00 +0500
- git_commit: 5acfb0f
- git_uncommitted_files: 0
- machine: Mac16,8, Apple M4 Pro
- os: macOS 26.2 (25C56)
- display: Built-in Liquid Retina XDR Display; 3024 x 1964 Retina; 1920 x 1080 (1080p FHD - Full High Definition)
- power_source: AC Power
- pmset_powermode: 2 (0 automatic, 1 low power, 2 high power)
- rustc: rustc 1.100.0 (0ef1bc386 2026-11-09)
- build: cargo build --release, default profile: opt-level 3, no LTO, codegen-units 16
- features: tree-sitter highlighting, gpui profiler compiled in, runtime_shaders, LSP client
- window: 1440x900 points, built-in display
- cold_start: not measured: sudo needs a password, so the file cache could not be purged
- language_server: Version 7.0.2 (/Users/max/Library/Caches/webcyclone-stage0/ts-lsp/node_modules/@typescript/typescript-darwin-arm64/lib/tsc)
- counts: parts: typing-lsp; warm launches 30, memory launches 5, keystrokes 2000, open runs 20

## Against the targets of the specification

| Metric | Target | Measured | Verdict |
|---|---|---|---|
| Typing, `typing-lsp`: keystroke to presented frame | p99 ≤ 16 ms | p50 8.8 ms, p95 17.6 ms, p99 19.9 ms, max 30.5 ms, 2000 keys | FAIL |
| Typing, `typing-lsp-popup`: keystroke to presented frame | p99 ≤ 16 ms | p50 6.8 ms, p95 9.7 ms, p99 11.8 ms, max 14.0 ms, 2000 keys | pass |
| Typing, `typing-lsp-stopped`: keystroke to presented frame | p99 ≤ 16 ms | p50 18.2 ms, p95 22.6 ms, p99 24.4 ms, max 30.8 ms, 2000 keys | FAIL |
| Typing, `typing-nolsp-a`: keystroke to presented frame | p99 ≤ 16 ms | p50 18.2 ms, p95 22.5 ms, p99 24.2 ms, max 32.3 ms, 2000 keys | FAIL |
| Typing, `typing-nolsp-b`: keystroke to presented frame | p99 ≤ 16 ms | p50 17.9 ms, p95 22.7 ms, p99 24.7 ms, max 27.7 ms, 2000 keys | FAIL |

## Launches

| Scenario | Label | Launches | Used | Failed | Power mode | Refresh, Hz |
|---|---|---|---|---|---|---|
| typing | `typing-lsp` | 1 | 1 | 0 | Unknown | 120.0 |
| typing | `typing-lsp-popup` | 1 | 1 | 0 | Unknown | 120.0 |
| typing | `typing-lsp-stopped` | 1 | 1 | 0 | Unknown | 120.0 |
| typing | `typing-nolsp-a` | 1 | 1 | 0 | Unknown | 120.0 |
| typing | `typing-nolsp-b` | 1 | 1 | 0 | Unknown | 120.0 |

## Typing, milliseconds

| Label | Keys | Latency p50 | p95 | p99 | max | Key handling p50 | p99 | Wait for frame signal p50 | p99 | Draw p50 | p99 | max | GPUI dirty-to-present p99 | GPUI input histogram: samples, p99 |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| `typing-lsp` | 2000 | 8.8 | 17.6 | 19.9 | 30.5 | 5.7 | 15.7 | 7.4 | 16.6 | 1.4 | 3.6 | 6.7 | 18.9 | 93, 30.5 |
| `typing-lsp-popup` | 2445 | 6.8 | 9.7 | 11.8 | 14.0 | 3.5 | 7.4 | 5.6 | 10.2 | 1.4 | 2.4 | 4.8 | 10.7 | 112, 16.0 |
| `typing-lsp-stopped` | 2000 | 18.2 | 22.6 | 24.4 | 30.8 | 13.6 | 20.4 | 14.6 | 20.5 | 3.3 | 5.2 | 8.8 | 23.5 | 87, 30.9 |
| `typing-nolsp-a` | 2000 | 18.2 | 22.5 | 24.2 | 32.3 | 13.8 | 20.3 | 14.6 | 20.4 | 3.2 | 4.8 | 8.7 | 23.5 | 87, 32.3 |
| `typing-nolsp-b` | 2000 | 17.9 | 22.7 | 24.7 | 27.7 | 13.5 | 20.6 | 14.4 | 20.7 | 3.4 | 5.0 | 10.8 | 23.9 | 87, 27.7 |

## Typing with the language server

| Label | Server | Server process before, after | Restarted | Keys sent | Measured | With the menu open | Key to menu frame p50, ms | p99, ms | First completion, ms | Server memory after, MB |
|---|---|---|---|---|---|---|---|---|---|---|
| `typing-lsp` | running | alive, alive | false | 2000 | 2000 | 695 | 23.3 | 51.4 | 51.5 | 289.5 |
| `typing-lsp-popup` | popup | alive, alive | false | 2445 | 2000 | 2000 | 22.0 | 37.2 | 32.8 | 295.2 |
| `typing-lsp-stopped` | stopped | stopped, stopped | false | 2000 | 2000 | 0 | n/a | n/a | 29.8 | 170.6 |

## AR-4: typing next to a server stopped with kill -STOP

| Launch | Server | Latency p99, ms |
|---|---|---|
| `typing-nolsp-a` | none (control) | 24.2 |
| `typing-nolsp-b` | none (control) | 24.7 |
| `typing-lsp-stopped` | stopped (process stopped before, stopped after) | 24.4 |

- worst control p99: 24.7 ms; spread of the controls (noise): 0.5 ms
- stopped minus worst control: -0.3 ms
- verdict (stopped is not above the worst control by more than the spread): pass
