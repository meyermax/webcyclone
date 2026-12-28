//! The languages that plugins of the person bring, with their grammars (PL-11, PL-16, SEC-2, REL-1, AR-4, docs/decisions/0080,
//! 0215): a folder with `plugin.toml`, a module that `plugin-sdk/build-grammar.sh` built (the ones of the tests of the host:
//! JSON, CSS with the scanner of its author, and one that loops) and the queries; the whole program runs it, without a screen.

use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

use webcyclone_app::{
    program::{PluginStartup, Program, ProgramStartup},
    projects::{Application, projects_in_open_order},
};
use webcyclone_core::{UserPath, api::commands::Argument};
use webcyclone_plugin_host::lifecycle::{GrantAsked, PluginState};
use webcyclone_ui::{
    editor::grammars::Syntax,
    projects::desk::{Desk, Directory, Making, Person, cards},
    testing::{press_keys, select, type_text},
};

const JSON: &str = r#"
(string) @string
(escape_sequence) @string.escape
(number) @number
(pair key: (string) @property)
[(true) (false)] @boolean
(null) @constant.builtin
["," ":" "{" "}" "[" "]"] @punctuation
"#;
const CSS: &str = r#"
(comment) @comment
(tag_name) @tag
(class_name) @type
(property_name) @property
(string_value) @string
[(integer_value) (float_value)] @number
["@media" "@import"] @keyword
"#;
const FOLDS: &str = "(object) @fold\n(array) @fold\n";

/// A plugin of one language `id`, whose files are `*.<id>`.
struct OfALanguage {
    id: &'static str,
    module: &'static str,
    highlights: &'static str,
}

const LINES: OfALanguage = OfALanguage {
    id: "lines",
    module: "json",
    highlights: JSON,
};

impl OfALanguage {
    /// Writes its folder among `plugins`.
    fn write(&self, plugins: &Path) -> PathBuf {
        let (id, folder) = (self.id, plugins.join(format!("acme.{}", self.id)));
        std::fs::create_dir_all(folder.join("grammar")).unwrap();
        std::fs::create_dir_all(folder.join("strings")).unwrap();
        let modules = Path::new(env!("CARGO_MANIFEST_DIR")).join("../plugin_host/tests/grammars");
        let module = modules.join(format!("{}.wasm", self.module));
        std::fs::copy(module, folder.join("grammar/module.wasm")).unwrap();
        std::fs::write(folder.join("grammar/highlights.scm"), self.highlights).unwrap();
        let folds = match self.module {
            "css" => "",
            _ => {
                std::fs::write(folder.join("grammar/folds.scm"), FOLDS).unwrap();
                ", folds = \"grammar/folds.scm\""
            }
        };
        let manifest = format!(
            "id = \"acme.{id}\"\nname-key = \"name\"\nversion = \"0.1.0\"\napi-version = \"0.4.0\"\n\n\
             [[language]]\nid = \"{id}\"\nname-key = \"name\"\nextensions = [\"{id}\"]\n\
             brackets = [{{ open = \"{{\", close = \"}}\" }}, {{ open = \"[\", close = \"]\" }}]\n\
             grammar = {{ module = \"grammar/module.wasm\", highlights = \"grammar/highlights.scm\"{folds} }}\n"
        );
        std::fs::write(folder.join("plugin.toml"), manifest).unwrap();
        std::fs::write(folder.join("strings/en.toml"), "name = \"Lines\"\n").unwrap();
        folder
    }
}

fn start(person: &Person, project: &Directory) -> Desk {
    let behind = ProgramStartup {
        user: Some(person.paths()),
        plugins: PluginStartup {
            // Compiled once for the tests of a run.
            cache: Some(Path::new(env!("CARGO_TARGET_TMPDIR")).join("plugin-lifecycle-cache")),
            // What they ask for is not the subject here.
            decision: Some(Arc::new(GrantAsked)),
            user_path: Some(UserPath::given("/usr/bin:/bin:/usr/sbin:/sbin")),
            ..PluginStartup::default()
        },
        control: None,
        runtime: None,
        secrets: None,
    };
    let making = Making {
        behind: Some(Box::new(move |main| Program::start(main, behind))),
        plugins: webcyclone_app::register_builtin_plugins,
        with_views: webcyclone_app::register_builtin_views,
        ..Making::default()
    };
    let mut desk = Desk::start_as(person, Some(project.root()), making);
    desk.wait("the project", |desk| desk.built() == [true]);
    desk
}

fn app(desk: &mut Desk) -> Application {
    let mut open = projects_in_open_order(&desk.front().rt.state).into_iter();
    open.next().expect("the project with its plugins")
}

fn until_registered(desk: &mut Desk, id: &str) {
    desk.wait(&format!("{id} is registered"), |desk| {
        let mut statuses = app(desk).plugins.statuses().into_iter();
        statuses.any(|status| status.id == id && status.state == PluginState::Registered)
    });
}

