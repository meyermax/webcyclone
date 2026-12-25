//! What the list of Alt+Enter gets from here (N45, docs/decisions/0187). The text is taken in the frame and read in the
//! task that asks the providers: a big file does not stop the window.

use std::sync::Arc;

use rust_i18n::t;
use webcyclone_core::api::{
    commands::Argument,
    documents::{Document as Record, DocumentEdits},
    positions::Lines,
    text::TextEdit,
};

use super::{Here, offered};
use crate::editor::{
    Editor,
    completion::own::unit_of,
    files::{MOVE_FILE, TO},
    plugin::PATH,
    refactor::{
        asked,
        code::Code,
        conversions,
        declarations::{MOVE_SYMBOL, taken::movable_at},
        file_names::called_after,
        paths::{directory, last},
        signature::{changing::UPDATE_USAGES, former::Former},
    },
    syntax::{Role, names::Declares},
};

/// The place that the list is about.
pub struct Asked {
    record: Record,
    text: Arc<str>,
    caret: usize,
    unit: String,
    /// The signature that the person changes in the text (N49).
    former: Option<Former>,
}

/// A row of the list.
#[derive(Clone, Debug, PartialEq)]
pub enum Row {
    Edits {
        title: String,
        edits: Vec<DocumentEdits>,
    },
    /// A refactoring that has a command of its own.
    Command(Refactoring),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Refactoring {
    pub title: String,
    command: &'static str,
    args: Vec<Argument>,
}

impl Refactoring {
    /// What an agent can do here (L35, docs/decisions/0212): the plugin of the agent has the commands.
    pub fn of_an_agent(title: String, command: &'static str, args: Vec<Argument>) -> Self {
        Self {
            title,
            command,
            args,
        }
    }

    /// Runs it as its key does.
    pub fn run(self, editor: &Editor) {
        asked::run(editor, self.command, self.args);
    }
}

/// The caret of the document in front; `None`: something is selected, and the list is about that.
pub fn asked_at(editor: &Editor) -> Option<Asked> {
    let tab = editor.front()?;
    let edit = &tab.edit;
    (edit.anchor == edit.focus).then(|| Asked {
        record: tab.record(),
        text: tab.edit.text.as_str().into(),
        caret: edit.focus,
        unit: unit_of(tab),
        former: tab.parts.refactor.watched.former().cloned(),
    })
}

impl Asked {
    pub fn rows(self) -> Vec<Row> {
        let Some(code) = Code::read(&self.record.language, self.text.clone()) else {
            return Vec::new();
        };
        let here = Here {
            code: &code,
            caret: self.caret,
            unit: &self.unit,
        };
        let lines = Lines::new(&self.text);
        let edits = offered(&here).into_iter().map(|offer| {
            let edits = offer.edits.into_iter().map(|(range, new_text)| TextEdit {
                range: lines.range(&self.text, range),
                new_text,
            });
            Row::Edits {
                title: offer.title,
                edits: vec![DocumentEdits {
                    path: self.record.path.clone(),
                    version: Some(self.record.version),
                    edits: edits.collect(),
                }],
            }
        });
        let conversions = conversions::possible(&code, self.caret, &self.record.path);
        let conversions = conversions.into_iter().map(|(command, title)| Refactoring {
            title,
            command,
            args: Vec::new(),
        });
        let commands = self
            .calls_that_follow(&code)
            .into_iter()
            .chain(conversions)
            .chain(self.file_after_the_class(&code))
            .chain(self.to_another_file(&code));
        edits.chain(commands.map(Row::Command)).collect()
    }

    /// The calls follow the signature of the function at the caret, which the person changed in the text (N49, NV-149).
    fn calls_that_follow(&self, code: &Code) -> Option<Refactoring> {
        let former = self.former.as_ref()?;
        let (function, _) = former.change(&self.record.language, code, self.caret)?;
        let name = code.of(function.declared.name);
        let title = t!("editor.refactor.intentions.update_usages", name = name).into_owned();
        Some(Refactoring {
            title,
            command: UPDATE_USAGES,
            args: Vec::new(),
        })
    }

