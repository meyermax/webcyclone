//! The commands and the settings of the part in the window (docs/decisions/0178): what is in front goes into a pure function
//! of the neighbours, what comes out goes into the field.

use rune::{Caret, Tx};
use webcyclone_core::api::{
    commands::{Argument, Command},
    errors::ApiError,
    languages::Language,
    manifest::Contribution,
    settings::{Setting, SettingChoice, Settings as _},
    values::{Value, ValueKind},
};

use super::{
    change::Change,
    chooser::{self, Purpose},
    clipboard::LineGoes,
    comments::{self, Comments},
    complete, copies,
    copying::{
        self, COPY_LINE, KEPT_COPIES, PASTE_COPIED_LINE, PASTE_ESCAPES, PASTE_JSX, PASTE_STARS,
        SELECT_COPIED_LINE,
    },
    jsdoc,
    keys::{
        CLOSE_TAGS, COMMENT_CONTINUES, DOLLAR_SURROUNDS, PAIR_BRACKETS, PAIR_QUOTES,
        QUOTE_ATTRIBUTES, RENAME_TAGS, STRING_BECOMES_TEMPLATE, SURROUND_SELECTION,
        TAB_LEAVES_BRACKETS,
    },
    lines, moving,
    scan::{Family, Place},
};
use crate::{
    editor::{Editor, edits, no_editor, plugin, sight},
    key_contexts,
    window::State,
};

/// Whether the caret goes to the next line after Comment with Line Comment (E4).
pub const COMMENT_MOVES_CARET: &str = "editor.comment-moves-caret";

/// Opens the list of the last copies ([`copying::ask_to_choose`]).
pub const PASTE_FROM_HISTORY: &str = "editor.paste-from-history";
/// Open the lists of [`surround`](super::surround).
pub const SURROUND_WITH: &str = "editor.surround-with";
pub const UNWRAP: &str = "editor.unwrap";

/// The commands that ask with a list, and the keys of their titles.
const ASKING: [(&str, &str); 3] = [
    (
        PASTE_FROM_HISTORY,
        "editor.typing.commands.paste_from_history",
    ),
    (SURROUND_WITH, "editor.typing.commands.surround_with"),
    (UNWRAP, "editor.typing.commands.unwrap"),
];

/// The settings that are on or off: the key, what it is at first, the key of its text.
const SWITCHES: [(&str, bool, &str); 16] = [
    (
        COMMENT_MOVES_CARET,
        true,
        "editor.typing.settings.comment_moves_caret",
    ),
    (COPY_LINE, true, "editor.typing.settings.copy_line"),
    (
        SELECT_COPIED_LINE,
        true,
        "editor.typing.settings.select_copied_line",
    ),
    (PAIR_BRACKETS, true, "editor.typing.settings.pair_brackets"),
    (PAIR_QUOTES, true, "editor.typing.settings.pair_quotes"),
    (
        SURROUND_SELECTION,
        true,
        "editor.typing.settings.surround_selection",
    ),
    (
        TAB_LEAVES_BRACKETS,
        true,
        "editor.typing.settings.tab_leaves_brackets",
    ),
    (
        COMMENT_CONTINUES,
        true,
        "editor.typing.settings.comment_continues",
    ),
    (
        STRING_BECOMES_TEMPLATE,
        true,
        "editor.typing.settings.string_becomes_template",
    ),
    (
        DOLLAR_SURROUNDS,
        true,
        "editor.typing.settings.dollar_surrounds_selection",
    ),
    (
        PASTE_ESCAPES,
        true,
        "editor.typing.settings.paste_escapes_in_strings",
    ),
    (
        PASTE_STARS,
        true,
        "editor.typing.settings.paste_continues_comment",
    ),
    (PASTE_JSX, true, "editor.typing.settings.paste_html_as_jsx"),
    (CLOSE_TAGS, true, "editor.typing.settings.close_tags"),
    (
        QUOTE_ATTRIBUTES,
        true,
        "editor.typing.settings.quote_attributes",
    ),
    (
        RENAME_TAGS,
        true,
        "editor.typing.settings.rename_paired_tags",
    ),
];

