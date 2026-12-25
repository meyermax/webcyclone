//! Reformat Code, the window Reformat File and what a save does with a document (N21, N22, N23).

use std::sync::Arc;

use rune::{Key, Runtime};
use webcyclone_core::{
    api::{
        documents::DocumentEdits,
        languages::{CodeAction, CodeActionKind},
        text::{Position, Range, TextEdit},
    },
    documents::text_file::Encoding,
};

use webcyclone_view_api::CHECKED;

use crate::{
    editor::{
        language::{
            sample::{Answers, SampleLanguage},
            tests::{answered, caret, press, put_caret, text, typed, window_of},
        },
        source::reformat_file::{CARD, IMPORTS, RUN, Scope},
        tests::id_of,
    },
    testing::{TestProject, click, element, press_keys, select, settle, wait_until},
    window::State,
};

const FILE: &str = "src/a.ts";
const TEXT: &str = "import b\nimport a\n\nlet x=1\nlet y=2\nlet z=3\n";

fn at(start: (u32, u32), end: (u32, u32), new: &str) -> TextEdit {
    TextEdit {
        range: Range::new(Position::new(start.0, start.1), Position::new(end.0, end.1)),
        new_text: new.into(),
    }
}

struct Desk {
    project: TestProject,
    rt: Runtime<State>,
    language: Arc<SampleLanguage>,
}

impl Desk {
    /// A window with the text and these settings of the editor.
    fn new(settings: &str, text: &str) -> Self {
        Self::with(TestProject::new(), settings, text)
    }

    fn with(project: TestProject, settings: &str, text: &str) -> Self {
        let project = project.settings(&format!("[editor]\n{settings}\n"));
        let (project, rt, language) = window_of(project, text, Answers::default());
        language.forget_the_questions();
        Self {
            project,
            rt,
            language,
        }
    }

    /// The provider formats the document by these edits and puts its imports in order by those.
    fn says(&self, formatted: &[TextEdit], organized: &[TextEdit]) {
        self.language.says(|answers| {
            answers.formatted = Some(formatted.to_vec());
            answers.actions = vec![CodeAction {
                title: "Organize Imports".into(),
                kind: CodeActionKind::OrganizeImports,
                preferred: false,
                data: "organize".into(),
            }];
            let file = |path: &str| DocumentEdits {
                path: path.into(),
                version: None,
                edits: organized.to_vec(),
            };
            answers.action_edits = vec![file("src/other.ts"), file(FILE)];
        });
    }

    /// The questions about the format and the imports.
    fn asked(&self) -> Vec<String> {
        let asked = self.language.asked().into_iter();
        let is_of_these = |question: &String| {
            ["format ", "code-actions ", "resolve-action "]
                .iter()
                .any(|start| question.starts_with(start))
        };
        asked.filter(is_of_these).collect()
    }

    fn on_disk(&self) -> String {
        std::fs::read_to_string(self.project.root().join(FILE)).unwrap()
    }

    /// Save, until the file has the text of the tab.
    fn save(&mut self) {
        press_keys(&mut self.rt, "cmd-s");
        let file = self.project.root().join(FILE);
        wait_until(&mut self.rt, "saved", |s| {
            let tab = s.editor.front().unwrap();
            let written = std::fs::read_to_string(&file).unwrap();
            // The mark of the encoding is of the file, not of the text.
            let is_written = written.trim_start_matches('\u{feff}') == tab.edit.text;
            is_written && !tab.saving && !tab.is_modified()
        });
        settle(&mut self.rt, 2);
    }

    /// Version control has this text of the file.
    fn has_base(&mut self, base: &str) {
        let id = id_of(&self.rt, FILE);
        let base = base.to_owned();
        self.rt.update(move |s, _| {
            s.editor.tab_mut(id).unwrap().changes.put_base(&base);
        });
        settle(&mut self.rt, 1);
    }

    fn note(&self) -> Option<String> {
        let tools = &self.rt.state.editor.language.tools;
        tools.note().map(str::to_owned)
    }

    fn undo(&mut self) {
        press_keys(&mut self.rt, "cmd-z");
        settle(&mut self.rt, 1);
    }
}

fn spaces(line: u32) -> TextEdit {
    at((line, 5), (line, 6), " = ")
}