    /// The declaration whose name is at the caret goes to another file (N19, NV-140).
    fn to_another_file(&self, code: &Code) -> Option<Refactoring> {
        let movable = movable_at(code, self.caret)?;
        let mut names = code.names.declarations().filter(|(_, declaration)| {
            let own = code.syntax.range(declaration.name);
            own.start <= self.caret && self.caret <= own.end
        });
        let name = names.find_map(|(_, declaration)| {
            let name = code.of(declaration.name);
            movable.names.iter().any(|own| own == name).then_some(name)
        })?;
        let title = t!("editor.refactor.intentions.move_to_file", name = name).into_owned();
        Some(Refactoring {
            title,
            command: MOVE_SYMBOL,
            args: Vec::new(),
        })
    }

    /// The file gets the name of the class whose name is at the caret (NV-140).
    fn file_after_the_class(&self, code: &Code) -> Option<Refactoring> {
        let syntax = &code.syntax;
        let mut declared = code.names.declarations();
        let (_, class) = declared.find(|(_, declaration)| {
            let own = syntax.range(declaration.name);
            declaration.declares == Declares::Class
                && declaration.scope == syntax.root()
                && syntax.role(declaration.name) == Role::Name
                && own.start <= self.caret
                && self.caret <= own.end
        })?;
        let path = self.record.path.as_str();
        let name = called_after(last(path), code.of(class.name))?;
        let title = t!("editor.refactor.intentions.rename_file", name = name).into_owned();
        Some(Refactoring {
            title,
            command: MOVE_FILE,
            args: vec![
                Argument::new(PATH, path),
                Argument::new(TO, asked::join(directory(path), &name)),
            ],
        })
    }
}

#[cfg(test)]
mod tests {
    use webcyclone_core::api::{
        documents::Indentation,
        text::{Position, Range},
    };

    use rune::Runtime;

    use super::*;
    use crate::{
        editor::{
            language::{
                sample::Answers,
                tests::{put_caret, window_of},
            },
            refactor::whole_imports::CONVERT_IMPORT,
        },
        testing::{TestProject, press_keys, select, settle, wait_until},
        window::State,
    };

    fn rows(path: &str, marked: &str) -> Vec<Row> {
        let text = marked.replace('‸', "");
        let asked = Asked {
            record: Record {
                path: path.into(),
                language: "typescript".into(),
                version: 7,
                indentation: Indentation {
                    size: 2,
                    tabs: false,
                },
            },
            text: text.as_str().into(),
            caret: marked.find('‸').expect("a caret"),
            unit: "  ".into(),
            former: None,
        };
        asked.rows()
    }

    #[test]
    fn n45_nv134_a_row_has_the_edits_of_the_version_it_was_made_for() {
        let rows = rows("a.ts", "const a = 1;\nb(‸a && a.b);\n");
        let edit = TextEdit {
            range: Range::new(Position::new(1, 2), Position::new(1, 10)),
            new_text: "a?.b".into(),
        };
        let expected = Row::Edits {
            title: "Convert to Optional Chaining".into(),
            edits: vec![DocumentEdits {
                path: "a.ts".into(),
                version: Some(7),
                edits: vec![edit],
            }],
        };
        assert_eq!(rows, [expected]);
    }

    /// Only the class at the root of the file has a word in the name of the file.
    #[test]
    fn n45_nv140_the_file_after_its_class() {
        let commands = |path: &str, marked: &str| {
            let rows = rows(path, marked).into_iter();
            let commands = rows.filter_map(|row| match row {
                Row::Command(it) if it.command == MOVE_FILE => Some((it.title, it.args)),
                _ => None,
            });
            commands.collect::<Vec<_>>()
        };
        let args = vec![
            Argument::new(PATH, "src/old-name.ts"),
            Argument::new(TO, "src/cart-service.ts"),
        ];
        assert_eq!(
            commands("src/old-name.ts", "export class Cart‸Service {}\n"),
            [("Rename File to 'cart-service.ts'".to_owned(), args)]
        );
        let none = Vec::new();
        assert_eq!(commands("src/cart.ts", "class C‸art {}\n"), none);
        assert_eq!(
            commands("src/a.ts", "function f() { class C‸art {} }\n"),
            none
        );
        assert_eq!(commands("src/a.ts", "class Cart { ‸b() {} }\n"), none);
    }

