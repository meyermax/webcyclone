//! U59, UI-123: the page Backup of the settings window.

use std::{fs, path::PathBuf};

use super::*;
use crate::{
    settings_window::exchange::{
        CANCEL_ID, CONFIRM_ID, EXPORT, EXPORT_ID, IMPORT_ID, PAGE_ID, QUESTION_ID, RESTORE,
        RESTORE_ID, SAID_ID, part_key,
    },
    testing::element_text,
};

const SETTINGS: &str = "# mine\n[ui]\nzoom = 125\n";
const SCHEME: &str = "appearance = \"dark\"\n";

/// The window of a person with settings, a key, a color scheme and something the file must not have.
fn window() -> Window {
    let project = TestProject::new().settings(SETTINGS);
    write_keymap(&project, &bound("f6", OPEN_SETTINGS));
    let there = Window::over(project);
    let directory = there.project.paths().config_dir().to_owned();
    fs::create_dir_all(directory.join("color-schemes")).unwrap();
    fs::write(directory.join("color-schemes/Own.toml"), SCHEME).unwrap();
    fs::write(directory.join("other.toml"), "other = 1\n").unwrap();
    there
}

impl Window {
    fn at_backup(&mut self) {
        press_keys(&mut self.rt, "f6");
        self.wait("the settings window opens", SettingsWindow::is_open);
        settle(&mut self.rt, 30);
        self.page("Backup");
    }

    fn mine(&self, name: &str) -> PathBuf {
        self.project.paths().config_dir().join(name)
    }

    fn text(&self, name: &str) -> Option<String> {
        fs::read_to_string(self.mine(name)).ok()
    }

    /// Presses a button of the page and gives the dialog of the system a file.
    fn gives(&mut self, button: &str, file: PathBuf) {
        click(&mut self.rt, button);
        assert!(self.rt.file_dialog().is_some(), "{button}");
        self.rt.resolve_file_dialog(Some(file)).unwrap();
        settle(&mut self.rt, 2);
    }

