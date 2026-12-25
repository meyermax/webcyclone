//! The refactorings that give an expression or a type a name, in the window (N18, N47, NV-142, NV-144, NV-145, NV-146,
//! docs/decisions/0187): which one, which of its occurrences, where a field gets its value, then the name in the text.

use std::{ops::Range, sync::Arc};

use rust_i18n::t;
use webcyclone_core::api::errors::ApiError;

use super::{
    choice::{self, List, Row},
    code::{Code, Draft, Refused, name_of},
    constant,
    expressions::{self, occurrences, scope_of, shown},
    extract,
    field::{self, Init},
    in_place::{self, Drafts, OF_A_VARIABLE, Words},
    interface, parameter, types, variable,
};
use crate::{
    editor::{
        Editor,
        completion::own::unit_of,
        find, follow_the_front,
        language::tools,
        syntax::{Id, Role},
    },
    window::State,
};

/// The commands: Introduce Variable, Constant, Field, Parameter, Extract Type Alias, Interface.
pub const VARIABLE: &str = "editor.introduce-variable";
pub const CONSTANT: &str = "editor.introduce-constant";
pub const FIELD: &str = "editor.introduce-field";
pub const PARAMETER: &str = "editor.introduce-parameter";
pub const TYPE_ALIAS: &str = "editor.extract-type-alias";
pub const INTERFACE: &str = "editor.extract-interface";

/// What an expression, or a type, becomes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Becomes {
    Variable,
    Constant,
    Field,
    Parameter,
    TypeAlias,
    Interface,
}

impl Becomes {
    pub fn by(command: &str) -> Option<Self> {
        Some(match command {
            VARIABLE => Self::Variable,
            CONSTANT => Self::Constant,
            FIELD => Self::Field,
            PARAMETER => Self::Parameter,
            TYPE_ALIAS => Self::TypeAlias,
            INTERFACE => Self::Interface,
            _ => return None,
        })
    }

    fn is_a_type(self) -> bool {
        matches!(self, Self::TypeAlias | Self::Interface)
    }

    /// What it may be about at the caret, the innermost first.
    fn candidates(self, code: &Code, selection: Range<usize>) -> Result<Vec<Id>, Refused> {
        match self.is_a_type() {
            true => types::candidates(code, selection, self == Self::Interface),
            false => expressions::candidates(code, selection),
        }
    }

    /// Every place that the name can stand for, in the order of the text.
    fn places(self, code: &Code, value: Id) -> Vec<Id> {
        let syntax = &code.syntax;
        match self {
            Self::Variable => occurrences(code, value, scope_of(code, value)),
            Self::Constant => occurrences(code, value, syntax.root()),
            Self::Field => field::places(code, value),
            Self::Parameter => {
                let function = parameter::function_of(code, value);
                let body = function.and_then(|function| syntax.child(function, Role::Body));
                body.map_or_else(Vec::new, |body| occurrences(code, value, body))
            }
            Self::TypeAlias | Self::Interface => types::occurrences(code, value),
        }
    }

    /// The name it gets at first.
    fn name(self, code: &Code, value: Id) -> String {
        let syntax = &code.syntax;
        let name = match self.is_a_type() {
            true => String::new(),
            false => name_of(code, value),
        };
        match self {
            Self::Variable => {
                let around = syntax.statement_of(value).and_then(|of| syntax.parent(of));
                code.free_name(&name, around.unwrap_or(syntax.root()))
            }
            Self::Constant => {
                let name = match constant::is_written_out(code, value) {
                    true => constant::in_capitals(&name),
                    false => name,
                };
                code.free_name(&name, syntax.root())
            }
            Self::Field => code.free_member(&name, value),
            Self::TypeAlias | Self::Interface => {
                code.free_name(&types::name_for(code, value), syntax.root())
            }
            Self::Parameter => {
                let function = parameter::function_of(code, value);
                code.free_name(&name, function.unwrap_or(syntax.root()))
            }
        }
    }
}

