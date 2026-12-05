//! The grammars of the languages of plugins in the application (PL-11, PL-16, AR-4, SEC-2, REL-1, UI-5,
//! docs/decisions/0080): a folder of a plugin with `plugin.toml`, the module of its grammar built by the SDK (the
//! modules of `crates/plugin_host/tests/grammars`), its queries and its language server; the grammar runs in the
//! host of plugins on threads of its own, so these tests let the executor wait for them (`allow_parking`) and
//! look again until it is done. The colours are compared with the ones of the same grammar run natively by
//! gpui-kit, with the theme of the window.

use std::{
    ops::Range,
    path::{Path, PathBuf},
    time::Duration,
};

use gpui_kit::{
    HighlightStyle, TestAppContext,
    base::input::HighlightStyleResolver,
    component::{
        highlighter::{GrammarConfig, HighlightTheme, LanguageRegistry, SyntaxHighlighter},
        input::{InputHighlighter, Rope},
    },
};
use webcyclone_core::api::commands::Argument;
use webcyclone_plugin_host::lifecycle::PluginState;

use crate::support::{Profile, Running};

/// The engine, the converter and the grammars compiled once for the tests of a run.
fn cache() -> PathBuf {
    PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("plugin-lifecycle-cache")
}

/// A module of the tests of the host of plugins, built by `plugin-sdk/build-grammar.sh`.
fn module(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("../plugin_host/tests/grammars/{name}.wasm"))
}

/// A plugin of one language with a grammar.
struct LanguagePlugin<'a> {
    id: &'a str,
    language: &'a str,
    extension: &'a str,
    module: &'a str,
    highlights: &'a str,
    folds: Option<&'a str>,
    /// A script of `sh` in the folder of the plugin, its language server (`place = "plugin"`).
    server: Option<String>,
}

