# WebCyclone stage 0: bench summary

## Conditions

- date: 2026-11-24 11:42:16 +0500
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
- counts: parts: memory-lsp typing-lsp; warm launches 30, memory launches 5, keystrokes 2000, open runs 20

## Against the targets of the specification

| Metric | Target | Measured | Verdict |
|---|---|---|---|
| Memory, `memory-lsp`: phys_footprint | ≤ 300 MB | median 226.7 MB, max 245.5 MB, 4 launches | pass |
| Memory, `memory-lsp`: without graphics memory | ≤ 300 MB | 49.8 MB (graphics 195.6 MB, one launch) | pass |
| Memory, `memory-lsp`: language server process | none | median 168.6 MB, max 168.6 MB, 4 launches | no target |
| Memory, `memory-lsp`: application and language server | none | median 395.3 MB, max 412.1 MB, 4 launches | no target |
| Typing, `typing-lsp`: keystroke to presented frame | p99 ≤ 16 ms | p50 9.0 ms, p95 17.8 ms, p99 20.2 ms, max 26.9 ms, 2000 keys | FAIL |
| Typing, `typing-lsp-popup`: keystroke to presented frame | p99 ≤ 16 ms | p50 6.8 ms, p95 9.8 ms, p99 11.4 ms, max 12.7 ms, 2000 keys | pass |
| Typing, `typing-lsp-stopped`: keystroke to presented frame | p99 ≤ 16 ms | p50 17.9 ms, p95 21.9 ms, p99 23.7 ms, max 31.3 ms, 2000 keys | FAIL |
| Typing, `typing-nolsp-a`: keystroke to presented frame | p99 ≤ 16 ms | p50 n/a ms, p95 n/a ms, p99 n/a ms, max n/a ms, null keys | not measured |
| Typing, `typing-nolsp-b`: keystroke to presented frame | p99 ≤ 16 ms | p50 18.1 ms, p95 22.6 ms, p99 24.2 ms, max 29.8 ms, 2000 keys | FAIL |

## Launches

| Scenario | Label | Launches | Used | Failed | Power mode | Refresh, Hz |
|---|---|---|---|---|---|---|
| memory | `memory-lsp` | 5 | 4 | 0 | Unknown | 120.0 |
| typing | `typing-lsp` | 1 | 1 | 0 | Unknown | 120.0 |
| typing | `typing-lsp-popup` | 1 | 1 | 0 | Unknown | 120.0 |
| typing | `typing-lsp-stopped` | 1 | 1 | 0 | Unknown | 120.0 |
| typing | `typing-nolsp-a` | 1 | 0 | 0 | Unknown | 120.0 |
| typing | `typing-nolsp-b` | 1 | 1 | 0 | Unknown | 120.0 |

## Typing, milliseconds

| Label | Keys | Latency p50 | p95 | p99 | max | Key handling p50 | p99 | Wait for frame signal p50 | p99 | Draw p50 | p99 | max | GPUI dirty-to-present p99 | GPUI input histogram: samples, p99 |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| `typing-lsp` | 2000 | 9.0 | 17.8 | 20.2 | 26.9 | 5.7 | 15.6 | 7.4 | 16.6 | 1.4 | 4.0 | 6.3 | 18.8 | 91, 26.9 |
| `typing-lsp-popup` | 2445 | 6.8 | 9.8 | 11.4 | 12.7 | 3.3 | 6.9 | 5.6 | 9.8 | 1.4 | 2.4 | 7.1 | 11.0 | 112, 17.6 |
| `typing-lsp-stopped` | 2000 | 17.9 | 21.9 | 23.7 | 31.3 | 13.5 | 19.6 | 14.2 | 19.7 | 3.3 | 5.0 | 8.3 | 22.7 | 87, 31.3 |
| `typing-nolsp-a` | null | n/a | n/a | n/a | n/a | n/a | n/a | n/a | n/a | n/a | n/a | n/a | n/a | null, n/a |
| `typing-nolsp-b` | 2000 | 18.1 | 22.6 | 24.2 | 29.8 | 13.6 | 20.5 | 14.4 | 20.6 | 3.3 | 4.8 | 6.8 | 23.5 | 87, 29.8 |

## Typing with the language server

| Label | Server | Server process before, after | Restarted | Keys sent | Measured | With the menu open | Key to menu frame p50, ms | p99, ms | First completion, ms | Server memory after, MB |
|---|---|---|---|---|---|---|---|---|---|---|
| `typing-lsp` | running | alive, alive | false | 2000 | 2000 | 696 | 23.7 | 50.4 | 46.3 | 292.8 |
| `typing-lsp-popup` | popup | alive, alive | false | 2445 | 2000 | 2000 | 22.0 | 36.5 | 29.3 | 294.0 |
| `typing-lsp-stopped` | stopped | stopped, stopped | false | 2000 | 2000 | 0 | n/a | n/a | 34.6 | 171.5 |

## AR-4: typing next to a server stopped with kill -STOP

| Launch | Server | Latency p99, ms |
|---|---|---|
| `typing-nolsp-b` | none (control) | 24.2 |
| `typing-lsp-stopped` | stopped (process stopped before, stopped after) | 23.7 |

- worst control p99: 24.2 ms; spread of the controls (noise): 0.0 ms
- stopped minus worst control: -0.5 ms
- verdict (stopped is not above the worst control by more than the spread): pass

## Memory of `memory-lsp` by category (`footprint`), MB

| Category | Dirty | Graphics |
|---|---|---|
| Owned physical footprint (unmapped) (graphics) | 107.0 | yes |
| IOSurface | 81.0 | yes |
| MALLOC_SMALL | 32.0 |  |
| IOAccelerator (graphics) | 6.4 | yes |
| Owned physical footprint (unmapped) | 5.0 |  |
| MALLOC_LARGE | 4.0 |  |
| __DATA_DIRTY | 1.5 |  |
| MALLOC metadata | 1.2 |  |
| __DATA_CONST | 1.1 |  |
| __DATA | 1.0 |  |
