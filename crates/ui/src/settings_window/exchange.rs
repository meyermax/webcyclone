//! The page Backup of the settings window (U59, UI-123, docs/decisions/0192): everything the person has set goes into one
//! file and comes back from it, here or on another computer, or all of it goes back to the standard. The settings the
//! person has in VS Code can be taken too (U53, UI-12). What was there is kept in a file of the same kind first, so each
//! of these can be taken back.
//!
//! What the person trusts, the permissions of plugins and the passwords are in no such file. The files are read and
//! written on threads of their own (AR-4); the stores hear of what is written as of any change of the files.

use std::path::{Path, PathBuf};

use async_channel::{Receiver, Sender};
use rune::{El, FileDialogOptions, FileDialogResult, ScrollSpec, TextStyle, Tx, col, row, text};
use rust_i18n::t;
use webcyclone_core::{
    ErrorCode, Paths, SettingsLayer,
    api::{
        commands::{Argument, Command},
        manifest::Contribution,
        settings::Setting,
        themes::{ColorRole, Theme},
        values::Value,
    },
    writes,
};

use super::{Page, model::SettingRow, open_at, row_of};
use crate::{
    dialog::{self, Words, button, check},
    projects::{self, welcome::small_button},
    scroll_bars,
    shell::title_bar::home_relative,
    surface::Face,
    theme::THEME_SETTING,
    window::{Done, State as Window},
};
use bundle::{Bundle, Part, Refusal};
use vscode::Theirs;

mod bundle;
pub(super) mod vscode;

pub const EXPORT: &str = "ui.export-settings";
pub const IMPORT: &str = "ui.import-settings";
pub const RESTORE: &str = "ui.restore-default-settings";
pub const IMPORT_VSCODE: &str = "ui.import-vscode-settings";
/// The commands, all done by the window.
pub const COMMANDS: [&str; 4] = [EXPORT, IMPORT, RESTORE, IMPORT_VSCODE];

/// The page and its buttons.
pub const PAGE_ID: &str = "settings-backup";
pub const EXPORT_ID: &str = "settings-backup-export";
pub const IMPORT_ID: &str = "settings-backup-import";
pub const RESTORE_ID: &str = "settings-backup-restore";
pub const VSCODE_ID: &str = "settings-backup-vscode";
/// What the last of them did, or why it did not.
pub const SAID_ID: &str = "settings-backup-said";
/// The question before the files change, and its buttons.
pub const QUESTION_ID: &str = "settings-exchange-question";
pub const CONFIRM_ID: &str = "settings-exchange-confirm";
pub const CANCEL_ID: &str = "settings-exchange-cancel";
/// The check of a part of the settings, or of a setting, by its number in the question.
pub fn part_key(at: usize) -> String {
    format!("settings-exchange-part-{at}")
}

/// The directory of what was there before, in the one with the data of the program.
const COPIES: &str = "settings-copies";
/// The list of what there is to choose from is not higher: the rest of it scrolls.
const LIST: f32 = 280.;

const BODY: TextStyle = TextStyle::new(13., 400.);
const SMALL: TextStyle = TextStyle::new(12., 400.);

/// What the window keeps of the page.
pub(super) struct Exchange {
    /// Where the other editors have their settings.
    pub(super) places: Vec<vscode::Place>,
    question: Option<Question>,
    said: Option<Said>,
    news: (Sender<News>, Receiver<News>),
}

impl Default for Exchange {
    fn default() -> Self {
        Self {
            places: vscode::places(),
            question: None,
            said: None,
            news: async_channel::unbounded(),
        }
    }
}

struct Said {
    text: String,
    is_wrong: bool,
}

/// What the person is asked about.
enum What {
    /// What a file has.
    Import(Bundle),
    /// What the person has now.
    Restore(Bundle),
    /// What another editor has and is not so here.
    Take(&'static str, Vec<(&'static str, Value)>),
}

struct Question {
    what: What,
    /// The parts of the bundle, or the settings, in the same order.
    choices: Vec<Choice>,
    detail: String,
}

struct Choice {
    label: String,
    is_wanted: bool,
}

impl Choice {
    fn new(label: String) -> Self {
        Self {
            label,
            is_wanted: true,
        }
    }
}

