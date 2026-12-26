//! The picture behind the code (U58, UI-113, docs/decisions/0192): a file of the person, faint behind the text of each split
//! and where nothing is open. It is drawn on the ground of the text, under everything of it, so it takes no press and no
//! letter is drawn over. Without the setting nothing is read and nothing is drawn.

use std::path::{Path, PathBuf};

use rune::{El, FileDialogOptions, FileDialogResult, SurfaceFit, Tx, el};
use rust_i18n::t;
use webcyclone_core::{
    SettingsStore, ValueRefusal,
    api::{
        commands::Command,
        manifest::Contribution,
        settings::{Setting, Settings as _},
        values::{Value, ValueKind},
    },
};

use super::{
    code_view::settings::{self, choice},
    kinds::picture,
};
use crate::window::State;

/// The file; empty: there is no picture.
pub const PICTURE: &str = "ui.background-picture";
/// How much of the picture is seen, in percent.
pub const STRENGTH: &str = "ui.background-strength";
const STANDARD: i64 = 15;

/// Asks for the file.
pub const CHOOSE: &str = "ui.set-background-picture";
/// Takes the picture away.
pub const REMOVE: &str = "ui.remove-background-picture";
/// The commands, both done by the window.
pub const COMMANDS: [&str; 2] = [CHOOSE, REMOVE];

/// The key of the picture in a split.
pub const KEY: &str = "editor-background";

/// The settings and the commands, for the plugin `ui`.
pub fn contributions() -> impl Iterator<Item = Contribution> {
    let setting = |key: &str, kind, default, description: &str| {
        Contribution::from(Setting {
            key: key.into(),
            kind,
            default,
            description_key: description.into(),
            choices: Vec::new(),
            program: false,
        })
    };
    let command = |id: &str, title: &str| {
        Contribution::from(Command {
            id: id.into(),
            title_key: title.into(),
            condition: None,
            parameters: Vec::new(),
        })
    };
    [
        setting(
            PICTURE,
            ValueKind::Text,
            Value::Text(String::new()),
            "settings.background_picture",
        ),
        setting(
            STRENGTH,
            ValueKind::Integer,
            Value::Integer(STANDARD),
            "settings.background_strength",
        ),
        command(CHOOSE, "commands.set_background_picture"),
        command(REMOVE, "commands.remove_background_picture"),
    ]
    .into_iter()
}

/// The strength is a part of the whole: a stronger picture is not one, a weaker one is not seen.
pub fn check_values(settings: &SettingsStore) {
    let check = |value: &Value| match value {
        Value::Integer(1..=100) => Ok(()),
        other => Err(ValueRefusal {
            message: format!("the strength of the picture is {other:?}, a number from 1 to 100 is"),
            expected: "a whole number from 1 to 100".to_owned(),
        }),
    };
    settings.check_values(STRENGTH, std::sync::Arc::new(check));
}

/// The file of the setting: `~/` is the home of the person.
fn file(s: &State) -> Option<PathBuf> {
    let written = choice(&s.project.as_ref()?.settings, PICTURE);
    let written = written.trim();
    if written.is_empty() {
        return None;
    }
    let of_the_home = written.strip_prefix("~/").zip(std::env::home_dir());
    let file = of_the_home.map(|(rest, home)| home.join(rest));
    let file = file.unwrap_or_else(|| PathBuf::from(written));
    file.is_absolute().then_some(file)
}

/// Asks for the file when it is a new one: it is read aside, once. Whether it came.
pub(crate) fn poll(s: &mut State) -> bool {
    let Some(file) = file(s) else {
        return false;
    };
    s.switcher.pictures.ask(&file, &s.bell);
    s.switcher.pictures.poll(&s.bell)
}

