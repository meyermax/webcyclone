//! The third-party plugins of the measures of stage 4 (docs/decisions/0083): the three examples of the SDK, the plugin
//! of the tests that loops at each edit, a plugin with the grammar of a language, and many small plugins written
//! here. Each set goes into the folder of the global plugins of a directory of the user of its own; what the
//! examples ask for is granted there, as a person's answer (docs/decisions/0078), so nothing asks on the screen.

use std::{
    fmt::Write as _,
    fs, io,
    path::{Path, PathBuf},
};

/// The folder of the global plugins in a directory of the user.
pub const FOLDER: &str = "plugins";

/// The examples of the SDK (docs/decisions/0082), in the repository.
pub const EXAMPLES_FOLDER: &str = "plugins/examples";

/// Their ids, which are the names of their folders.
pub const EXAMPLES: [&str; 3] = ["acme.hello", "acme.no-console", "acme.todo"];

/// The command of an example that wakes it: Say Hello shows a notification and counts in the store of the plugin.
pub const FIRST_COMMAND: &str = "acme.hello.greet";

/// What the examples ask for in their `[permissions]`, as `Permission` of the core writes it into the file of the
/// answers (`crates/core/src/permissions/model.rs`).
pub const GRANTED: [(&str, &[&str]); 2] = [
    (
        "acme.no-console",
        &["files.read:project", "files.write:project"],
    ),
    ("acme.todo", &["files.read:project"]),
];

/// The file of the answers of a person in the data directory, which is the directory of the user when
/// `WEBCYCLONE_CONFIG_DIR` names it (`core::GRANTS_FILE`).
pub const GRANTS_FILE: &str = "plugin-permissions.toml";

/// Where the host keeps the engine and the converter that wasmtime compiled (`Paths::plugin_cache`).
pub const CACHE: &str = "plugin-cache";

/// The plugin of the tests of the application that loops for ever in the handler of each change of a document (PL-16,
/// AR-4): a limit of 50 ms stops each call.
pub const LOOPING: &str = "acme.endless";
pub const LOOPING_FOLDER: &str = "crates/app/tests/application/plugins/acme.endless";

/// What the copy of [`LOOPING`] asks for besides: the host tells a plugin only about the documents it may read (PL-14),
/// and the plugin of the tests asks for nothing, so its handler would never see a change (docs/decisions/0083).
const LOOPING_ASKS: &str = "\n# Added by the benchmark: a plugin hears about the changes of the documents it may read only (PL-14).\n\
                            [permissions]\nfiles = { read = [\"project\"] }\n";

/// What the copy of [`LOOPING`] is granted.
const LOOPING_GRANTED: [(&str, &[&str]); 1] = [(LOOPING, &["files.read:project"])];

/// The plugin of the language JSON Lines (`.jsonl`) with the grammar of JSON in WASM that the tests of the host run
/// (built by the SDK), and the query of gpui-kit for JSON, as the station of the grammars measured
/// (`crates/app/examples/plugin_grammar`, docs/decisions/0080).
pub const GRAMMAR: &str = "acme.lines";
pub const GRAMMAR_MODULE: &str = "crates/plugin_host/tests/grammars/json.wasm";
pub const GRAMMAR_QUERY: &str =
    "third_party/gpui-component/src/highlighter/languages/json/highlights.scm";

/// How many small plugins there are; the measures wake some of them ([`WOKEN`]).
pub const SMALL: usize = 50;

/// How many of the small plugins are woken for the memory, each in launches of its own; none woken is the base.
pub const WOKEN: [usize; 3] = [1, 10, 50];

/// The id of a small plugin: `bench.plugin-07`.
pub fn small(number: usize) -> String {
    format!("bench.plugin-{number:02}")
}

/// Its command that only writes a line of its log.
pub fn answer(number: usize) -> String {
    format!("{}.answer", small(number))
}

/// Its command that shows its `VERSION` in a notification: what `--benchmark reload:…` waits for.
pub fn version(number: usize) -> String {
    format!("{}.version", small(number))
}

/// `wake:…` of the first `count` small plugins, in their order.
pub fn wake(count: usize) -> String {
    let commands: Vec<String> = (1..=count).map(answer).collect();
    format!("wake:{}", commands.join(","))
}

/// `plugins:COUNT:` before `scenario`: the application waits for COUNT plugins to be registered first.
pub fn registered(count: usize, scenario: &str) -> String {
    format!("plugins:{count}:{scenario}")
}

/// The examples into the folder of the plugins of `config`, as the repository has them, and what they ask for granted.
pub fn write_examples(config: &Path, repository: &Path) -> io::Result<()> {
    for id in EXAMPLES {
        let from = repository.join(EXAMPLES_FOLDER).join(id);
        copy_folder(&from, &config.join(FOLDER).join(id))?;
    }
    fs::write(config.join(GRANTS_FILE), grants(&GRANTED))
}