    /// Only on the name of something at the top of the file.
    #[test]
    fn n19_nv140_a_declaration_goes_to_another_file() {
        for (marked, title) in [
            ("export class C‸art {}\n", Some("Move 'Cart' to File…")),
            ("const a = 1, ‸b = 2;\n", None),
            ("const ‸a = 1;\n", Some("Move 'a' to File…")),
            ("exp‸ort class Cart {}\n", None),
            ("function f() { const ‸a = 1; }\n", None),
        ] {
            let rows = rows("src/cart.ts", marked).into_iter();
            let mut moves = rows.filter_map(|row| match row {
                Row::Command(it) if it.command == MOVE_SYMBOL => Some(it.title),
                _ => None,
            });
            assert_eq!(moves.next().as_deref(), title, "{marked}");
        }
    }

    /// Alt+Enter with a provider that knows nothing here: a row changes the text in one step, another one opens the dialog
    /// of its refactoring. With a selection the list is about that.
    #[test]
    fn n45_nv134_the_rows_are_in_the_list_of_alt_enter() {
        let text = "export const a = 1;\nif (a == 2) b();\n";
        let (_project, mut rt, _language) = window_of(TestProject::new(), text, Answers::default());
        let titles = |s: &State| -> Vec<String> {
            let pick = s.editor.language.tools.pick();
            let rows = pick.map(|pick| pick.rows.iter().map(|(title, _)| title.clone()));
            rows.map(Iterator::collect).unwrap_or_default()
        };
        let choose = |rt: &mut Runtime<State>, title: &str| {
            press_keys(rt, "alt-enter");
            wait_until(rt, "the list", |s| !titles(s).is_empty());
            settle(rt, 1);
            let all = titles(&rt.state);
            let at = all.iter().position(|row| row == title);
            for _ in 0..at.unwrap_or_else(|| panic!("{title}: {all:?}")) {
                press_keys(rt, "down");
            }
            press_keys(rt, "enter");
        };
        let has = |s: &State, expected: &str| {
            let tab = s.editor.front();
            tab.is_some_and(|tab| tab.edit.text == expected)
        };
        put_caret(&mut rt, text.find("a == 2").unwrap());
        choose(&mut rt, "Add Braces");
        let after = "export const a = 1;\nif (a == 2) {\n    b();\n}\n";
        wait_until(&mut rt, "the braces", |s| has(s, after));
        settle(&mut rt, 2);
        press_keys(&mut rt, "cmd-z");
        wait_until(&mut rt, "the undo", |s| has(s, text));

        put_caret(&mut rt, text.find("a =").unwrap());
        choose(&mut rt, "Move 'a' to File…");
        wait_until(&mut rt, "the dialog", |s| {
            s.editor.parts.refactor.form.is_some()
        });

        press_keys(&mut rt, "escape");
        settle(&mut rt, 2);
        assert!(asked_at(&rt.state.editor).is_some());
        select(&mut rt, 0..6);
        assert!(asked_at(&rt.state.editor).is_none());
    }

    /// What Refactor This converts is in this list too.
    #[test]
    fn n45_nv134_the_conversions_have_their_commands() {
        let rows = rows("a.ts", "import * as ‸a from './a';\na.b();\n");
        let commands = rows.iter().filter_map(|row| match row {
            Row::Command(it) => Some(it.command),
            Row::Edits { .. } => None,
        });
        let commands: Vec<&str> = commands.collect();
        assert_eq!(commands, [CONVERT_IMPORT]);
    }
}
