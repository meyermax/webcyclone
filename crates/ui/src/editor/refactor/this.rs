//! Refactor This (N46, NV-137, docs/decisions/0187): the refactorings that work at the caret, as the list of [`choice`]
//! with a digit for each of them. A server may know more of them, as TypeScript 5 and 6 do (N16, docs/decisions/0217): they
//! come after ours, when it answers, and show what they change before it is done.

use std::sync::Arc;

use rust_i18n::t;
use webcyclone_core::{
    Answer,
    api::{documents::Document as Record, errors::ApiError, languages::CodeAction},
};

use super::{
    asked,
    choice::{self, List, Row},
    code::Code,
    conversions,
    copying::COPY_TO,
    declarations::MOVE_SYMBOL,
    delete::SAFE_DELETE,
    extract,
    inline::{self, INLINE},
    introduce::{self, Becomes, CONSTANT, FIELD, INTERFACE, PARAMETER, TYPE_ALIAS, VARIABLE},
    removal::declared_at,
    signature::{changing::CHANGE_SIGNATURE, function_at},
};
use crate::{
    editor::{Editor, Tab, find, follow_the_front, language, language::tools, menu},
    window::State,
};

/// The command of the list.
pub const REFACTOR_THIS: &str = "editor.refactor-this";

/// The refactorings in the order of the list.
const REFACTORINGS: [&str; 13] = [
    language::RENAME,
    CHANGE_SIGNATURE,
    MOVE_SYMBOL,
    COPY_TO,
    VARIABLE,
    CONSTANT,
    FIELD,
    PARAMETER,
    extract::METHOD,
    TYPE_ALIAS,
    INTERFACE,
    INLINE,
    SAFE_DELETE,
];

/// Whether a refactoring has something to do at the caret. What needs the server says so when it is asked.
fn is_possible(tab: &Tab, code: Option<&Arc<Code>>, command: &str) -> bool {
    let of_the_code = |is_possible: &dyn Fn(&Arc<Code>) -> bool| code.is_some_and(is_possible);
    if let Some(becomes) = Becomes::by(command) {
        return of_the_code(&|code| introduce::is_possible(code, find::selected(tab), becomes));
    }
    match command {
        language::RENAME => {
            let is_of_a_name =
                |letter: char| letter.is_alphanumeric() || matches!(letter, '_' | '$');
            let (before, after) = tab.edit.text.split_at(tab.edit.focus);
            before.ends_with(is_of_a_name) || after.starts_with(is_of_a_name)
        }
        extract::METHOD => of_the_code(&|code| extract::is_possible(code, find::selected(tab))),
        INLINE => of_the_code(&|code| inline::is_possible(code, tab.edit.focus)),
        CHANGE_SIGNATURE => of_the_code(&|code| function_at(code, tab.edit.focus).is_ok()),
        SAFE_DELETE => of_the_code(&|code| declared_at(code, tab.edit.focus).is_some()),
        _ => true,
    }
}

/// Opens the list; the chosen refactoring runs as its own key runs it.
pub fn this(s: &mut State) -> Result<(), ApiError> {
    follow_the_front(&mut s.editor);
    let items = menu::view::items(s);
    let Some(tab) = s.editor.front() else {
        return Ok(());
    };
    let id = tab.id;
    let code = Code::read(&tab.language, tab.edit.text.as_str().into()).map(Arc::new);
    let possible = REFACTORINGS
        .into_iter()
        .filter(|command| is_possible(tab, code.as_ref(), command));
    let found = possible.filter_map(|command| {
        let mut items = items.iter();
        let item = items.find(|item| item.command == command && item.is_available)?;
        let row = Row {
            detail: item.keys.clone(),
            ..Row::new(item.title.clone(), Vec::new())
        };
        Some((command, row))
    });
    let (mut commands, mut rows): (Vec<&str>, Vec<Row>) = found.unzip();
    let conversions = code.as_deref().map_or_else(Vec::new, |code| {
        conversions::possible(code, tab.edit.focus, &tab.name)
    });
    for (command, title) in conversions {
        commands.push(command);
        rows.push(Row::new(title, Vec::new()));
    }
    let has_ours = !rows.is_empty();
    choice::ask(&mut s.editor, id, list(rows), move |s, at| {
        asked::run(&s.editor, commands[at], Vec::new());
    });
    // The list does not wait for the server.
    if !tools::ask_refactorings(&mut s.editor, has_ours) && !has_ours {
        say_nothing(&mut s.editor);
    }
    Ok(())
}

fn list(rows: Vec<Row>) -> List {
    List {
        title: t!("editor.refactor.this.title").into_owned(),
        rows,
        has_digits: true,
    }
}

fn say_nothing(editor: &mut Editor) {
    tools::say(editor, t!("editor.refactor.this.nothing").into_owned());
    editor.touched();
}

/// The one of the server that ours stands for, where ours can be done: the words of TypeScript.
const OF_PARAMETERS: &str = "Convert parameters to destructured object";

/// What a server offers for the place that the list is about.
pub(in crate::editor) struct Offered {
    pub record: Record,
    /// What was selected when it was asked.
    pub selected: (usize, usize),
    /// The list had lines of ours: they are gone with it when the person closed it.
    pub has_ours: bool,
    pub actions: Vec<Answer<CodeAction>>,
}

/// The server answered: its lines come after ours.
pub(in crate::editor) fn heard(editor: &mut Editor, offered: Offered) {
    let Offered {
        record,
        selected,
        has_ours,
        actions,
    } = offered;
    let rows = actions.into_iter().map(|action| {
        let label = action.value.title.clone();
        Row {
            offered: Some(Box::new((record.clone(), action))),
            ..Row::new(label, Vec::new())
        }
    });
    let mut rows: Vec<Row> = rows.collect();
    let Some(tab) = editor.front() else {
        return;
    };
    let (id, now) = (tab.id, (tab.edit.anchor, tab.edit.focus));
    if now != selected {
        return;
    }
    if has_ours {
        let Some(choice) = &mut editor.parts.refactor.choice else {
            return;
        };
        let parameters = t!("editor.refactor.commands.convert_parameters");
        if choice.rows().iter().any(|row| row.label == parameters) {
            rows.retain(|row| row.label != OF_PARAMETERS);
        }
        choice.add(&t!("editor.refactor.this.title"), rows);
    } else if rows.is_empty() {
        say_nothing(editor);
    } else {
        choice::ask(editor, id, list(rows), |_, _| {});
    }
}