/// The file of the answers of a person that grants plugins what they ask for, in the place of the global plugins.
fn grants(plugins: &[(&str, &[&str])]) -> String {
    let mut text = String::from("format = 1\n");
    for (id, granted) in plugins {
        let granted: Vec<String> = granted.iter().map(|line| format!("\"{line}\"")).collect();
        let _ = write!(
            text,
            "\n[[plugin]]\nid = \"{id}\"\nplace = \"global\"\ngranted = [{}]\n",
            granted.join(", ")
        );
    }
    text
}

/// The plugin that loops, from the tests of the application, allowed to read the files of the project: its handler hears
/// about each edit.
pub fn write_looping(config: &Path, repository: &Path) -> io::Result<()> {
    let to = config.join(FOLDER).join(LOOPING);
    copy_folder(&repository.join(LOOPING_FOLDER), &to)?;
    let manifest = to.join("plugin.toml");
    let mut text = fs::read_to_string(&manifest)?;
    if text.contains("[permissions]") {
        return Err(io::Error::other(format!(
            "{} asks for permissions of its own now: write what it is granted here",
            manifest.display()
        )));
    }
    text.push_str(LOOPING_ASKS);
    fs::write(&manifest, text)?;
    fs::write(config.join(GRANTS_FILE), grants(&LOOPING_GRANTED))
}

/// The plugin with the grammar of JSON Lines: a manifest, its texts, the module and the queries.
pub fn write_grammar(config: &Path, repository: &Path) -> io::Result<()> {
    let folder = config.join(FOLDER).join(GRAMMAR);
    fs::create_dir_all(folder.join("grammar"))?;
    fs::create_dir_all(folder.join("strings"))?;
    fs::copy(
        repository.join(GRAMMAR_MODULE),
        folder.join("grammar/json.wasm"),
    )?;
    fs::copy(
        repository.join(GRAMMAR_QUERY),
        folder.join("grammar/highlights.scm"),
    )?;
    fs::write(
        folder.join("grammar/folds.scm"),
        "(object) @fold\n(array) @fold\n",
    )?;
    let manifest = format!(
        "id = \"{GRAMMAR}\"\nname-key = \"name\"\nversion = \"1.0.0\"\napi-version = \"0.4.0\"\n\n\
         [[language]]\nid = \"jsonl\"\nname-key = \"language\"\nextensions = [\"jsonl\"]\n\
         brackets = [{{ open = \"[\", close = \"]\" }}, {{ open = \"{{\", close = \"}}\" }}]\n\
         auto-closing = [{{ open = \"\\\"\", close = \"\\\"\" }}]\n\
         grammar = {{ module = \"grammar/json.wasm\", highlights = \"grammar/highlights.scm\", \
         folds = \"grammar/folds.scm\" }}\n"
    );
    fs::write(folder.join("plugin.toml"), manifest)?;
    fs::write(
        folder.join("strings/en.toml"),
        "name = \"JSON Lines\"\nlanguage = \"JSON Lines\"\n",
    )
}

/// [`SMALL`] small plugins of TypeScript: two modules each, the entry and [`VERSION_FILE`].
pub fn write_small(config: &Path) -> io::Result<()> {
    for number in 1..=SMALL {
        write_small_plugin(&config.join(FOLDER).join(small(number)), number)?;
    }
    Ok(())
}

/// The module of the version of a small plugin, which `--benchmark reload:…` writes again: `webcyclone_app::VERSION_FILE`.
pub const VERSION_FILE: &str = "src/version.ts";

fn write_small_plugin(folder: &Path, number: usize) -> io::Result<()> {
    let id = small(number);
    fs::create_dir_all(folder.join("src"))?;
    fs::create_dir_all(folder.join("strings"))?;
    let manifest = format!(
        "id = \"{id}\"\nname-key = \"name\"\nversion = \"1.0.0\"\napi-version = \"0.4.0\"\n\
         implementation = \"ts\"\nmain = \"src/main.ts\"\n\n\
         [[command]]\nid = \"{id}.answer\"\ntitle-key = \"answer\"\n\n\
         [[command]]\nid = \"{id}.version\"\ntitle-key = \"version\"\n\n\
         [[notification]]\nid = \"{id}.version\"\nseverity = \"information\"\ntext-key = \"said\"\n"
    );
    fs::write(folder.join("plugin.toml"), manifest)?;
    let strings = format!(
        "name = \"Plugin {number:02} of the Benchmark\"\nanswer = \"Answer\"\nversion = \"Show the Version\"\n\
         said = \"Plugin {number:02}: %{{version}}.\"\n"
    );
    fs::write(folder.join("strings/en.toml"), strings)?;
    fs::write(
        folder.join(VERSION_FILE),
        "export const VERSION = \"version 0\";\n",
    )?;
    let main = format!(
        "// A small plugin of the benchmark (docs/decisions/0083): `answer` only writes into its log, `version` shows the\n\
         // version of its other module, which the benchmark writes again.\n\
         import {{ notifications, type Plugin }} from \"webcyclone:plugin\";\n\
         import {{ VERSION }} from \"./version.ts\";\n\n\
         let answers = 0;\n\n\
         export default {{\n  commandHandler: {{\n    run(command: string): void {{\n      \
         if (command === \"{id}.version\") {{\n        \
         notifications.show(\"{id}.version\", [{{ name: \"version\", value: VERSION }}]);\n        return;\n      }}\n      \
         answers += 1;\n      console.log(`answer ${{answers}}`);\n    }},\n  }},\n}} satisfies Plugin;\n"
    );
    fs::write(folder.join("src/main.ts"), main)
}

