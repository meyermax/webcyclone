//! A plugin made like the one a person writes for the files of a server, and the whole way of the person through it (S7,
//! docs/decisions/0213): the hosts in a tree at the right, a level at a time, a file that opens as a copy on this machine
//! and goes back when it is saved, the menus and the questions about a row; then what the window says when a permission is
//! refused or taken back. Its `ssh` is a script and the server a folder beside it, the home of the plugin is a folder of the
//! test: no server is called and nothing of the person is read.

use std::{path::PathBuf, rc::Rc};

use tempfile::TempDir;
use webcyclone_core::{UserPath, api::manifest::Permissions};
use webcyclone_ui::{
    editor::kinds::protection,
    shell::{consents, status_bar},
    testing,
    tool_windows::{
        REFUSED_ID, REVIEW_ID, action_key, failed_key, menu_item_key, row_key, trouble_key,
    },
};

use super::kit::*;

const REMOTE: &str = "acme.remote";
const FILES: &str = "acme.remote.files";
const HOST: &str = "sample-host";
/// The script that stands for `ssh`. The one of the person is never run: the plugin does not name it, and the places where
/// its programs are looked for do not have it.
const SSH: &str = "acme-ssh";

/// The machine of the test: the server, the home the plugin works in, the program.
struct Machine {
    folder: TempDir,
    running: Running,
    _profile: Rc<Profile>,
}

impl Machine {
    fn new() -> Self {
        let folder = TempDir::new().unwrap();
        let root = folder.path().canonicalize().unwrap();
        let (home, bin) = (root.join("home"), root.join("bin"));
        let server = bin.join("server").join(HOST);
        // The file `acme-hosts` and the folder of the copies are not there: the plugin asks for places that may not be.
        for (file, text) in [
            (
                home.join(".ssh/config"),
                "Include configs/*\nHost sample-host\n  User sample\n\nHost *\n",
            ),
            (home.join(".ssh/configs/work"), "Host other-host\n"),
            (server.join("notes/plan.txt"), "a plan — первый\n"),
            (server.join("readme.md"), "# The server\n"),
        ] {
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(file, text).unwrap();
        }
        let profile = Profile::new();
        install(&profile.plugins(), REMOTE);
        let plugin = profile.plugins().join(REMOTE);
        std::fs::rename(plugin.join("bin/acme-ssh"), bin.join("acme-ssh")).unwrap();
        for file in ["plugin.toml", "src/main.ts"] {
            let file = plugin.join(file);
            let text = std::fs::read_to_string(&file).unwrap();
            let own = text.replace("\"~", &format!("\"{}", home.display()));
            assert_ne!(own, text, "the plugin works in the home of the test");
            assert!(!own.contains("\"~"));
            std::fs::write(&file, own).unwrap();
        }
        let path = format!("{}:/bin", bin.display());
        let running = start_with(&profile, |startup| {
            // The project looks for the programs, not the host of the plugins.
            startup.window.user_path = Some(UserPath::given(&path));
            startup.plugins.user_path = Some(UserPath::given(&path));
        });
        running.app.trust.set(true);
        registered(&running, &[REMOTE]);
        Self {
            folder,
            running,
            _profile: profile,
        }
    }

    /// A file of the server.
    fn on_the_server(&self, path: &str) -> PathBuf {
        self.folder.path().join("bin/server").join(HOST).join(path)
    }

    /// The copy of a file of the server on this machine, as the documents name it.
    fn copy_of(&self, path: &str) -> String {
        let root = self.folder.path().canonicalize().unwrap();
        let copy = root.join("home/.cache/acme-remote").join(HOST).join(path);
        copy.display().to_string()
    }

    fn row(path: &str) -> String {
        match path {
            "" => row_key(FILES, HOST),
            path => row_key(FILES, &format!("{HOST}:{path}")),
        }
    }

    /// Opens the window, and the host in it.
    fn open_the_host(&self) {
        press_button(&self.running, FILES);
        until_rows(&self.running, FILES, &["other-host", HOST]);
        self.running.click(&Self::row(""));
        press(&self.running, "right");
        until_rows(
            &self.running,
            FILES,
            &["other-host", HOST, "notes", "readme.md"],
        );
    }