/// N21: Reformat Code formats the selection when there is one, the whole document otherwise; a provider that cannot format a
/// part says so, one that changes nothing too.
#[test]
fn n21_reformat_code_formats_the_selection() {
    let mut desk = Desk::new("", TEXT);
    desk.says(&[spaces(4)], &[]);
    let y = TEXT.find("let y").unwrap();
    select(&mut desk.rt, y..y + 7);
    press_keys(&mut desk.rt, "alt-cmd-l");
    answered(&mut desk.rt);
    assert_eq!(desk.asked(), [format!("format {FILE} 4:0-4:7")]);
    let formatted = TEXT.replace("y=2", "y = 2");
    assert_eq!(text(&desk.rt), formatted);
    desk.undo();
    assert_eq!(text(&desk.rt), TEXT);

    desk.language.forget_the_questions();
    put_caret(&mut desk.rt, 0);
    press_keys(&mut desk.rt, "alt-cmd-l");
    answered(&mut desk.rt);
    assert_eq!(desk.asked(), [format!("format {FILE}")]);
    assert_eq!(text(&desk.rt), formatted);

    desk.says(&[], &[]);
    press_keys(&mut desk.rt, "alt-cmd-l");
    answered(&mut desk.rt);
    assert_eq!(desk.note().as_deref(), Some("Nothing to change"));
    desk.language.says(|answers| answers.formatted = None);
    select(&mut desk.rt, 0..3);
    press_keys(&mut desk.rt, "alt-cmd-l");
    answered(&mut desk.rt);
    let refused = "Reformat Code: nothing formats a part of a file of this language";
    assert_eq!(desk.note().as_deref(), Some(refused));
}

/// N21: the window offers what the document has; the imports go before the format, which is asked about the text after them,
/// and both are one step of undo. What was chosen is there the next time, and Return is the button.
#[test]
fn n21_the_window_reformat_file_does_what_is_chosen() {
    let mut desk = Desk::new("", TEXT);
    let open = |desk: &mut Desk| {
        press_keys(&mut desk.rt, "alt-shift-cmd-l");
        settle(&mut desk.rt, 2);
    };
    let is_on = |desk: &Desk, key: &str| {
        let mark = element(&desk.rt, key).test_id;
        mark.as_deref() == Some(CHECKED)
    };
    open(&mut desk);
    let title = element(&desk.rt, CARD).label.map(|label| label.to_string());
    assert_eq!(title.as_deref(), Some("Reformat File: a.ts"));
    assert!(is_on(&desk, Scope::Whole.key()));
    for scope in [Scope::Changed, Scope::Selected] {
        assert!(element(&desk.rt, scope.key()).disabled, "{scope:?}");
    }
    press(&mut desk.rt, Key::Escape);
    settle(&mut desk.rt, 30);
    assert!(desk.rt.find(CARD).is_none());
    assert_eq!(desk.asked(), Vec::<String>::new(), "Escape does nothing");

    desk.has_base(&TEXT.replace("let z=3", "let z = 0"));
    let organized = at((0, 0), (2, 0), "import a\n");
    desk.says(&[spaces(4)], &[organized]);
    open(&mut desk);
    click(&mut desk.rt, Scope::Changed.key());
    click(&mut desk.rt, IMPORTS);
    assert!(is_on(&desk, Scope::Changed.key()) && is_on(&desk, IMPORTS));
    assert!(!is_on(&desk, Scope::Whole.key()));
    click(&mut desk.rt, RUN);
    answered(&mut desk.rt);
    let asked = [
        format!("code-actions {FILE} 0:0-0:0 Some(OrganizeImports)"),
        "resolve-action organize".into(),
        // The changed imports are lines that version control does not have.
        format!("format {FILE} 4:0-4:7"),
    ];
    assert_eq!(desk.asked(), asked);
    let after = "import a\n\nlet x=1\nlet y=2\nlet z = 3\n";
    assert_eq!(text(&desk.rt), after);
    desk.undo();
    assert_eq!(text(&desk.rt), TEXT, "one step");
    press_keys(&mut desk.rt, "cmd-shift-z");
    assert_eq!(text(&desk.rt), after);

    desk.language.forget_the_questions();
    open(&mut desk);
    assert!(is_on(&desk, Scope::Changed.key()) && is_on(&desk, IMPORTS));
    press(&mut desk.rt, Key::Escape);
    settle(&mut desk.rt, 30);
    select(&mut desk.rt, 0..8);
    open(&mut desk);
    assert!(is_on(&desk, Scope::Selected.key()), "who selected means it");
    click(&mut desk.rt, IMPORTS);
    press(&mut desk.rt, Key::Enter);
    answered(&mut desk.rt);
    assert_eq!(desk.asked(), [format!("format {FILE} 0:0-0:8")]);
}