enum News {
    /// The files are read: the person is asked what of them is wanted.
    Import(Bundle),
    Restore(Bundle),
    Take(Theirs),
    /// What was there is kept: these settings change now.
    Kept(&'static str, Vec<(&'static str, Value)>, Option<PathBuf>),
    Said(Said),
}

/// The commands, for the plugin `ui`.
pub fn contributions() -> impl Iterator<Item = Contribution> {
    let commands = [
        (EXPORT, "commands.export_settings"),
        (IMPORT, "commands.import_settings"),
        (RESTORE, "commands.restore_default_settings"),
        (IMPORT_VSCODE, "commands.import_vscode_settings"),
    ];
    commands.into_iter().map(|(id, title)| {
        Command {
            id: id.into(),
            title_key: title.into(),
            condition: None,
            parameters: Vec::new(),
        }
        .into()
    })
}

/// Does a command of the page: the page is there to say how it ended.
pub(super) fn run(s: &mut Window, command: &str, args: Vec<Argument>, tx: &mut Tx) -> Done {
    let run = match command {
        EXPORT => export,
        IMPORT => import,
        RESTORE => restore,
        IMPORT_VSCODE => import_vscode,
        _ => return Done::NotMine(args),
    };
    open_at(s, Page::BACKUP, tx);
    run(s, tx);
    Done::Did(Ok(()))
}

/// Whether the search of the settings finds the page: it has no settings with words of their own.
pub(super) fn matches(query: &str) -> bool {
    let words = [
        t!("settings_pages.backup"),
        t!("backup.export"),
        t!("backup.import"),
        t!("backup.restore"),
        t!("backup.vscode"),
        t!("backup.vscode_words"),
        t!("backup.page"),
    ];
    let words = words.join(" ").to_lowercase();
    let query = query.to_lowercase();
    let mut query = query.split_whitespace().peekable();
    query.peek().is_some() && query.all(|word| words.contains(word))
}

fn files() -> Vec<(String, Vec<String>)> {
    vec![(t!("backup.files").into_owned(), vec!["toml".to_owned()])]
}

/// Asks the system where the file goes and writes everything the person has set there.
fn export(s: &mut Window, tx: &mut Tx) {
    s.settings_window.exchange.said = None;
    let options = FileDialogOptions {
        title: t!("backup.export").into_owned(),
        file_name: Some(format!("{}.toml", t!("backup.file_name"))),
        filters: files(),
        ..FileDialogOptions::default()
    };
    tx.save_file(options, |s: &mut Window, chosen, _tx| {
        with_the_file(s, chosen, |file, paths| {
            let bundle = Bundle::of(paths.config_dir()).map_err(not_read)?;
            if bundle.is_empty() {
                return Err(t!("backup.nothing").into_owned());
            }
            let written = writes::write_once(&file, writes::Place::Data, || {
                bundle::write(&file, &bundle.text(&t!("backup.comment")))
            });
            written.map_err(|error| not_written(&error))?;
            Ok(News::Said(Said {
                text: t!("backup.exported", file = home_relative(&file)).into_owned(),
                is_wrong: false,
            }))
        });
    });
}

/// Asks the system for a file and then the person what of it is wanted.
fn import(s: &mut Window, tx: &mut Tx) {
    s.settings_window.exchange.said = None;
    let options = FileDialogOptions {
        title: t!("backup.import").into_owned(),
        filters: files(),
        ..FileDialogOptions::default()
    };
    tx.open_file(options, |s: &mut Window, chosen, _tx| {
        with_the_file(s, chosen, |file, _| {
            let place = home_relative(&file);
            match Bundle::read(&file) {
                Ok(bundle) => Ok(News::Import(bundle)),
                Err(refusal) => Err(match refusal {
                    Refusal::NotRead(reason) => {
                        t!("backup.not_read", file = place, reason = reason)
                    }
                    Refusal::Another => t!("backup.another", file = place),
                    Refusal::Newer => t!("backup.newer", file = place),
                }
                .into_owned()),
            }
        });
    });
}

/// Asks the person what goes back to the standard.
fn restore(s: &mut Window, _tx: &mut Tx) {
    s.settings_window.exchange.said = None;
    aside(s, |paths| {
        let bundle = Bundle::of(paths.config_dir()).map_err(not_read)?;
        match bundle.is_empty() {
            true => Err(t!("backup.nothing").into_owned()),
            false => Ok(News::Restore(bundle)),
        }
    });
}

