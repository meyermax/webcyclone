The three plugins of the specification of stage 4, as the guide (`crates/plugin_api/GUIDE.md`, "Сторонний плагин:
папка и `plugin.toml`") writes them: a command, a tool window with a list, a diagnostic with a quick fix. The
tests of the reader of `plugin.toml` read and register them (PL-2). They are test data of the host; the examples of
the SDK, with their code and tests, are `plugins/examples` (docs/decisions/0082).
