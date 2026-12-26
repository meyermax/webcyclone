# WebCyclone

A lightweight desktop IDE for JavaScript and TypeScript, written in Rust. Its window is drawn by
[Rune](https://github.com/anomalyco/rune), without a browser inside.

WebCyclone is an early preview: it is under active development, and things will change. Today it is built and
tested on macOS on Apple Silicon only.

**[`GUIDE.md`](GUIDE.md)** is the guide for a person, in Russian: where things are for those who come from WebStorm, the
keys, [what goes over the network and when](GUIDE.md#что-программа-отправляет-в-сеть), and what is not there yet.

## What is in it

- **Editor.** Completion, documentation, signatures, problems and their fixes with the TypeScript 7 language server; the
  refactorings of a TypeScript project, Prettier, ESLint and Stylelint of the project, live templates, several carets.
  JSON and YAML have schemas, Markdown has a preview, and many more kinds of files have colors.
- **Navigation.** Search Everywhere, Find in Files with replacing, usages, hierarchies, Structure, bookmarks, TODO.
- **Git.** Commits of a part of a file, changelists and a shelf, Push Commits, a log with rebasing, a merge in three
  columns, blame, worktrees, several repositories in one project. Merge requests of GitLab and GitHub, tasks of Jira and
  the findings of SonarQube once you log in.
- **Running.** Run configurations, a debugger of Node.js, the tests of Jest, Vitest, Mocha, `node --test` and Playwright,
  coverage, a terminal in tabs, an HTTP client, Docker.
- **Agents.** Claude Code and other agents work beside the code, and what they changed can be looked at and rolled back.
  A control API, as a command line (`webcyclone ctl`) and as an MCP server, lets an agent read the IDE and write plugins.
- **Plugins** in JavaScript or TypeScript. They run in a sandbox (QuickJS inside WebAssembly) and get only the
  permissions a person grants them. A frozen plugin whose own code is slow can get a version in Rust, which must repeat
  every recording of the plugin's calls before it may run. The compiler of Rust is not a part of WebCyclone: it is
  downloaded once (138 MB) and only when you allow it.

Nothing of a project runs until you trust the project.

## Install

The releases so far are older than this page: they have another window and less in them. What is written here is in a
[build from source](#build-from-source) until the next one.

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

or start it from Finder and choose Open Project. WebCyclone → Create Command-Line Launcher makes the command
`webcyclone`: `webcyclone src/app.ts:12` opens a file at its line.

The settings of a person are in `~/Library/Application Support/webcyclone/settings.toml`, the ones of a project in its
`.webcyclone/settings.toml`.

In a project you trust WebCyclone runs the TypeScript 7 of the project's `node_modules`; in any other project
it uses a pinned version that it offers to download.

## Build from source

The Rust toolchain is pinned in `rust-toolchain.toml`. Cargo fetches Rune by the revision that `Cargo.toml` names.

```sh
sh scripts/install-macos.sh ~/Applications    # builds the release binary and installs WebCyclone.app
sh scripts/ci.sh                              # every check a change has to pass
sh scripts/ci.sh --quick                      # the format, Clippy and the tests, while you work
```

`install-macos.sh` without a directory installs into `/Applications`. `ci.sh` needs `cargo-deny`, `cargo-about` and
`cargo-nextest`; which versions, is said at its top. `WEBCYCLONE_OFFLINE=1` runs it without the network. A disk image for
other people is made by `scripts/package-macos.sh`, after the benchmark is within its limits.

## Where things are

- [`docs/decisions/`](docs/decisions/) — why things are as they are: a record for each decision, in Russian.
- [`docs/plans/`](docs/plans/) — the stages of the work and their reports, in Russian: what is done, what is not and
  what was not checked. The last stage is [`docs/plans/stage-e/`](docs/plans/stage-e/).
- [`crates/`](crates/) — `core` knows no window, `ui` draws it, `app` is the program, `builtin` has the plugins that
  come with it.

## Plugins and agents

- [`docs/agent/README.md`](docs/agent/README.md) — what an agent can do with a running WebCyclone and how.
- [`plugin-sdk/`](plugin-sdk/) — the SDK of plugins: a template, the declarations of the API, examples in
  [`plugins/examples/`](plugins/examples/). Its guide is in Russian.
- [`crates/plugin_api/GUIDE.md`](crates/plugin_api/GUIDE.md) — the reference of the contract of plugins, in Russian.

## License

WebCyclone is under the [Apache License 2.0](LICENSE). The licenses of everything it is built from are in
[`NOTICE`](NOTICE) and [`THIRD_PARTY_LICENSES.md`](THIRD_PARTY_LICENSES.md); they travel in the disk image and
inside the application too.
