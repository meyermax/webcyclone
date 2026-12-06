# Probe of stage 5, step 1: recording and replaying the calls of a plugin

Throwaway code (AG-9, AG-10, AG-11). The report with the numbers and the recommendations:
`docs/plans/stage-5/report-step-1-recording.md`.

The product is not changed. The probe wraps from outside what the host of plugins gives and gets: the services of a
plugin (`webcyclone_plugin_api::Host`) and its handlers (`webcyclone_plugin_api::Handlers`). The wrappers, the
conversions of every type of the contract to JSON and back, the services that answer from a recording and the
call of a handler with recorded arguments are generated from the WIT files by `build.rs` (`src/codegen.rs`), with
the class of AG-10 of every function from `src/classes.txt`.

| File | What |
| --- | --- |
| `src/codegen.rs`, `build.rs`, `src/classes.txt` | The generator and the classes of AG-10 |
| `src/json.rs` | The values as the TypeScript of the SDK shows them |
| `src/recorder.rs` | Recording: calls into the plugin with their calls of services; marks, placeholders, places |
| `src/player.rs` | Replay: answers from the recording, matching (`Strict`, `Ordered`, `ByCall`), divergences |
| `src/places.rs` | `$PROJECT`, `$PLUGIN`, `$DATA`, `~` |
| `src/format.rs` | The file: fixed order of keys, a call of a service a line |
| `src/session.rs`, `src/scenarios.rs` | A session on `TestHost` of the core and the engine; a minute of each example |
| `src/clock.rs`, `patched/` | The clocks and the random bytes of an instance from a recording: needs `patched/host.diff` |
| `plugins/acme.awkward` | A plugin that does what does not repeat and what a recording must not keep |
| `tests/` | The tests; `examples/measures.rs` — the numbers |

```sh
export CARGO_TARGET_DIR=<a directory outside of the repository>
cargo test -- --test-threads 4                                     # every test against the product as it is
cargo run --release --example measures -- <a cache directory>      # the numbers
sh patched/run.sh <a directory for the copy> --test awkward        # with the clocks of the recording
```
