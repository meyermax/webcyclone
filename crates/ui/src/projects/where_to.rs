//! Where a project opens that a person chose in the window of another one (U53, UI-06, docs/decisions/0191): in a window of its
//! own, in place of the project of the window, or as they answer each time. A project that is open already comes to the front
//! whatever they want.

use std::path::{Path, PathBuf};

use rune::El;
use rust_i18n::t;
use webcyclone_core::{
    SettingsStore,
    api::{
        manifest::Contribution,
        settings::{Setting, SettingChoice},
        values::ValueKind,
    },
};

use super::titles::name_of;
use crate::{
    dialog::{self, Words, button},
    editor::code_view::settings::choice,
    window::State as Window,
};

/// Where a project opens.
pub const SETTING: &str = "app.open-projects-in";
pub const NEW_WINDOW: &str = "new-window";
pub const THIS_WINDOW: &str = "this-window";
pub const ASK: &str = "ask";
/// The directory of the projects of the person: the dialogs begin there.
pub const DIRECTORY: &str = "app.projects-directory";

/// The question and its answers.
pub const QUESTION_ID: &str = "where-to-open";
pub const NEW_WINDOW_ID: &str = "where-to-open-new";
pub const THIS_WINDOW_ID: &str = "where-to-open-this";
pub const CANCEL_ID: &str = "where-to-open-cancel";

#[derive(Default)]
pub(crate) struct State {
    asked: Option<PathBuf>,
}

pub(super) fn contributions() -> Vec<Contribution> {
    let choice = |value: &str, title: &str| SettingChoice {
        value: value.into(),
        title_key: title.into(),
    };
    let setting = |key: &str, default: &str, description: &str, choices| Setting {
        key: key.into(),
        kind: ValueKind::Text,
        default: default.into(),
        description_key: description.into(),
        choices,
        program: false,
    };
    let where_to = setting(
        SETTING,
        NEW_WINDOW,
        "settings.open_projects_in",
        vec![
            choice(NEW_WINDOW, "where_to_open.new_window"),
            choice(THIS_WINDOW, "where_to_open.this_window"),
            choice(ASK, "where_to_open.ask"),
        ],
    );
    let directory = setting(DIRECTORY, "", "settings.projects_directory", Vec::new());
    vec![where_to.into(), directory.into()]
}

/// The directory of the projects, from the home when it begins with `~/`; `None`: the person has said none.
pub(super) fn directory_of_projects(settings: &SettingsStore) -> Option<PathBuf> {
    let written = choice(settings, DIRECTORY);
    whole(written.trim(), std::env::home_dir().as_deref())
}

fn whole(written: &str, home: Option<&Path>) -> Option<PathBuf> {
    let path = match (written.strip_prefix('~'), home) {
        (Some(rest), Some(home)) => home.join(rest.trim_start_matches('/')),
        _ => PathBuf::from(written),
    };
    path.is_absolute().then_some(path)
}

/// The settings that this window knows: the ones of its project, with the ones of the person in them; without a project the ones of
/// the person, which are read by then.
pub(super) fn settings_of(s: &Window) -> Option<&SettingsStore> {
    match &s.project {
        Some(project) => Some(&project.settings),
        None => s.projects.of_the_person().map(|(_, settings)| settings),
    }
}

/// Opens a project that the person chose in this window.
pub(crate) fn open(s: &mut Window, path: PathBuf) {
    let Some(program) = s.projects.program.clone() else {
        return;
    };
    let wanted = settings_of(s).map(|settings| choice(settings, SETTING));
    let is_open = program.open_projects().iter().any(|open| open.root == path);
    // A window without a project gives its place anyway.
    let has_a_place = s.project.is_some() && !s.projects.is_welcome() && !is_open;
    match wanted.as_deref().filter(|_| has_a_place) {
        Some(THIS_WINDOW) => program.open_instead(path, &s.projects.key),
        Some(ASK) => s.projects.where_to.asked = Some(path),
        _ => program.open_directory(path),
    }
}

fn close(s: &mut Window) {
    s.projects.where_to.asked = None;
}

pub(super) fn overlay(s: &Window) -> Option<El> {
    let asked = s.projects.where_to.asked.as_ref()?;
    let look = &s.look;
    let title = t!("where_to_open.question", name = name_of(asked)).into_owned();
    let detail = t!("where_to_open.detail").into_owned();
    let words = Words {
        key: QUESTION_ID,
        title_key: "where-to-open-question",
        title: &title,
        detail_key: "where-to-open-detail",
        detail: &detail,
        is_private: false,
    };
    let answer = |s: &mut Window, is_here: bool| {
        let asked = s.projects.where_to.asked.take();
        if let (Some(path), Some(program)) = (asked, s.projects.program.clone()) {
            match is_here {
                true => program.open_instead(path, &s.projects.key),
                false => program.open_directory(path),
            }
        }
    };
    let buttons = [
        button(
            look,
            CANCEL_ID,
            t!("where_to_open.cancel").into_owned(),
            false,
            |s, _| close(s),
        ),
        button(
            look,
            THIS_WINDOW_ID,
            t!("where_to_open.this_window").into_owned(),
            false,
            move |s, _| answer(s, true),
        ),
        button(
            look,
            NEW_WINDOW_ID,
            t!("where_to_open.new_window").into_owned(),
            true,
            move |s, _| answer(s, false),
        ),
    ];
    let card = dialog::card(look, words, close, buttons);
    Some(dialog::layer("where-to-open-layer", look, card))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// UI-06: the directory is absolute, or in the home.
    #[test]
    fn u53_ui06_the_directory_of_the_projects() {
        let home = Path::new("/Users/one");
        let of = |written: &str| whole(written, Some(home));
        assert_eq!(of("~/work"), Some("/Users/one/work".into()));
        assert_eq!(of("~"), Some("/Users/one".into()));
        assert_eq!(of("/work"), Some("/work".into()));
        assert_eq!(of("work"), None);
        assert_eq!(of(""), None);
        assert_eq!(whole("~/work", None), None);
    }
}
