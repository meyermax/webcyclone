//! The tests of the tools of the language (RS-1, NAV-3, NAV-4, NAV-5, ED-6, docs/decisions/0033, 0162), the ones of
//! `main` (`crates/app/tests/lsp/{tools,places}.rs`) on `rune::Runtime`. The names keep their requirement after `rs1_`.

use std::sync::Arc;

use rune::{PhysicalInput, Runtime};
use webcyclone_core::api::{
    diagnostics::{Diagnostic, DiagnosticTag, Diagnostics as _, Severity},
    documents::DocumentEdits,
    languages::{CodeAction, CodeActionKind, Location, RenameCheck, RenameTarget, Target},
    texts::Message,
};

use super::{
    super::{
        sample::{Answers, PROVIDER, SampleLanguage},
        view,
        windows::{FIND_WINDOW, PROBLEMS_WINDOW},
    },
    *,
};
use crate::{
    editor::go_to_line,
    navigation::STRUCTURE,
    testing::{click, press_keys, type_text, until_open},
};

const FILE: &str = "src/главная.ts";
/// The emoji and the Cyrillic before the places: bytes, characters and UTF-16 do not agree.
const TEXT: &str = "const 👋 = 'привет';\nlet user = { имя: 1 };\nuser.имя;\n";
/// Not open: the core edits it on the disk.
const OTHER: &str = "src/другой.ts";
const OTHER_TEXT: &str = "import { user } from './главная';\nexport const x = user;\n";
/// Where the caret is: in the name `user`.
const CARET: &str = "let us";

fn started() -> (TestProject, Runtime<State>, Arc<SampleLanguage>) {
    started_in(TestProject::new())
}

fn started_in(project: TestProject) -> (TestProject, Runtime<State>, Arc<SampleLanguage>) {
    let project = project.file(FILE, TEXT).file(OTHER, OTHER_TEXT);
    let mut rt = headless(State::opening(project.startup(), None), false);
    until_open(&mut rt);
    let language = SampleLanguage::new(Answers::default());
    let registry = rt.state.project.as_ref().unwrap().registry.clone();
    language.register(&registry).expect("the provider");
    open_file(&mut rt, FILE);
    caret_after(&mut rt, CARET);
    language.forget_the_questions();
    (project, rt, language)
}

fn range(start: (u32, u32), end: (u32, u32)) -> Range {
    Range::new(Position::new(start.0, start.1), Position::new(end.0, end.1))
}

pub(super) fn place(path: &str, start: (u32, u32), end: (u32, u32)) -> Location {
    Location {
        path: path.into(),
        range: range(start, end),
    }
}

/// The name the caret is on: where the provider declares it.
fn declaration() -> Location {
    place(FILE, (1, 4), (1, 8))
}

pub(super) fn finds(language: &SampleLanguage, target: Target, places: Vec<Location>) {
    language.says(|answers| {
        answers.places.retain(|(of, _)| *of != target);
        answers.places.push((target, places));
    });
}

fn caret_after(rt: &mut Runtime<State>, marker: &str) {
    let content = text(rt);
    let at = content.find(marker).expect("the marker") + marker.len();
    put_caret(rt, at);
}

/// The line of the caret in the document in front and its column in UTF-16 units.
fn caret_line(rt: &Runtime<State>) -> (String, usize) {
    let (content, at) = (text(rt), caret(rt));
    let start = content[..at].rfind('\n').map_or(0, |at| at + 1);
    let line = content[start..].lines().next().unwrap_or_default();
    (line.to_owned(), content[start..at].encode_utf16().count())
}

/// The rows of the list at the caret, the chosen one after `> `.
fn pick(rt: &Runtime<State>) -> Vec<String> {
    let Some(pick) = rt.state.editor.language.tools.pick() else {
        return Vec::new();
    };
    let rows = pick.rows.iter().enumerate();
    rows.map(|(at, (label, _))| match at == pick.selected {
        true => format!("> {label}"),
        false => label.clone(),
    })
    .collect()
}

fn note(rt: &Runtime<State>) -> Option<String> {
    rt.state.editor.language.tools.note().map(str::to_owned)
}

fn is_front(rt: &mut Runtime<State>, path: &str) {
    wait_until(rt, &format!("{path} is in front"), |s| {
        s.editor.front().is_some_and(|tab| tab.name == path)
    });
    settle(rt, 2);
}