/// An expression that becomes something.
#[derive(Clone)]
struct Asked {
    tab: u64,
    code: Arc<Code>,
    becomes: Becomes,
    value: Id,
}

impl Asked {
    fn draft(&self, editor: &Editor, places: &[Id], init: Init) -> Result<Draft, Refused> {
        let unit = unit_in(editor, self.tab);
        self.drafted(
            places,
            init,
            in_place::chosen(editor, self.words(init)),
            &unit,
        )
    }

    fn drafted(&self, places: &[Id], init: Init, word: &str, unit: &str) -> Result<Draft, Refused> {
        let (code, value) = (&self.code, self.value);
        match self.becomes {
            Becomes::Variable => variable::introduced(code, value, places, word, unit),
            Becomes::Constant => constant::introduced(code, value, places),
            Becomes::Field => field::introduced(code, value, places, init, word, unit),
            Becomes::Parameter => parameter::introduced(code, value, places),
            Becomes::TypeAlias => types::introduced(code, value, places, false),
            Becomes::Interface => types::introduced(code, value, places, true),
        }
    }

    /// Where the value can be given; for all but a field there is one place.
    fn inits(&self, places: &[Id]) -> Result<Vec<Init>, Refused> {
        let mut why = None;
        let all: &[Init] = match self.becomes {
            Becomes::Field => &Init::ALL,
            _ => &[Init::Declaration],
        };
        let mut found = all.to_vec();
        found.retain(|init| match self.drafted(places, *init, "", "  ") {
            Ok(_) => true,
            Err(refused) => {
                why.get_or_insert(refused);
                false
            }
        });
        match (found.is_empty(), why) {
            (true, Some(why)) => Err(why),
            _ => Ok(found),
        }
    }

    fn words(&self, init: Init) -> Words {
        match self.becomes {
            Becomes::Variable => OF_A_VARIABLE,
            Becomes::Field => field::words(&self.code, self.value, init),
            Becomes::Constant | Becomes::Parameter | Becomes::TypeAlias | Becomes::Interface => &[],
        }
    }
}

/// What a refactoring says when it is not done.
fn said(refused: &Refused) -> String {
    match refused {
        Refused::NothingHere => t!("editor.refactor.refused.nothing_here"),
        Refused::NotOneExpression => t!("editor.refactor.refused.not_one_expression"),
        Refused::NotUnderstood => t!("editor.refactor.refused.not_understood"),
        Refused::UsesWhatIsInside(name) => {
            t!("editor.refactor.refused.uses_what_is_inside", name = name)
        }
        Refused::NotInAClass => t!("editor.refactor.refused.not_in_a_class"),
        Refused::NotInAFunction => t!("editor.refactor.refused.not_in_a_function"),
        Refused::TakesTheRest => t!("editor.refactor.refused.takes_the_rest"),
        Refused::NotWholeStatements => t!("editor.refactor.refused.not_whole_statements"),
        Refused::LeavesInTheMiddle => t!("editor.refactor.refused.leaves_in_the_middle"),
        Refused::NotAType => t!("editor.refactor.refused.not_a_type"),
        Refused::NoMembers => t!("editor.refactor.refused.no_members"),
        Refused::NothingToDelete => t!("editor.refactor.refused.nothing_to_delete"),
        Refused::NothingToInline => t!("editor.refactor.refused.nothing_to_inline"),
        Refused::HasNoUsages(name) => t!("editor.refactor.refused.has_no_usages", name = name),
        Refused::IsAnotherThere(name) => {
            t!("editor.refactor.refused.is_another_there", name = name)
        }
        Refused::HasNoValue(name) => t!("editor.refactor.refused.has_no_value", name = name),
        Refused::IsChanged(name) => t!("editor.refactor.refused.is_changed", name = name),
        Refused::NeedsAName(name) => t!("editor.refactor.refused.needs_a_name", name = name),
        Refused::IsNotCalled(line) => t!("editor.refactor.refused.is_not_called", line = line),
        Refused::CallsItself => t!("editor.refactor.refused.calls_itself"),
        Refused::ReturnsInTheMiddle => t!("editor.refactor.refused.returns_in_the_middle"),
        Refused::IsInAnExpression => t!("editor.refactor.refused.is_in_an_expression"),
        Refused::IsNotAwaited => t!("editor.refactor.refused.is_not_awaited"),
        Refused::HasADefault(name) => t!("editor.refactor.refused.has_a_default", name = name),
        Refused::NotAnExport => t!("editor.refactor.refused.not_an_export"),
        Refused::NotAnImport => t!("editor.refactor.refused.not_an_import"),
        Refused::HasADefaultExport => t!("editor.refactor.refused.has_a_default_export"),
        Refused::IsExported(name) => t!("editor.refactor.refused.is_exported", name = name),
        Refused::ExportsSeveral => t!("editor.refactor.refused.exports_several"),
        Refused::IsUsedAsAWhole(name, line) => t!(
            "editor.refactor.refused.is_used_as_a_whole",
            name = name,
            line = line
        ),
        Refused::NothingToDestructure => t!("editor.refactor.refused.nothing_to_destructure"),
        Refused::NotAFunction => t!("editor.refactor.refused.not_a_function"),
        Refused::NoParameters => t!("editor.refactor.refused.no_parameters"),
        Refused::NotPlainParameters => t!("editor.refactor.refused.not_plain_parameters"),
        Refused::HasSignatures(name) => {
            t!("editor.refactor.refused.has_signatures", name = name)
        }
        Refused::MayBeUndefined(name) => {
            t!("editor.refactor.refused.may_be_undefined", name = name)
        }
        Refused::IsAsBefore => t!("editor.refactor.refused.is_as_before"),
    }
    .into_owned()
}