/// The language of the text in front and its words with a color.
fn front(desk: &mut Desk) -> (String, Vec<(String, Syntax)>) {
    let tab = desk.front().rt.state.editor.front().expect("a text");
    let runs = tab.parts.grammars.runs().iter();
    let words = runs.map(|run| (tab.snapshot[run.start..run.end].to_owned(), run.kind));
    (tab.language.clone(), words.collect())
}

fn text(desk: &mut Desk) -> String {
    let tab = desk.front().rt.state.editor.front().expect("a text");
    tab.edit.text.clone()
}

fn until_colored(desk: &mut Desk) {
    desk.wait("the colors of the grammar", |desk| {
        !front(desk).1.is_empty()
    });
}

fn kind_of(desk: &mut Desk, word: &str) -> Option<Syntax> {
    let words = front(desk).1.into_iter();
    let mut found = words.filter(|(text, _)| text == word);
    found.next().map(|(_, kind)| kind)
}

/// A line of JSON for each number, with letters of one and of two bytes.
fn lines_of_json(count: usize) -> String {
    let line = |n: usize| {
        format!(
            "{{\"id\": {n}, \"name\": \"item {n} \\u00e9 é\", \"tags\": [\"a\"], \"ok\": true, \"none\": null}}\n"
        )
    };
    (0..count).map(line).collect()
}

/// PL-11: the files of two plugins are colored by the grammar of each, and an edit in a long one ends with the colors that
/// the same text has when it is opened.
#[test]
fn pl11_the_files_have_the_colors_of_the_grammars_of_their_plugins() {
    let person = Person::new();
    let long = lines_of_json(2000);
    let edited = long.replacen("\"item 1000", "\"\"item 1000", 1);
    let project = Directory::new("sample")
        .file("a.lines", &long)
        .file("edited.lines", &edited)
        .file(
            "b.wcss",
            "/* one */\nnav .link { color: 1px; }\n@media x { }\n",
        );
    LINES.write(&person.paths().plugins());
    let styles = OfALanguage {
        id: "wcss",
        module: "css",
        highlights: CSS,
    };
    styles.write(&person.paths().plugins());
    let mut desk = start(&person, &project);
    until_registered(&mut desk, "acme.lines");
    until_registered(&mut desk, "acme.wcss");

    desk.open_file("b.wcss");
    until_colored(&mut desk);
    assert_eq!(front(&mut desk).0, "wcss");
    for (word, kind) in [
        ("/* one */", Syntax::Comment),
        ("link", Syntax::Type),
        ("color", Syntax::Property),
        ("1px", Syntax::Number),
        ("@media", Syntax::Keyword),
    ] {
        assert_eq!(kind_of(&mut desk, word), Some(kind), "{word}");
    }

    desk.open_file("edited.lines");
    until_colored(&mut desk);
    let expected = front(&mut desk).1;
    desk.open_file("a.lines");
    until_colored(&mut desk);
    assert_ne!(front(&mut desk).1, expected);
    for (word, kind) in [
        ("\"name\"", Syntax::Property),
        ("1999", Syntax::Number),
        ("\"item 1999 ", Syntax::String),
        // What this grammar takes for the escape.
        ("\\u", Syntax::Keyword),
        ("true", Syntax::Keyword),
        ("null", Syntax::Keyword),
    ] {
        assert_eq!(kind_of(&mut desk, word), Some(kind), "{word}");
    }
    // A quote opens a string up to the next one: the words after it are others.
    let at = long.find("\"item 1000").unwrap();
    select(&mut desk.front().rt, at..at);
    type_text(&mut desk.front().rt, "\"");
    assert_eq!(text(&mut desk), edited, "typed at once");
    desk.wait("the colors after the edit", |desk| {
        front(desk).1 == expected
    });
    let app = app(&mut desk);
    assert_eq!(app.plugins.grammars().instances(), 3, "one for a text");
}

/// SEC-2, PL-20: the grammar of a plugin in the folder of a project that nobody trusts does not run; once the person trusts
/// the project, the file that is open gets its language and its colors, and loses them with the plugin.
#[test]
fn pl11_sec2_the_grammar_of_a_project_waits_for_trust_and_goes_with_its_plugin() {
    let person = Person::new();
    let project = Directory::new("sample").file("a.lines", &lines_of_json(3));
    let folder = LINES.write(&project.root().join(".webcyclone/plugins"));
    let mut desk = start(&person, &project);
    let app = app(&mut desk);
    desk.wait("the plugin is seen", |_| {
        let mut statuses = app.plugins.statuses().into_iter();
        statuses.any(|status| status.state == PluginState::UntrustedProject)
    });
    desk.open_file("a.lines");
    desk.settle(20);
    assert_eq!(front(&mut desk), ("plaintext".to_owned(), Vec::new()));
    assert_eq!(app.plugins.grammars().made(), 0, "no grammar ran");

    app.trust.set(true);
    until_colored(&mut desk);
    assert_eq!(front(&mut desk).0, "lines");
    assert_eq!(kind_of(&mut desk, "true"), Some(Syntax::Keyword));

    // Another version of the query: the open file is colored by it.
    let query = folder.join("grammar/highlights.scm");
    std::fs::write(&query, "(true) @string\n").unwrap();
    app.watcher.saw(&query, false);
    desk.wait("the colors of the new version", |desk| {
        kind_of(desk, "true") == Some(Syntax::String)
    });
    assert_eq!(kind_of(&mut desk, "null"), None);

    std::fs::remove_dir_all(&folder).unwrap();
    app.watcher.saw(&folder, false);
    desk.wait("the plugin is gone", |desk| {
        front(desk) == ("plaintext".to_owned(), Vec::new())
    });
    desk.wait("its grammar ended", |_| {
        app.plugins.grammars().instances() == 0
    });
}