/// Reads what the person has set in VS Code, or in an editor made of it, and asks what of it is wanted.
fn import_vscode(s: &mut Window, _tx: &mut Tx) {
    s.settings_window.exchange.said = None;
    let places = s.settings_window.exchange.places.clone();
    aside(s, move |_| match vscode::read(&places) {
        Ok(theirs) => Ok(News::Take(theirs)),
        Err(vscode::Refusal::Nothing) => Err(t!("backup.no_vscode").into_owned()),
        Err(vscode::Refusal::NotRead(file, reason)) => Err(t!(
            "backup.not_read",
            file = home_relative(&file),
            reason = reason
        )
        .into_owned()),
    });
}

fn not_read(error: std::io::Error) -> String {
    t!("backup.settings_not_read", reason = error).into_owned()
}

fn not_written(error: &std::io::Error) -> String {
    let again = matches!(
        writes::Failure::found_in(error),
        Some(writes::Failure::RefusedToProcess)
    );
    let said = match again {
        true => t!("backup.refused", reason = error),
        false => t!("backup.not_written", reason = error),
    };
    said.into_owned()
}

/// Works with the file the person chose.
fn with_the_file(
    s: &mut Window,
    chosen: FileDialogResult,
    work: impl FnOnce(PathBuf, &Paths) -> Result<News, String> + Send + 'static,
) {
    match chosen {
        Ok(Some(file)) => aside(s, |paths| work(file, paths)),
        Ok(None) => {}
        Err(error) => {
            s.settings_window.exchange.said = Some(Said {
                text: error.to_string(),
                is_wrong: true,
            });
        }
    }
}

/// Works with the files of the person on a thread of its own.
fn aside(s: &Window, work: impl FnOnce(&Paths) -> Result<News, String> + Send + 'static) {
    let Some(project) = &s.project else {
        return;
    };
    let Some(paths) = project.user.clone() else {
        project
            .messages
            .command_failed(ErrorCode::SettingsNoFile.error(
                "the files of the user",
                "there is no place for the files of the user",
                "a home directory, or the variable WEBCYCLONE_CONFIG_DIR",
                "start the application with WEBCYCLONE_CONFIG_DIR set to a directory",
            ));
        return;
    };
    let (news, bell) = (s.settings_window.exchange.news.0.clone(), s.bell.clone());
    projects::aside(move || {
        let done = work(&paths).unwrap_or_else(|text| {
            News::Said(Said {
                text,
                is_wrong: true,
            })
        });
        // The window may be gone.
        if news.try_send(done).is_ok() {
            bell.ring();
        }
    });
}

/// What the threads have done.
pub(super) fn poll(s: &mut Window) -> bool {
    let mut changed = false;
    while let Ok(news) = s.settings_window.exchange.news.1.try_recv() {
        changed = true;
        match news {
            News::Said(said) => s.settings_window.exchange.said = Some(said),
            News::Import(bundle) => {
                let question = about_the_file(s, bundle);
                s.settings_window.exchange.question = Some(question);
            }
            News::Restore(bundle) => {
                let question = about_the_standard(s, bundle);
                s.settings_window.exchange.question = Some(question);
            }
            News::Take(theirs) => about_the_other(s, theirs),
            News::Kept(program, values, kept) => take(s, program, values, kept),
        }
    }
    changed
}

/// Where what is there is kept, as the person reads it.
fn copies(s: &Window) -> String {
    let paths = s.project.as_ref().and_then(|project| project.user.as_ref());
    paths.map_or_else(String::new, |paths| home_relative(&copies_of(paths)))
}

fn about_the_file(s: &Window, bundle: Bundle) -> Question {
    let mut detail = t!("backup.import_detail", folder = copies(s)).into_owned();
    let settings = s
        .project
        .as_ref()
        .map(|project| project.registry.all::<Setting>());
    let settings = settings.unwrap_or_default();
    let programs = settings.iter().filter(|entry| entry.value.program);
    let programs = bundle.has_of(programs.map(|entry| entry.value.key.as_str()));
    if !programs.is_empty() {
        let programs = programs.into_iter().collect::<Vec<_>>().join(", ");
        detail += "\n\n";
        detail += &t!("backup.programs", settings = programs);
    }
    Question {
        choices: parts_of(&bundle),
        what: What::Import(bundle),
        detail,
    }
}