    /// Whether the program of the connection runs: the last one that was asked to stay.
    fn is_connected(&self) -> bool {
        let ran = std::fs::read_to_string(self.folder.path().join("bin/ran")).unwrap_or_default();
        let mut stays = ran
            .lines()
            .rev()
            .filter_map(|line| line.strip_suffix(" cat"));
        let number = stays.next().expect("it was asked to stay");
        let mut asked = std::process::Command::new("/bin/kill");
        let asked = asked
            .args(["-0", number])
            .stderr(std::process::Stdio::null());
        asked.status().unwrap().success()
    }

    /// A person answers about what the plugin may do.
    fn answer(&self, change: impl FnOnce(&mut Permissions)) {
        let asked = |running: &Running| status(running, REMOTE).unwrap().requested.unwrap();
        let mut allowed = asked(&self.running);
        change(&mut allowed);
        assert!(self.running.app.registry.set_granted(REMOTE, allowed));
        self.running.settle();
    }

    fn refusal(&self) -> Option<String> {
        name_of(&self.running, &trouble_key(FILES, REFUSED_ID))
    }
}

/// UI-142, PL-6, PL-9, PL-12: the whole way of a person: the hosts of their configuration, a host whose folders are read
/// when they are opened, a file that opens in the editor, an edit that is on the server once it is saved.
#[test]
fn s7_ui142_a_person_works_with_the_files_of_a_server() {
    let machine = Machine::new();
    let running = &machine.running;
    machine.open_the_host();
    assert!(has_said(running, "Connected to sample-host"));
    assert_eq!(machine.refusal(), None, "everything is allowed");
    let item = status_bar::item_key("acme.remote.state");
    assert!(name_of(running, &item).unwrap().contains(HOST));
    assert!(machine.is_connected());

    running.click(&Machine::row("notes"));
    press(running, "right");
    let plan = Machine::row("notes/plan.txt");
    running.until("the folder is read", |running| running.shows(&plan));
    running.click(&plan);
    running.click(&plan);
    let copy = machine.copy_of("notes/plan.txt");
    running.until("the file is in the editor", |running| {
        running.text(&copy).as_deref() == Some("a plan — первый\n")
    });
    // The first edit of a file of another place asks, as for any file that is not of the project.
    running.select(0..0);
    testing::type_text(&mut running.rt.borrow_mut(), ">");
    until_still(running, protection::DIRECTORY_ID);
    running.click(protection::DIRECTORY_ID);
    running.until("the edit goes in", |running| {
        running.text(&copy).as_deref() == Some(">a plan — первый\n")
    });
    running.execute_by_person("editor.save-all", Vec::new());
    let sent = machine.on_the_server("notes/plan.txt");
    running.until("the edit is on the server", |_| {
        std::fs::read_to_string(&sent).unwrap() == ">a plan — первый\n"
    });
    running.until("and the plugin says so", |running| {
        has_said(running, "plan.txt is on sample-host")
    });
    assert_eq!(running.messages(), [""; 0]);
}

/// UI-23, PL-9: what the person does with a row and with the window: the menu of a folder makes a file in it, which is
/// selected then; the button "+" adds a host, the item of the status bar lists them, the button that disconnects ends the
/// program of the connection. A host that does not answer says so with the words of `ssh`, and the others stay.
#[test]
fn s7_ui23_the_rows_the_questions_and_the_buttons_of_the_window() {
    let machine = Machine::new();
    let running = &machine.running;
    machine.open_the_host();
    right_click(running, &Machine::row("notes"));
    let lines = running.rt.borrow().state.tool_windows.menu(FILES);
    assert_eq!(
        testing::shown_in_menu(&lines.unwrap()),
        [
            "Open the Remote File",
            "New Remote File…",
            "—",
            "Open a Terminal",
            "—",
            "Disconnect"
        ]
    );
    running.click(&menu_item_key(FILES, "acme.remote.create"));
    answer_the_prompt(running, "todo.txt");
    let made = machine.on_the_server("notes/todo.txt");
    running.until("the file is on the server", |_| made.is_file());
    running.until("it is selected", |running| {
        let rt = running.rt.borrow();
        let selected = rt.state.tool_windows.selected_element(FILES);
        selected.as_deref() == Some("sample-host:notes/todo.txt")
    });

    running.click(&action_key(FILES, "acme.remote.add"));
    answer_the_prompt(running, "third-host");
    let third = row_key(FILES, "third-host");
    running.until("the host is there", |running| running.shows(&third));
    running.click(&status_bar::item_key("acme.remote.state"));
    let host = |name: &str| (name.to_owned(), None);
    running.until("the hosts", |running| {
        found(running) == [host("other-host"), host(HOST), host("third-host")]
    });
    press(running, "escape");

    running.click(&third);
    press(running, "right");
    let refused = "ssh: connect to host third-host port 22: Connection refused";
    running.until("ssh says why", |running| {
        said(running).iter().any(|text| text.contains(refused))
    });
    assert!(running.shows(&Machine::row("readme.md")));

    // The button is about the selected row.
    assert!(machine.is_connected());
    running.click(&Machine::row(""));
    running.click(&action_key(FILES, "acme.remote.disconnect"));
    running.until("the program ends", |_| !machine.is_connected());
    running.settle();
    let over = "The connection to sample-host is over";
    assert!(!has_said(running, over), "the person ended it");
}

