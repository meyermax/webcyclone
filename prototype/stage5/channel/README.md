# Probe of stage 5, step 1: the channel

Throwaway code. The answers and the numbers: `docs/plans/stage-5/report-step-1-channel.md`.

| Package | What |
| --- | --- |
| `control` | The table of methods (`table.rs`), JSON-RPC one message a line (`jsonrpc.rs`), the server of the socket on a thread with a runtime of tokio (`server.rs`), the place of the socket and the check of the peer (`paths.rs`), what the agent may not do (`policy.rs`), the client of `ctl` (`client.rs`, `cli.rs`), the MCP bridge U2 of our own (`mcp.rs`). Binary `webcyclone-probe`: `app` (the application without windows) and `ctl` |
| `bridge-rmcp` | The MCP bridge U1 on `rmcp` 3.12.1. Binary `webcyclone-probe-rmcp ctl … mcp` |
| `gpui-host` | The server next to GPUI, the jobs of the main thread through a task of GPUI. Binary `webcyclone-probe-gpui`. Not a default member: it builds GPUI |
| `docs/methods.md` | The reference page the table gives; a test keeps it fresh |
| `scripts/idle.py` | The cost at rest next to GPUI, a call through the main thread, a quit with a call in flight |
| `scripts/startup.py` | The time from the start of a process to its answer |
| `scripts/mutations.py` | Puts each of 19 mistakes back into the code and runs the test that must catch it |

```sh
export CARGO_TARGET_DIR=<scratchpad>/target          # never the target of the repository
cargo test --workspace                                # 40 tests
WEBCYCLONE_UPDATE_PROBE_DOCS=1 cargo test -p webcyclone-stage5-control-probe --test faces ag1_the_reference_page

B=$CARGO_TARGET_DIR/debug/webcyclone-probe
D=$(mktemp -d)/data
$B app --data-dir $D --project /tmp &                 # ends when its standard input closes
$B ctl --data-dir $D app.info
$B ctl --data-dir $D commands.execute --command plugins.enable    # control.person-only, exit 1
$B ctl --data-dir $D commands.execute --help
$B ctl --data-dir $D mcp                              # U2 on the standard streams

cargo build -p webcyclone-stage5-gpui-host-probe
python3 -I scripts/idle.py $CARGO_TARGET_DIR/debug/webcyclone-probe-gpui 60
```

A real client without touching its settings: a file of MCP servers in a temporary directory and

```sh
claude -p --model haiku --strict-mcp-config --mcp-config ./mcp.json --setting-sources "" \
  --settings '{"disableAllHooks": true}' --no-session-persistence --tools "" \
  --allowedTools "mcp__webcyclone__*" --max-budget-usd 0.10 --output-format stream-json --verbose "…"
```

with `{"mcpServers": {"webcyclone": {"type": "stdio", "command": "<B>", "args": ["ctl", "--data-dir", "<D>", "mcp"]}}}`.
