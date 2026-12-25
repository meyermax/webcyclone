//! The layouts of the tool windows (U26, UI-30, docs/decisions/0188): where the windows stand, how big the places are and
//! which windows are shown, under a name. The person goes from one to another and back to the one in use as it was saved.
//! Default is always there: until the person saves it, it has every window where its plugin wants it.
//!
//! The layouts are of the person, not of the project ([`file`]). Every command reads the file first, on a thread of the
//! core, and goes on when the answer comes ([`poll`]).

pub mod file;

use std::collections::VecDeque;

use async_channel::Receiver;
use rune::Tx;
use rust_i18n::t;
use webcyclone_core::{
    ErrorCode,
    api::{
        commands::{Argument, Command, Parameter},
        dialogs::{Confirmation, TextPrompt},
        errors::ApiError,
        manifest::Contribution,
        texts::{Message, MessageArgument},
        values::{Value, ValueKind},
    },
    writes,
};

use self::file::{Change, Changed, Layouts, LayoutsFile, Unreadable, Wrong};
use super::{Focus, MoveFocus, places::Layout};
use crate::{
    editor::code_view::menu::{self, Act, Item, Line, Menu, Place},
    look,
    shell::moving,
    window::State,
};

/// The list of the layouts and what can be done with them.
pub const SHOW: &str = "ui.layouts";
/// Puts the windows as the layout in use has them.
pub const RESTORE: &str = "ui.restore-layout";
/// The layout in use is what the window has now.
pub const SAVE: &str = "ui.save-layout";
/// With a name it makes the layout, without one it asks for it.
pub const SAVE_AS: &str = "ui.save-layout-as";
/// The same for another name of the layout in use.
pub const RENAME: &str = "ui.rename-layout";
/// Asks whether to delete the layout in use.
pub const DELETE: &str = "ui.delete-layout";
/// What the button of that question runs.
pub const DELETE_CONFIRMED: &str = "ui.delete-layout-confirmed";

const COMMANDS: [&str; 7] = [
    SHOW,
    RESTORE,
    SAVE,
    SAVE_AS,
    RENAME,
    DELETE,
    DELETE_CONFIRMED,
];

/// The fields for a name and the question.
pub const NAME: &str = "ui.name-of-layout";
pub const NEW_NAME: &str = "ui.new-name-of-layout";
pub const CONFIRM: &str = "ui.confirm-delete-layout";

/// The argument with the name.
const TEXT: &str = "text";
const LAYOUT: &str = "layout";

pub fn is_command(command: &str) -> bool {
    COMMANDS.contains(&command)
}

/// The commands, the fields and the question, for the plugin `ui`.
pub fn contributions() -> impl Iterator<Item = Contribution> {
    let command = |id: &str, title: &str, parameter: Option<(&str, bool)>| {
        let parameter = parameter.map(|(name, required)| Parameter {
            name: name.into(),
            kind: ValueKind::Text,
            required,
        });
        Contribution::from(Command {
            id: id.into(),
            title_key: title.into(),
            condition: None,
            parameters: parameter.into_iter().collect(),
        })
    };
    let prompt = |id: &str, title: &str, runs: &str| {
        Contribution::from(TextPrompt {
            id: id.into(),
            title_key: title.into(),
            placeholder_key: None,
            command: runs.into(),
        })
    };
    [
        command(SHOW, "commands.layouts", None),
        command(RESTORE, "commands.restore_layout", None),
        command(SAVE, "commands.save_layout", None),
        command(SAVE_AS, "commands.save_layout_as", Some((TEXT, false))),
        command(RENAME, "commands.rename_layout", Some((TEXT, false))),
        command(DELETE, "commands.delete_layout", None),
        // Only the question runs it: a required parameter keeps it out of Find Action.
        command(
            DELETE_CONFIRMED,
            "commands.delete_layout",
            Some((LAYOUT, true)),
        ),
        prompt(NAME, "layouts.name", SAVE_AS),
        prompt(NEW_NAME, "layouts.new_name", RENAME),
        Confirmation {
            id: CONFIRM.into(),
            title_key: "layouts.delete_title".into(),
            text_key: "layouts.delete_text".into(),
            confirm_key: "layouts.delete_button".into(),
            command: DELETE_CONFIRMED.into(),
        }
        .into(),
    ]
    .into_iter()
}

