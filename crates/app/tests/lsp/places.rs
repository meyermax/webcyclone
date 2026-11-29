//! Every gesture of NAV-3 in the editor of the application, against a provider that the test plays: Go to
//! Declaration on a declaration lists its usages (one opens at once), Go to Implementation by its keys and
//! by Cmd+Alt+click, Cmd+click with and without the underlined name, the history of the jumps (NAV-7),
//! what is said when nothing is found and while the provider takes long. The mouse runs the commands of the
//! keys (docs/decisions/0016): the provider hears the same questions. The keys are the ones of the default
//! keymap, the clicks the events of the pointer with the modifiers held.

use std::{sync::Arc, time::Duration};

use gpui_kit::{
    Modifiers, MouseButton, TestAppContext,
    test::{TestEventExt as _, TestWindowExt as _},
};
use webcyclone_core::api::{
    languages::Location,
    text::{Position, Range},
};
use webcyclone_editor::{GO_TO_DECLARATION, GO_TO_IMPLEMENTATION, SHOW_USAGES};

use crate::window::{Fake, Running, with_fake};

const FILE: &str = "src/главная.ts";
/// The emoji and the Cyrillic before the places: bytes, characters and UTF-16 do not agree.
const TEXT: &str = "const 👋 = 'привет';\nlet user = { имя: 1 };\nuser.имя;\n";
/// Not open: the lines of its places are read from the disk.
const OTHER: &str = "src/другой.ts";
const OTHER_TEXT: &str = "import { user } from './главная';\nexport const x = user;\n";
/// Outside of the project and not there: its name only, without a line.
const OUTSIDE: &str = "/elsewhere/types/lib.d.ts";

/// The caret of the tests: in `user` of its declaration, at 1:6 in UTF-16.
const CARET: &str = "let us";

fn started(cx: &TestAppContext) -> (Running, Arc<Fake>) {
    let fake = Arc::new(Fake::default());
    let files = [(FILE, TEXT), (OTHER, OTHER_TEXT)];
    let running = Running::start(&files, |_, _| {}, with_fake(fake.clone()), cx);
    running.open_file(FILE);
    running.caret_after(FILE, CARET);
    fake.take_log();
    (running, fake)
}

fn place(path: &str, start: (u32, u32), end: (u32, u32)) -> Location {
    let at = |(line, character)| Position::new(line, character);
    Location {
        path: path.into(),
        range: Range::new(at(start), at(end)),
    }
}

/// The name the caret is on: where the provider declares it.
fn declaration() -> Location {
    place(FILE, (1, 4), (1, 8))
}

/// What the provider answers for one target.
fn answer(fake: &Fake, target: &str, places: Vec<Location>) {
    let mut located = fake.located.lock().unwrap();
    located.insert(target.into(), places);
}

fn press(running: &Running, command: &str) {
    running.press(&running.shortcut(command));
}

fn pick(running: &Running) -> Vec<String> {
    let assist = running.assist(FILE);
    running.read(|cx| assist.read(cx).pick_rows())
}

fn details(running: &Running) -> Vec<String> {
    let assist = running.assist(FILE);
    running.read(|cx| assist.read(cx).pick_details())
}

fn title(running: &Running) -> Option<String> {
    let assist = running.assist(FILE);
    running.read(|cx| assist.read(cx).pick_title())
}

fn note(running: &Running) -> Option<String> {
    let assist = running.assist(FILE);
    running.read(|cx| assist.read(cx).note())
}

fn cmd(running: &Running) -> Modifiers {
    running.read(Modifiers::secondary_key)
}

fn cmd_alt(running: &Running) -> Modifiers {
    Modifiers {
        alt: true,
        ..cmd(running)
    }
}

/// The questions of the provider about places, without the ones of the hover.
fn located(fake: &Fake) -> Vec<String> {
    let log = fake.take_log().into_iter();
    log.filter(|line| line.starts_with("locate")).collect()
}