    fn there(&mut self, key: &str) {
        let deadline = std::time::Instant::now() + crate::testing::WAIT;
        while self.rt.find(key).is_none() {
            assert!(std::time::Instant::now() < deadline, "{key}");
            self.rt.frame(1. / 60.);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        settle(&mut self.rt, 40);
    }

    /// What the page says once the thread is done.
    fn says(&mut self) -> String {
        self.there(SAID_ID);
        element_text(&self.rt, SAID_ID).unwrap()
    }

    fn copies(&self) -> Vec<String> {
        let copies = self.project.paths().data_dir().join("settings-copies");
        let copies = fs::read_dir(copies).into_iter().flatten().flatten();
        let mut copies: Vec<String> = copies
            .map(|entry| entry.file_name().into_string().unwrap())
            .collect();
        copies.sort();
        copies
    }
}

#[test]
fn u59_ui123_the_settings_go_into_a_file_and_come_back() {
    let mut window = window();
    window.at_backup();
    let file = window.project.root().join("kept.toml");
    window.gives(EXPORT_ID, file.clone());
    let said = window.says();
    assert!(said.contains("kept.toml"), "{said}");
    let text = fs::read_to_string(&file).unwrap();
    for there in ["zoom = 125", "f6", "color-schemes/Own.toml"] {
        assert!(text.contains(there), "{there}: {text}");
    }
    assert!(!text.contains("other"), "{text}");
    assert!(window.copies().is_empty());

    // Everything goes back to the standard; a copy stays.
    click(&mut window.rt, RESTORE_ID);
    window.there(QUESTION_ID);
    assert!(
        window.text("settings.toml").is_some(),
        "not before the answer"
    );
    click(&mut window.rt, CONFIRM_ID);
    let said = window.says();
    assert!(said.contains("settings-1.toml"), "{said}");
    for gone in ["settings.toml", "keymap.toml", "color-schemes/Own.toml"] {
        assert_eq!(window.text(gone), None, "{gone}");
    }
    assert!(window.text("other.toml").is_some());
    assert_eq!(window.copies(), ["settings-1.toml"]);
    let zoom = |window: &mut Window, zoom: i64| {
        wait_until(&mut window.rt, "the zoom", |s| {
            let settings = &s.project.as_ref().unwrap().settings;
            settings.get("ui.zoom".into()) == Ok(zoom.into())
        });
    };
    zoom(&mut window, 100);

    // The file brings back what the person wants of it.
    let mine = "[[bindings]]\ncommand = \"app.quit\"\nkeys = \"f9\"\n";
    fs::write(window.mine("keymap.toml"), mine).unwrap();
    window.gives(IMPORT_ID, file);
    window.there(QUESTION_ID);
    assert!(window.rt.find(&part_key(2)).is_some());
    assert!(window.rt.find(&part_key(3)).is_none(), "no live templates");
    click(&mut window.rt, &part_key(1));
    settle(&mut window.rt, 2);
    click(&mut window.rt, CONFIRM_ID);
    let said = window.says();
    assert!(said.contains("settings-2.toml"), "{said}");
    assert_eq!(window.text("settings.toml").as_deref(), Some(SETTINGS));
    assert_eq!(
        window.text("color-schemes/Own.toml").as_deref(),
        Some(SCHEME)
    );
    assert_eq!(
        window.text("keymap.toml").as_deref(),
        Some(mine),
        "not wanted"
    );
    zoom(&mut window, 125);
}

/// The question changes nothing before its answer, and says what a file of somebody else would start.
#[test]
fn u59_ui123_the_question_names_the_programs_of_the_file() {
    let mut window = window();
    let registry = window.core().registry.clone();
    registry.register(forge(), TrustLevel::BuiltIn).unwrap();
    settle(&mut window.rt, 2);
    window.at_backup();
    let file = window.project.root().join("theirs.toml");
    let text = |settings: &str| {
        format!("webcyclone-settings = 1\n[files]\n\"settings.toml\" = '''\n{settings}'''\n")
    };
    let ask = |window: &mut Window, settings: &str| {
        fs::write(&file, text(settings)).unwrap();
        window.gives(IMPORT_ID, file.clone());
        window.there(QUESTION_ID);
        let detail = element_text(&window.rt, "settings-exchange-detail").unwrap();
        click(&mut window.rt, CANCEL_ID);
        settle(&mut window.rt, 40);
        assert!(window.rt.find(QUESTION_ID).is_none());
        detail
    };
    let detail = ask(&mut window, "[forge]\nlanguages = []\n");
    assert!(!detail.contains("names programs"), "{detail}");
    assert!(detail.contains("settings-copies"), "{detail}");
    let detail = ask(&mut window, "[forge]\ntool = \"/x\"\nlanguages = []\n");
    assert!(detail.contains("starts: forge.tool. "), "{detail}");
    assert_eq!(window.text("settings.toml").as_deref(), Some(SETTINGS));
    assert!(window.copies().is_empty());

    fs::write(&file, "Call me").unwrap();
    window.gives(IMPORT_ID, file);
    let said = window.says();
    assert!(said.contains("theirs.toml has no settings"), "{said}");
}

/// The commands open the page and begin; the search of the settings finds it.
#[test]
fn u59_ui123_the_commands_lead_to_the_page() {
    let mut window = window();
    let runs = |window: &mut Window, command: &str| {
        window.rt.update(|s, tx| {
            assert!(matches!(run(s, command, Vec::new(), tx), Done::Did(Ok(()))));
        });
        settle(&mut window.rt, 40);
    };
    runs(&mut window, EXPORT);
    assert!(window.rt.file_dialog().is_some());
    assert!(window.rt.find(PAGE_ID).is_some());
    window.rt.resolve_file_dialog(None).unwrap();
    runs(&mut window, RESTORE);
    window.there(QUESTION_ID);
    // Escape is no answer: nothing changes.
    press_keys(&mut window.rt, "escape");
    settle(&mut window.rt, 40);
    assert!(window.rt.find(QUESTION_ID).is_none());
    assert_eq!(window.text("settings.toml").as_deref(), Some(SETTINGS));
    assert!(window.view().is_open(), "the settings stay");
    window.search("another computer");
    settle(&mut window.rt, 5);
    assert_eq!(window.view().page(), Some(&Page::BACKUP));
}