fn is_at(rt: &mut Runtime<State>, line: &str, column: usize) {
    let expected = (line.to_owned(), column);
    for _ in 0..400 {
        if caret_line(rt) == expected {
            break;
        }
        settle(rt, 1);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert_eq!(caret_line(rt), expected);
}

fn locates(language: &SampleLanguage) -> Vec<String> {
    let asked = language.asked().into_iter();
    let asked = asked.filter(|question| question.contains("locate"));
    let asked = asked.map(|question| question.replace(&format!("{FILE} "), ""));
    let asked = asked.collect();
    language.forget_the_questions();
    asked
}

fn undo(rt: &mut Runtime<State>) {
    press_keys(rt, "cmd-z");
    settle(rt, 2);
}

/// Where the character after `marker` is in the window.
pub(super) fn point_after(rt: &Runtime<State>, marker: &str) -> (f32, f32) {
    let content = text(rt);
    let at = content.find(marker).expect("the marker") + marker.len();
    let start = content[..at].rfind('\n').map_or(0, |at| at + 1);
    let line = content[..start].matches('\n').count() as f32;
    let style = rt.state.code_font.style();
    let id = rt.state.editor.front.unwrap();
    let field = rect(rt, &text_key(id));
    let x = field[0]
        + crate::editor::view::PAD_X
        + rune::text::advance(&content[start..at], style)
        + 1.;
    let y = field[1] + crate::editor::view::PAD_Y + (line + 0.5) * style.line_px();
    (x, y)
}

/// Presses the main button on the character after `marker`.
pub(super) fn press_on(rt: &mut Runtime<State>, marker: &str, mods: Mods) {
    let (x, y) = point_after(rt, marker);
    rt.pointer_move(x, y);
    rt.physical_input(PhysicalInput::Modifiers(mods));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.physical_input(PhysicalInput::Modifiers(Mods::default()));
    rt.frame(1. / 60.);
}

/// A press at a point of the window.
pub(super) fn press_at(rt: &mut Runtime<State>, x: f32, y: f32) {
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(rt, 2);
}

pub(super) fn cmd() -> Mods {
    Mods {
        cmd: true,
        logo: true,
        ..Mods::default()
    }
}

/// NAV-3: one place opens, in another file too; more places are a list at the caret with the lines, the arrows go around
/// its ends, Enter opens the chosen one; Escape closes it; nothing found is said with the name.
#[test]
fn rs1_nav3_one_place_opens_and_more_places_are_a_list_at_the_caret() {
    let (_project, mut rt, language) = started();
    finds(
        &language,
        Target::Declaration,
        vec![place(OTHER, (1, 13), (1, 14))],
    );
    press_keys(&mut rt, "cmd-b");
    is_front(&mut rt, OTHER);
    assert_eq!(locates(&language), ["locate 1:6 Declaration"]);
    is_at(&mut rt, "export const x = user;", 13);

    open_file(&mut rt, FILE);
    caret_after(&mut rt, CARET);
    finds(
        &language,
        Target::Implementation,
        vec![
            place(FILE, (2, 0), (2, 4)),
            place(OTHER, (1, 17), (1, 21)),
            place(FILE, (0, 6), (0, 8)),
        ],
    );
    press_keys(&mut rt, "alt-cmd-b");
    answered(&mut rt);
    let [first, second, third] = ["src/главная.ts:3", "src/другой.ts:2", "src/главная.ts:1"];
    let chosen = |row: &str| format!("> {row}");
    assert_eq!(pick(&rt), [&chosen(first), second, third]);
    let list = shown(&rt, view::PICK);
    assert!(list.contains("Implementations"), "{list}");
    assert!(
        list.contains("export const x = user;"),
        "from the disk: {list}"
    );
    press(&mut rt, Key::Up);
    assert_eq!(pick(&rt), [first, second, &chosen(third)], "around");
    press(&mut rt, Key::Down);
    press(&mut rt, Key::Down);
    assert_eq!(pick(&rt), [first, &chosen(second), third]);
    press(&mut rt, Key::Enter);
    is_front(&mut rt, OTHER);
    is_at(&mut rt, "export const x = user;", 17);

    open_file(&mut rt, FILE);
    caret_after(&mut rt, CARET);
    press_keys(&mut rt, "alt-cmd-b");
    answered(&mut rt);
    assert_eq!(pick(&rt).len(), 3);
    press(&mut rt, Key::Escape);
    assert!(pick(&rt).is_empty());
    press_keys(&mut rt, "cmd-shift-b");
    answered(&mut rt);
    let nothing = "No type declaration of user found";
    assert_eq!(note(&rt).as_deref(), Some(nothing));
    assert!(shown(&rt, view::NOTE).contains(nothing));
    press(&mut rt, Key::Escape);
    settle(&mut rt, 1);
    assert!(rt.find(view::NOTE).is_none());
}

/// NAV-3: a press on a row of the list opens it, as Enter on it.
#[test]
fn rs1_nav3_a_press_on_a_row_opens_the_place() {
    let (_project, mut rt, language) = started();
    let places = vec![place(FILE, (2, 0), (2, 4)), place(OTHER, (1, 13), (1, 14))];
    finds(&language, Target::Implementation, places);
    press_keys(&mut rt, "alt-cmd-b");
    answered(&mut rt);
    click(&mut rt, &view::pick_key(1));
    is_front(&mut rt, OTHER);
    is_at(&mut rt, "export const x = user;", 13);
}

/// Go to Declaration where the provider names the place of the caret: the usages, as Show Usages lists them, without the
/// declaration; one opens at once; none is said (docs/decisions/0037).
#[test]
fn rs1_nav3_go_to_declaration_on_a_declaration_lists_its_usages_and_one_opens() {
    let (_project, mut rt, language) = started();
    finds(&language, Target::Declaration, vec![declaration()]);
    let usages = vec![
        declaration(),
        place(FILE, (2, 0), (2, 4)),
        place(OTHER, (1, 17), (1, 21)),
        place("/usr/share/lib.d.ts", (7, 2), (7, 6)),
    ];
    finds(&language, Target::Usages, usages);
    press_keys(&mut rt, "cmd-b");
    answered(&mut rt);
    assert_eq!(
        locates(&language),
        ["locate 1:6 Declaration", "locate 1:6 Usages"]
    );
    let rows = ["> src/главная.ts:3", "src/другой.ts:2", "lib.d.ts:8"];
    assert_eq!(pick(&rt), rows, "without the declaration");
    let list = rt.state.editor.language.tools.pick().unwrap();
    assert_eq!(list.title, "Usages");
    let lines: Vec<_> = list.rows.iter().map(|(_, line)| line.as_deref()).collect();
    assert_eq!(
        lines,
        [Some("user.имя;"), Some("export const x = user;"), None]
    );
    press(&mut rt, Key::Escape);

    // Show Usages has a list of its own (N5, `crate::show_usages`).
    press_keys(&mut rt, "alt-cmd-f7");
    wait_until(&mut rt, "Show Usages has the same usages", |s| {
        let list = s.find_window.show_usages.as_ref();
        list.is_some_and(|list| list.shown().count() == 2)
    });
    press(&mut rt, Key::Escape);

    finds(
        &language,
        Target::Usages,
        vec![declaration(), place(FILE, (2, 0), (2, 4))],
    );
    press_keys(&mut rt, "cmd-b");
    is_at(&mut rt, "user.имя;", 0);
    assert!(pick(&rt).is_empty());

    caret_after(&mut rt, CARET);
    finds(&language, Target::Usages, vec![declaration()]);
    press_keys(&mut rt, "cmd-b");
    answered(&mut rt);
    assert_eq!(note(&rt).as_deref(), Some("No usages of user found"));
}

/// NAV-3: the place of the caret is not an implementation of itself; without another one that is said.
#[test]
fn rs1_nav3_the_place_of_the_caret_is_not_its_implementation() {
    let (_project, mut rt, language) = started();
    let places = vec![declaration(), place(FILE, (2, 0), (2, 4))];
    finds(&language, Target::Implementation, places);
    press_keys(&mut rt, "alt-cmd-b");
    is_at(&mut rt, "user.имя;", 0);
    caret_after(&mut rt, CARET);
    finds(&language, Target::Implementation, vec![declaration()]);
    press_keys(&mut rt, "alt-cmd-b");
    answered(&mut rt);
    let nothing = "No implementations of user found";
    assert_eq!(note(&rt).as_deref(), Some(nothing));
}

/// Cmd+click is Go to Declaration where the pointer is and Cmd+Alt+click Go to Implementation: the caret goes there, no
/// caret is added; with Shift it is a selection as everywhere.
#[test]
fn rs1_nav3_cmd_click_asks_under_the_pointer() {
    let (_project, mut rt, language) = started();
    let places = vec![place(OTHER, (1, 13), (1, 14))];
    finds(&language, Target::Declaration, places.clone());
    finds(&language, Target::Implementation, places);
    press_on(&mut rt, "user.им", cmd());
    is_front(&mut rt, OTHER);
    // Two questions apart: one is about the name under the pointer, for its underline.
    let mut asked = locates(&language);
    asked.sort_unstable();
    let underline = "locate 2:5 Declaration";
    assert_eq!(asked, [underline, "locate 2:7 Declaration"]);
    is_at(&mut rt, "export const x = user;", 13);

    open_file(&mut rt, FILE);
    assert_eq!(caret_line(&rt), ("user.имя;".to_owned(), 7));
    assert!(!rt.state.editor.front().unwrap().edit.has_extra_carets());
    language.forget_the_questions();
    let alt = Mods { alt: true, ..cmd() };
    press_on(&mut rt, "let u", alt);
    is_front(&mut rt, OTHER);
    // Two questions apart: a declaration is looked for among the variables of `.env` before the server is asked (L24).
    let mut asked = locates(&language);
    asked.sort_unstable();
    let underline = "locate 1:4 Declaration";
    assert_eq!(asked, [underline, "locate 1:5 Implementation"]);

    open_file(&mut rt, FILE);
    let shift = Mods {
        shift: true,
        ..cmd()
    };
    press_on(&mut rt, "user.им", shift);
    settle(&mut rt, 3);
    assert_eq!(locates(&language), [""; 0]);
}

/// While Cmd is held, the name under the pointer that has a declaration is underlined (docs/decisions/0033): asked once
/// for a name, not for a place without one; without a declaration, without the key and after an edit there is no line.
#[test]
fn rs1_nav3_the_name_under_the_pointer_is_underlined_while_cmd_is_held() {
    let (_project, mut rt, language) = started();
    let hold = |rt: &mut Runtime<State>, mods| {
        rt.physical_input(PhysicalInput::Modifiers(mods));
        rt.frame(1. / 60.);
    };
    let link = |rt: &Runtime<State>| {
        let editor = &rt.state.editor;
        let name = editor.language.link.name()?;
        Some(editor.front().unwrap().edit.text[name].to_owned())
    };
    finds(
        &language,
        Target::Declaration,
        vec![place(OTHER, (1, 13), (1, 14))],
    );
    let (x, y) = point_after(&rt, "user.им");
    rt.pointer_move(x, y);
    settle(&mut rt, 2);
    assert_eq!(
        locates(&language),
        [""; 0],
        "without the key a pointer asks nothing"
    );
    hold(&mut rt, cmd());
    answered(&mut rt);
    assert_eq!(link(&rt).as_deref(), Some("имя"));
    assert_eq!(locates(&language), ["locate 2:5 Declaration"]);
    // Along the name: nothing is asked again.
    let (x, y) = point_after(&rt, "user.и");
    rt.pointer_move(x, y);
    settle(&mut rt, 2);
    assert_eq!(locates(&language), [""; 0]);
    // Off the names.
    let (x, y) = point_after(&rt, "user.имя;");
    rt.pointer_move(x + 60., y);
    settle(&mut rt, 2);
    assert_eq!(link(&rt), None);
    assert_eq!(locates(&language), [""; 0]);
    // The key alone makes the difference, and Cmd+Shift is a selection.
    let (x, y) = point_after(&rt, "user.им");
    rt.pointer_move(x, y);
    answered(&mut rt);
    assert_eq!(link(&rt).as_deref(), Some("имя"));
    let shift = Mods {
        shift: true,
        ..cmd()
    };
    hold(&mut rt, shift);
    assert_eq!(link(&rt), None);
    hold(&mut rt, cmd());
    answered(&mut rt);
    assert_eq!(link(&rt).as_deref(), Some("имя"));
    hold(&mut rt, Mods::default());
    assert_eq!(link(&rt), None);
    // Another name, without a declaration.
    finds(&language, Target::Declaration, Vec::new());
    language.forget_the_questions();
    let (x, y) = point_after(&rt, "let u");
    rt.pointer_move(x, y);
    hold(&mut rt, cmd());
    answered(&mut rt);
    assert_eq!(locates(&language), ["locate 1:4 Declaration"]);
    assert_eq!(link(&rt), None);
    hold(&mut rt, Mods::default());
    // An edit: the name of the text before.
    finds(
        &language,
        Target::Declaration,
        vec![place(OTHER, (1, 13), (1, 14))],
    );
    let (x, y) = point_after(&rt, "user.им");
    rt.pointer_move(x, y);
    hold(&mut rt, cmd());
    answered(&mut rt);
    assert!(link(&rt).is_some());
    // The name is asked about again for the new text: that answer may not come before the look at the old one.
    language.hold();
    typed(&mut rt, "x");
    settle(&mut rt, 1);
    assert_eq!(link(&rt), None);
    language.release();
    answered(&mut rt);
    assert_eq!(link(&rt).as_deref(), Some("имя"));
}

/// A provider that takes long, as a server that starts or loads the project: the note says that the jump waits, the
/// answer takes its place; Escape drops the question, and nothing comes later.
#[test]
fn rs1_nav3_a_jump_that_waits_for_its_provider_says_so_and_then_goes() {
    let (_project, mut rt, language) = started();
    // In the same document: nothing but the jump takes the note away.
    let places = vec![place(FILE, (2, 0), (2, 4))];
    finds(&language, Target::Declaration, places.clone());
    finds(&language, Target::Implementation, places);
    language.hold();
    press_keys(&mut rt, "cmd-b");
    assert_eq!(note(&rt), None, "not at once");
    wait_until(&mut rt, "the note", |s| {
        s.editor.language.tools.note().is_some()
    });
    assert_eq!(
        note(&rt).as_deref(),
        Some("Declaration: waiting for the language server…")
    );
    language.release();
    is_at(&mut rt, "user.имя;", 0);
    assert_eq!(note(&rt), None, "the jump took the note away");

    caret_after(&mut rt, CARET);
    locates(&language);
    language.hold();
    press_keys(&mut rt, "alt-cmd-b");
    wait_until(&mut rt, "the question is asked", |_| {
        !language.asked().is_empty()
    });
    press(&mut rt, Key::Escape);
    let cancelled = format!("cancelled locate {FILE} 1:6 Implementation");
    wait_until(&mut rt, "the question is cancelled", |_| {
        language.asked().contains(&cancelled)
    });
    language.release();
    settle(&mut rt, 5);
    assert_eq!(
        caret_line(&rt),
        ("let user = { имя: 1 };".to_owned(), 6),
        "dropped"
    );
}

/// NAV-3: Find Usages fills the window Find: the summary, the files with their counts, the usages with their lines
/// without the declaration; the first usage is selected; a double click opens one in a file that is not open; an edit of
/// a file with usages makes them outdated, and the lines stay as they were found.
#[test]
fn rs1_nav3_find_usages_fills_the_window_find() {
    let (_project, mut rt, language) = started();
    finds(&language, Target::Declaration, vec![declaration()]);
    finds(
        &language,
        Target::Usages,
        vec![
            declaration(),
            place(FILE, (2, 0), (2, 4)),
            place(OTHER, (1, 17), (1, 21)),
        ],
    );
    press_keys(&mut rt, "alt-f7");
    wait_until(&mut rt, "the usages are shown", |s| {
        let rows = s.tool_windows.rows(FIND_WINDOW);
        rows.len() == 5 && !rows.iter().any(|row| row.trim() == "…")
    });
    assert_eq!(
        rt.state.tool_windows.rows(FIND_WINDOW),
        [
            "2 usages of user in 2 files",
            "src/главная.ts",
            "  user.имя;",
            "src/другой.ts",
            "  export const x = user;",
        ]
    );
    wait_until(&mut rt, "the first usage is selected", |s| {
        s.tool_windows.selected_row(FIND_WINDOW) == Some(2)
    });
    press(&mut rt, Key::Down);
    press(&mut rt, Key::Down);
    press(&mut rt, Key::Enter);
    is_front(&mut rt, OTHER);
    is_at(&mut rt, "export const x = user;", 17);

    open_file(&mut rt, FILE);
    put_caret(&mut rt, 0);
    type_text(&mut rt, "// edited\n");
    let outdated = "2 usages of user in 2 files: outdated, the files changed since. Find Usages again for the new places";
    wait_until(&mut rt, "the usages are outdated", |s| {
        let rows = s.tool_windows.rows(FIND_WINDOW);
        rows.first().is_some_and(|row| row == outdated)
    });
    assert_eq!(rt.state.tool_windows.rows(FIND_WINDOW)[2], "  user.имя;");
}

/// NAV-3: without usages the window stays as it is, and the note says so; the text may have changed meanwhile.
#[test]
fn rs1_nav3_no_usages_are_said() {
    let (_project, mut rt, language) = started();
    finds(&language, Target::Declaration, vec![declaration()]);
    finds(&language, Target::Usages, vec![declaration()]);
    press_keys(&mut rt, "alt-f7");
    answered(&mut rt);
    assert_eq!(note(&rt).as_deref(), Some("No usages of user found"));
    assert!(rt.state.tool_windows.rows(FIND_WINDOW).is_empty());
}

/// NAV-4: Shift+F6 is the key of Rename beside a tool window too, where Rune by itself would move the focus to the next
/// pane.
#[test]
fn rs1_nav4_shift_f6_renames_beside_a_tool_window() {
    let (_project, mut rt, language) = started();
    press_keys(&mut rt, "cmd-7");
    wait_until(&mut rt, "Structure has the focus", |s| {
        s.shell.places.has_focus(STRUCTURE)
    });
    open_file(&mut rt, FILE);
    // The tab is open already: only the focus says that the editor has the keys.
    wait_until(&mut rt, "the editor has the focus", |s| {
        !s.shell.places.has_focus(STRUCTURE)
    });
    settle(&mut rt, 2);
    let possible = RenameCheck::Possible(RenameTarget {
        range: range((1, 4), (1, 8)),
        placeholder: "user".into(),
    });
    language.says(|answers| answers.rename_check = Some(possible));
    press_keys(&mut rt, "shift-f6");
    answered(&mut rt);
    assert!(rt.state.editor.language.tools.renaming().is_some());
    assert!(!rt.state.shell.places.has_focus(STRUCTURE));
    type_text(&mut rt, "one");
    let renaming = rt.state.editor.language.tools.renaming().unwrap();
    assert_eq!(renaming.field.text, "one");
}

/// The keys of the editor in a field over its text are the ones of the field (ED-3, NAV-4, NAV-7): no command of the
/// editor changes the document behind it or asks the provider about it, and undo takes back what was typed into the
/// field.
#[test]
fn rs1_ed3_the_keys_of_the_editor_in_a_field_over_the_text_leave_the_document() {
    for (field, opens) in [
        (view::RENAME_FIELD, "shift-f6"),
        (go_to_line::FIELD, "cmd-l"),
    ] {
        let (_project, mut rt, language) = started();
        let possible = RenameCheck::Possible(RenameTarget {
            range: range((1, 4), (1, 8)),
            placeholder: "user".into(),
        });
        language.says(|answers| answers.rename_check = Some(possible));
        // Something to undo, and something undone to make again. Blanks: a letter asks for completions, and a question that
        // nobody waits for any more may still reach the provider while the field is open.
        type_text(&mut rt, "  ");
        press_keys(&mut rt, "cmd-z");
        answered(&mut rt);
        let open = |rt: &mut Runtime<State>| {
            press_keys(rt, opens);
            answered(rt);
            settle(rt, 2);
            assert!(rt.find(field).is_some(), "{field} is open");
            language.forget_the_questions();
        };
        let value = |rt: &Runtime<State>| {
            let editor = &rt.state.editor;
            let renaming = editor.language.tools.renaming();
            let bar = editor.go_to_line.as_ref();
            let name = renaming.map(|renaming| renaming.field.text.clone());
            name.or(bar.map(|bar| bar.field.text.clone()))
        };
        let seen = |rt: &Runtime<State>| {
            let edit = &rt.state.editor.front().unwrap().edit;
            (edit.text.clone(), edit.anchor, edit.focus)
        };

        open(&mut rt);
        let document = seen(&rt);
        type_text(&mut rt, "12");
        assert_eq!(value(&rt).as_deref(), Some("12"), "{field}");
        press_keys(&mut rt, "cmd-z");
        assert_ne!(value(&rt).as_deref(), Some("12"), "{field}: its undo");
        assert_eq!(seen(&rt), document, "{field}: the undo is not the text's");

        let bindings: Vec<(String, String)> = {
            let project = rt.state.project.as_ref().unwrap();
            let keymap = project.keymap.keymap();
            let own = keymap.bindings().iter();
            let own = own.filter(|binding| binding.command.starts_with("editor."));
            own.map(|binding| (binding.command.clone(), binding.keys.to_string()))
                .collect()
        };
        assert!(bindings.len() > 20, "{}", bindings.len());
        for (command, keys) in bindings {
            // These two are the fields themselves; the tab goes with its document.
            let opens_a_field = ["editor.go-to-line", "editor.rename", "editor.close-tab"];
            if opens_a_field.contains(&command.as_str()) {
                continue;
            }
            if value(&rt).is_none() {
                open(&mut rt);
            }
            let document = seen(&rt);
            language.forget_the_questions();
            press_keys(&mut rt, &keys);
            answered(&mut rt);
            assert_eq!(seen(&rt), document, "{field}: {command} by {keys}");
            assert_eq!(language.asked(), [""; 0], "{field}: {command} by {keys}");
        }
    }
}

/// NAV-4: the new name is typed over the name, the edits are made in every file, one undo takes the ones of the document
/// back; a text that changed meanwhile and a refusal are said.
#[test]
fn rs1_nav4_rename_takes_the_new_name_at_the_caret_and_edits_every_file_at_once() {
    let (project, mut rt, language) = started();
    let possible = RenameCheck::Possible(RenameTarget {
        range: range((1, 4), (1, 8)),
        placeholder: "user".into(),
    });
    language.says(|answers| answers.rename_check = Some(possible));
    press_keys(&mut rt, "shift-f6");
    answered(&mut rt);
    let value = |rt: &Runtime<State>| {
        let renaming = rt.state.editor.language.tools.renaming();
        renaming.map(|renaming| renaming.field.text.clone())
    };
    assert_eq!(value(&rt).as_deref(), Some("user"));
    // Under the name, whose place the provider said.
    let field = rect(&rt, view::RENAME);
    let id = rt.state.editor.front.unwrap();
    let style = rt.state.code_font.style();
    let left = rect(&rt, &text_key(id))[0]
        + crate::editor::view::PAD_X
        + rune::text::advance("let ", style);
    assert!((field[0] - left).abs() < 1.5, "{field:?} at {left}");
    // The name is selected: typing replaces it, the document does not change.
    type_text(&mut rt, "пользователь");
    assert_eq!(value(&rt).as_deref(), Some("пользователь"));
    assert_eq!(text(&rt), TEXT);
    let version = rt.state.editor.front().unwrap().version;
    let edit = |at: Range| TextEdit {
        range: at,
        new_text: "пользователь".into(),
    };
    let edits = |version, path: &str, edits| DocumentEdits {
        path: path.into(),
        version,
        edits,
    };
    language.says(|answers| {
        answers.renamed = vec![
            edits(
                Some(version),
                FILE,
                vec![edit(range((1, 4), (1, 8))), edit(range((2, 0), (2, 4)))],
            ),
            edits(
                None,
                OTHER,
                vec![edit(range((0, 9), (0, 13))), edit(range((1, 17), (1, 21)))],
            ),
        ];
    });
    press(&mut rt, Key::Enter);
    wait_until(&mut rt, "the field is gone", |s| {
        s.editor.language.tools.renaming().is_none()
    });
    settle(&mut rt, 1);
    let asked = language.asked();
    assert!(
        asked.contains(&format!("rename {FILE} 1:4 пользователь")),
        "{asked:?}"
    );
    assert_eq!(text(&rt), TEXT.replace("user", "пользователь"));
    let on_disk = std::fs::read_to_string(project.root().join(OTHER)).unwrap();
    assert_eq!(on_disk, OTHER_TEXT.replace("user", "пользователь"));
    // The focus is in the text again; one undo takes the edits of the document back.
    undo(&mut rt);
    assert_eq!(text(&rt), TEXT);

    // The text changed meanwhile: nothing is renamed, the person is told, the name can be typed again.
    language.says(|answers| {
        answers.renamed = vec![edits(
            Some(version),
            FILE,
            vec![edit(range((1, 4), (1, 8)))],
        )];
    });
    press_keys(&mut rt, "shift-f6");
    answered(&mut rt);
    press(&mut rt, Key::Enter);
    answered(&mut rt);
    assert_eq!(text(&rt), TEXT);
    let said = shown(&rt, view::NOTE);
    assert!(said.contains("nothing was renamed"), "{said}");
    assert!(value(&rt).is_some(), "the field stays");
    press(&mut rt, Key::Escape);
    assert_eq!(value(&rt), None);
    assert_eq!(note(&rt), None);
    // The focus is in the text again.
    type_text(&mut rt, "x");
    assert_eq!(text(&rt), TEXT.replacen(CARET, "let usx", 1));
    undo(&mut rt);

    // A refusal of the provider is its text.
    let refused = Message::new("refused").with("name", "user");
    language.says(|answers| answers.rename_check = Some(RenameCheck::Refused(refused)));
    press_keys(&mut rt, "shift-f6");
    answered(&mut rt);
    assert_eq!(value(&rt), None);
    assert_eq!(note(&rt).as_deref(), Some("user cannot be renamed"));
    language.says(|answers| answers.rename_check = None);
    press_keys(&mut rt, "shift-f6");
    answered(&mut rt);
    let nothing = "There is nothing to rename here";
    assert_eq!(note(&rt).as_deref(), Some(nothing));
}

/// RS-13, NAV-4: Cmd+Z after Rename and after a fix of the list of Alt+Enter takes back every file they changed: the
/// document, the one in the background, the one of the disk.
#[test]
fn rs13_nav4_undo_after_rename_and_after_a_fix_takes_every_file_back() {
    const THIRD: &str = "src/third.ts";
    const THIRD_TEXT: &str = "user;\n";
    let project = TestProject::new().file(THIRD, THIRD_TEXT);
    let (project, mut rt, language) = started_in(project);
    open_file(&mut rt, THIRD);
    open_file(&mut rt, FILE);
    let edits = |rt: &Runtime<State>| {
        let edit = |path: &str, at: Range| {
            let tab = rt.state.editor.named(path);
            DocumentEdits {
                path: path.into(),
                version: tab.map(|tab| tab.version),
                edits: vec![TextEdit::new(at, "client")],
            }
        };
        vec![
            edit(FILE, range((1, 4), (1, 8))),
            edit(OTHER, range((0, 9), (0, 13))),
            edit(THIRD, range((0, 0), (0, 4))),
        ]
    };
    let on_disk = |path: &str| std::fs::read_to_string(project.root().join(path)).unwrap();
    let in_the_background = |rt: &Runtime<State>| {
        let tab = rt.state.editor.named(THIRD).expect("the tab");
        tab.edit.text.clone()
    };
    let changed = |rt: &Runtime<State>| {
        assert_eq!(text(rt), TEXT.replacen("user", "client", 1));
        assert_eq!(on_disk(OTHER), OTHER_TEXT.replacen("user", "client", 1));
        assert_eq!(in_the_background(rt), "client;\n");
    };
    let taken_back = |rt: &mut Runtime<State>| {
        undo(rt);
        assert_eq!(text(rt), TEXT);
        assert_eq!(in_the_background(rt), THIRD_TEXT);
        wait_until(rt, "the file of the disk", |_| on_disk(OTHER) == OTHER_TEXT);
    };

    let possible = RenameCheck::Possible(RenameTarget {
        range: range((1, 4), (1, 8)),
        placeholder: "user".into(),
    });
    let renamed = edits(&rt);
    language.says(|answers| {
        answers.rename_check = Some(possible);
        answers.renamed = renamed;
    });
    press_keys(&mut rt, "shift-f6");
    answered(&mut rt);
    type_text(&mut rt, "client");
    press(&mut rt, Key::Enter);
    wait_until(&mut rt, "the field is gone", |s| {
        s.editor.language.tools.renaming().is_none()
    });
    settle(&mut rt, 1);
    changed(&rt);
    taken_back(&mut rt);

    let fixed = edits(&rt);
    language.says(|answers| {
        answers.actions = vec![CodeAction {
            title: "Fix everywhere".into(),
            kind: CodeActionKind::QuickFix,
            preferred: true,
            data: "fix".into(),
        }];
        answers.action_edits = fixed;
    });
    press_keys(&mut rt, "alt-enter");
    answered(&mut rt);
    assert_eq!(pick(&rt)[0], "> Fix everywhere");
    press(&mut rt, Key::Enter);
    answered(&mut rt);
    changed(&rt);
    taken_back(&mut rt);
}

/// NAV-4: Alt+Enter lists what can be done at the caret, the fixes first, and Enter makes the chosen action; Optimize
/// Imports makes the action of its kind at once, or says that there is nothing to do.
#[test]
fn rs1_nav4_alt_enter_lists_the_fixes_first_and_makes_the_chosen_action() {
    let (_project, mut rt, language) = started();
    let action = |title: &str, kind, preferred, data: &str| CodeAction {
        title: title.into(),
        kind,
        preferred,
        data: data.into(),
    };
    let version = rt.state.editor.front().unwrap().version;
    let import = "import { u } from './u';\n";
    let edit = |version, at, new_text: &str| {
        vec![DocumentEdits {
            path: FILE.into(),
            version: Some(version),
            edits: vec![TextEdit {
                range: at,
                new_text: new_text.into(),
            }],
        }]
    };
    let extract = CodeActionKind::Refactoring;
    language.says(|answers| {
        answers.actions = vec![
            action("Extract to function", extract, false, "extract"),
            action("Add import", CodeActionKind::QuickFix, true, "import"),
        ];
        answers.action_edits = edit(version, range((0, 0), (0, 0)), import);
    });
    press_keys(&mut rt, "alt-enter");
    answered(&mut rt);
    assert_eq!(
        language.asked_for_actions()[0],
        format!("code-actions {FILE} 1:6-1:6 None")
    );
    // The ones of the editor itself stand behind the ones of the provider (N45).
    let ours = [
        "Split into Declaration and Assignment",
        "Introduce Destructuring",
        "Move 'user' to File…",
    ];
    assert_eq!(pick(&rt)[..2], ["> Add import", "Extract to function"]);
    assert_eq!(pick(&rt)[2..], ours);
    press(&mut rt, Key::Enter);
    answered(&mut rt);
    assert!(language.asked().contains(&"resolve-action import".into()));
    assert_eq!(text(&rt), format!("{import}{TEXT}"));

    // The one below the first.
    language.says(|answers| answers.action_edits.clear());
    press_keys(&mut rt, "alt-enter");
    answered(&mut rt);
    press(&mut rt, Key::Down);
    press(&mut rt, Key::Enter);
    answered(&mut rt);
    assert_eq!(
        language.asked().last().map(String::as_str),
        Some("resolve-action extract")
    );

    let version = rt.state.editor.front().unwrap().version;
    language.forget_the_questions();
    language.says(|answers| {
        let kind = CodeActionKind::OrganizeImports;
        answers.actions = vec![action("Organize Imports", kind, false, "organize")];
        answers.action_edits = edit(version, range((0, 0), (1, 0)), "");
    });
    press_keys(&mut rt, "ctrl-alt-o");
    answered(&mut rt);
    assert_eq!(
        language.asked(),
        [
            format!("code-actions {FILE} 0:0-0:0 Some(OrganizeImports)"),
            "resolve-action organize".into()
        ]
    );
    assert_eq!(text(&rt), TEXT, "made at once");
    language.says(|answers| answers.actions.clear());
    press_keys(&mut rt, "ctrl-alt-o");
    answered(&mut rt);
    assert_eq!(note(&rt).as_deref(), Some("The imports are in order"));
    // On the empty line the editor has nothing of its own either.
    caret_after(&mut rt, TEXT);
    press_keys(&mut rt, "alt-enter");
    answered(&mut rt);
    assert_eq!(note(&rt).as_deref(), Some("No actions here"));
}

/// NAV-4: in a file whose language no plugin knows the list of actions is empty as at any other place: the words of the
/// contract of the plugins are not for a person.
#[test]
fn rs1_nav4_alt_enter_where_no_plugin_knows_the_language() {
    let project = TestProject::new().file("a.txt", "one two\n");
    let mut rt = headless(State::opening(project.startup(), None), false);
    open_file(&mut rt, "a.txt");
    press_keys(&mut rt, "alt-enter");
    wait_until(&mut rt, "the words", |s| {
        s.editor.language.tools.note().is_some()
    });
    assert_eq!(note(&rt).as_deref(), Some("No actions here"));
}

fn diagnostic(
    at: Range,
    severity: Severity,
    message: &str,
    tags: Vec<DiagnosticTag>,
) -> Diagnostic {
    Diagnostic {
        range: at,
        severity,
        message: message.into(),
        code: Some("2322".into()),
        source: Some("ts".into()),
        tags,
        related: Vec::new(),
    }
}

fn publish(rt: &mut Runtime<State>, version: u32, found: Vec<Diagnostic>) {
    let project = rt.state.project.as_ref().unwrap();
    project
        .services
        .diagnostics
        .publish(PROVIDER.into(), FILE.into(), Some(version), found)
        .expect("published");
}

/// NAV-5: the problems are marked at their places in bytes, F2 and Shift+F2 walk over the errors and the warnings around
/// the end and say the message, and the window Problems lists them without the hints.
#[test]
fn rs1_nav5_the_problems_are_marked_walked_and_listed_in_their_window() {
    let (_project, mut rt, _language) = started();
    let version = rt.state.editor.front().unwrap().version;
    let unused = vec![DiagnosticTag::Unnecessary];
    let old = vec![DiagnosticTag::Deprecated];
    publish(
        &mut rt,
        version,
        vec![
            diagnostic(range((1, 13), (1, 16)), Severity::Error, "Тип 😀", vec![]),
            diagnostic(
                range((0, 6), (0, 8)),
                Severity::Warning,
                "unused 👋",
                unused,
            ),
            diagnostic(range((2, 0), (2, 4)), Severity::Hint, "old", old),
        ],
    );
    wait_until(&mut rt, "the problems are marked", |s| {
        !s.editor.language.problems.is_empty()
    });
    let at = |marker: &str| TEXT.find(marker).unwrap();
    let marked = rt.state.editor.language.problems.shown();
    assert_eq!(
        marked,
        [
            (at("имя")..at(": 1"), Severity::Error, "Тип 😀".to_owned()),
            (at("👋")..at(" = 'п"), Severity::Warning, "unused 👋".into()),
            (at("user.")..at(".имя"), Severity::Hint, "old".into()),
        ]
    );
    let look = rt.state.look.clone();
    let problems = &rt.state.editor.language.problems;
    assert_eq!(problems.decorations(TEXT, &look).len(), 4, "one struck out");
    assert_eq!(problems.spans(&look).len(), 1, "one faded");

    press_keys(&mut rt, "f2");
    settle(&mut rt, 1);
    assert_eq!(caret_line(&rt), ("let user = { имя: 1 };".to_owned(), 13));
    assert_eq!(note(&rt).as_deref(), Some("Тип 😀"));
    press_keys(&mut rt, "f2");
    settle(&mut rt, 1);
    assert_eq!(caret_line(&rt).1, 6, "the hint is not walked");
    press_keys(&mut rt, "shift-f2");
    settle(&mut rt, 1);
    assert_eq!(caret_line(&rt).1, 13);
    press_keys(&mut rt, "cmd-f1");
    assert_eq!(note(&rt).as_deref(), Some("Тип 😀"));

    press_keys(&mut rt, "cmd-6");
    wait_until(&mut rt, "the window Problems", |s| {
        let rows = s.tool_windows.rows(PROBLEMS_WINDOW);
        rows.len() == 4 && !rows.iter().any(|row| row.trim() == "…")
    });
    assert_eq!(
        rt.state.tool_windows.rows(PROBLEMS_WINDOW),
        [
            "1 error, 1 warning",
            "src/главная.ts",
            "  unused 👋",
            "  Тип 😀"
        ]
    );

    // Of an older text: not marked, the next one is waited for.
    rt.update(|s, _| {
        super::super::super::take_focus(&mut s.editor);
    });
    caret_after(&mut rt, "user.");
    type_text(&mut rt, "x");
    settle(&mut rt, 1);
    let error = Severity::Error;
    publish(
        &mut rt,
        version,
        vec![diagnostic(range((0, 0), (0, 1)), error, "old", vec![])],
    );
    settle(&mut rt, 10);
    let shown = rt.state.editor.language.problems.shown();
    assert!(
        !shown
            .iter()
            .any(|(_, _, said)| said == "old" && shown.len() == 1)
    );
    press_keys(&mut rt, "cmd-f1");
    let nothing = "No problem at the caret";
    assert_eq!(note(&rt).as_deref(), Some(nothing));
}

/// ED-6: the edits of the formatter are one step of undo and the caret stays; its error is the answer.
#[test]
fn rs1_ed6_reformat_makes_the_edits_in_one_step_and_the_caret_stays() {
    let (_project, mut rt, language) = started();
    let quotes = TextEdit {
        range: range((0, 11), (0, 19)),
        new_text: "\"привет\"".into(),
    };
    let semicolon = TextEdit {
        range: range((2, 8), (2, 9)),
        new_text: ";;".into(),
    };
    language.says(|answers| answers.formatted = Some(vec![quotes, semicolon]));
    press_keys(&mut rt, "alt-cmd-l");
    answered(&mut rt);
    let formatted = TEXT
        .replace("'привет'", "\"привет\"")
        .replace(".имя;", ".имя;;");
    assert_eq!(text(&rt), formatted);
    assert_eq!(caret_line(&rt), ("let user = { имя: 1 };".to_owned(), 6));
    undo(&mut rt);
    assert_eq!(text(&rt), TEXT);

    language.says(|answers| answers.format_fails = Some("SyntaxError 😀 (1:7)".into()));
    press_keys(&mut rt, "alt-cmd-l");
    answered(&mut rt);
    let failed = "Reformat Code: SyntaxError 😀 (1:7)";
    assert_eq!(note(&rt).as_deref(), Some(failed));
    assert_eq!(text(&rt), TEXT);
}

/// ED-6, AR-4: with the setting, Save formats first; a provider that does not answer in time does not keep the document
/// from being saved, and typing goes on meanwhile. Without the setting nothing is formatted.
#[test]
fn rs1_ed6_save_formats_first_when_the_setting_says_so_within_its_limit() {
    let on_disk =
        |project: &TestProject| std::fs::read_to_string(project.root().join(FILE)).unwrap();
    let quotes = || TextEdit {
        range: range((0, 11), (0, 19)),
        new_text: "\"привет\"".into(),
    };
    {
        let (project, mut rt, language) = started();
        language.says(|answers| answers.formatted = Some(vec![quotes()]));
        type_text(&mut rt, "w");
        press_keys(&mut rt, "cmd-s");
        wait_until(&mut rt, "saved", |_| on_disk(&project).contains("let usw"));
        assert!(on_disk(&project).contains("'привет'"), "as it is");
    }
    let settings = TestProject::new().settings("[editor]\nformat-on-save = true\n");
    let (project, mut rt, language) = started_in(settings);
    language.says(|answers| answers.formatted = Some(vec![quotes()]));
    type_text(&mut rt, "x");
    press_keys(&mut rt, "cmd-s");
    let expected = TEXT
        .replace("'привет'", "\"привет\"")
        .replacen(CARET, "let usx", 1);
    wait_until(&mut rt, "formatted and saved", |_| {
        on_disk(&project) == expected
    });

    language.hold();
    type_text(&mut rt, "y");
    press_keys(&mut rt, "cmd-s");
    type_text(&mut rt, "z");
    assert!(text(&rt).contains("usxyz"), "typing goes on");
    assert_eq!(on_disk(&project), expected, "not yet");
    wait_until(&mut rt, "saved without the formatting", |_| {
        on_disk(&project).contains("usxyz")
    });
}
