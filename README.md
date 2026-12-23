# WebCyclone

A lightweight desktop IDE for JavaScript and TypeScript, written in Rust on GPUI.

WebCyclone is an early preview: it is under active development, and things will change. Today it is built and
tested on macOS on Apple Silicon only.

## What is in it

- An editor for JavaScript and TypeScript with the TypeScript 7 language server: completion, hover, signatures,
  go to definition, find usages, rename, diagnostics.
- Project tree with a menu of the right button — new, cut, copy, paste, rename, delete to the Trash (macOS 15 or
  newer), reveal in Finder, open in the terminal —, Search Everywhere and Find in Files.
- Git: changes, commit, branches, log, diff, stash, and blame: in a column and after the line of the caret.
- A dark and a light theme. The fonts Inter and JetBrains Mono come with the application.
- A terminal with the shell of the user in tabs; Cmd+click on a path in the output of a program opens the file
  at its line.
- Plugins written in JavaScript or TypeScript. They run in a sandbox (QuickJS inside WebAssembly) and get only
  the permissions a person grants them.
- A frozen plugin whose own code is slow can get a version in Rust: Port Plugin to Rust gives an agent the task,
  and WebCyclone compiles the agent's sources offline, in the sandbox of the system. The TypeScript stays as it is:
  a port must repeat every recording of the plugin's calls before it may run in its place, and when the version in
  Rust fails in its work WebCyclone goes back to the TypeScript by itself and says why. The compiler of Rust is
  not a part of WebCyclone: it is downloaded once (138 MB) and only when you allow it.
- A control API for AI agents, as a command line (`webcyclone ctl`) and as an MCP server: an agent reads the
  IDE, writes plugins, checks them, and every change it makes can be rolled back.

## Install

One command in a terminal downloads the newest release and puts `WebCyclone.app` into `/Applications`, or into
`~/Applications` when `/Applications` cannot be written:

```sh
curl -fsSL https://raw.githubusercontent.com/meyermax/webcyclone/main/scripts/get-macos.sh | sh
```

It asks for no administrator rights and compares the download with the SHA-256 GitHub names for the file. What
else it can do — another directory, a release by its name — is said at the top of
[`scripts/get-macos.sh`](scripts/get-macos.sh).

Or by hand: download the disk image from [Releases](https://github.com/meyermax/webcyclone/releases), open it
and drag WebCyclone to Applications. The application is signed ad hoc and is not notarized by Apple, so macOS
does not open it by a double click after a download with a browser. Allow it once: open it, then go to System
Settings → Privacy & Security and press "Open Anyway".

Requirements: a Mac with Apple Silicon. Built and tested on macOS 27; older versions of macOS were not tested.

## Use

```sh
open -a WebCyclone /path/to/project
```

or start it from Finder and choose Open Project. The settings of a person are in
`~/Library/Application Support/webcyclone/settings.toml`.

In a project you trust WebCyclone runs the TypeScript 7 of the project's `node_modules`; in any other project
it uses a pinned version that it offers to download.

## Build from source

The Rust toolchain is pinned in `rust-toolchain.toml`.

```sh
sh scripts/install-macos.sh ~/Applications    # builds the release binary and installs WebCyclone.app
sh scripts/ci.sh                              # every check a change has to pass
sh scripts/ci.sh --quick                      # the format, Clippy and the tests, while you work
```

## Plugins and agents

- [`docs/agent/README.md`](docs/agent/README.md) — what an agent can do with a running WebCyclone and how.
- [`plugin-sdk/`](plugin-sdk/) — the SDK of plugins: a template, the declarations of the API, examples in
  [`plugins/examples/`](plugins/examples/). Its guide is in Russian.
- [`docs/decisions/`](docs/decisions/) — the records of the design decisions, in Russian.

## License

WebCyclone is under the [Apache License 2.0](LICENSE). The licenses of everything it is built from are in
[`NOTICE`](NOTICE) and [`THIRD_PARTY_LICENSES.md`](THIRD_PARTY_LICENSES.md); they travel in the disk image and
inside the application too.
