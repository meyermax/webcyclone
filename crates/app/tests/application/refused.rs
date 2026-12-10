//! The system refuses this running application to write (REL-1, ED-5, UI-8, SEC-2, UI-6, docs/decisions/0047):
//! the window says it once and what to do, and takes it back when a write works again; closing a project
//! names the loss; a trust, a recent project and a setting that are not written say so and do not look
//! written.
//!
//! The refusal is the one of `webcyclone_core::writes::refuse`: making and renaming files in a directory fails
//! with the error of the system, while the permissions of the disk let the user write. A directory without
//! the permission to write is a real one (`chmod`).

use std::time::Duration;

use gpui_kit::{TestAppContext, test::TestWindowExt as _};
use webcyclone_app::{CLOSE_PROJECT, TRUST_ID, TRUST_PROJECT};
use webcyclone_core::writes::{self, Refusal};
use webcyclone_editor::{
    BAR_TEXT_ID, KEEP_WORKING_ID, QUIT_ADVICE_ID, QUIT_WITHOUT_SAVING_ID, SAVE, SAVE_AND_QUIT_ID,
    UNWRITTEN_BAR_ID,
};
use webcyclone_ui::WRITE_REFUSAL_ID;

use crate::support::{FILE, Profile, Running};

/// "Operation not permitted", what the owner's process got (docs/decisions/0046).
const EPERM: i32 = 1;
/// "No space left on device".
const ENOSPC: i32 = 28;

/// What the window says, word for word (docs/decisions/0114): a program that protects the Mac did not answer in time
/// or refused, WebCyclone tried again by itself, the text stays, try again in a minute, and only then copy it, quit and
/// start again, the administrators; no name of a product.
const REFUSAL: &str = "A program that protects this Mac, or the system, did not answer in time or refused this \
running WebCyclone to write files, and WebCyclone tried again by itself. It happens for a minute or two while many \
files are opened at once, as when projects start. The changes that are not saved stay in the window. What to do: save \
again, or do again what was not written, in a minute. Only if it is refused again and again: copy the text that is \
not saved to another place (Copy Text in the bar of the document), then quit WebCyclone and start it again; if that \
does not help either, ask the administrators of this Mac to allow WebCyclone.";

fn config_dir(profile: &Profile) -> std::path::PathBuf {
    let config = profile.settings().parent().unwrap().to_owned();
    std::fs::create_dir_all(&config).unwrap();
    config
}

impl Running {
    /// The message of the window about the refusal of the system to write, if it is there.
    fn refusal(&self) -> Option<String> {
        let found = self.update(|window, _| window.find_all(WRITE_REFUSAL_ID));
        assert!(found.len() <= 1, "one message for the window");
        found
            .first()
            .map(|message| message.label().unwrap().to_owned())
    }

    /// Long enough for a card that is taken away to be gone.
    fn wait_for(&self, time: Duration) {
        self.cx.borrow().executor().advance_clock(time);
        self.settle();
    }

    fn save(&self) {
        self.execute(SAVE, Vec::new());
        self.settle();
    }

    fn press_id(&self, id: &'static str) {
        self.update(|window, cx| window.click(id, cx));
        self.settle();
    }

