//! The page Backup of the settings window (U59, UI-123, docs/decisions/0192): everything the person has set goes into one
//! file and comes back from it, here or on another computer, or all of it goes back to the standard. What was there is
//! kept in a file of the same kind first, so each of these can be taken back.
//!
//! What the person trusts, the permissions of plugins and the passwords are in no such file. The files are read and
//! written on threads of their own (AR-4); the stores hear of what is written as of any change of the files.

use std::path::{Path, PathBuf};

use async_channel::{Receiver, Sender};
use rune::{El, FileDialogOptions, FileDialogResult, TextStyle, Tx, col, row, text};
use rust_i18n::t;
use webcyclone_core::{
    ErrorCode, Paths,
    api::{
        commands::{Argument, Command},
        manifest::Contribution,
        settings::Setting,
        themes::ColorRole,
    },
    writes,
};

use super::{Page, open_at};
use crate::{
    dialog::{self, Words, button, check},
    projects::{self, welcome::small_button},
    shell::title_bar::home_relative,
    surface::Face,
    window::{Done, State as Window},
};
use bundle::{Bundle, Part, Refusal};

mod bundle;

pub const EXPORT: &str = "ui.export-settings";
pub const IMPORT: &str = "ui.import-settings";
pub const RESTORE: &str = "ui.restore-default-settings";
/// The commands, all done by the window.
pub const COMMANDS: [&str; 3] = [EXPORT, IMPORT, RESTORE];

/// The page and its buttons.
pub const PAGE_ID: &str = "settings-backup";
pub const EXPORT_ID: &str = "settings-backup-export";
pub const IMPORT_ID: &str = "settings-backup-import";
pub const RESTORE_ID: &str = "settings-backup-restore";
/// What the last of them did, or why it did not.
pub const SAID_ID: &str = "settings-backup-said";
/// The question before the files change, and its buttons.
pub const QUESTION_ID: &str = "settings-exchange-question";
pub const CONFIRM_ID: &str = "settings-exchange-confirm";
pub const CANCEL_ID: &str = "settings-exchange-cancel";
/// The check of a part of the settings, by its number in the question.
pub fn part_key(at: usize) -> String {
    format!("settings-exchange-part-{at}")
}

/// The directory of what was there before, in the one with the data of the program.
const COPIES: &str = "settings-copies";

const BODY: TextStyle = TextStyle::new(13., 400.);
const SMALL: TextStyle = TextStyle::new(12., 400.);

/// What the window keeps of the page.
pub(super) struct Exchange {
    question: Option<Question>,
    said: Option<Said>,
    news: (Sender<News>, Receiver<News>),
}