fn about_the_standard(s: &Window, bundle: Bundle) -> Question {
    Question {
        choices: parts_of(&bundle),
        what: What::Restore(bundle),
        detail: t!("backup.restore_detail", folder = copies(s)).into_owned(),
    }
}

fn parts_of(bundle: &Bundle) -> Vec<Choice> {
    let parts = bundle.parts().into_iter().map(|(part, files)| {
        let label = match part {
            Part::Settings => t!("backup.part_settings"),
            Part::Keymap => t!("backup.part_keymap"),
            Part::LiveTemplates => t!("backup.part_live_templates"),
            Part::ColorSchemes => t!("backup.part_color_schemes", count = files),
        };
        Choice::new(label.into_owned())
    });
    parts.collect()
}

/// Asks about the settings of the other editor that are not so here, or says that there are none.
fn about_the_other(s: &mut Window, theirs: Theirs) {
    let (Some(project), Some(_)) = (&s.project, &s.settings_window.open) else {
        return;
    };
    let mut seen = Vec::new();
    let mut values = Vec::new();
    let mut choices = Vec::new();
    for (key, value) in theirs.values {
        // The first value that the setting takes counts: a font this computer has.
        if seen.contains(&key) || project.settings.check(key, value.clone()).is_err() {
            continue;
        }
        seen.push(key);
        let row = row_of(s, key).filter(|row| row.value != value);
        if let Some(row) = row {
            let said = said_value(s, row, &value);
            let label = t!("backup.setting", name = place_of(row), value = said);
            choices.push(Choice::new(label.into_owned()));
            values.push((key, value));
        }
    }
    if values.is_empty() {
        s.settings_window.exchange.said = Some(Said {
            text: t!("backup.vscode_nothing", program = theirs.program).into_owned(),
            is_wrong: false,
        });
        return;
    }
    let file = home_relative(&theirs.file);
    let detail = t!("backup.vscode_detail", file = file, folder = copies(s));
    s.settings_window.exchange.question = Some(Question {
        what: What::Take(theirs.program, values),
        choices,
        detail: detail.into_owned(),
    });
}

/// Where the setting is and what it is called there: the font of the code and the one of the terminal have a size each.
fn place_of(row: &SettingRow) -> String {
    let page = row.page.title().map(std::borrow::Cow::into_owned);
    let way = [page, row.group.clone(), Some(row.name.clone())];
    let way: Vec<String> = way.into_iter().flatten().collect();
    way.join(" | ")
}

/// A value as the person reads it.
fn said_value(s: &Window, row: &SettingRow, value: &Value) -> String {
    let choice = row.choices.iter().find(|(choice, _)| choice == value);
    if let Some((_, title)) = choice {
        return title.clone();
    }
    match value {
        Value::Boolean(true) => t!("backup.on").into_owned(),
        Value::Boolean(false) => t!("backup.off").into_owned(),
        Value::Text(theme) if row.key == THEME_SETTING => theme_name(s, theme),
        Value::Texts(values) => values.join(", "),
        other => super::text_of(other),
    }
}

/// The name of a theme by its id; without one it is as the system.
fn theme_name(s: &Window, id: &str) -> String {
    if id.is_empty() {
        return t!("backup.as_the_system").into_owned();
    }
    let registry = s.project.as_ref().map(|project| &project.registry);
    let name = registry.and_then(|registry| {
        let entry = registry.find::<Theme>(id)?;
        let locale = rust_i18n::locale();
        Some(registry.text(entry.plugin.as_str(), &entry.value.name_key, &locale))
    });
    name.unwrap_or_else(|| id.to_owned())
}

fn copies_of(paths: &Paths) -> PathBuf {
    paths.data_dir().join(COPIES)
}

/// The person agreed: what is there is kept, then the wanted of it changes.
fn change(s: &mut Window) {
    let Some(Question { what, choices, .. }) = s.settings_window.exchange.question.take() else {
        return;
    };
    if !choices.iter().any(|choice| choice.is_wanted) {
        return;
    }
    match what {
        What::Import(bundle) => {
            let parts = wanted(bundle.parts().into_keys(), &choices);
            let done = t!("backup.imported").into_owned();
            change_the_files(s, done, move |directory, _| bundle.put(directory, &parts));
        }
        What::Restore(bundle) => {
            let parts = wanted(bundle.parts().into_keys(), &choices);
            let done = t!("backup.restored").into_owned();
            change_the_files(s, done, move |directory, there| {
                there.remove(directory, &parts)
            });
        }
        What::Take(program, values) => {
            let values = wanted(values, &choices);
            aside(s, move |paths| {
                let kept = kept_before(paths, |_, _| Ok(()))?;
                Ok(News::Kept(program, values, kept))
            });
        }
    }
}