impl LanguagePlugin<'_> {
    fn write(&self, folder: &Path) -> PathBuf {
        let plugin = folder.join(self.id);
        std::fs::create_dir_all(plugin.join("grammar")).unwrap();
        std::fs::create_dir_all(plugin.join("strings")).unwrap();
        std::fs::copy(module(self.module), plugin.join("grammar/module.wasm")).unwrap();
        std::fs::write(plugin.join("grammar/highlights.scm"), self.highlights).unwrap();
        let folds = match self.folds {
            Some(folds) => {
                std::fs::write(plugin.join("grammar/folds.scm"), folds).unwrap();
                ", folds = \"grammar/folds.scm\""
            }
            None => "",
        };
        let (id, language, extension) = (self.id, self.language, self.extension);
        let mut manifest = format!(
            "id = \"{id}\"\nname-key = \"name\"\nversion = \"0.1.0\"\napi-version = \"0.4.0\"\n\n\
             [[language]]\nid = \"{language}\"\nname-key = \"language\"\nextensions = [\"{extension}\"]\n\
             brackets = [{{ open = \"[\", close = \"]\" }}, {{ open = \"{{\", close = \"}}\" }}]\n\
             grammar = {{ module = \"grammar/module.wasm\", highlights = \"grammar/highlights.scm\"{folds} }}\n"
        );
        if let Some(script) = &self.server {
            manifest.push_str(&format!(
                "\n[[language-server]]\nid = \"{id}.server\"\ntitle-key = \"server\"\nlanguages = [\"{language}\"]\n\
                 program = {{ command = {{ program = \"server.sh\", place = \"plugin\" }} }}\n\n\
                 [permissions]\nprocesses = [\"server.sh\"]\n"
            ));
            let server = plugin.join("server.sh");
            std::fs::write(&server, format!("#!/bin/sh\n{script}\n")).unwrap();
            use std::os::unix::fs::PermissionsExt as _;
            std::fs::set_permissions(&server, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        std::fs::write(plugin.join("plugin.toml"), manifest).unwrap();
        let strings = "name = \"Lines\"\nlanguage = \"Lines\"\nserver = \"Lines Server\"\n";
        std::fs::write(plugin.join("strings/en.toml"), strings).unwrap();
        plugin
    }
}

/// The query of gpui-kit for a built-in language: the plugin uses the very same one.
fn query_of(language: &str) -> String {
    let config = LanguageRegistry::singleton()
        .language(language)
        .expect("a built-in language");
    config.highlights.to_string()
}

/// Settles until `done`, with the threads of the host working meanwhile; at most a minute and a half: a debug
/// build compiles a module of a megabyte in seconds the first time.
fn settle_until(running: &Running, what: &str, done: impl Fn(&Running) -> bool) {
    for _ in 0..9000 {
        if done(running) {
            return;
        }
        running.settle();
        std::thread::sleep(Duration::from_millis(10));
    }
    let notifications = running.app.services.notifications.shown("en").into_iter();
    let notifications: Vec<String> = notifications.map(|shown| shown.text).collect();
    let items = running.app.services.status_items.items("en").into_iter();
    let items: Vec<String> = items.map(|item| item.text).collect();
    panic!(
        "not in time: {what}; {:?} {:?}; notifications {notifications:?}; status {items:?}",
        running.app.plugins.statuses(),
        running.messages()
    );
}

/// The application with the plugins of the profile; what they ask for is granted, as a person would (PL-15).
fn start(profile: &std::rc::Rc<Profile>, cx: &mut TestAppContext) -> Running {
    let mut startup = profile.startup();
    startup.plugins.cache = Some(cache());
    startup.plugins.decision = Some(std::sync::Arc::new(
        webcyclone_plugin_host::lifecycle::GrantAsked,
    ));
    let running = profile.start_with(startup, cx);
    running.cx.borrow().executor().allow_parking();
    running
}

fn registered(running: &Running, id: &str) {
    settle_until(running, &format!("{id} registered"), |running| {
        let statuses = running.app.plugins.statuses();
        statuses
            .iter()
            .any(|status| status.id == id && status.state == PluginState::Registered)
    });
}

fn language_of(running: &Running, path: &str) -> String {
    let tab = running.tab(path).expect("open");
    running
        .cx
        .borrow()
        .read(|cx| tab.read(cx).document().read(cx).language().to_owned())
}

/// The styles of the highlighter of a document, with the resolver given; `None` without a highlighter.
fn styles_of(
    running: &Running,
    path: &str,
    resolver: &dyn HighlightStyleResolver,
) -> Option<Vec<(Range<usize>, HighlightStyle)>> {
    let tab = running.tab(path)?;
    running.cx.borrow().read(|cx| {
        let editor = tab.read(cx).editor().read(cx);
        let length = editor.text().len();
        editor.read_highlighter(|highlighter: &dyn InputHighlighter| {
            highlighter.styles(&(0..length), resolver)
        })
    })
}

/// Selects a range of the editor of a document.
fn select(running: &Running, path: &str, range: Range<usize>) {
    let tab = running.tab(path).expect("open");
    running.update(|_, cx| {
        let editor = tab.read(cx).editor().clone();
        editor.update(cx, |editor, cx| editor.set_selected_range(range, cx));
    });
    running.settle();
}

fn text_of(running: &Running, path: &str) -> String {
    let tab = running.tab(path).expect("open");
    running
        .cx
        .borrow()
        .read(|cx| tab.read(cx).editor().read(cx).text().to_string())
}

fn is_coloured(running: &Running, path: &str) -> bool {
    let theme = running.theme().highlight_theme.clone();
    styles_of(running, path, &*theme)
        .is_some_and(|styles| styles.iter().any(|(_, style)| style.color.is_some()))
}

/// The styles of the same text by the native highlighter of gpui-kit for `language`.
fn native(
    language: &str,
    text: &str,
    resolver: &dyn HighlightStyleResolver,
) -> Vec<(Range<usize>, HighlightStyle)> {
    let mut highlighter = SyntaxHighlighter::new(language);
    highlighter.update(None, &Rope::from(text), None);
    highlighter.styles(&(0..text.len()), resolver)
}

/// The style of every byte, as runs: neighbours with the same style joined, so two highlighters that split the
/// runs differently but colour the same compare equal.
fn normalized(styles: &[(Range<usize>, HighlightStyle)]) -> Vec<(Range<usize>, HighlightStyle)> {
    let mut joined: Vec<(Range<usize>, HighlightStyle)> = Vec::new();
    for (range, style) in styles {
        if range.is_empty() {
            continue;
        }
        match joined.last_mut() {
            Some((last, was)) if last.end == range.start && was == style => last.end = range.end,
            _ => joined.push((range.clone(), *style)),
        }
    }
    joined
}

/// Where the styles differ first, to read in a failure.
fn first_difference(
    ours: &[(Range<usize>, HighlightStyle)],
    theirs: &[(Range<usize>, HighlightStyle)],
) -> String {
    let at = ours.iter().zip(theirs).position(|(a, b)| a != b);
    match at {
        Some(at) => format!("run {at}: ours {:?}, native {:?}", ours[at], theirs[at]),
        None => format!("{} runs and {} runs", ours.len(), theirs.len()),
    }
}

/// The colours of the document are the native ones of `language` with both themes.
fn coloured_as_natively(running: &Running, path: &str, language: &str) {
    let text = text_of(running, path);
    for theme in [
        HighlightTheme::default_light(),
        HighlightTheme::default_dark(),
        running.theme().highlight_theme,
    ] {
        let ours = normalized(&styles_of(running, path, &*theme).expect("a highlighter"));
        let theirs = normalized(&native(language, &text, &*theme));
        assert!(
            ours == theirs,
            "{path}: {}",
            first_difference(&ours, &theirs)
        );
    }
}

/// JSON Lines: values one a line, thousands of lines.
fn lines_of_json(count: usize) -> String {
    let mut text = String::new();
    for n in 0..count {
        text.push_str(&format!(
            "{{\"id\": {n}, \"name\": \"item {n} \\u00e9\", \"tags\": [\"a\", \"b\"], \"price\": -{n}.5e2, \"ok\": true, \"none\": null}}\n"
        ));
    }
    text
}

/// A server in `sh` that says hello and what is wrong with a file, then reads what it is told.
fn server(root: &Path, file: &str) -> String {
    let framed = |body: &str| format!("Content-Length: {}\\r\\n\\r\\n{body}", body.len());
    let hello = r#"{"jsonrpc":"2.0","id":1,"result":{"capabilities":{"textDocumentSync":1},"serverInfo":{"name":"lines","version":"1.0"}}}"#;
    let uri = format!("file://{}/{file}", root.display());
    let diagnostics = format!(
        r#"{{"jsonrpc":"2.0","method":"textDocument/publishDiagnostics","params":{{"uri":"{uri}","diagnostics":[{{"range":{{"start":{{"line":0,"character":0}},"end":{{"line":0,"character":1}}}},"severity":2,"message":"A server in the folder of the plugin","source":"lines"}}]}}}}"#
    );
    format!(
        "printf '{}'; printf '{}'; exec cat > /dev/null",
        framed(hello),
        framed(&diagnostics)
    )
}

/// PL-11: a folder of a plugin with `plugin.toml` — a language with its grammar and a language server whose
/// program is in the folder — works in the window: the file is in the language, coloured by the grammar as the
/// same grammar colours it natively, and the server of the folder says what is wrong with it. The files of a
/// grammar that are not in the folder are an error at the line of the language.
#[gpui_kit::test]
fn pl11_a_folder_of_a_plugin_with_a_language_its_grammar_and_its_server_works(
    cx: &mut TestAppContext,
) {
    let profile = Profile::new();
    let root = profile.project().canonicalize().unwrap();
    std::fs::write(root.join("data.jsonl"), lines_of_json(20)).unwrap();
    LanguagePlugin {
        id: "acme.lines",
        language: "jsonl",
        extension: "jsonl",
        module: "json",
        highlights: &query_of("json"),
        folds: None,
        server: Some(server(&root, "data.jsonl")),
    }
    .write(&profile.plugins());
    // A plugin whose grammar is not where its manifest says.
    let broken = LanguagePlugin {
        id: "acme.broken",
        language: "broken",
        extension: "broken",
        module: "json",
        highlights: "(string) @string",
        folds: None,
        server: None,
    }
    .write(&profile.plugins());
    std::fs::remove_file(broken.join("grammar/module.wasm")).unwrap();

    let running = start(&profile, cx);
    registered(&running, "acme.lines");
    let failed = running
        .app
        .plugins
        .statuses()
        .into_iter()
        .find(|status| status.id == "acme.broken");
    let Some(PluginState::Failed(error)) = failed.map(|status| status.state) else {
        panic!("{:?}", running.app.plugins.statuses());
    };
    assert_eq!(error.code, "languages.invalid-grammar");
    assert!(
        error.message.contains("grammar/module.wasm"),
        "{}",
        error.message
    );
    let source = error.source.expect("a place in plugin.toml");
    assert_eq!(
        (source.path.as_str(), source.position.line),
        ("plugin.toml", 5),
        "the line of [[language]]"
    );

    // A third-party plugin runs its server only in a trusted project (docs/decisions/0084).
    running.app.trust.set(true);
    running.open_file("data.jsonl");
    assert_eq!(language_of(&running, "data.jsonl"), "jsonl");
    settle_until(&running, "the colours of the grammar", |running| {
        is_coloured(running, "data.jsonl")
    });
    coloured_as_natively(&running, "data.jsonl", "json");
    settle_until(
        &running,
        "the server of the folder of the plugin",
        |running| {
            let published = running.app.services.diagnostics.of("data.jsonl");
            published
                .iter()
                .any(|published| !published.diagnostics.is_empty())
        },
    );
    let published = running.app.services.diagnostics.of("data.jsonl");
    assert_eq!(
        published[0].diagnostics[0].message,
        "A server in the folder of the plugin"
    );
}

/// PL-11, UI-5: a file of thousands of lines in a language of a plugin is coloured as the same grammar colours it
/// natively, with the theme of the window and with each theme; an edit in its middle colours it again, the same
/// as natively.
#[gpui_kit::test]
fn pl11_ui5_a_large_file_is_coloured_as_the_grammar_colours_it_natively(cx: &mut TestAppContext) {
    let profile = Profile::new();
    let root = profile.project().canonicalize().unwrap();
    std::fs::write(root.join("big.jsonl"), lines_of_json(4000)).unwrap();
    LanguagePlugin {
        id: "acme.lines",
        language: "jsonl",
        extension: "jsonl",
        module: "json",
        highlights: &query_of("json"),
        folds: Some("(object) @fold\n(array) @fold\n"),
        server: None,
    }
    .write(&profile.plugins());
    let running = start(&profile, cx);
    registered(&running, "acme.lines");
    running.open_file("big.jsonl");
    settle_until(&running, "the colours of the grammar", |running| {
        is_coloured(running, "big.jsonl")
    });
    coloured_as_natively(&running, "big.jsonl", "json");

    // In the middle: a quote opens a string to the next one, the colours of the line change.
    let text = text_of(&running, "big.jsonl");
    let at = text.find("\"item 2000").unwrap();
    select(&running, "big.jsonl", at..at);
    running.type_text("\"");
    let edited = text_of(&running, "big.jsonl");
    assert_eq!(edited.len(), text.len() + 1, "typed at once");
    let theme = running.theme().highlight_theme.clone();
    settle_until(&running, "the colours after the edit", |running| {
        let ours = normalized(&styles_of(running, "big.jsonl", &*theme).unwrap_or_default());
        ours == normalized(&native("json", &edited, &*theme))
    });
    coloured_as_natively(&running, "big.jsonl", "json");
}

/// PL-11: the predicates of the query of a plugin — `#match?`, `#eq?`, `#any-of?` and their negations — colour as
/// natively: the same query on the native grammar of gpui-kit.
#[gpui_kit::test]
fn pl11_the_predicates_of_a_query_colour_as_natively(cx: &mut TestAppContext) {
    const QUERY: &str = r#"
(string) @string
(number) @number
((pair key: (string (string_content) @keyword)) (#any-of? @keyword "id" "name"))
((pair key: (string (string_content) @type)) (#not-any-of? @type "id" "name" "tags"))
((string (string_content) @constant) (#match? @constant "^[a-b]$"))
((string (string_content) @label) (#not-match? @label "^[a-z ]+"))
((pair key: (string (string_content) @tag)) (#eq? @tag "tags"))
((number) @boolean (#not-eq? @boolean "0"))
"#;
    let profile = Profile::new();
    let root = profile.project().canonicalize().unwrap();
    std::fs::write(root.join("data.jsonl"), lines_of_json(300)).unwrap();
    LanguagePlugin {
        id: "acme.lines",
        language: "jsonl",
        extension: "jsonl",
        module: "json",
        highlights: QUERY,
        folds: None,
        server: None,
    }
    .write(&profile.plugins());
    let running = start(&profile, cx);
    registered(&running, "acme.lines");
    let json = LanguageRegistry::singleton()
        .language("json")
        .expect("json")
        .language
        .expect("a grammar");
    let native = GrammarConfig::new("test-predicates", json, Vec::new(), QUERY, "", "");
    LanguageRegistry::singleton().register("test-predicates", &native);
    running.open_file("data.jsonl");
    settle_until(&running, "the colours of the grammar", |running| {
        is_coloured(running, "data.jsonl")
    });
    coloured_as_natively(&running, "data.jsonl", "test-predicates");
}

/// PL-11: two languages of two plugins, each document coloured by the grammar of its own: JSON and CSS (whose
/// grammar has an external scanner of its author).
#[gpui_kit::test]
fn pl11_two_languages_of_two_plugins_are_coloured_by_their_grammars(cx: &mut TestAppContext) {
    let profile = Profile::new();
    let root = profile.project().canonicalize().unwrap();
    std::fs::write(root.join("data.jsonl"), lines_of_json(100)).unwrap();
    let css = "/* the style */\nnav a.link:hover, #main > p::before {\n  margin: 10px auto !important;\n  color: #fa0;\n}\n@media (min-width: 600px) { .x { width: calc(100% - 2em); } }\n";
    std::fs::write(root.join("style.pcss"), css.repeat(50)).unwrap();
    let json_query = query_of("json");
    let css_query = query_of("css");
    for plugin in [
        LanguagePlugin {
            id: "acme.lines",
            language: "jsonl",
            extension: "jsonl",
            module: "json",
            highlights: &json_query,
            folds: None,
            server: None,
        },
        LanguagePlugin {
            id: "acme.styles",
            language: "pcss",
            extension: "pcss",
            module: "css",
            highlights: &css_query,
            folds: None,
            server: None,
        },
    ] {
        plugin.write(&profile.plugins());
    }
    let running = start(&profile, cx);
    registered(&running, "acme.lines");
    registered(&running, "acme.styles");
    running.open_file("data.jsonl");
    running.open_file("style.pcss");
    settle_until(&running, "both coloured", |running| {
        is_coloured(running, "data.jsonl") && is_coloured(running, "style.pcss")
    });
    coloured_as_natively(&running, "data.jsonl", "json");
    coloured_as_natively(&running, "style.pcss", "css");
    assert_eq!(
        running.app.plugins.grammars().instances(),
        2,
        "one instance a document"
    );
}

/// SEC-2, PL-20: the grammar of a plugin of a project that is not trusted does not run: the plugin is not read,
/// its file is plain text without a highlighter; trusted, the same file is coloured.
#[gpui_kit::test]
fn sec2_the_grammar_of_a_plugin_of_an_untrusted_project_does_not_run(cx: &mut TestAppContext) {
    let profile = Profile::new();
    let root = profile.project().canonicalize().unwrap();
    std::fs::write(root.join("data.jsonl"), lines_of_json(10)).unwrap();
    LanguagePlugin {
        id: "acme.lines",
        language: "jsonl",
        extension: "jsonl",
        module: "json",
        highlights: &query_of("json"),
        folds: None,
        server: None,
    }
    .write(&root.join(".webcyclone/plugins"));
    let running = start(&profile, cx);
    settle_until(&running, "the plugin of the project is seen", |running| {
        let statuses = running.app.plugins.statuses();
        statuses
            .iter()
            .any(|status| status.state == PluginState::UntrustedProject)
    });
    running.open_file("data.jsonl");
    for _ in 0..20 {
        running.settle();
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(language_of(&running, "data.jsonl"), "plaintext");
    let theme = running.theme().highlight_theme.clone();
    assert!(
        styles_of(&running, "data.jsonl", &*theme).is_none(),
        "no highlighter for plain text"
    );
    assert_eq!(
        running.app.plugins.grammars().made(),
        0,
        "no instance of its grammar was made"
    );

    running.app.trust.set(true);
    registered(&running, "acme.lines");
    settle_until(&running, "coloured once trusted", |running| {
        is_coloured(running, "data.jsonl")
    });
    assert_eq!(language_of(&running, "data.jsonl"), "jsonl");
}

/// PL-16, REL-1, AR-4: a grammar that never returns on a character of the file: typing goes on while it runs, it
/// is stopped at its limit, the document stays without colours, the user is told, the window works.
#[gpui_kit::test]
fn pl16_rel1_ar4_a_grammar_that_never_returns_leaves_the_document_without_colours(
    cx: &mut TestAppContext,
) {
    let profile = Profile::new();
    let root = profile.project().canonicalize().unwrap();
    std::fs::write(root.join("data.jsonl"), "{\"a\": 1}\n").unwrap();
    LanguagePlugin {
        id: "acme.hostile",
        language: "jsonl",
        extension: "jsonl",
        module: "hostile",
        highlights: &query_of("json"),
        folds: None,
        server: None,
    }
    .write(&profile.plugins());
    let running = start(&profile, cx);
    registered(&running, "acme.hostile");
    running.open_file("data.jsonl");
    settle_until(&running, "coloured first", |running| {
        is_coloured(running, "data.jsonl")
    });
    let at = text_of(&running, "data.jsonl").find('1').unwrap();
    select(&running, "data.jsonl", at..at + 1);
    running.type_text("\"\u{221E}\"");
    // While the grammar runs on the threads of the host.
    running.type_text(", \"b\": 2");
    assert_eq!(
        text_of(&running, "data.jsonl"),
        "{\"a\": \"\u{221E}\", \"b\": 2}\n",
        "typed at once"
    );
    settle_until(&running, "the user is told", |running| {
        running
            .messages()
            .iter()
            .any(|message| message.contains("did not answer within"))
    });
    settle_until(&running, "no colours", |running| {
        !is_coloured(running, "data.jsonl")
    });
    running.type_text(" ");
    assert!(text_of(&running, "data.jsonl").ends_with("2 }\n"));
    settle_until(&running, "the instance is gone", |running| {
        running.app.plugins.grammars().instances() == 0
    });
}

/// PL-11, REL-1: a plugin of the project whose grammar changes colours its open document with the new one; the
/// plugin that goes takes the colours and the instance of its grammar.
#[gpui_kit::test]
fn pl11_rel1_a_new_grammar_colours_the_document_again_and_a_plugin_that_goes_takes_it(
    cx: &mut TestAppContext,
) {
    let profile = Profile::new();
    let root = profile.project().canonicalize().unwrap();
    std::fs::write(root.join("data.jsonl"), lines_of_json(10)).unwrap();
    let plugins = root.join(".webcyclone/plugins");
    let folder = LanguagePlugin {
        id: "acme.lines",
        language: "jsonl",
        extension: "jsonl",
        module: "json",
        highlights: "(number) @number\n",
        folds: None,
        server: None,
    }
    .write(&plugins);
    let running = start(&profile, cx);
    running.app.trust.set(true);
    registered(&running, "acme.lines");
    running.open_file("data.jsonl");
    settle_until(&running, "numbers coloured", |running| {
        is_coloured(running, "data.jsonl")
    });
    let theme = running.theme().highlight_theme.clone();
    let colours = |running: &Running| {
        let styles = styles_of(running, "data.jsonl", &*theme).unwrap_or_default();
        styles
            .iter()
            .filter(|(_, style)| style.color.is_some())
            .count()
    };
    let numbers = colours(&running);

    // A new version of the grammar: its query colours the strings too.
    let query = folder.join("grammar/highlights.scm");
    std::fs::write(&query, "(number) @number\n(string) @string\n").unwrap();
    running.app.watcher.saw(&query, false);
    settle_until(&running, "coloured by the new version", |running| {
        colours(running) > numbers
    });
    settle_until(&running, "one instance, of the new version", |running| {
        running.app.plugins.grammars().instances() == 1
    });

    std::fs::remove_dir_all(&folder).unwrap();
    running.app.watcher.saw(&folder, false);
    settle_until(&running, "the plugin is gone", |running| {
        language_of(running, "data.jsonl") == "plaintext"
    });
    settle_until(&running, "its instance too", |running| {
        running.app.plugins.grammars().instances() == 0
    });
    let theme = running.theme().highlight_theme.clone();
    assert!(styles_of(&running, "data.jsonl", &*theme).is_none());
}

/// PL-11, REL-1: a hundred times a document of a language of a plugin opened, coloured and closed: no instance
/// of the grammar is left and the process does not grow.
#[gpui_kit::test]
fn pl11_rel1_a_hundred_documents_opened_and_closed_leave_nothing(cx: &mut TestAppContext) {
    let profile = Profile::new();
    let root = profile.project().canonicalize().unwrap();
    std::fs::write(root.join("data.jsonl"), lines_of_json(200)).unwrap();
    LanguagePlugin {
        id: "acme.lines",
        language: "jsonl",
        extension: "jsonl",
        module: "json",
        highlights: &query_of("json"),
        folds: None,
        server: None,
    }
    .write(&profile.plugins());
    let running = start(&profile, cx);
    registered(&running, "acme.lines");
    let cycle = |running: &Running| {
        running.open_file("data.jsonl");
        settle_until(running, "coloured", |running| {
            is_coloured(running, "data.jsonl")
        });
        running.execute(
            webcyclone_editor::CLOSE_TAB,
            vec![Argument::new("path", "data.jsonl")],
        );
        settle_until(running, "closed", |running| {
            running.tab("data.jsonl").is_none()
        });
        // The instance goes with the document, whatever keeps its editor.
        settle_until(running, "the instance is gone", |running| {
            running.app.plugins.grammars().instances() == 0
        });
    };
    for _ in 0..10 {
        cycle(&running);
    }
    settle_until(&running, "no instance", |running| {
        running.app.plugins.grammars().instances() == 0
    });
    let before = resident_bytes();
    let made = running.app.plugins.grammars().made();
    for _ in 0..100 {
        cycle(&running);
    }
    settle_until(&running, "no instance", |running| {
        running.app.plugins.grammars().instances() == 0
    });
    assert_eq!(
        running.app.plugins.grammars().made(),
        made + 100,
        "one instance a document"
    );
    let grown = resident_bytes().saturating_sub(before);
    eprintln!("a hundred documents: {} KiB more", grown >> 10);
    assert!(grown < 24 << 20, "the process grew by {} MiB", grown >> 20);
}

fn resident_bytes() -> u64 {
    let output = std::process::Command::new("ps")
        .args(["-o", "rss=", "-p", &std::process::id().to_string()])
        .output()
        .expect("ps");
    let kib: u64 = String::from_utf8_lossy(&output.stdout)
        .trim()
        .parse()
        .expect("KiB");
    kib * 1024
}

fn status_of(
    running: &Running,
    id: &str,
) -> Option<webcyclone_plugin_host::lifecycle::PluginStatus> {
    let statuses = running.app.plugins.statuses();
    statuses.into_iter().rfind(|status| status.id == id)
}

/// PL-11, PL-21: a frozen plugin colours with the grammar of its snapshot (`frozen/` has the module and the
/// queries, its fingerprint covers them): a new query in its folder changes nothing, not even in a document opened
/// again; unfrozen, the document is coloured with the new one.
#[gpui_kit::test]
fn pl11_pl21_a_frozen_plugin_colours_with_the_grammar_of_its_snapshot(cx: &mut TestAppContext) {
    let profile = Profile::new();
    let root = profile.project().canonicalize().unwrap();
    std::fs::write(root.join("data.jsonl"), lines_of_json(10)).unwrap();
    let folder = LanguagePlugin {
        id: "acme.lines",
        language: "jsonl",
        extension: "jsonl",
        module: "json",
        highlights: "(number) @number\n",
        folds: None,
        server: None,
    }
    .write(&root.join(".webcyclone/plugins"));
    let running = start(&profile, cx);
    running.app.trust.set(true);
    registered(&running, "acme.lines");
    running.open_file("data.jsonl");
    settle_until(&running, "numbers coloured", |running| {
        is_coloured(running, "data.jsonl")
    });
    let theme = running.theme().highlight_theme.clone();
    let colours = |running: &Running| {
        let styles = styles_of(running, "data.jsonl", &*theme).unwrap_or_default();
        styles
            .iter()
            .filter(|(_, style)| style.color.is_some())
            .count()
    };
    let numbers = colours(&running);

    let plugin = [Argument::new("plugin", "acme.lines")];
    running.execute("plugins.freeze", plugin.to_vec());
    settle_until(&running, "frozen", |running| {
        status_of(running, "acme.lines").is_some_and(|status| status.frozen)
    });
    for file in ["grammar/module.wasm", "grammar/highlights.scm"] {
        assert!(
            folder.join("frozen").join(file).is_file(),
            "{file} in the snapshot"
        );
    }

    let query = folder.join("grammar/highlights.scm");
    std::fs::write(&query, "(number) @number\n(string) @string\n").unwrap();
    running.app.watcher.saw(&query, false);
    settle_until(&running, "the draft differs", |running| {
        status_of(running, "acme.lines").is_some_and(|status| status.draft_differs)
    });
    running.execute(
        webcyclone_editor::CLOSE_TAB,
        vec![Argument::new("path", "data.jsonl")],
    );
    running.open_file("data.jsonl");
    settle_until(&running, "coloured again", |running| {
        is_coloured(running, "data.jsonl")
    });
    assert_eq!(colours(&running), numbers, "the grammar of the snapshot");

    // The button of the question of the core answers it (docs/decisions/0084).
    running
        .app
        .runner
        .run_confirmed("plugins.confirm-unfreeze", plugin.to_vec());
    running.settle();
    settle_until(&running, "coloured by the new query", |running| {
        colours(running) > numbers
    });
}

/// PL-11, PL-21 (review B, untested combination): a plugin with a language, its grammar and a language server whose
/// program is in its folder works frozen as it worked as a draft: the file is coloured by the grammar of the
/// snapshot and the server runs and says what is wrong with the file.
#[gpui_kit::test]
fn pl11_pl21_a_frozen_plugin_with_a_language_a_grammar_and_a_server_works(cx: &mut TestAppContext) {
    let profile = Profile::new();
    let root = profile.project().canonicalize().unwrap();
    std::fs::write(root.join("data.jsonl"), lines_of_json(20)).unwrap();
    LanguagePlugin {
        id: "acme.lines",
        language: "jsonl",
        extension: "jsonl",
        module: "json",
        highlights: &query_of("json"),
        folds: None,
        server: Some(server(&root, "data.jsonl")),
    }
    .write(&profile.plugins());
    let running = start(&profile, cx);
    registered(&running, "acme.lines");
    let plugin = [Argument::new("plugin", "acme.lines")];
    running.execute("plugins.freeze", plugin.to_vec());
    settle_until(&running, "frozen", |running| {
        status_of(running, "acme.lines")
            .is_some_and(|status| status.frozen && status.state == PluginState::Registered)
    });
    // A third-party plugin runs its server only in a trusted project (docs/decisions/0084).
    running.app.trust.set(true);
    running.open_file("data.jsonl");
    assert_eq!(language_of(&running, "data.jsonl"), "jsonl");
    settle_until(
        &running,
        "the colours of the grammar of the snapshot",
        |running| is_coloured(running, "data.jsonl"),
    );
    settle_until(&running, "the server of the frozen plugin", |running| {
        let published = running.app.services.diagnostics.of("data.jsonl");
        published
            .iter()
            .any(|published| !published.diagnostics.is_empty())
    });
}