impl Default for Exchange {
    fn default() -> Self {
        Self {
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

#[derive(Clone, Copy, PartialEq, Eq)]
enum What {
    Import,
    Restore,
}

struct Question {
    what: What,
    /// What the file has, or what the person has now.
    bundle: Bundle,
    parts: Vec<Choice>,
    detail: String,
}

struct Choice {
    part: Part,
    files: usize,
    is_wanted: bool,
}

enum News {
    /// The files are read: the person is asked what of them is wanted.
    Asks(What, Bundle),
    Said(Said),
}

/// The commands, for the plugin `ui`.
pub fn contributions() -> impl Iterator<Item = Contribution> {
    let commands = [
        (EXPORT, "commands.export_settings"),
        (IMPORT, "commands.import_settings"),
        (RESTORE, "commands.restore_default_settings"),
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
                Ok(bundle) => Ok(News::Asks(What::Import, bundle)),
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
            false => Ok(News::Asks(What::Restore, bundle)),
        }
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
            News::Asks(what, bundle) => {
                s.settings_window.exchange.question = Some(question(s, what, bundle));
            }
        }
    }
    changed
}

fn question(s: &Window, what: What, bundle: Bundle) -> Question {
    let copies = s.project.as_ref().and_then(|project| project.user.as_ref());
    let copies = copies.map_or_else(String::new, |paths| home_relative(&copies_of(paths)));
    let mut detail = match what {
        What::Import => t!("backup.import_detail", folder = copies),
        What::Restore => t!("backup.restore_detail", folder = copies),
    }
    .into_owned();
    if what == What::Import {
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
    }
    let parts = bundle.parts().into_iter();
    let parts = parts.map(|(part, files)| Choice {
        part,
        files,
        is_wanted: true,
    });
    Question {
        what,
        parts: parts.collect(),
        bundle,
        detail,
    }
}

fn copies_of(paths: &Paths) -> PathBuf {
    paths.data_dir().join(COPIES)
}

/// The person agreed: what is there is kept, then the files change.
fn change(s: &mut Window) {
    let Some(question) = s.settings_window.exchange.question.take() else {
        return;
    };
    let parts = question.parts.iter().filter(|choice| choice.is_wanted);
    let parts: Vec<Part> = parts.map(|choice| choice.part).collect();
    if parts.is_empty() {
        return;
    }
    let (what, bundle) = (question.what, question.bundle);
    aside(s, move |paths| {
        let (directory, copies) = (paths.config_dir(), copies_of(paths));
        let there = Bundle::of(directory).map_err(not_read)?;
        let written = writes::write_once(directory, writes::Place::Data, || {
            put(what, &bundle, &there, &parts, directory, &copies)
        });
        let kept = written.map_err(|error| not_written(&error))?;
        let done = match what {
            What::Import => t!("backup.imported"),
            What::Restore => t!("backup.restored"),
        };
        let kept = kept.map(|file| t!("backup.kept", file = home_relative(&file)).into_owned());
        let text: Vec<String> = [done.into_owned()].into_iter().chain(kept).collect();
        Ok(News::Said(Said {
            text: text.join(" "),
            is_wrong: false,
        }))
    });
}

/// Keeps what is there and changes the files; gives the file with what was there.
fn put(
    what: What,
    bundle: &Bundle,
    there: &Bundle,
    parts: &[Part],
    directory: &Path,
    copies: &Path,
) -> std::io::Result<Option<PathBuf>> {
    let kept = match there.is_empty() {
        true => None,
        false => Some(there.keep(copies, &t!("backup.comment"))?),
    };
    match what {
        What::Import => bundle.put(directory, parts)?,
        What::Restore => there.remove(directory, parts)?,
    }
    Ok(kept)
}

fn close(s: &mut Window) {
    s.settings_window.exchange.question = None;
}

/// The question over the window.
pub(crate) fn overlay(s: &Window) -> Option<El> {
    let asked = s.settings_window.exchange.question.as_ref()?;
    let look = &s.look;
    let (title, confirm) = match asked.what {
        What::Import => (t!("backup.import_question"), t!("backup.import_confirm")),
        What::Restore => (t!("backup.restore_question"), t!("backup.restore_confirm")),
    };
    let words = Words {
        key: "settings-exchange-dialog",
        title_key: QUESTION_ID,
        title: &title,
        detail_key: "settings-exchange-detail",
        detail: &asked.detail,
        is_private: false,
    };
    let checks = asked.parts.iter().enumerate().map(|(at, choice)| {
        let label = match choice.part {
            Part::Settings => t!("backup.part_settings"),
            Part::Keymap => t!("backup.part_keymap"),
            Part::LiveTemplates => t!("backup.part_live_templates"),
            Part::ColorSchemes => t!("backup.part_color_schemes", count = choice.files),
        };
        check(
            look,
            &part_key(at),
            label.into_owned(),
            choice.is_wanted,
            move |s, _| {
                let question = s.settings_window.exchange.question.as_mut();
                if let Some(choice) = question.and_then(|asked| asked.parts.get_mut(at)) {
                    choice.is_wanted = !choice.is_wanted;
                }
            },
        )
    });
    let checks = col().gap(8.).items_start().children(checks);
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
            .child(text(detail).wrap().font(SMALL).color(look.muted()));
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
            .wrap()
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
        .children(said)
}

/// The scene of the question.
pub(super) fn scene(s: &mut Window) {
    let choice = |part, files| Choice {
        part,
        files,
        is_wanted: true,
    };
    let programs = t!("backup.programs", settings = "git.path");
    let detail = t!("backup.import_detail", folder = "~/copies");
    s.settings_window.exchange.question = Some(Question {
        what: What::Import,
        bundle: Bundle::default(),
        parts: vec![
            choice(Part::Settings, 1),
            choice(Part::Keymap, 1),
            choice(Part::ColorSchemes, 2),
        ],
        detail: format!("{detail}\n\n{programs}"),
    });
}