/// What the window does when it has the layouts.
#[derive(Clone, Debug, PartialEq)]
enum Then {
    Nothing,
    /// Puts the windows as the layout in use has them.
    Put,
    Menu,
    /// Asks for another name of the layout in use.
    AskNewName,
    AskToDelete,
    /// A name that cannot be taken is asked for again in this field.
    AskAgain(&'static str, String),
}

type Answer = Result<Changed, ApiError>;

/// What the window waits for: one thing at a time, in the order the person asked.
#[derive(Default)]
pub struct Waiting {
    asked: VecDeque<(Change, Then)>,
    now: Option<(Receiver<Answer>, Then)>,
}

/// An item of the menu of the layouts.
#[derive(Clone, Debug, PartialEq)]
pub enum Press {
    /// The layout with the name; empty: Default.
    Use(String),
    Run(&'static str),
}

/// The windows as they are now. What a view mode hid is shown in the layout.
fn layout_now(s: &State) -> Layout {
    let places = &s.shell.places;
    let modes = &s.view_modes;
    Layout {
        arrangement: modes.arrangement_without_the_mode(places.arrangement()),
        places: modes.without_the_mode(places.place_states()),
    }
}

/// Runs a command of this module.
pub(super) fn run(s: &mut State, command: &str, args: &[Argument]) -> Result<(), ApiError> {
    let of = |name: &str| {
        let argument = args.iter().find(|argument| argument.name == name);
        match argument.map(|argument| &argument.value) {
            Some(Value::Text(text)) => Some(text.clone()),
            _ => None,
        }
    };
    let (change, then) = match (command, of(TEXT)) {
        (SHOW, _) => (Change::Nothing, Then::Menu),
        (RESTORE, _) => (Change::Nothing, Then::Put),
        (SAVE, _) => (Change::Save(layout_now(s)), Then::Nothing),
        (SAVE_AS, None) => return ask_for_a_name(s, NAME, "", None),
        (SAVE_AS, Some(name)) => (
            Change::SaveAs(name.clone(), layout_now(s)),
            Then::AskAgain(NAME, name),
        ),
        (RENAME, None) => (Change::Nothing, Then::AskNewName),
        (RENAME, Some(name)) => (Change::Rename(name.clone()), Then::AskAgain(NEW_NAME, name)),
        (DELETE, _) => (Change::Nothing, Then::AskToDelete),
        _ => (
            Change::Delete(of(LAYOUT).unwrap_or_default()),
            Then::Nothing,
        ),
    };
    ask(s, change, then);
    Ok(())
}

/// An item of the menu was chosen.
pub(super) fn press(s: &mut State, press: Press) {
    match press {
        Press::Use(name) => ask(s, Change::Use(name), Then::Put),
        Press::Run(command) => super::run_command(s, command),
    }
}

fn ask(s: &mut State, change: Change, then: Then) {
    s.shell.layouts.asked.push_back((change, then));
    s.bell.ring();
}

/// Starts what was asked next, and goes on with what is answered.
pub(super) fn poll(s: &mut State, tx: &mut Tx) -> bool {
    let mut changed = false;
    if let Some((answers, then)) = s.shell.layouts.now.take() {
        match answers.try_recv() {
            Ok(answer) => {
                go_on(s, answer, then, tx);
                changed = true;
            }
            Err(async_channel::TryRecvError::Empty) => {
                s.shell.layouts.now = Some((answers, then));
            }
            Err(async_channel::TryRecvError::Closed) => {}
        }
    }
    if s.shell.layouts.now.is_none()
        && let Some((change, then)) = s.shell.layouts.asked.pop_front()
        && let Some(answers) = start(s, change)
    {
        s.shell.layouts.now = Some((answers, then));
    }
    changed
}

/// Does the change on a thread of the core.
fn start(s: &State, change: Change) -> Option<Receiver<Answer>> {
    let project = s.project.as_ref()?;
    let (say, answers) = async_channel::bounded(1);
    let bell = s.bell.clone();
    let file = project.user.as_ref().map(LayoutsFile::of);
    project.runtime.spawn(Box::pin(async move {
        let answer = answer(file, change).await;
        let _ = say.send(answer).await;
        bell.ring();
    }));
    Some(answers)
}

async fn answer(file: Option<LayoutsFile>, change: Change) -> Answer {
    let Some(file) = file else {
        // Without a place for the files of the person there is Default as the plugins want it.
        return match change {
            Change::Nothing | Change::Use(_) => Ok((Layouts::default(), None)),
            _ => Err(no_place()),
        };
    };
    if change == Change::Nothing {
        let read = file.read().map(|layouts| (layouts, None));
        return read.map_err(|error| unreadable(&file, &error));
    }
    let writer = file.clone();
    let written = writes::write(
        file.path(),
        writes::Place::Data,
        writes::Kind::Change,
        writes::Patience::Once,
        None,
        move || writer.change(&change),
    );
    match written.await {
        Ok(changed) => changed.map_err(|error| unreadable(&file, &error)),
        Err(error) => Err(ErrorCode::SettingsUnwritableFile.error(
            format!("file {}", file.path().display()),
            format!("cannot write the layouts of the tool windows: {error}"),
            "a file that can be written",
            "allow to write the file and its directory, then try once more",
        )),
    }
}

fn no_place() -> ApiError {
    ErrorCode::SettingsNoFile.error(
        "the layouts of the tool windows",
        "there is no place for the files of the user",
        "a home directory, or the variable WEBCYCLONE_CONFIG_DIR",
        "start the application with WEBCYCLONE_CONFIG_DIR set to a directory",
    )
}

fn unreadable(file: &LayoutsFile, error: &Unreadable) -> ApiError {
    ErrorCode::SettingsUnreadableFile.error(
        format!("file {}", file.path().display()),
        format!("cannot read the layouts of the tool windows: {}", error.0),
        "a file this version of the application wrote",
        "correct the file, or take it out of the directory",
    )
}

/// Why the person cannot have it, as a key of the strings.
fn key_of(wrong: Wrong) -> &'static str {
    match wrong {
        Wrong::NotAName => "layouts.not_a_name",
        Wrong::IsTaken => "layouts.is_taken",
        Wrong::TooMany => "layouts.too_many",
        Wrong::IsGone => "layouts.is_gone",
        Wrong::IsDefault => "layouts.is_default",
    }
}

fn go_on(s: &mut State, answer: Answer, then: Then, tx: &mut Tx) {
    let failed = |s: &State, error: ApiError| {
        if let Some(project) = &s.project {
            project.messages.command_failed(error);
        }
    };
    let (layouts, wrong) = match answer {
        Ok(answer) => answer,
        Err(error) => return failed(s, error),
    };
    let refused = |wrong: Wrong| {
        let text = match wrong {
            Wrong::NotAName => t!("layouts.not_a_name"),
            Wrong::IsTaken => t!("layouts.is_taken"),
            Wrong::TooMany => t!("layouts.too_many"),
            Wrong::IsGone => t!("layouts.is_gone"),
            Wrong::IsDefault => t!("layouts.is_default"),
        };
        ErrorCode::CommandsUnavailable.error(
            "the layouts of the tool windows",
            text,
            "a layout of the list, with a name of its own",
            "choose another layout or another name in Window | Layouts",
        )
    };
    let done = match (then, wrong) {
        (Then::AskAgain(field, typed), Some(wrong @ (Wrong::NotAName | Wrong::IsTaken))) => {
            ask_for_a_name(s, field, &typed, Some(key_of(wrong)))
        }
        (_, Some(wrong)) => Err(refused(wrong)),
        (Then::Put, None) => {
            let own = layouts.get(&layouts.current).cloned();
            let layout = own.unwrap_or_else(|| s.shell.places.stock());
            put(s, &layout, tx);
            Ok(())
        }
        (Then::Menu, None) => {
            open_menu(s, &layouts, tx);
            Ok(())
        }
        (Then::AskNewName | Then::AskToDelete, None) if layouts.current.is_empty() => {
            Err(refused(Wrong::IsDefault))
        }
        (Then::AskNewName, None) => ask_for_a_name(s, NEW_NAME, &layouts.current, None),
        (Then::AskToDelete, None) => ask_to_delete(s, &layouts.current),
        (Then::Nothing | Then::AskAgain(..), None) => Ok(()),
    };
    if let Err(error) = done {
        failed(s, error);
    }
}

/// The windows stand, are shown and are as big as the layout has them. The focus leaves a window that is hidden now.
fn put(s: &mut State, layout: &Layout, tx: &mut Tx) {
    let places = &mut s.shell.places;
    if places.maximized().is_some() {
        let _ = places.toggle_maximized();
    }
    places.arrange(&layout.arrangement);
    let _ = places.restore(&layout.places, &[]);
    let is_lost = match places.focus() {
        Focus::ToolWindow(id) => !places.is_shown(id),
        Focus::Editors | Focus::Elsewhere => false,
    };
    s.shell.sync_shown();
    super::move_focus(s, is_lost.then_some(MoveFocus::Editors), tx);
    tx.animated();
}

fn ask_for_a_name(
    s: &State,
    field: &str,
    typed: &str,
    wrong: Option<&str>,
) -> Result<(), ApiError> {
    let Some(project) = &s.project else {
        return Ok(());
    };
    let error = wrong.map(|key| Message {
        key: key.to_owned(),
        arguments: Vec::new(),
    });
    let host = project.registry.host_of(&project.host, "ui");
    let dialogs = &host.dialogs;
    dialogs.ask_text(field.into(), typed.to_owned(), error, Vec::new())
}

fn ask_to_delete(s: &State, name: &str) -> Result<(), ApiError> {
    let Some(project) = &s.project else {
        return Ok(());
    };
    let host = project.registry.host_of(&project.host, "ui");
    let texts = vec![MessageArgument {
        name: "name".into(),
        value: name.to_owned(),
    }];
    let arguments = vec![Argument::new(LAYOUT, name)];
    host.dialogs.confirm(CONFIRM.into(), texts, arguments)
}

/// The list of the layouts, over the middle of the window.
fn open_menu(s: &mut State, layouts: &Layouts, tx: &mut Tx) {
    let item = |title: String, is_checked, press| {
        Line::Item(Item {
            title,
            is_checked,
            act: Act::ToolWindow(moving::Press::Layout(press)),
        })
    };
    let layout = |name: &str| {
        let title = match name {
            "" => t!("layouts.default").into_owned(),
            name => name.to_owned(),
        };
        item(title, layouts.current == name, Press::Use(name.to_owned()))
    };
    let mut lines = vec![Line::Title(t!("layouts.title").into_owned()), layout("")];
    lines.extend(layouts.names().map(layout));
    lines.push(Line::Separator);
    let command = |title: String, command| item(title, false, Press::Run(command));
    lines.extend([
        command(t!("commands.restore_layout").into_owned(), RESTORE),
        command(t!("commands.save_layout").into_owned(), SAVE),
        command(t!("commands.save_layout_as").into_owned(), SAVE_AS),
    ]);
    if !layouts.current.is_empty() {
        lines.push(Line::Separator);
        lines.push(command(t!("commands.rename_layout").into_owned(), RENAME));
        lines.push(command(t!("commands.delete_layout").into_owned(), DELETE));
    }
    let room = s.shell.room.get();
    let at = Place::At(
        s.look.measures().stripe + room.width / 2. - MENU_WIDTH / 2.,
        look::TITLE_BAR_HEIGHT + room.height / 6.,
    );
    menu::open_over_the_window(s, Menu::new(at, lines), tx);
}

/// About as wide as the menu is.
const MENU_WIDTH: f32 = 280.;