/// The person types into the field that a plugin shows and presses Return.
fn answer_the_prompt(running: &Running, text: &str) {
    running.until("the field", Running::is_palette_open);
    running.type_text(text);
    press(running, "enter");
}

/// PL-14, PL-15, SEC-1: a person did not allow `ssh`: the window says what is not allowed, whatever the plugin makes of it,
/// and has the button of the question. Allowed, the plugin works without a restart. Taken back while a connection is open,
/// its program ends at once and the window says why.
#[test]
fn s7_pl15_the_window_says_what_is_not_allowed() {
    let machine = Machine::new();
    let running = &machine.running;
    let without_ssh = |allowed: &mut Permissions| allowed.processes.retain(|it| it != SSH);
    machine.answer(without_ssh);
    press_button(running, FILES);
    let ssh = Some("Not allowed: run acme-ssh".to_owned());
    assert_eq!(machine.refusal(), ssh);
    until_rows(running, FILES, &["other-host", HOST]);
    running.click(&Machine::row(""));
    press(running, "right");
    running.until("the plugin hears of it", |running| {
        let mut said = said(running).into_iter();
        said.any(|text| text.contains("(permissions.not-granted)"))
    });
    // The row of the host is too narrow for the whole reason: the tooltip has it.
    let failed = failed_key(FILES, 2);
    running.until("the row says why", |running| running.shows(&failed));
    let words = testing::words_under_pointer(&mut running.rt.borrow_mut(), &failed);
    let whole = "Cannot show the content: the plugin";
    assert!(words.iter().any(|it| it.starts_with(whole)), "{words:?}");
    running.click(&trouble_key(FILES, REVIEW_ID));
    running.until("the question", |running| {
        running.shows(consents::CONSENT_KEY)
    });

    machine.answer(|_| {});
    assert_eq!(machine.refusal(), None);
    running.click(&action_key(FILES, "acme.remote.refresh"));
    let file = Machine::row("readme.md");
    running.until("the host opens", |running| running.shows(&file));
    assert!(machine.is_connected());

    machine.answer(without_ssh);
    assert_eq!(machine.refusal(), ssh, "at once");
    running.until("the connection ends", |_| !machine.is_connected());
    running.until("the plugin hears of it", |running| {
        has_said(running, "The connection to sample-host is over")
    });
}

/// UI-142: the bar names the programs first and counts the rest; closed by the person it stays away until something else is
/// not allowed.
#[test]
fn s7_ui142_the_bar_of_what_is_not_allowed_is_closed_until_the_answer_is_another() {
    let machine = Machine::new();
    let running = &machine.running;
    press_button(running, FILES);
    machine.answer(|allowed| *allowed = Permissions::default());
    let all = "Not allowed: run acme-ssh, run dd, run mkdir and 5 more";
    assert_eq!(machine.refusal().as_deref(), Some(all));
    running.click(&trouble_key(FILES, "refused-close"));
    assert_eq!(machine.refusal(), None);
    press_button(running, FILES);
    press_button(running, FILES);
    assert_eq!(machine.refusal(), None, "the same answer");
    machine.answer(|allowed| allowed.commands.clear());
    let command = "Not allowed: run the action terminal.new-tab";
    assert_eq!(machine.refusal().as_deref(), Some(command));
}