/// Go to Declaration where the provider names the place of the caret: the usages, as Show Usages lists
/// them, without the declaration; one opens at once; none is said. Cmd+click there does the same.
#[gpui_kit::test]
fn nav3_go_to_declaration_on_a_declaration_lists_its_usages_and_one_opens(cx: &mut TestAppContext) {
    let (running, fake) = started(cx);
    answer(&fake, "declaration", vec![declaration()]);
    let usages = vec![
        declaration(),
        place(FILE, (2, 0), (2, 4)),
        place(OTHER, (1, 17), (1, 21)),
        place(OUTSIDE, (7, 2), (7, 6)),
    ];
    answer(&fake, "usages", usages.clone());
    press(&running, GO_TO_DECLARATION);
    assert_eq!(
        fake.take_log(),
        ["locate declaration 1:6 v1", "locate usages 1:6 v1"]
    );
    assert_eq!(title(&running).as_deref(), Some("Usages"));
    assert_eq!(
        pick(&running),
        ["> src/главная.ts:3", "src/другой.ts:2", "lib.d.ts:8"],
        "without the declaration; a file outside of the project by its name"
    );
    assert_eq!(
        details(&running),
        ["user.имя;", "export const x = user;", ""],
        "the line of the file that is not open comes from the disk"
    );
    // Show Usages there is the same list, without the declaration too (docs/decisions/0037).
    running.press("escape");
    fake.take_log();
    press(&running, SHOW_USAGES);
    assert_eq!(
        fake.take_log(),
        ["locate usages 1:6 v1", "locate declaration 1:6 v1"]
    );
    assert_eq!(
        pick(&running),
        ["> src/главная.ts:3", "src/другой.ts:2", "lib.d.ts:8"]
    );
    assert_eq!(title(&running).as_deref(), Some("Usages"));
    running.press("escape");

    // The chosen one opens; the jump is in the history (NAV-7).
    press(&running, GO_TO_DECLARATION);
    running.press("down");
    running.press("enter");
    assert_eq!(
        running.caret_line(OTHER),
        ("export const x = user;".to_owned(), 17)
    );
    press(&running, "navigation.back");
    assert_eq!(running.active().as_deref(), Some(FILE), "back");
    assert_eq!(running.caret_line(FILE).1, 6);

    // One usage: there at once.
    answer(
        &fake,
        "usages",
        vec![declaration(), place(FILE, (2, 0), (2, 4))],
    );
    press(&running, GO_TO_DECLARATION);
    assert_eq!(running.caret_line(FILE), ("user.имя;".to_owned(), 0));
    assert!(pick(&running).is_empty());

    // Nothing uses it: said with its name.
    running.caret_after(FILE, CARET);
    answer(&fake, "usages", vec![declaration()]);
    press(&running, GO_TO_DECLARATION);
    assert_eq!(note(&running).as_deref(), Some("No usages of user found"));
    running.press("escape");

    // Cmd+click on the name is the command: the same questions, the same list.
    answer(&fake, "usages", usages);
    let at = running.point_after(FILE, CARET);
    fake.take_log();
    running.click_with(at, cmd(&running), |_| {});
    assert_eq!(
        located(&fake),
        [
            "locate declaration 1:6 v1",
            "locate declaration 1:6 v1",
            "locate usages 1:6 v1"
        ],
        "the editor asks under the pointer, then the command asks at the caret"
    );
    assert_eq!(
        pick(&running),
        ["> src/главная.ts:3", "src/другой.ts:2", "lib.d.ts:8"]
    );
    assert_eq!(running.carets(FILE), 1);
}

/// Cmd+click where the editor did not ask under the pointer, because Cmd came after it stopped: the click
/// puts the caret there and the command asks, as on the underlined name.
#[gpui_kit::test]
fn nav3_cmd_click_without_the_underline_runs_the_command_where_it_was(cx: &mut TestAppContext) {
    let (running, fake) = started(cx);
    answer(&fake, "declaration", vec![place(OTHER, (1, 13), (1, 14))]);
    let at = running.point_after(FILE, "user.им");
    fake.take_log();
    let cmd = cmd(&running);
    running.update(|window, cx| window.pointer_move(at, None, cx));
    running.update(|window, cx| window.change_modifiers(cmd, cx));
    running.settle();
    running.update(|window, cx| {
        window.pointer_down(at, MouseButton::Left, cx);
        window.pointer_up(at, MouseButton::Left, cx);
    });
    running.update(|window, cx| window.change_modifiers(Modifiers::default(), cx));
    running.settle();
    assert_eq!(located(&fake), ["locate declaration 2:7 v1"]);
    assert_eq!(
        running.caret_line(OTHER),
        ("export const x = user;".to_owned(), 13)
    );
    // Back returns to where the click put the caret.
    press(&running, "navigation.back");
    assert_eq!(running.caret_line(FILE), ("user.имя;".to_owned(), 7));
}