/// N22: Save puts the imports in order and formats, as the settings say, in one step of undo; the caret stays in its word.
#[test]
fn n22_save_optimizes_the_imports_and_formats() {
    let settings = "format-on-save = true\noptimize-imports-on-save = true";
    let mut desk = Desk::new(settings, TEXT);
    desk.save();
    assert_eq!(desk.asked(), Vec::<String>::new(), "nothing changed");
    put_caret(&mut desk.rt, TEXT.len() - 1);
    typed(&mut desk.rt, "0");
    desk.says(&[spaces(2)], &[at((0, 0), (2, 0), "import a\n")]);
    desk.save();
    let after = "import a\n\nlet x = 1\nlet y=2\nlet z=30\n";
    assert_eq!(desk.on_disk(), after);
    assert_eq!(caret(&desk.rt), after.len() - 1);
    let asked = [
        format!("code-actions {FILE} 0:0-0:0 Some(OrganizeImports)"),
        "resolve-action organize".into(),
        format!("format {FILE}"),
    ];
    assert_eq!(desk.asked(), asked);
    desk.undo();
    let typed_only = TEXT.replace("z=3", "z=30");
    assert_eq!(text(&desk.rt), typed_only, "one step");
}

/// L7, LG-092, NV-111: Save lets ESLint correct the file before it is formatted: the preferred action about the whole file,
/// not another one of the language server; without one nothing is said.
#[test]
fn l7_save_runs_the_fixes_of_eslint() {
    let mut desk = Desk::new("format-on-save = true\nfix-on-save = true", TEXT);
    desk.says(&[spaces(4)], &[at((3, 0), (3, 3), "const")]);
    let action = |title: &str, preferred: bool| CodeAction {
        title: title.into(),
        kind: CodeActionKind::Source,
        preferred,
        data: title.into(),
    };
    desk.language.says(|answers| {
        let of_the_server = action("remove-unused", false);
        answers.actions.push(of_the_server);
        answers.actions.push(action("fix", true));
    });
    put_caret(&mut desk.rt, TEXT.len() - 1);
    typed(&mut desk.rt, "0");
    desk.save();
    let after = "import b\nimport a\n\nconst x=1\nlet y = 2\nlet z=30\n";
    assert_eq!(desk.on_disk(), after);
    let asked = [
        format!("code-actions {FILE} 0:0-0:0 Some(Source)"),
        "resolve-action fix".into(),
        format!("format {FILE}"),
    ];
    assert_eq!(desk.asked(), asked);
    desk.undo();
    assert_eq!(text(&desk.rt), TEXT.replace("z=3", "z=30"), "one step");

    desk.language.forget_the_questions();
    desk.language.says(|answers| answers.actions.clear());
    typed(&mut desk.rt, "0");
    desk.save();
    let asked = [
        format!("code-actions {FILE} 0:0-0:0 Some(Source)"),
        format!("format {FILE}"),
    ];
    assert_eq!(desk.asked(), asked);
    assert_eq!(desk.note(), None);
}

/// L8, LG-097, NV-168: Reformat with Prettier asks nobody else, about the selection or the whole document, and says why the
/// file stays as it is.
#[test]
fn l8_reformat_with_prettier_asks_nobody_else() {
    let mut desk = Desk::new("", TEXT);
    let registry = desk.rt.state.project.as_ref().unwrap().registry.clone();
    desk.language.register_prettier(&registry).unwrap();
    desk.says(&[spaces(4)], &[]);
    press_keys(&mut desk.rt, "alt-shift-cmd-p");
    answered(&mut desk.rt);
    let formatted = TEXT.replace("y=2", "y = 2");
    assert_eq!(text(&desk.rt), formatted);
    desk.undo();
    let y = TEXT.find("let y").unwrap();
    select(&mut desk.rt, y..y + 7);
    press_keys(&mut desk.rt, "alt-shift-cmd-p");
    answered(&mut desk.rt);
    assert_eq!(text(&desk.rt), formatted);
    let asked = desk.language.asked().into_iter();
    let asked: Vec<_> = asked
        .filter(|question| question.starts_with("prettier ") || question.starts_with("format "))
        .collect();
    let expected = [
        format!("prettier {FILE}"),
        format!("prettier {FILE} 4:0-4:7"),
    ];
    assert_eq!(asked, expected);

    let why = "there is no package prettier";
    desk.language
        .says(|answers| answers.format_fails = Some(why.into()));
    press_keys(&mut desk.rt, "alt-shift-cmd-p");
    answered(&mut desk.rt);
    let said = format!("Reformat with Prettier: {why}");
    assert_eq!(desk.note(), Some(said));
}