fn wanted<T>(all: impl IntoIterator<Item = T>, choices: &[Choice]) -> Vec<T> {
    let all = all.into_iter().zip(choices);
    all.filter_map(|(it, choice)| choice.is_wanted.then_some(it))
        .collect()
}
/// Keeps what is there and changes the files of the person on a thread of its own.
fn change_the_files(
    s: &Window,
    done: String,
    change: impl FnOnce(&Path, &Bundle) -> std::io::Result<()> + Send + 'static,
) {
    aside(s, |paths| {
        let kept = kept_before(paths, change)?;
        Ok(News::Said(Said {
            text: with_the_copy(done, kept),
            is_wrong: false,
        }))
    });
}

/// Keeps what is there in a file and then does the change; gives the file. `None`: there was nothing to keep.
fn kept_before(
    paths: &Paths,
    change: impl FnOnce(&Path, &Bundle) -> std::io::Result<()>,
) -> Result<Option<PathBuf>, String> {
    let directory = paths.config_dir();
    let there = Bundle::of(directory).map_err(not_read)?;
    let written = writes::write_once(directory, writes::Place::Data, || {
        let kept = match there.is_empty() {
            true => None,
            false => Some(there.keep(&copies_of(paths), &t!("backup.comment"))?),
        };
        change(directory, &there)?;
        Ok(kept)
    });
    written.map_err(|error| not_written(&error))
}

/// What is done, and where what was there is.
fn with_the_copy(done: String, kept: Option<PathBuf>) -> String {
    match kept {
        Some(file) => format!("{done} {}", t!("backup.kept", file = home_relative(&file))),
        None => done,
    }
}

