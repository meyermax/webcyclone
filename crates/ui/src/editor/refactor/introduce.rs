//! The refactorings that give an expression a name, in the window (N18, NV-142, docs/decisions/0187): which expression,
//! which of its occurrences, then the name in the text.

use std::sync::Arc;

use rust_i18n::t;
use webcyclone_core::api::errors::ApiError;

use super::{
    choice::{self, List, Row},
    code::{Code, Draft, Refused, name_of},
    expressions::{candidates, occurrences, scope_of, shown},
    in_place::{self, Start},
    variable,
};
use crate::{
    editor::{
        Editor, completion::own::unit_of, find, follow_the_front, language::tools, syntax::Id,
    },
    window::State,
};

/// The command of Introduce Variable.
pub const VARIABLE: &str = "editor.introduce-variable";

/// What a refactoring says when it is not done.
fn said(refused: &Refused) -> String {
    match refused {
        Refused::NothingHere => t!("editor.refactor.refused.nothing_here"),
        Refused::NotOneExpression => t!("editor.refactor.refused.not_one_expression"),
        Refused::NotUnderstood => t!("editor.refactor.refused.not_understood"),
        Refused::UsesWhatIsInside(name) => {
            t!("editor.refactor.refused.uses_what_is_inside", name = name)
        }
    }
    .into_owned()
}

fn refuse(editor: &mut Editor, refused: &Refused) {
    tools::say(editor, said(refused));
    editor.touched();
}

/// Introduce Variable: asks what there is to ask, then the name is in the text.
pub fn variable(s: &mut State) -> Result<(), ApiError> {
    let editor = &mut s.editor;
    follow_the_front(editor);
    let Some(tab) = editor.front() else {
        return Ok(());
    };
    let (id, selection) = (tab.id, find::selected(tab));
    let Some(code) = Code::read(&tab.language, tab.edit.text.as_str().into()) else {
        let only = t!("editor.refactor.refused.not_a_script").into_owned();
        tools::say(editor, only);
        editor.touched();
        return Ok(());
    };
    let found = match candidates(&code, selection) {
        Ok(found) => found,
        Err(refused) => {
            refuse(editor, &refused);
            return Ok(());
        }
    };
    let code = Arc::new(code);
    if let [only] = found[..] {
        ask_how_many(s, id, code, only);
        return Ok(());
    }
    let rows = found.iter().map(|expression| {
        let place = code.syntax.range(*expression);
        Row::new(shown(&code, *expression), vec![place])
    });
    let list = List {
        title: t!("editor.refactor.choice.expressions").into_owned(),
        rows: rows.collect(),
        has_digits: false,
    };
    choice::ask(editor, id, list, move |s, at| {
        ask_how_many(s, id, code, found[at]);
    });
    Ok(())
}

/// The expression is known: how many of its occurrences become the name.
fn ask_how_many(s: &mut State, id: u64, code: Arc<Code>, value: Id) {
    let editor = &mut s.editor;
    let Some(tab) = editor.tab(id) else {
        return;
    };
    let unit = unit_of(tab);
    let word = editor.parts.refactor.word.text();
    let value = code.syntax.bare(value);
    let all = occurrences(&code, value, scope_of(&code, value));
    let one = match variable::introduced(&code, value, &[value], word, &unit) {
        Ok(draft) => draft,
        Err(refused) => {
            refuse(editor, &refused);
            return;
        }
    };
    let more = (all.len() > 1).then(|| variable::introduced(&code, value, &all, word, &unit));
    let Some(Ok(more)) = more else {
        name(editor, id, &code, value, &[value], one);
        return;
    };
    let range = |id: &Id| code.syntax.range(*id);
    let rows = vec![
        Row::new(
            t!("editor.refactor.choice.this_only").into_owned(),
            vec![range(&value)],
        ),
        Row::new(
            t!("editor.refactor.choice.all", count = all.len()).into_owned(),
            all.iter().map(range).collect(),
        ),
    ];
    let list = List {
        title: t!("editor.refactor.choice.occurrences").into_owned(),
        rows,
        has_digits: false,
    };
    choice::ask(editor, id, list, move |s, at| match at {
        0 => name(&mut s.editor, id, &code, value, &[value], one),
        _ => name(&mut s.editor, id, &code, value, &all, more),
    });
}

/// Everything is known but the name, which the person types in `places` and in the declaration.
fn name(editor: &mut Editor, id: u64, code: &Code, value: Id, places: &[Id], draft: Draft) {
    // The text is the one the edits are for: another edit may have come while the list was open.
    if editor
        .tab(id)
        .is_none_or(|tab| tab.edit.text.as_str() != &*code.text)
    {
        return;
    }
    let scope = code.syntax.statement_of(value);
    let scope = scope.and_then(|statement| code.syntax.parent(statement));
    let free = code.free_name(&name_of(code, value), scope.unwrap_or(code.syntax.root()));
    let named = draft.named(&free);
    // The declaration is before all the places, unless it is in the first one of them.
    let declared = named.names.len().saturating_sub(places.len());
    let number = places.iter().position(|place| *place == value);
    let start = Start {
        ends_at: number.unwrap_or_default() + declared,
        named,
        has_a_word: true,
    };
    in_place::begin(editor, id, start);
}