    fn label(&self, id: &'static str) -> Option<String> {
        self.update(|window, _| {
            let element = window.try_find(id)?;
            Some(element.label().unwrap_or_default().to_owned())
        })
    }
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

/// REL-1: "not permitted" where the permissions let the user write is a refusal of the process: the
/// window says it once, whatever is refused after it, and no card of a document repeats it; when a write
/// works again, the message goes.
#[gpui_kit::test]
fn rel1_the_window_says_once_that_the_system_refuses_the_process_until_a_write_works(
    cx: &mut TestAppContext,
) {
    let profile = Profile::new();
    let running = profile.start(cx);
    running.open_file(FILE);
    running.type_text("// a\n");
    assert_eq!(running.refusal(), None);
    let refusal = writes::refuse(profile.project(), EPERM);
    running.save();
    // docs/decisions/0114: the save is tried again first; the window says it when the tries end.
    assert_eq!(running.refusal(), None, "tried again first");
    running.wait_seconds(writes::LIMIT);
    assert_eq!(running.refusal().as_deref(), Some(REFUSAL));
    assert_eq!(running.messages(), [""; 0], "no card of the document");
    assert!(
        running.label(UNWRITTEN_BAR_ID).is_some(),
        "the bar of the tab"
    );
    // UI-5: the message does not hide the text of the bar.
    let (card, text) = running.update(|window, _| {
        let card = window.find(WRITE_REFUSAL_ID).bounds();
        (card, window.find(BAR_TEXT_ID).bounds())
    });
    assert!(text.right() <= card.left(), "{text:?} under {card:?}");
    // A second document, a second try: still one message.
    running.open_file(crate::support::OTHER_FILE);
    running.type_text("// o\n");
    running.save();
    running.open_file(FILE);
    running.save();
    assert_eq!(running.refusal().as_deref(), Some(REFUSAL));

    drop(refusal);
    running.save();
    running.wait_for(Duration::from_secs(1));
    assert_eq!(running.refusal(), None, "a write works: the message goes");
    assert_eq!(
        std::fs::read_to_string(profile.project().join(FILE)).unwrap(),
        "// a\nlet a;\n"
    );
}

/// REL-1: "not permitted" in a document of the project and in a file of the user in a row — places that
/// nothing but the process has in common — is a refusal of the process too, though each directory is one
/// without the permission to write. A write that works in either takes the message back.
#[gpui_kit::test]
fn rel1_not_permitted_in_a_document_and_a_file_of_the_user_in_a_row_is_a_refusal_of_the_process(
    cx: &mut TestAppContext,
) {
    let profile = Profile::new();
    let config = config_dir(&profile);
    let running = profile.start(cx);
    running.open_file(FILE);
    running.type_text("// a\n");
    let source = ReadOnly::new(&profile.project().join("src"));
    running.save();
    assert_eq!(running.refusal(), None, "one place: its permissions");
    let messages = running.messages();
    assert_eq!(messages.len(), 1, "{messages:?}");
    assert!(
        messages[0].contains("Permission denied")
            && messages[0].contains("let the user write the file and its directory"),
        "{messages:?}"
    );

    let data = ReadOnly::new(&config);
    running.execute(TRUST_PROJECT, Vec::new());
    running.press_id(TRUST_ID);
    assert_eq!(
        running.refusal().as_deref(),
        Some(REFUSAL),
        "two places in a row"
    );
    drop(data);
    drop(source);
    running.save();
    running.wait_for(Duration::from_secs(1));
    assert_eq!(running.refusal(), None);
}

/// UI-8, REL-1: Close Project with a document the system refuses to write does not close: it says which
/// document and why, offers to go back and copy the text, to try again, or to close and lose the changes.
#[gpui_kit::test]
fn ui8_rel1_closing_a_project_with_a_document_that_cannot_be_written_names_the_loss(
    cx: &mut TestAppContext,
) {
    let profile = Profile::new();
    let running = profile.start(cx);
    running.open_file(FILE);
    running.type_text("// a\n");
    let _refusal = writes::refuse(profile.project(), EPERM);
    running.execute(CLOSE_PROJECT, Vec::new());
    running.settle();
    assert_eq!(
        running.quit_title().as_deref(),
        Some("Some changes of the project cannot be written")
    );
    assert_eq!(
        running.quit_question().as_deref(),
        Some("src/main.ts (the file cannot be written: Operation not permitted (os error 1))")
    );
    assert_eq!(
        running.label(QUIT_ADVICE_ID).as_deref(),
        Some(
            "To keep the changes, go back and copy the text of each document to another place: Copy \
             Text in its bar puts it on the clipboard. Closing the project now loses them."
        )
    );
    let labels: Vec<_> = [KEEP_WORKING_ID, QUIT_WITHOUT_SAVING_ID, SAVE_AND_QUIT_ID]
        .into_iter()
        .map(|id| running.label(id).unwrap_or_default())
        .collect();
    assert_eq!(
        labels,
        ["Go Back", "Close and Lose the Changes", "Try Again"]
    );
    running.press_id(SAVE_AND_QUIT_ID);
    assert!(running.window_is_open(), "Try Again does not close");
    assert!(
        running.quit_question().is_some(),
        "refused again: asked again"
    );
    running.press_id(KEEP_WORKING_ID);
    assert!(running.window_is_open());
    assert_eq!(running.quits.get(), 0);
    running.execute(CLOSE_PROJECT, Vec::new());
    running.settle();
    running.press_id(QUIT_WITHOUT_SAVING_ID);
    assert!(!running.window_is_open(), "closed, as the button said");
    assert_eq!(
        std::fs::read_to_string(profile.project().join(FILE)).unwrap(),
        "let a;\n"
    );
}

/// SEC-2, REL-1: a trust that cannot be written lasts this run only and says so, with what to do by why;
/// nothing on the disk looks trusted. (A refusal of the process is tried again first: the tests at the end.)
#[gpui_kit::test]
fn sec2_rel1_a_trust_that_cannot_be_written_says_so_and_lasts_this_run_only(
    cx: &mut TestAppContext,
) {
    let fix = "make room on the disk, then trust the project again";
    let profile = Profile::new();
    let config = config_dir(&profile);
    let running = profile.start(cx);
    let _refusal = writes::refuse(&config, ENOSPC);
    running.execute(TRUST_PROJECT, Vec::new());
    running.press_id(TRUST_ID);
    let messages = running.messages();
    assert_eq!(messages.len(), 1, "{messages:?}");
    let expected = format!(
        "To fix it: {fix}; until then the project is trusted only until the application quits."
    );
    assert!(messages[0].ends_with(&expected), "{messages:?}");
    assert!(
        messages[0].contains("the project cannot be remembered as trusted"),
        "{messages:?}"
    );
    assert!(running.app.trust.is_trusted(), "for this run");
    assert!(!config.join("trusted-projects.toml").exists());
}

/// UI-8, REL-1: the recent projects that cannot be written are said once for each reason, with what to do;
/// a refusal of the process is said by the window only.
#[gpui_kit::test]
fn ui8_rel1_recent_projects_that_cannot_be_written_are_said_once_for_each_reason(
    cx: &mut TestAppContext,
) {
    let a = Profile::new();
    let config = config_dir(&a);
    let full = writes::refuse(&config, ENOSPC);
    let in_a = a.start(cx);
    let said = |running: &Running| {
        let messages = running.messages();
        let said = messages
            .iter()
            .filter(|message| message.contains("cannot be remembered among the recent ones"));
        said.cloned().collect::<Vec<_>>()
    };
    let messages = said(&in_a);
    assert_eq!(messages.len(), 1, "{:?}", in_a.messages());
    assert!(
        messages[0].contains("No space left on device")
            && messages[0].ends_with("To fix it: make room on the disk; nothing else is needed."),
        "{messages:?}"
    );
    let b = a.of_the_same_user();
    let in_b = b.open_in(&in_a);
    assert_eq!(said(&in_a).len() + said(&in_b).len(), 1, "said once");
    drop(full);

    let refused = writes::refuse(&config, EPERM);
    let c = a.of_the_same_user();
    let in_c = c.open_in(&in_a);
    // docs/decisions/0114: tried again first.
    in_c.wait_seconds(writes::LIMIT);
    assert_eq!(said(&in_c), [""; 0], "the window says it");
    assert_eq!(in_c.refusal().as_deref(), Some(REFUSAL));
    drop(refused);
    let calls = Refusal::calls();
    assert!(calls.iter().any(|call| call.starts_with(&config)));
}

/// UI-8: the lock of the list of recent projects is made without the core; in a directory without the
/// permission to write it fails first, and the message still says why — the permissions, not the disk
/// (found with the real binary, docs/plans/stage-2a/report-write-refused.md).
#[gpui_kit::test]
fn ui8_recent_projects_in_a_directory_that_cannot_be_written_say_it_is_the_permissions(
    cx: &mut TestAppContext,
) {
    let profile = Profile::new();
    let config = config_dir(&profile);
    std::fs::write(profile.settings(), "").unwrap();
    let _data = ReadOnly::new(&config);
    let running = profile.start(cx);
    let messages = running.messages();
    let said: Vec<_> = messages
        .iter()
        .filter(|message| message.contains("cannot be remembered among the recent ones"))
        .collect();
    assert_eq!(said.len(), 1, "{messages:?}");
    assert!(
        said[0].contains("Permission denied")
            && said[0].ends_with(
                "To fix it: let the user write the directory of the data of WebCyclone and its \
                 files (their permissions); nothing else is needed."
            ),
        "{said:?}"
    );
}

// docs/decisions/0114: a write the system refused this process — a program that protects the machine did not decide
// in time — is done again, the same way, before anybody hears of it.

/// The file of the trusted projects of the profile.
fn trusted_file(config: &std::path::Path) -> std::path::PathBuf {
    config.join("trusted-projects.toml")
}

/// The lock of the list: the first call of a trust that goes to the disk, refused alone.
fn trusted_lock(config: &std::path::Path) -> std::path::PathBuf {
    config.join("trusted-projects.lock")
}

/// The files whose writes wait for their next try.
fn waiting_files() -> Vec<std::path::PathBuf> {
    writes::waiting()
        .into_iter()
        .map(|waiting| waiting.file)
        .collect()
}

/// REL-1, SEC-2: a trust the system refused for a moment is written by the next try: nobody hears of it, the project
/// is trusted at once and after a new start of the process.
#[gpui_kit::test]
fn rel1_sec2_a_trust_refused_for_a_moment_is_written_again_without_a_word(cx: &mut TestAppContext) {
    let profile = Profile::new();
    let config = config_dir(&profile);
    let root = profile.project().canonicalize().unwrap();
    {
        let running = profile.start(cx);
        let _refusal = writes::refuse_times(&trusted_lock(&config), EPERM, 1);
        running.execute(TRUST_PROJECT, Vec::new());
        running.press_id(TRUST_ID);
        assert!(running.app.trust.is_trusted(), "at once");
        assert!(!trusted_file(&config).exists(), "refused");
        assert_eq!(
            waiting_files(),
            [trusted_file(&config)],
            "waits for its next try"
        );
        assert_eq!(running.messages(), [""; 0], "nobody hears of it");
        assert_eq!(running.refusal(), None, "the process is not refused");
        running.wait_seconds(writes::FIRST_PAUSE);
        let list = std::fs::read_to_string(trusted_file(&config)).unwrap();
        assert!(list.contains(&*root.to_string_lossy()), "{list}");
        assert!(waiting_files().is_empty());
        assert_eq!(running.messages(), [""; 0]);
        assert_eq!(running.refusal(), None);
    }
    let again = profile.start(cx);
    again.settle();
    assert!(again.app.trust.is_trusted(), "the next start trusts it");
}

/// REL-1, SEC-2: a trust the system refuses past the limits of the tries is one card, not one a try, with what to
/// do in the new words — who refused, that WebCyclone tried, try in a minute, a new start last —; the project is
/// trusted for this run, the window says that the process is refused, and when the refusal is over the next write
/// passes and the message goes.
#[gpui_kit::test]
fn rel1_sec2_a_trust_refused_past_the_limits_is_one_card_and_holds_this_run(
    cx: &mut TestAppContext,
) {
    let profile = Profile::new();
    let config = config_dir(&profile);
    let running = profile.start(cx);
    let refusal = writes::refuse(&trusted_lock(&config), EPERM);
    running.execute(TRUST_PROJECT, Vec::new());
    running.press_id(TRUST_ID);
    // Tries at 0, 5, 15, 35, 65, 95, 125 and 155 s.
    running.wait_seconds(Duration::from_secs(154));
    assert_eq!(running.messages(), [""; 0], "still tried");
    assert_eq!(running.refusal(), None);
    assert_eq!(writes::waiting()[0].tries, 7);
    running.wait_seconds(Duration::from_secs(1));
    let messages = running.messages();
    assert_eq!(messages.len(), 1, "one card, not one a try: {messages:?}");
    let fix = writes::refused_fix(
        "trust the project again in a minute",
        "quit WebCyclone, start it again and trust the project again",
    );
    assert!(
        messages[0].contains("the project cannot be remembered as trusted")
            && messages[0].ends_with(&format!(
                "To fix it: {fix}; until then the project is trusted only until the application quits."
            )),
        "{messages:?}"
    );
    assert!(running.app.trust.is_trusted(), "for this run");
    assert!(!trusted_file(&config).exists());
    assert_eq!(running.refusal().as_deref(), Some(REFUSAL), "refused now");
    assert!(waiting_files().is_empty());

    drop(refusal);
    // The next write of the data: the list of recent projects, when another project opens.
    let other = profile.of_the_same_user();
    let in_other = other.open_in(&running);
    in_other.wait_for(Duration::from_secs(1));
    assert_eq!(running.refusal(), None, "a write passed: the message goes");
    assert_eq!(running.messages().len(), 1, "no other card");
}

/// REL-1, ED-5, AR-4: a save the system refused for a moment is done again; while it waits the document is marked
/// changed, the person types on — the thread that draws waits for nothing —, and a newer save takes its place: the
/// older text never lands over the newer one, and the mark is right at every step.
#[gpui_kit::test]
fn rel1_ed5_ar4_a_refused_save_is_done_again_and_never_lands_over_a_newer_one(
    cx: &mut TestAppContext,
) {
    let profile = Profile::new();
    let running = profile.start(cx);
    let file = profile.project().join(FILE);
    let before = std::fs::read_to_string(&file).unwrap();
    let state = |running: &Running| {
        let documents = running.documents();
        let (_, text, modified, _) = documents
            .into_iter()
            .find(|(name, ..)| name == FILE)
            .expect("open");
        (text, modified)
    };
    running.open_file(FILE);
    running.type_text("// a\n");
    // The rename onto the file, twice: the first save and the one that takes its place.
    let _refusal = writes::refuse_times(&file, EPERM, 2);
    running.save();
    assert_eq!(std::fs::read_to_string(&file).unwrap(), before, "refused");
    assert_eq!(waiting_files(), std::slice::from_ref(&file));
    assert_eq!(
        state(&running),
        (format!("// a\n{before}"), true),
        "changed"
    );
    assert_eq!(
        running.label(UNWRITTEN_BAR_ID),
        None,
        "no bar while it is tried"
    );
    assert_eq!(running.messages(), [""; 0]);

    // AR-4: typing goes on while the write waits.
    running.type_text("// b\n");
    let newer = format!("// a\n// b\n{before}");
    assert_eq!(state(&running), (newer.clone(), true));
    running.save();
    assert_eq!(
        waiting_files(),
        std::slice::from_ref(&file),
        "one write of the file waits: the newer one"
    );
    // The newer one waits for the pause the file is at.
    running.wait_seconds(writes::LONGEST_PAUSE);
    assert_eq!(std::fs::read_to_string(&file).unwrap(), newer);
    assert_eq!(state(&running), (newer.clone(), false), "saved");
    running.wait_seconds(writes::LIMIT);
    assert_eq!(
        std::fs::read_to_string(&file).unwrap(),
        newer,
        "the older text never comes"
    );
    assert_eq!(state(&running), (newer, false));
    assert_eq!(running.refusal(), None);
    assert_eq!(running.label(UNWRITTEN_BAR_ID), None);
}

/// REL-1, AR-4: quitting while a write waits for its next try tries it once more and waits for no pause.
#[gpui_kit::test]
fn rel1_ar4_quitting_while_a_write_waits_does_not_wait_for_its_pause(cx: &mut TestAppContext) {
    let profile = Profile::new();
    let config = config_dir(&profile);
    let running = profile.start(cx);
    let _refusal = writes::refuse(&trusted_lock(&config), EPERM);
    running.execute(TRUST_PROJECT, Vec::new());
    running.press_id(TRUST_ID);
    assert_eq!(waiting_files(), [trusted_file(&config)]);
    let calls = Refusal::calls().len();
    drop(running);
    cx.run_until_parked();
    assert!(waiting_files().is_empty(), "ended without a pause");
    let lock = trusted_lock(&config);
    let tried = Refusal::calls()[calls..]
        .iter()
        .filter(|call| **call == lock)
        .count();
    assert_eq!(tried, 1, "tried once more");
}