/// The document of a tab, as a command finds it.
pub struct Here<'a> {
    editor: &'a Editor,
    pub text: &'a str,
    /// The main one first.
    pub carets: Vec<Caret>,
    /// Of the contract (`documents.wit`), or the one of a plugin.
    pub language: &'a str,
    /// A level of the indentation of the document.
    pub unit: String,
}

impl<'a> Here<'a> {
    pub fn of(editor: &'a Editor, id: u64) -> Option<Self> {
        let tab = editor.tab(id)?;
        let size = tab.indentation.size as usize;
        Some(Self {
            editor,
            text: &tab.edit.text,
            carets: tab.edit.carets(),
            language: &tab.language,
            unit: match tab.indentation.tabs {
                true => "\t".to_owned(),
                false => " ".repeat(size),
            },
        })
    }

    /// How the code at the main caret is written.
    pub fn family(&self) -> Option<Family> {
        let at = self.carets.first()?.focus;
        Family::of(Place::of(self.text, self.language, at).language)
    }

    fn setting(&self, key: &str) -> Option<Value> {
        let link = self.editor.link.as_ref()?;
        link.settings.get(key.into()).ok()
    }

    /// The value of a setting of the part that has a choice; empty: none was read.
    pub fn choice(&self, key: &str) -> String {
        match self.setting(key) {
            Some(Value::Text(choice)) => choice,
            _ => String::new(),
        }
    }

    /// How many copies Paste from History has.
    pub fn kept_copies(&self) -> usize {
        match self.setting(KEPT_COPIES) {
            Some(Value::Integer(kept)) => usize::try_from(kept).unwrap_or(1),
            _ => copies::LIMIT,
        }
    }

    /// Whether a setting of the part is on.
    pub fn is_on(&self, key: &str) -> bool {
        match self.setting(key) {
            Some(Value::Boolean(on)) => on,
            _ => SWITCHES
                .iter()
                .any(|(switch, default, _)| *switch == key && *default),
        }
    }

    /// The record of the language when it is one of a plugin (PL-11).
    pub fn of_a_plugin(&self) -> Option<Language> {
        let link = self.editor.link.as_ref()?;
        let entry = link.calls.registry().find::<Language>(self.language)?;
        Some(entry.value.clone())
    }
}