/// Changes the settings of the person to the ones of the other editor and says how it ended.
fn take(s: &mut Window, program: &str, values: Vec<(&'static str, Value)>, kept: Option<PathBuf>) {
    let Some(project) = &s.project else {
        return;
    };
    let settings = &project.settings;
    let set = values
        .into_iter()
        .map(|(key, value)| settings.set(SettingsLayer::User, key, value));
    let set: Vec<_> = set.collect();
    let done = t!("backup.vscode_done", program = program).into_owned();
    let (news, bell) = (s.settings_window.exchange.news.0.clone(), s.bell.clone());
    project.runtime.spawn(Box::pin(async move {
        let mut wrong = None;
        for call in set {
            let ended = match call {
                Ok(call) => call.await,
                Err(error) => Err(error),
            };
            if let Err(error) = ended {
                wrong.get_or_insert(error.message);
            }
        }
        let said = Said {
            is_wrong: wrong.is_some(),
            text: match wrong {
                Some(reason) => t!("backup.not_written", reason = reason).into_owned(),
                None => with_the_copy(done, kept),
            },
        };
        if news.send(News::Said(said)).await.is_ok() {
            bell.ring();
        }
    }));
}

fn close(s: &mut Window) {
    s.settings_window.exchange.question = None;
}

/// The question over the window.
pub(crate) fn overlay(s: &Window) -> Option<El> {
    let asked = s.settings_window.exchange.question.as_ref()?;
    let look = &s.look;
    let (title, confirm) = match &asked.what {
        What::Import(_) => (t!("backup.import_question"), t!("backup.import_confirm")),
        What::Restore(_) => (t!("backup.restore_question"), t!("backup.restore_confirm")),
        What::Take(program, _) => (
            t!("backup.vscode_question", program = program),
            t!("backup.import_confirm"),
        ),
    };
    let words = Words {
        key: "settings-exchange-dialog",
        title_key: QUESTION_ID,
        title: &title,
        detail_key: "settings-exchange-detail",
        detail: &asked.detail,
        is_private: false,
    };
    let checks = asked.choices.iter().enumerate().map(|(at, choice)| {
        let label = choice.label.clone();
        check(look, &part_key(at), label, choice.is_wanted, move |s, _| {
            let question = s.settings_window.exchange.question.as_mut();
            if let Some(choice) = question.and_then(|asked| asked.choices.get_mut(at)) {
                choice.is_wanted = !choice.is_wanted;
            }
        })
    });
    let checks = col()
        .key("settings-exchange-choices")
        .w_full()
        .max_h(LIST)
        .gap(8.)
        .items_start()
        .scroll(ScrollSpec::default())
        .children(checks);
    let checks = scroll_bars::down(checks, look);
    let cancel = t!("backup.cancel").into_owned();
    let buttons = [
        button(look, CANCEL_ID, cancel, false, |s, _| close(s)),
        button(look, CONFIRM_ID, confirm.into_owned(), true, |s, _| {
            change(s);
        }),
    ];
    let card = dialog::card_with(look, words, close, Some(checks), buttons);
    Some(dialog::layer("settings-exchange-layer", look, card))
}

/// The page.
pub(super) fn view(s: &Window) -> El {
    let look = &s.look;
    let line = |id: &str, title: String, detail: String, press: fn(&mut Window, &mut Tx)| {
        let words = col()
            .grow(1.)
            .min_w(0.)
            .gap(2.)
            .child(text(title.clone()).font(BODY).color(look.text()))
            .child(text(detail).wrap_anywhere().font(SMALL).color(look.muted()));
        row()
            .w_full()
            .py(8.)
            .gap(16.)
            .center_y()
            .border_sides([0., 0., 1., 0.], look.border())
            .child(words)
            .child(small_button(
                s,
                id,
                t!("backup.dots", action = title).into_owned(),
                Face::Plain,
                press,
            ))
    };
    let said = s.settings_window.exchange.said.as_ref().map(|said| {
        let (role, color) = match said.is_wrong {
            true => ("alert", look.color(ColorRole::Error)),
            false => ("status", look.muted()),
        };
        text(said.text.as_str())
            .key(SAID_ID)
            .role(role)
            .wrap_anywhere()
            .font(SMALL)
            .color(color)
    });
    col()
        .key(PAGE_ID)
        .gap(12.)
        .child(
            text(t!("backup.page").into_owned())
                .wrap()
                .font(SMALL)
                .color(look.muted()),
        )
        .child(line(
            EXPORT_ID,
            t!("backup.export").into_owned(),
            t!("backup.export_words").into_owned(),
            export,
        ))
        .child(line(
            IMPORT_ID,
            t!("backup.import").into_owned(),
            t!("backup.import_words").into_owned(),
            import,
        ))
        .child(line(
            RESTORE_ID,
            t!("backup.restore").into_owned(),
            t!("backup.restore_words").into_owned(),
            restore,
        ))
        .child(line(
            VSCODE_ID,
            t!("backup.vscode").into_owned(),
            t!("backup.vscode_words").into_owned(),
            import_vscode,
        ))
        .children(said)
}

/// The scene of the question about a file.
pub(super) fn scene(s: &mut Window) {
    let programs = t!("backup.programs", settings = "git.path");
    let detail = t!("backup.import_detail", folder = "~/copies");
    let schemes = t!("backup.part_color_schemes", count = 2);
    let parts = [
        t!("backup.part_settings"),
        t!("backup.part_keymap"),
        schemes,
    ];
    s.settings_window.exchange.question = Some(Question {
        what: What::Import(Bundle::default()),
        choices: parts.map(|it| Choice::new(it.into_owned())).into(),
        detail: format!("{detail}\n\n{programs}"),
    });
}

/// The scene of the question about the settings of VS Code.
pub(super) fn scene_vscode(s: &mut Window) {
    let text = |text: &str| Value::Text(text.to_owned());
    let values = vec![
        (THEME_SETTING, text("themes.dark")),
        ("ui.zoom", Value::Integer(110)),
        ("editor.font-size", Value::Number(14.)),
        ("editor.soft-wrap", Value::Boolean(true)),
        ("editor.line-numbers", text("relative")),
        (
            "editor.visual-guides",
            Value::Texts(vec!["80".into(), "120".into()]),
        ),
    ];
    let theirs = Theirs {
        program: "VS Code",
        file: PathBuf::from("/code/settings.json"),
        values,
    };
    about_the_other(s, theirs);
}