/// PL-16, REL-1, AR-4: a grammar that never answers on a letter of the text is stopped at its limit; the text was edited
/// meanwhile and is edited afterwards, without colors, and the person is told once which plugin it was.
#[test]
fn pl16_rel1_a_grammar_that_never_answers_is_stopped_and_the_text_stays() {
    let person = Person::new();
    let project = Directory::new("sample").file("a.lines", "{\"a\": 1}\n");
    let hostile = OfALanguage {
        module: "hostile",
        ..LINES
    };
    hostile.write(&person.paths().plugins());
    let mut desk = start(&person, &project);
    until_registered(&mut desk, "acme.lines");
    desk.open_file("a.lines");
    until_colored(&mut desk);
    let at = "{\"a\": ".len();
    select(&mut desk.front().rt, at..at + 1);
    press_keys(&mut desk.front().rt, "delete");
    type_text(&mut desk.front().rt, "\"\u{221E}\"");
    type_text(&mut desk.front().rt, ", \"b\": 2");
    assert_eq!(text(&mut desk), "{\"a\": \"\u{221E}\", \"b\": 2}\n");
    let told = |desk: &mut Desk| {
        let cards = cards(&desk.front().rt).into_iter();
        let mut cards = cards.filter(|error| error.code == "grammar.too-slow");
        (cards.next(), cards.count())
    };
    desk.wait("the person is told", |desk| told(desk).0.is_some());
    let (card, others) = told(&mut desk);
    assert_eq!(others, 0, "once");
    assert!(card.unwrap().place.contains("acme.lines"));
    desk.wait("no colors", |desk| front(desk).1.is_empty());
    assert_eq!(front(&mut desk).0, "lines");
    type_text(&mut desk.front().rt, " ");
    assert_eq!(text(&mut desk), "{\"a\": \"\u{221E}\", \"b\": 2 }\n");
    let app = app(&mut desk);
    desk.wait("its grammar ended", |_| {
        app.plugins.grammars().instances() == 0
    });
}

/// PL-11: a query that does not fit the grammar is told with its place, and the file is read as a text.
#[test]
fn pl11_a_wrong_query_is_told_at_its_place() {
    let person = Person::new();
    let project = Directory::new("sample").file("a.lines", "{\"a\": 1}\n");
    let wrong = OfALanguage {
        highlights: "(number) @number\n(no_such_node) @string\n",
        ..LINES
    };
    wrong.write(&person.paths().plugins());
    let mut desk = start(&person, &project);
    until_registered(&mut desk, "acme.lines");
    desk.open_file("a.lines");
    let told = |desk: &mut Desk| {
        let cards = cards(&desk.front().rt).into_iter();
        cards
            .filter(|error| error.code == "grammar.invalid-query")
            .find_map(|error| error.source)
    };
    desk.wait("the person is told", |desk| told(desk).is_some());
    let place = told(&mut desk).unwrap();
    assert_eq!(place.path, "grammar/highlights.scm");
    assert_eq!((place.position.line, place.position.character), (1, 1));
    assert_eq!(front(&mut desk), ("lines".to_owned(), Vec::new()));
}

/// REL-1: a text that closes takes its grammar with it.
#[test]
fn pl11_rel1_the_grammars_end_with_their_texts() {
    let person = Person::new();
    let project = Directory::new("sample").file("a.lines", &lines_of_json(200));
    LINES.write(&person.paths().plugins());
    let mut desk = start(&person, &project);
    until_registered(&mut desk, "acme.lines");
    let app = app(&mut desk);
    for round in 1..=20_u64 {
        desk.open_file("a.lines");
        until_colored(&mut desk);
        assert_eq!(app.plugins.grammars().made(), round);
        desk.run_with("editor.close-tab", vec![Argument::new("path", "a.lines")]);
        desk.wait("its grammar ended", |_| {
            app.plugins.grammars().instances() == 0
        });
    }
    assert_eq!(app.plugins.grammars().memory_of("acme.lines"), 0);
}
