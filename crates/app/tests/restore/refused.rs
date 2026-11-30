//! The set of open projects when the system refuses this running application to write (REL-3, REL-1,
//! docs/decisions/0047): no advice about room on the disk, one message of the window, tries that grow
//! rarer while they fail, and the set written again when the system lets it.

use gpui_kit::{TestAppContext, test::TestWindowExt as _};
use webcyclone_core::writes::{self, Refusal};
use webcyclone_ui::WRITE_REFUSAL_ID;

use crate::support::{Project, Run, User};

/// "Operation not permitted", what the owner's process got (docs/decisions/0046).
const EPERM: i32 = 1;
/// "No space left on device".
const ENOSPC: i32 = 28;

/// How many files the application made or renamed onto in a directory.
fn calls(under: &std::path::Path) -> usize {
    let real = under.canonicalize().unwrap();
    let calls = Refusal::calls();
    calls
        .iter()
        .filter(|call| call.starts_with(under) || call.starts_with(&real))
        .count()
}

/// Looks of the set for a minute, the caret moving between them when `typing`.
fn a_minute(run: &Run, app: &webcyclone_app::Application, typing: bool) {
    for n in 0..30 {
        if typing {
            run.open(app, "a.ts", n % 2, n % 5);
        }
        run.wait(2);
    }
}

fn refusals(run: &Run, window: gpui_kit::AnyWindowHandle) -> usize {
    run.update(window, |window, _| window.find_all(WRITE_REFUSAL_ID).len())
}

fn remembered(run: &Run, window: gpui_kit::AnyWindowHandle) -> Vec<String> {
    let messages = run.messages(window);
    let said = messages
        .iter()
        .filter(|message| message.contains("cannot be remembered"));
    said.cloned().collect()
}

/// REL-3, REL-1: while the system refuses the process, the set is tried again less and less often — once a
/// minute at the least — also when nothing changes; the window says the refusal once and no card about the
/// set tells to make room on the disk. When the system lets the process write, the set is written within a
/// minute and the message goes.
#[gpui_kit::test]
fn rel3_rel1_a_refused_set_is_tried_less_often_said_by_the_window_and_written_when_it_can_be(
    cx: &mut TestAppContext,
) {
    let user = User::new();
    let a = Project::new(&[("a.ts", "let a;\nlet b;\n")]);
    let run = user.launch(Some(&a.root), cx);
    let in_a = run.app(&a.root);
    run.open(&in_a, "a.ts", 0, 1);
    run.wait(3);
    let config = user.config().to_owned();

    let refusal = writes::refuse(&config, EPERM);
    let before = calls(&config);
    a_minute(&run, &in_a, true);
    let typing = calls(&config) - before;
    let before = calls(&config);
    a_minute(&run, &in_a, false);
    a_minute(&run, &in_a, false);
    let idle = calls(&config) - before;
    // 30 looks a minute: 2, 4, 8, 16 … seconds between the tries, then a minute.
    assert!(
        (4..=6).contains(&typing),
        "{typing} tries in the first minute"
    );
    assert!((1..=3).contains(&idle), "{idle} tries in two idle minutes");
    assert_eq!(refusals(&run, in_a.window), 1, "the window says it");
    assert_eq!(
        remembered(&run, in_a.window),
        [""; 0],
        "no card about the set"
    );

    drop(refusal);
    for _ in 0..32 {
        run.wait(2);
    }
    let text = std::fs::read_to_string(user.session()).expect("written again");
    assert!(text.contains(a.root.to_str().unwrap()));
    assert!(!writes::is_refused());
    run.wait(1);
    assert_eq!(refusals(&run, in_a.window), 0, "the message goes");
}

/// REL-3: what to do about a set that is not written follows from why: room on the disk for a full disk.
#[gpui_kit::test]
fn rel3_what_to_do_about_a_set_that_is_not_written_follows_from_why(cx: &mut TestAppContext) {
    let user = User::new();
    let a = Project::new(&[("a.ts", "let a;\n")]);
    let run = user.launch(Some(&a.root), cx);
    let in_a = run.app(&a.root);
    let _full = writes::refuse(user.config(), ENOSPC);
    run.open(&in_a, "a.ts", 0, 1);
    for _ in 0..3 {
        run.wait(2);
    }
    let said = remembered(&run, in_a.window);
    assert_eq!(said.len(), 1, "{said:?}");
    assert!(
        said[0].contains("No space left on device")
            && said[0].ends_with("To fix it: make room on the disk; nothing else is needed."),
        "{said:?}"
    );
    assert_eq!(refusals(&run, in_a.window), 0, "a full disk is no refusal");
}

/// Gives a directory back its permissions when the test ends, also when it fails.
struct ReadOnly(std::path::PathBuf);

impl ReadOnly {
    fn new(directory: &std::path::Path) -> Self {
        set_mode(directory, 0o555);
        Self(directory.to_owned())
    }
}

impl Drop for ReadOnly {
    fn drop(&mut self) {
        set_mode(&self.0, 0o755);
    }
}

fn set_mode(directory: &std::path::Path, mode: u32) {
    use std::os::unix::fs::PermissionsExt as _;
    let permissions = std::fs::Permissions::from_mode(mode);
    std::fs::set_permissions(directory, permissions).unwrap();
}

/// REL-1, REL-3: directories without the permission to write, as the real window is checked (`chmod`): a
/// document of the project, then the set of the projects — not permitted in both places in a row is a
/// refusal of the process. The window says it, and no card about the set comes over its message.
#[gpui_kit::test]
fn rel1_rel3_not_permitted_for_a_document_and_the_set_is_said_by_the_window_only(
    cx: &mut TestAppContext,
) {
    let user = User::new();
    let a = Project::new(&[("src/a.ts", "let a;\n")]);
    let run = user.launch(Some(&a.root), cx);
    let in_a = run.app(&a.root);
    run.open(&in_a, "src/a.ts", 0, 0);
    run.update(in_a.window, |window, cx| window.input("// a ", cx));
    run.wait(3);
    let _source = ReadOnly::new(&a.root.join("src"));
    run.execute(&in_a, webcyclone_editor::SAVE, Vec::new());
    assert_eq!(refusals(&run, in_a.window), 0, "one place: its permissions");
    let _data = ReadOnly::new(user.config());
    run.open(&in_a, "src/a.ts", 0, 2);
    for _ in 0..3 {
        run.wait(2);
    }
    assert!(writes::is_refused());
    assert_eq!(refusals(&run, in_a.window), 1, "the window says it");
    assert_eq!(remembered(&run, in_a.window), [""; 0], "no card over it");
}