pub(super) fn refuse(editor: &mut Editor, refused: &Refused) {
    tools::say(editor, said(refused));
    editor.touched();
}

/// The code of the tab in front, with its number; the person is told when it is not one that is refactored here.
pub(super) fn code_in_front(editor: &mut Editor) -> Option<(u64, Code)> {
    follow_the_front(editor);
    let tab = editor.front()?;
    let id = tab.id;
    if let Some(code) = Code::read(&tab.language, tab.edit.text.as_str().into()) {
        return Some((id, code));
    }
    tools::say(
        editor,
        t!("editor.refactor.refused.not_a_script").into_owned(),
    );
    editor.touched();
    None
}

/// What one more level of the indentation of a tab is.
pub(super) fn unit_in(editor: &Editor, id: u64) -> String {
    editor.tab(id).map(unit_of).unwrap_or_default()
}

/// Whether the text of a tab is the one that the code was read from: another edit may have come while a list was open.
pub(super) fn is_of(editor: &Editor, id: u64, code: &Code) -> bool {
    let tab = editor.tab(id);
    tab.is_some_and(|tab| tab.edit.text.as_str() == &*code.text)
}

/// The refactorings of this module: ask what there is to ask, then the name is in the text.
pub fn introduce(s: &mut State, becomes: Becomes) -> Result<(), ApiError> {
    let editor = &mut s.editor;
    let Some((id, code)) = code_in_front(editor) else {
        return Ok(());
    };
    let selection = editor.tab(id).map(find::selected).unwrap_or_default();
    let at = selection.start;
    let found = becomes.candidates(&code, selection);
    if becomes == Becomes::Interface
        && found.is_err()
        && let Some(class) = interface::class_at(&code, at)
    {
        extract::interface_of(editor, id, Arc::new(code), class);
        return Ok(());
    }
    let title = match becomes.is_a_type() {
        true => t!("editor.refactor.choice.types"),
        false => t!("editor.refactor.choice.expressions"),
    };
    let title = title.into_owned();
    with_one_of(s, id, code, found, title, move |s, code, value| {
        let value = code.syntax.bare(value);
        let asked = Asked {
            tab: id,
            code,
            becomes,
            value,
        };
        ask_how_many(s, asked);
    });
    Ok(())
}