/// N22: only the changed lines are formatted when the setting says so, all of them without version control; and only the
/// files of the masks.
#[test]
fn n22_save_formats_the_changed_lines_of_the_wanted_files() {
    let settings = "format-on-save = true\nformat-on-save-scope = \"changed-lines\"";
    let mut desk = Desk::new(settings, TEXT);
    let change = |desk: &mut Desk| {
        put_caret(&mut desk.rt, TEXT.len() - 1);
        typed(&mut desk.rt, "0");
        desk.language.forget_the_questions();
        desk.save();
        desk.asked()
    };
    desk.says(&[], &[]);
    assert_eq!(change(&mut desk), [format!("format {FILE}")]);
    desk.has_base(&TEXT.replace("let x=1", "let x = 0"));
    let asked = change(&mut desk);
    let expected = [
        format!("format {FILE} 3:0-3:7"),
        format!("format {FILE} 5:0-5:9"),
    ];
    assert_eq!(asked, expected);

    for (masks, asked) in [("*.js; *.css", 0), ("*.js; *.TS", 1)] {
        let settings = format!("format-on-save = true\nformat-on-save-files = [\"{masks}\"]");
        let mut desk = Desk::new(&settings, TEXT);
        desk.says(&[], &[]);
        assert_eq!(change(&mut desk).len(), asked, "{masks}");
    }
}

/// N22, AR-4: a provider that does not answer does not keep the document from being written, and what is typed meanwhile
/// stays; a second Save before the first one ends writes once more and nobody waits for ever.
#[test]
fn n22_a_slow_provider_does_not_hold_the_save() {
    let settings = "format-on-save = true\noptimize-imports-on-save = true";
    let mut desk = Desk::new(settings, TEXT);
    desk.says(&[spaces(3)], &[]);
    desk.language.hold();
    put_caret(&mut desk.rt, TEXT.len());
    typed(&mut desk.rt, "a");
    press_keys(&mut desk.rt, "cmd-s");
    press_keys(&mut desk.rt, "cmd-s");
    typed(&mut desk.rt, "b");
    assert_eq!(desk.on_disk(), TEXT, "not yet");
    let busy = &desk.rt.state.editor.parts.source.tidying;
    assert_eq!(busy.len(), 1, "one run for the document");
    let root = desk.project.root().join(FILE);
    let expected = format!("{TEXT}ab");
    wait_until(&mut desk.rt, "written as it is", |_| {
        std::fs::read_to_string(&root).unwrap() == expected
    });
    assert_eq!(text(&desk.rt), expected);
}

/// N23: every save cleans the lines that were changed and keeps the line of the caret; the formatting and the cleaning are
/// one step of undo.
#[test]
fn n23_a_save_strips_the_changed_lines() {
    let mut desk = Desk::new("format-on-save = true", "old  \nlet x=1\nend");
    desk.says(&[at((1, 5), (1, 6), " = ")], &[]);
    put_caret(&mut desk.rt, "old  \nlet x=1".len());
    typed(&mut desk.rt, "  ");
    put_caret(&mut desk.rt, 0);
    desk.save();
    assert_eq!(desk.on_disk(), "old  \nlet x = 1\nend");
    desk.undo();
    assert_eq!(text(&desk.rt), "old  \nlet x=1  \nend", "one step");

    let mut desk = Desk::new("strip-trailing-spaces = \"none\"", "a\nb\n");
    put_caret(&mut desk.rt, 1);
    typed(&mut desk.rt, "  ");
    put_caret(&mut desk.rt, 5);
    desk.save();
    assert_eq!(desk.on_disk(), "a  \nb\n");
}

/// N23: `.editorconfig` is stronger than the settings, unless the person does not want it; a new file has its encoding.
#[test]
fn n23_a_save_follows_editorconfig() {
    let config = "root = true\n[*]\ntrim_trailing_whitespace = true\ninsert_final_newline = true\n\
        charset = utf-8-bom\nindent_size = 3\n";
    let edited = |settings: &str, before: &str| {
        let project = TestProject::new().file(".editorconfig", config);
        let mut desk = Desk::with(project, settings, before);
        put_caret(&mut desk.rt, before.len());
        typed(&mut desk.rt, "z");
        desk.save();
        let tab = desk.rt.state.editor.front().unwrap();
        let format = (tab.format.encoding, tab.indentation.size);
        (
            std::fs::read(desk.project.root().join(FILE)).unwrap(),
            format,
        )
    };
    let (bytes, format) = edited("strip-trailing-spaces = \"none\"", "a  \nb");
    assert_eq!(bytes, b"a\nbz\n");
    assert_eq!(format, (Encoding::Utf8, 3), "the file keeps its encoding");
    let (bytes, format) = edited("", "");
    assert_eq!(bytes, "\u{feff}z\n".as_bytes());
    assert_eq!(format, (Encoding::Utf8WithBom, 3));
    let (bytes, format) = edited("editorconfig = false", "a  \nb");
    assert_eq!(bytes, b"a  \nbz");
    assert_eq!(format, (Encoding::Utf8, 4));
}