/// A command that changes the text in front.
struct Edits {
    id: &'static str,
    title_key: &'static str,
    change: fn(&Here<'_>) -> Change,
}

const COMMANDS: [Edits; 19] = [
    Edits {
        id: "editor.comment-line",
        title_key: "editor.typing.commands.comment_line",
        change: comment_line,
    },
    Edits {
        id: "editor.comment-block",
        title_key: "editor.typing.commands.comment_block",
        change: comment_block,
    },
    Edits {
        id: "editor.duplicate-line",
        title_key: "editor.typing.commands.duplicate_line",
        change: |here| lines::duplicate(here.text, &here.carets),
    },
    Edits {
        id: "editor.delete-line",
        title_key: "editor.typing.commands.delete_line",
        change: |here| lines::delete(here.text, &here.carets),
    },
    Edits {
        id: "editor.move-line-up",
        title_key: "editor.typing.commands.move_line_up",
        change: |here| lines::shift(here.text, &here.carets, true),
    },
    Edits {
        id: "editor.move-line-down",
        title_key: "editor.typing.commands.move_line_down",
        change: |here| lines::shift(here.text, &here.carets, false),
    },
    Edits {
        id: "editor.join-lines",
        title_key: "editor.typing.commands.join_lines",
        change: |here| lines::join(here.text, &here.carets, here.family()),
    },
    Edits {
        id: "editor.start-new-line",
        title_key: "editor.typing.commands.start_new_line",
        change: |here| lines::new_line_after(here.text, &here.carets, &here.unit),
    },
    Edits {
        id: "editor.start-new-line-before",
        title_key: "editor.typing.commands.start_new_line_before",
        change: |here| lines::new_line_before(here.text, &here.carets, &here.unit),
    },
    Edits {
        id: "editor.split-line",
        title_key: "editor.typing.commands.split_line",
        change: |here| lines::split(here.text, &here.carets, &here.unit),
    },
    Edits {
        id: "editor.toggle-case",
        title_key: "editor.typing.commands.toggle_case",
        change: |here| lines::toggle_case(here.text, &here.carets),
    },
    Edits {
        id: "editor.sort-lines",
        title_key: "editor.typing.commands.sort_lines",
        change: |here| lines::sort(here.text, &here.carets),
    },
    Edits {
        id: "editor.reverse-lines",
        title_key: "editor.typing.commands.reverse_lines",
        change: |here| lines::reverse(here.text, &here.carets),
    },
    Edits {
        id: "editor.fix-doc-comment",
        title_key: "editor.typing.commands.fix_doc_comment",
        change: fix_doc_comment,
    },
    Edits {
        id: "editor.complete-statement",
        title_key: "editor.typing.commands.complete_statement",
        change: complete_statement,
    },
    Edits {
        id: "editor.move-statement-up",
        title_key: "editor.typing.commands.move_statement_up",
        change: |here| moving::statement(here.text, &here.carets, here.language, &here.unit, true),
    },
    Edits {
        id: "editor.move-statement-down",
        title_key: "editor.typing.commands.move_statement_down",
        change: |here| moving::statement(here.text, &here.carets, here.language, &here.unit, false),
    },
    Edits {
        id: "editor.move-element-left",
        title_key: "editor.typing.commands.move_element_left",
        change: |here| moving::element(here.text, &here.carets, here.language, true),
    },
    Edits {
        id: "editor.move-element-right",
        title_key: "editor.typing.commands.move_element_right",
        change: |here| moving::element(here.text, &here.carets, here.language, false),
    },
];

/// The commands and the settings of the part, for the manifest.
pub fn contributions() -> Vec<Contribution> {
    let commands = COMMANDS.iter().map(|command| {
        Command {
            id: command.id.into(),
            title_key: command.title_key.into(),
            condition: Some(key_contexts::EDITOR.into()),
            parameters: Vec::new(),
        }
        .into()
    });
    let switches = SWITCHES.iter().map(|(key, default, description_key)| {
        Setting {
            key: (*key).into(),
            kind: ValueKind::Boolean,
            default: Value::Boolean(*default),
            description_key: (*description_key).into(),
            choices: Vec::new(),
            program: false,
        }
        .into()
    });
    let titles = [
        "editor.typing.settings.paste_copied_line_above",
        "editor.typing.settings.paste_copied_line_below",
        "editor.typing.settings.paste_copied_line_at_the_caret",
    ];
    let choices = LineGoes::CHOICES.into_iter().zip(titles);
    let choices = choices.map(|(choice, title_key)| SettingChoice {
        value: Value::Text(choice.into()),
        title_key: title_key.into(),
    });
    let paste_copied_line = Setting {
        key: PASTE_COPIED_LINE.into(),
        kind: ValueKind::Text,
        default: Value::Text(LineGoes::CHOICES[0].into()),
        description_key: "editor.typing.settings.paste_copied_line".into(),
        choices: choices.collect(),
        program: false,
    };
    let kept_copies = Setting {
        key: KEPT_COPIES.into(),
        kind: ValueKind::Integer,
        default: Value::Integer(copies::LIMIT as i64),
        description_key: "editor.typing.settings.kept_copies".into(),
        choices: Vec::new(),
        program: false,
    };
    let asking = ASKING.into_iter().map(|(id, title_key)| {
        Command {
            id: id.into(),
            title_key: title_key.into(),
            parameters: Vec::new(),
            condition: Some(key_contexts::EDITOR.into()),
        }
        .into()
    });
    commands
        .chain(asking)
        .chain(switches)
        .chain([paste_copied_line.into(), kept_copies.into()])
        .collect()
}

/// Runs a command of the part, or Copy, Cut and Paste of the editors; `None`: it is another one's.
pub fn run(
    s: &mut State,
    command: &str,
    _args: &[Argument],
    tx: &mut Tx,
) -> Option<Result<(), ApiError>> {
    let edits = COMMANDS.iter().find(|edits| edits.id == command);
    let is_of_the_clipboard = [plugin::COPY, plugin::CUT, plugin::PASTE].contains(&command);
    let asks = ASKING.iter().any(|(id, _)| *id == command);
    if edits.is_none() && !is_of_the_clipboard && !asks {
        return None;
    }
    // The keys typed into the bar of Go to Line and into our list are not about the text behind it (ED-3).
    let bar = s.editor.go_to_line.as_ref();
    if bar.is_some_and(|bar| bar.field.focused) || chooser::is_open(&s.editor) {
        return Some(Ok(()));
    }
    let Some(id) = s.editor.front().map(|tab| tab.id) else {
        return Some(Err(no_editor(command)));
    };
    match (edits, command) {
        (Some(edits), _) => {
            let change = Here::of(&s.editor, id).map(|here| (edits.change)(&here));
            make(&mut s.editor, id, &change.unwrap_or_default());
        }
        (None, plugin::PASTE) => copying::ask_to_paste(&s.editor, tx),
        (None, PASTE_FROM_HISTORY) => copying::ask_to_choose(&mut s.editor, tx),
        (None, SURROUND_WITH) => chooser::ask(&mut s.editor, Purpose::Surround),
        (None, UNWRAP) => chooser::ask(&mut s.editor, Purpose::Unwrap),
        (None, _) => {
            copying::copy(s, command == plugin::CUT, tx);
        }
    }
    Some(Ok(()))
}

/// Writes a change into the text of a tab, one step of undo, and puts the carets where it says. Whether anything changed.
pub fn make(editor: &mut Editor, id: u64, change: &Change) -> bool {
    let Some(tab) = editor.tab_mut(id) else {
        return false;
    };
    if tab.is_composing() || change.is_nothing() {
        return false;
    }
    let carets = change.carets_after(&tab.edit.carets());
    if let Some(edit) = change.as_one(&tab.edit.text) {
        return edits::make_with_carets(editor, id, &[edit], &carets);
    }
    // Only the carets move.
    let Some((main, others)) = carets.split_first() else {
        return false;
    };
    tab.edit.set_carets(*main, others.iter().copied());
    sight::want(editor, id);
    editor.touched();
    true
}

/// Works with the comments of the document: the ones of its built-in language, or the ones a plugin says.
fn with_comments(here: &Here<'_>, f: impl FnOnce(Comments<'_>) -> Change) -> Change {
    let Some(language) = here.of_a_plugin() else {
        return f(comments::comments_of(here.language));
    };
    f(Comments {
        line: language.comment.as_deref(),
        block: language
            .block_comment
            .as_ref()
            .map(|marks| (marks.open.as_str(), marks.close.as_str())),
    })
}

fn comment_line(here: &Here<'_>) -> Change {
    let goes_down = here.is_on(COMMENT_MOVES_CARET);
    with_comments(here, |document| {
        let at = |at| comments::comments_at(here.text, here.language, document, at);
        comments::comment_lines(here.text, &here.carets, at, goes_down)
    })
}

/// The statement is the one of the main caret, which stays alone, as in the reference.
fn complete_statement(here: &Here<'_>) -> Change {
    let caret = here.carets.first();
    let change =
        caret.map(|caret| complete::statement(here.text, caret, here.language, &here.unit));
    change.unwrap_or_default()
}

/// The documentation is the one of the function at the main caret; the others stay where they are.
fn fix_doc_comment(here: &Here<'_>) -> Change {
    let caret = here.carets.first();
    let change = caret.and_then(|caret| jsdoc::fix(here.text, caret, here.language));
    change.unwrap_or_default()
}

fn comment_block(here: &Here<'_>) -> Change {
    with_comments(here, |document| {
        comments::comment_block(
            here.text,
            &here.carets,
            |at| comments::comments_at(here.text, here.language, document, at),
            |comments, range| comments::comment_around(here.text, here.language, comments, range),
        )
    })
}
