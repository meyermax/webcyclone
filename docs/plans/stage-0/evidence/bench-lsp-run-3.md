# WebCyclone stage 0: bench summary

## Conditions

- date: 2026-11-24 12:06:55 +0500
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
| Typing, `typing-lsp`: keystroke to presented frame | p99 ≤ 16 ms | p50 9.1 ms, p95 17.4 ms, p99 20.5 ms, max 24.3 ms, 2000 keys | FAIL |
| Typing, `typing-lsp-popup`: keystroke to presented frame | p99 ≤ 16 ms | p50 6.8 ms, p95 9.9 ms, p99 11.0 ms, max 13.5 ms, 2000 keys | pass |
| Typing, `typing-lsp-stopped`: keystroke to presented frame | p99 ≤ 16 ms | p50 18.3 ms, p95 22.8 ms, p99 24.6 ms, max 35.6 ms, 2000 keys | FAIL |
| Typing, `typing-nolsp-a`: keystroke to presented frame | p99 ≤ 16 ms | p50 18.0 ms, p95 23.0 ms, p99 24.7 ms, max 26.9 ms, 2000 keys | FAIL |
| Typing, `typing-nolsp-b`: keystroke to presented frame | p99 ≤ 16 ms | p50 18.4 ms, p95 24.0 ms, p99 27.0 ms, max 33.5 ms, 2000 keys | FAIL |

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
| `typing-lsp` | 2000 | 9.1 | 17.4 | 20.5 | 24.3 | 5.7 | 16.3 | 7.8 | 16.6 | 1.3 | 3.7 | 8.8 | 19.2 | 91, 22.7 |
| `typing-lsp-popup` | 2445 | 6.8 | 9.9 | 11.0 | 13.5 | 3.4 | 7.1 | 5.5 | 9.6 | 1.4 | 2.5 | 8.9 | 10.6 | 113, 18.0 |
| `typing-lsp-stopped` | 2000 | 18.3 | 22.8 | 24.6 | 35.6 | 13.6 | 20.2 | 14.5 | 20.4 | 3.4 | 5.1 | 9.3 | 24.0 | 87, 35.6 |
| `typing-nolsp-a` | 2000 | 18.0 | 23.0 | 24.7 | 26.9 | 13.5 | 20.8 | 14.3 | 20.9 | 3.3 | 5.0 | 6.3 | 23.8 | 87, 26.8 |
| `typing-nolsp-b` | 2000 | 18.4 | 24.0 | 27.0 | 33.5 | 13.6 | 21.0 | 14.7 | 22.8 | 3.4 | 5.3 | 8.8 | 26.1 | 163, 33.4 |

## Typing with the language server

| Label | Server | Server process before, after | Restarted | Keys sent | Measured | With the menu open | Key to menu frame p50, ms | p99, ms | First completion, ms | Server memory after, MB |
|---|---|---|---|---|---|---|---|---|---|---|
| `typing-lsp` | running | alive, alive | false | 2000 | 2000 | 695 | 23.2 | 53.2 | 46.1 | 285.1 |
| `typing-lsp-popup` | popup | alive, alive | false | 2445 | 2000 | 2000 | 22.4 | 36.5 | 35.0 | 297.4 |
| `typing-lsp-stopped` | stopped | stopped, stopped | false | 2000 | 2000 | 0 | n/a | n/a | 28.2 | 172.6 |

## AR-4: typing next to a server stopped with kill -STOP

| Launch | Server | Latency p99, ms |
|---|---|---|
| `typing-nolsp-a` | none (control) | 24.7 |
| `typing-nolsp-b` | none (control) | 27.0 |
| `typing-lsp-stopped` | stopped (process stopped before, stopped after) | 24.6 |

- worst control p99: 27.0 ms; spread of the controls (noise): 2.3 ms
- stopped minus worst control: -2.5 ms
- verdict (stopped is not above the worst control by more than the spread): pass