/// Go to Implementation by Cmd+Alt+click and by its keys: the same question at the place of the pointer, no
/// caret added; more places are a list with the lines, the chosen one opens, Back and Forward; the place
/// of the caret is not an implementation of itself; none is said.
#[gpui_kit::test]
fn nav3_cmd_alt_click_and_its_keys_list_the_implementations_and_the_chosen_one_opens(
    cx: &mut TestAppContext,
) {
    let (running, fake) = started(cx);
    let implementations = vec![
        declaration(),
        place(FILE, (2, 0), (2, 4)),
        place(OTHER, (1, 13), (1, 14)),
    ];
    answer(&fake, "implementation", implementations);
    let at = running.point_after(FILE, CARET);
    fake.take_log();
    running.click_with(at, cmd_alt(&running), |_| {});
    assert_eq!(
        located(&fake),
        ["locate implementation 1:6 v1"],
        "asked once, where the pointer was"
    );
    assert_eq!(running.carets(FILE), 1, "Alt adds no caret");
    assert_eq!(running.caret_line(FILE).1, 6);
    assert_eq!(title(&running).as_deref(), Some("Implementations"));
    assert_eq!(
        pick(&running),
        ["> src/главная.ts:3", "src/другой.ts:2"],
        "without the place of the caret"
    );
    assert_eq!(details(&running), ["user.имя;", "export const x = user;"]);
    running.press("down");
    running.press("enter");
    assert_eq!(
        running.caret_line(OTHER),
        ("export const x = user;".to_owned(), 13)
    );
    press(&running, "navigation.back");
    assert_eq!(running.active().as_deref(), Some(FILE), "back");
    assert_eq!(running.caret_line(FILE).1, 6);
    press(&running, "navigation.forward");
    assert_eq!(running.active().as_deref(), Some(OTHER), "forward");

    // The keys ask the same.
    running.open_file(FILE);
    running.caret_after(FILE, CARET);
    fake.take_log();
    press(&running, GO_TO_IMPLEMENTATION);
    assert_eq!(located(&fake), ["locate implementation 1:6 v1"]);
    assert_eq!(pick(&running), ["> src/главная.ts:3", "src/другой.ts:2"]);
    running.press("escape");

    // One besides the place of the caret: there at once.
    answer(
        &fake,
        "implementation",
        vec![declaration(), place(FILE, (2, 0), (2, 4))],
    );
    press(&running, GO_TO_IMPLEMENTATION);
    assert_eq!(running.caret_line(FILE), ("user.имя;".to_owned(), 0));

    // Only the place of the caret, or nothing: said with the name.
    running.caret_after(FILE, CARET);
    answer(&fake, "implementation", vec![declaration()]);
    press(&running, GO_TO_IMPLEMENTATION);
    assert_eq!(
        note(&running).as_deref(),
        Some("No implementations of user found")
    );
    running.press("escape");
    answer(&fake, "implementation", Vec::new());
    let at = running.point_after(FILE, CARET);
    running.click_with(at, cmd_alt(&running), |_| {});
    assert_eq!(
        note(&running).as_deref(),
        Some("No implementations of user found")
    );
}

/// A provider that takes long, as a server that starts or loads the project: the note says that the jump
/// waits, the answer takes its place; Escape drops the question, and nothing comes later.
#[gpui_kit::test]
fn nav3_a_jump_that_waits_for_its_provider_says_so_and_then_goes(cx: &mut TestAppContext) {
    let (running, fake) = started(cx);
    // In the same document: nothing but the jump takes the note away.
    answer(&fake, "declaration", vec![place(FILE, (2, 0), (2, 4))]);
    fake.hold();
    press(&running, GO_TO_DECLARATION);
    assert_eq!(note(&running), None, "not at once");
    running.advance(Duration::from_millis(600));
    assert_eq!(
        note(&running).as_deref(),
        Some("Declaration: waiting for the language server…")
    );
    fake.release();
    running.settle();
    assert_eq!(
        running.caret_line(FILE),
        ("user.имя;".to_owned(), 0),
        "it goes"
    );
    assert_eq!(note(&running), None, "the jump took the note away");

    running.caret_after(FILE, CARET);
    fake.take_log();
    fake.hold();
    press(&running, GO_TO_IMPLEMENTATION);
    running.advance(Duration::from_millis(600));
    assert_eq!(
        note(&running).as_deref(),
        Some("Implementations: waiting for the language server…")
    );
    running.press("escape");
    assert_eq!(note(&running), None);
    fake.release();
    running.settle();
    assert_eq!(running.active().as_deref(), Some(FILE), "dropped");
    assert_eq!(located(&fake), ["locate implementation 1:6 v1"]);
}

/// A click goes to the document it is in, also in a split that is not the current one: the command of the
/// gesture asks about that document, not about the one in front.
#[gpui_kit::test]
fn nav3_cmd_click_in_a_split_that_is_not_current_asks_about_its_own_document(
    cx: &mut TestAppContext,
) {
    let (running, fake) = started(cx);
    running.open_file(OTHER);
    running.execute(webcyclone_ui::SPLIT_AND_MOVE_RIGHT, Vec::new());
    assert_eq!(running.active().as_deref(), Some(OTHER));
    answer(&fake, "declaration", vec![place(OTHER, (1, 13), (1, 14))]);
    let editor = running.editor(FILE);
    let offset = TEXT.find(CARET).unwrap() + CARET.len();
    let at = running.update(|window, cx| {
        window.render_frame(cx);
        let next = editor.read(cx).range_to_bounds(&(offset..offset + 1));
        let next = next.expect("drawn");
        gpui_kit::point(next.origin.x + gpui_kit::px(1.), next.center().y)
    });
    fake.take_log();
    running.click_with(at, cmd(&running), |_| {});
    assert_eq!(
        located(&fake).last().map(String::as_str),
        Some("locate declaration 1:6 v1")
    );
    assert_eq!(
        running.caret_line(OTHER),
        ("export const x = user;".to_owned(), 13)
    );
}