/// Asks which of the expressions, or of the types, around the caret is meant, when there are several.
pub(super) fn with_one_of(
    s: &mut State,
    id: u64,
    code: Code,
    found: Result<Vec<Id>, Refused>,
    title: String,
    then: impl FnOnce(&mut State, Arc<Code>, Id) + Send + Sync + 'static,
) {
    let found = match found {
        Ok(found) => found,
        Err(refused) => return refuse(&mut s.editor, &refused),
    };
    let code = Arc::new(code);
    if let [only] = found[..] {
        return then(s, code, only);
    }
    let rows = found.iter().map(|expression| {
        let place = code.syntax.range(*expression);
        Row::new(shown(&code, *expression), vec![place])
    });
    let list = List {
        title,
        rows: rows.collect(),
        has_digits: false,
    };
    choice::ask(&mut s.editor, id, list, move |s, at| {
        then(s, code, found[at]);
    });
}

/// Whether something at the caret can become this.
pub fn is_possible(code: &Arc<Code>, selection: Range<usize>, becomes: Becomes) -> bool {
    let is_in_a_class = || interface::class_at(code, selection.start).is_some();
    if becomes == Becomes::Interface && is_in_a_class() {
        return code.is_typed;
    }
    let found = becomes.candidates(code, selection).unwrap_or_default();
    found.into_iter().any(|value| {
        let asked = Asked {
            tab: 0,
            code: code.clone(),
            becomes,
            value: code.syntax.bare(value),
        };
        asked.inits(&[asked.value]).is_ok()
    })
}

/// The expression is known: how many of its occurrences become the name.
fn ask_how_many(s: &mut State, asked: Asked) {
    let one = vec![asked.value];
    if let Err(refused) = asked.inits(&one) {
        return refuse(&mut s.editor, &refused);
    }
    let all = asked.becomes.places(&asked.code, asked.value);
    if all.len() < 2 || asked.inits(&all).is_err() {
        return ask_where_the_value_is(s, asked, one);
    }
    let range = |id: &Id| asked.code.syntax.range(*id);
    let rows = vec![
        Row::new(
            t!("editor.refactor.choice.this_only").into_owned(),
            vec![range(&asked.value)],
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
    choice::ask(&mut s.editor, asked.tab, list, move |s, at| {
        let places = if at == 0 { one } else { all };
        ask_where_the_value_is(s, asked, places);
    });
}

/// The places are known: where a field gets its value.
fn ask_where_the_value_is(s: &mut State, asked: Asked, places: Vec<Id>) {
    let inits = asked.inits(&places).unwrap_or_default();
    if let [only] = inits[..] {
        return name(&mut s.editor, &asked, &places, only);
    }
    let label = |init: &Init| match init {
        Init::Declaration => t!("editor.refactor.choice.in_the_declaration"),
        Init::Here => t!("editor.refactor.choice.in_the_method"),
        Init::Constructor => t!("editor.refactor.choice.in_the_constructor"),
    };
    let rows = inits
        .iter()
        .map(|init| Row::new(label(init).into_owned(), Vec::new()));
    let list = List {
        title: t!("editor.refactor.choice.inits").into_owned(),
        rows: rows.collect(),
        has_digits: false,
    };
    choice::ask(&mut s.editor, asked.tab, list, move |s, at| {
        name(&mut s.editor, &asked, &places, inits[at]);
    });
}

/// Everything is known but the name, which the person types in `places` and in the declaration.
fn name(editor: &mut Editor, asked: &Asked, places: &[Id], init: Init) {
    if !is_of(editor, asked.tab, &asked.code) {
        return;
    }
    match asked.draft(editor, places, init) {
        Ok(plain) => {
            let (code, value) = (&asked.code, asked.value);
            let language = editor.tab(asked.tab).map(|tab| tab.language.clone());
            let language = language.filter(|_| asked.becomes == Becomes::Parameter);
            let documented =
                language.and_then(|of| parameter::documented(code, value, &plain, &of));
            let drafts = Drafts { plain, documented };
            let name = asked.becomes.name(code, value);
            in_place::begin(editor, asked.tab, drafts, &name, asked.words(init));
        }
        Err(refused) => refuse(editor, &refused),
    }
}