/// The picture over the whole element it is in, whose size it does not change; the first child, so that the others are
/// over it.
pub(super) fn view(s: &State) -> Option<El> {
    let file = file(s)?;
    let image = s.switcher.pictures.get(&file)?;
    let settings = &s.project.as_ref()?.settings;
    let strength = match settings.get(STRENGTH.into()) {
        Ok(Value::Integer(percent)) => percent,
        _ => STANDARD,
    };
    let layer = el()
        .key(KEY)
        .pin(Some(0.), Some(0.), Some(0.), Some(0.))
        .pixels_fit(image.pixels(), SurfaceFit::Fill)
        .opacity(strength as f32 / 100.)
        .a11y_hidden();
    Some(layer)
}

/// Runs a command of the picture; `false`: it is another one.
pub(crate) fn run(s: &mut State, command: &str, tx: &mut Tx) -> bool {
    match command {
        CHOOSE => ask(tx),
        REMOVE => settings::set(s, PICTURE, Value::Text(String::new())),
        _ => return false,
    }
    true
}

fn ask(tx: &mut Tx) {
    let title = t!("commands.set_background_picture").into_owned();
    let options = FileDialogOptions {
        title: title.clone(),
        filters: vec![(title, picture::EXTENSIONS.map(str::to_owned).into())],
        ..FileDialogOptions::default()
    };
    tx.open_file(options, |s: &mut State, chosen: FileDialogResult, _| {
        if let Ok(Some(file)) = chosen {
            chose(s, &file);
        }
    });
}

fn chose(s: &mut State, file: &Path) {
    // The same file may have another picture by now.
    s.switcher.pictures.forget(file);
    let written = file.to_string_lossy().into_owned();
    settings::set(s, PICTURE, Value::Text(written));
}

#[cfg(test)]
mod tests {
    use rune::Runtime;

    use super::*;
    use crate::{
        editor::view::text_key,
        testing::{
            TestProject, click, headless, open_file, rect, settle, type_text, until_open,
            wait_until,
        },
    };

    const DRAWING: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16"><rect width="16" height="16" fill="#ff0000"/></svg>"##;

    fn window(settings: &str) -> (TestProject, Runtime<State>) {
        let project = TestProject::new().file("a.ts", "one\n");
        let project = project.file("red.svg", DRAWING).settings(settings);
        let mut rt = headless(State::opening(project.startup(), None), false);
        until_open(&mut rt);
        (project, rt)
    }

    /// UI-113: the picture is behind the text of the editor and where nothing is open; the text is pressed and typed as
    /// without it; without the setting there is none.
    #[test]
    fn u58_ui113_a_picture_is_behind_the_code() {
        let (_project, mut rt) = window("");
        settle(&mut rt, 4);
        assert!(rt.find(KEY).is_none());
        let root = rt.state.project.as_ref().unwrap().root.clone();
        rt.update(|s, _| chose(s, &root.join("red.svg")));
        wait_until(&mut rt, "the picture", |s| view(s).is_some());
        settle(&mut rt, 2);
        assert!(rt.find(KEY).is_some(), "where nothing is open");
        open_file(&mut rt, "a.ts");
        settle(&mut rt, 2);
        let id = rt.state.editor.front().unwrap().id;
        let (behind, body) = (rect(&rt, KEY), rect(&rt, "editor-body"));
        assert_eq!(behind, body, "it fills the place of the text");
        click(&mut rt, &text_key(id));
        type_text(&mut rt, "x");
        assert!(
            rt.state.editor.front().unwrap().edit.text.contains('x'),
            "it takes no press"
        );
        rt.update(|s, tx| assert!(run(s, REMOVE, tx)));
        wait_until(&mut rt, "it is gone", |s| view(s).is_none());
    }

    /// A strength that is no part of the whole is refused, and a path that is not whole names no file.
    #[test]
    fn u58_ui113_what_the_settings_may_say() {
        let (_project, rt) = window("[ui]\nbackground-picture = \"red.svg\"\n");
        let settings = rt.state.project.as_ref().unwrap().settings.clone();
        assert_eq!(file(&rt.state), None);
        let layer = webcyclone_core::SettingsLayer::User;
        for (percent, is_taken) in [(0, false), (1, true), (100, true), (101, false)] {
            let set = settings.set(layer, STRENGTH, percent);
            assert_eq!(set.is_ok(), is_taken, "{percent}");
        }
    }
}