/// Copies a folder as a user who installs a plugin does.
fn copy_folder(from: &Path, to: &Path) -> io::Result<()> {
    fs::create_dir_all(to)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let target: PathBuf = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_folder(&entry.path(), &target)?;
        } else {
            fs::copy(entry.path(), &target)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn repository() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..")
    }

    /// What the file of the answers grants must be what the examples ask for: a plugin that asks for more waits for
    /// a person, and the benchmark stops (`--benchmark plugins:…`).
    #[test]
    fn pl15_the_examples_are_granted_what_they_ask_for() {
        let asks = |id: &str| {
            let manifest = repository()
                .join(EXAMPLES_FOLDER)
                .join(id)
                .join("plugin.toml");
            let manifest = fs::read_to_string(manifest).unwrap();
            let permissions = manifest.lines().filter(|line| line.starts_with("files = "));
            permissions.map(str::to_owned).collect::<Vec<_>>()
        };
        assert_eq!(asks("acme.hello"), [""; 0]);
        assert_eq!(
            asks("acme.no-console"),
            ["files = { read = [\"project\"], write = [\"project\"] }"]
        );
        assert_eq!(asks("acme.todo"), ["files = { read = [\"project\"] }"]);
        let names: Vec<&str> = GRANTED.iter().map(|(id, _)| *id).collect();
        assert!(names.iter().all(|id| EXAMPLES.contains(id)));
        assert_eq!(
            grants(&GRANTED),
            "format = 1\n\n[[plugin]]\nid = \"acme.no-console\"\nplace = \"global\"\n\
             granted = [\"files.read:project\", \"files.write:project\"]\n\n\
             [[plugin]]\nid = \"acme.todo\"\nplace = \"global\"\ngranted = [\"files.read:project\"]\n"
        );
    }

    /// PL-3, PL-11, PL-16: each set of plugins is in a folder of its own, made of the files of the repository.
    #[test]
    fn pl3_every_plugin_of_the_measures_is_written_whole() {
        let config = tempfile::tempdir().unwrap();
        let config = config.path();
        write_examples(config, &repository()).unwrap();
        write_looping(config, &repository()).unwrap();
        write_grammar(config, &repository()).unwrap();
        write_small(config).unwrap();
        let folder = config.join(FOLDER);
        for id in EXAMPLES.into_iter().chain([LOOPING, GRAMMAR]) {
            assert!(folder.join(id).join("plugin.toml").is_file(), "{id}");
        }
        assert!(folder.join("acme.todo/src/scan.ts").is_file());
        assert!(folder.join(LOOPING).join("src/main.ts").is_file());
        // PL-14: the plugin that loops may read the project, so its handler hears about each edit.
        let looping = fs::read_to_string(folder.join(LOOPING).join("plugin.toml")).unwrap();
        assert!(
            looping.ends_with("[permissions]\nfiles = { read = [\"project\"] }\n"),
            "{looping}"
        );
        let granted = fs::read_to_string(config.join(GRANTS_FILE)).unwrap();
        assert!(
            granted.contains(
                "id = \"acme.endless\"\nplace = \"global\"\ngranted = [\"files.read:project\"]"
            ),
            "{granted}"
        );
        let module = fs::metadata(folder.join(GRAMMAR).join("grammar/json.wasm")).unwrap();
        assert!(module.len() > 100_000, "{module:?}");
        assert!(config.join(GRANTS_FILE).is_file());
        let mut names: Vec<String> = fs::read_dir(&folder)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .filter(|name| name.starts_with("bench."))
            .collect();
        names.sort();
        assert_eq!(names.len(), SMALL);
        assert_eq!(names[6], "bench.plugin-07");
        let plugin = folder.join("bench.plugin-07");
        let main = fs::read_to_string(plugin.join("src/main.ts")).unwrap();
        assert!(
            main.contains("import { VERSION } from \"./version.ts\";"),
            "{main}"
        );
        assert!(main.contains("\"bench.plugin-07.version\""), "{main}");
        let manifest = fs::read_to_string(plugin.join("plugin.toml")).unwrap();
        for id in [answer(7), version(7)] {
            assert!(manifest.contains(&format!("id = \"{id}\"")), "{manifest}");
        }
        assert_eq!(
            fs::read_to_string(plugin.join(VERSION_FILE)).unwrap(),
            "export const VERSION = \"version 0\";\n"
        );
    }

    #[test]
    fn qa1_the_scenarios_of_the_plugins_name_their_commands() {
        assert_eq!(wake(1), "wake:bench.plugin-01.answer");
        assert_eq!(
            registered(50, &wake(3)),
            "plugins:50:wake:bench.plugin-01.answer,bench.plugin-02.answer,bench.plugin-03.answer"
        );
        assert!(WOKEN.iter().all(|count| *count <= SMALL));
        assert!(FIRST_COMMAND.starts_with(EXAMPLES[0]));
    }
}
