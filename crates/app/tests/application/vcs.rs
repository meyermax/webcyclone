//! Version control in the window of a project (GIT-1, GIT-6, docs/decisions/0054): the colors of the
//! statuses in the tree and on the tabs, the marks of the changes before the line numbers with the panel of a
//! change and its revert, the column of annotations. The provider is the sample of `sample_vcs.rs`; the core
//! does not know which provider it talks to.

use std::time::Duration;

use gpui_kit::{
    App, Entity, MouseButton, Pixels, Point, TestAppContext,
    component::input::RopeExt as _,
    test::{TestEventExt as _, TestWindowExt as _},
};
use webcyclone_core::{
    BASE_LIMIT,
    api::vcs::FileState,
    line_changes::{Kind, LARGEST},
};
use webcyclone_editor::{
    Changes, EditorTab, LONGEST_WAIT, NEXT_CHANGE, PREVIOUS_CHANGE, REVERT_CHANGE, RULER_MARKS,
    ShownChange, TOGGLE_ANNOTATIONS, TYPING_PAUSE,
    gutter::{
        ANNOTATION_GAP, BAR, CHANGE_PANEL_ID, CHANGES_WIDTH, Column, Drawn, ORDER, REVERT_ID,
        SHOW_DIFF_ID, Widths,
    },
    ruler_runs,
};

use crate::{
    sample_vcs::{PLUGIN, REVISION, SHOW_COMMIT, SHOW_DIFF, SampleVcs, set_statuses},
    support::{HAS_TREE, Profile, Running, TREE},
};

/// The annotation after the end of the line of the caret (UI-22).
mod inline_blame;

/// A file without a language provider: the strip has the column of the changes only.
const NOTES: &str = "src/notes.txt";

const BASE: &str = "let a = 1;\nlet b = 2;\nlet c = 3;\nlet d = 4;\nlet e = 5;\n";
/// A line added after the first one, the third one changed, the last one deleted.
const TEXT: &str = "let a = 1;\nlet added = 0;\nlet b = 2;\nlet c = 30;\nlet d = 4;\n";

fn change(lines: std::ops::Range<usize>, kind: Kind) -> ShownChange {
    ShownChange { lines, kind }
}

fn expected() -> Vec<ShownChange> {
    vec![
        change(1..2, Kind::Added),
        change(3..4, Kind::Modified),
        change(5..5, Kind::Deleted),
    ]
}

/// The project has [`NOTES`] with [`TEXT`]; its base is [`BASE`].
fn started(cx: &TestAppContext) -> (Running, SampleVcs) {
    let profile = Profile::new();
    std::fs::write(profile.project().join(NOTES), TEXT).unwrap();
    let running = profile.start(cx);
    let vcs = SampleVcs::new();
    vcs.set_base(NOTES, BASE);
    vcs.register(&running, true);
    (running, vcs)
}

impl Running {
    fn read<R>(&self, read: impl FnOnce(&App) -> R) -> R {
        self.cx.borrow().read(read)
    }

    fn editor_tab(&self, path: &str) -> Entity<EditorTab> {
        self.tab(path).unwrap_or_else(|| panic!("{path} is open"))
    }

    fn changes(&self, path: &str) -> Entity<Changes> {
        let tab = self.editor_tab(path);
        self.read(|cx| tab.read(cx).changes().clone())
    }

    fn shown(&self, path: &str) -> Vec<ShownChange> {
        let changes = self.changes(path);
        self.read(|cx| changes.read(cx).shown())
    }

    /// What the layer drew in a new frame.
    fn drawn(&self, path: &str) -> Drawn {
        self.update(|window, cx| window.render_frame(cx));
        let tab = self.editor_tab(path);
        self.read(|cx| tab.read(cx).gutter_drawn())
    }

    fn text(&self, path: &str) -> String {
        let tab = self.editor_tab(path);
        self.read(|cx| tab.read(cx).editor().read(cx).text().to_string())
    }

    fn caret_line(&self, path: &str) -> usize {
        let tab = self.editor_tab(path);
        self.read(|cx| {
            let editor = tab.read(cx).editor().read(cx);
            editor.text().offset_to_point(editor.cursor()).row
        })
    }

    fn put_caret(&self, path: &str, line: usize) {
        let tab = self.editor_tab(path);
        self.update(|_, cx| {
            let editor = tab.read(cx).editor().clone();
            editor.update(cx, |editor, cx| {
                let offset = editor.text().line_start_offset(line);
                editor.set_selected_range(offset..offset, cx);
            });
        });
        self.settle();
    }

    /// The left of the strip before the numbers and the top of a line, where the editor laid them out.
    fn line_top(&self, path: &str, line: usize) -> (Pixels, Pixels) {
        let tab = self.editor_tab(path);
        self.read(|cx| {
            let editor = tab.read(cx).editor().read(cx);
            let start = editor.text().line_start_offset(line);
            let bounds = editor.range_to_bounds(&(start..start)).expect("laid out");
            (editor.input_bounds().origin.x, bounds.origin.y)
        })
    }

    fn click_point(&self, at: Point<Pixels>) {
        self.update(|window, cx| window.pointer_move(at, None, cx));
        self.settle();
        self.update(|window, cx| {
            window.pointer_down(at, MouseButton::Left, cx);
            window.pointer_up(at, MouseButton::Left, cx);
        });
        self.settle();
    }

    fn is_shown(&self, id: &'static str) -> bool {
        self.update(|window, _| window.try_find(id).is_some())
    }

    fn click_id(&self, id: &'static str) {
        self.update(|window, cx| window.click(id, cx));
        self.settle();
    }

    fn advance_by(&self, by: Duration) {
        self.cx.borrow().executor().advance_clock(by);
        self.settle();
    }
}

/// GIT-1, UI-5: the tree colors a file and a directory with a change inside by their statuses, an ignored
/// directory and what is in it; a reader of the screen hears what the color says. The tab of the file has
/// its color. The provider that goes takes the colors with it.
#[gpui_kit::test]
fn git1_ui5_the_tree_and_the_tab_have_the_colors_of_the_statuses(cx: &mut TestAppContext) {
    let (running, _vcs) = started(cx);
    std::fs::create_dir(running.project().join("node_modules")).unwrap();
    running
        .app
        .watcher
        .saw(&running.project().join("node_modules"), true);
    running.open_file(NOTES);
    let store = running.app.services.vcs.clone();
    set_statuses(
        &store,
        &[
            (NOTES, FileState::Modified),
            ("node_modules", FileState::Ignored),
            ("src/other.ts", FileState::Untracked),
        ],
    );
    running.settle();
    let tab = running.editor_tab(NOTES);
    assert_eq!(
        running.read(|cx| tab.read(cx).vcs_state(cx)),
        Some(FileState::Modified)
    );
    if HAS_TREE {
        running.click_row(TREE, "src", 2);
        let rows = running.row_descriptions(TREE).expect("the tree is shown");
        let of = |label: &str| {
            let row = rows.iter().find(|(row, _)| row == label);
            row.unwrap_or_else(|| panic!("{label} in {rows:?}"))
                .1
                .clone()
        };
        assert_eq!(of("src").as_deref(), Some("Modified"), "a change inside");
        assert_eq!(of("notes.txt").as_deref(), Some("Modified"));
        assert_eq!(of("other.ts").as_deref(), Some("Unversioned"));
        assert_eq!(of("main.ts"), None);
        // The directory of the libraries says so too (UI-19).
        assert_eq!(of("node_modules").as_deref(), Some("Ignored, library root"));
    }
    // The provider goes: no colors.
    running.app.registry.unregister(PLUGIN).unwrap();
    running.settle();
    assert_eq!(running.read(|cx| tab.read(cx).vcs_state(cx)), None);
    if HAS_TREE {
        let rows = running.row_descriptions(TREE).unwrap();
        // The directory of the libraries is one without version control too (UI-19).
        assert!(
            rows.iter().all(|(row, description)| match row.as_str() {
                "node_modules" => description.as_deref() == Some("library root"),
                _ => description.is_none(),
            }),
            "{rows:?}"
        );
    }
}

/// The labels of the rows of the tree that have the background of a row outside of the project (UI-19), with the row
/// of `node_modules` and what it says after its name.
fn outside_rows(running: &Running) -> (Vec<String>, Vec<(String, String)>) {
    use gpui_kit::{ElementId, Role};
    use webcyclone_ui::{LIBRARY_ROOT_ID, OUTSIDE_ID, tool_window_element_id};
    running.update(|window, _| {
        let rows = window
            .within(tool_window_element_id(TREE))
            .find_all_by_role(Role::TreeItem);
        let (mut outside, mut captions) = (Vec::new(), Vec::new());
        for row in rows {
            let label = row.label().unwrap().to_owned();
            let id: ElementId = row.path().last().unwrap().clone();
            let mut panel = window.within(tool_window_element_id(TREE));
            let scope = panel.within(id);
            if let Some(background) = scope.try_find(OUTSIDE_ID) {
                // Across the row, under the plate and its margins.
                assert_eq!(background.bounds(), row.bounds(), "{label}");
                outside.push(label.clone());
            }
            if let Some(caption) = scope.try_find(LIBRARY_ROOT_ID) {
                let text = caption.label().map(str::to_owned).unwrap_or_default();
                captions.push((label, text));
            }
        }
        (outside, captions)
    })
}

/// UI-19: in the tree a directory that version control ignores and what is in it, `node_modules` and what is in it
/// have the background of a row outside of the project across the row; the row of `node_modules` says "library root"
/// after its name, to a reader of the screen too; the tree does not show `.git`. A selected row outside keeps its
/// plate.
#[gpui_kit::test]
fn ui19_the_rows_outside_of_the_project_and_no_git_in_the_tree(cx: &mut TestAppContext) {
    if !HAS_TREE {
        return;
    }
    let profile = Profile::new();
    for file in ["node_modules/react/index.js", "dist/bundle.js", ".git/HEAD"] {
        let path = profile.project().join(file);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, "x\n").unwrap();
    }
    let running = profile.start(cx);
    let vcs = SampleVcs::new();
    vcs.register(&running, true);
    set_statuses(&running.app.services.vcs, &[("dist", FileState::Ignored)]);
    running.settle();
    for directory in ["dist", "node_modules", "react"] {
        running.click_row(TREE, directory, 2);
    }
    let rows = running.rows(TREE).unwrap();
    assert!(!rows.iter().any(|row| row == ".git"), "{rows:?}");
    assert!(rows.iter().any(|row| row == "src"), "{rows:?}");
    let (outside, captions) = outside_rows(&running);
    assert_eq!(
        outside,
        ["dist", "bundle.js", "node_modules", "react", "index.js"],
        "{rows:?}"
    );
    assert_eq!(
        captions,
        [("node_modules".to_owned(), "library root".to_owned())]
    );
    let descriptions = running.row_descriptions(TREE).unwrap();
    let of = |label: &str| {
        let row = descriptions.iter().find(|(row, _)| row == label);
        row.and_then(|(_, description)| description.clone())
    };
    assert_eq!(of("node_modules").as_deref(), Some("library root"));
    assert_eq!(of("dist").as_deref(), Some("Ignored"));
    // A selected row outside keeps its plate over the background.
    running.click_row(TREE, "bundle.js", 1);
    assert_eq!(running.selected_row(TREE).as_deref(), Some("bundle.js"));
    let (outside, _) = outside_rows(&running);
    assert!(outside.iter().any(|row| row == "bundle.js"), "{outside:?}");
}

/// UI-5: each state has the color of its role in the theme.
#[gpui_kit::test]
fn ui5_a_state_has_the_color_of_its_role(cx: &mut TestAppContext) {
    let running = Profile::new().start(cx);
    running.read(|cx| {
        let roles = webcyclone_ui::ThemeRoles::global(cx).vcs;
        let pairs = [
            (FileState::Added, roles.added),
            (FileState::Modified, roles.modified),
            (FileState::Deleted, roles.deleted),
            (FileState::Renamed, roles.renamed),
            (FileState::Untracked, roles.untracked),
            (FileState::Ignored, roles.ignored),
            (FileState::Conflicted, roles.conflicted),
        ];
        for (state, color) in pairs {
            assert_eq!(webcyclone_ui::vcs_color(state, cx), color, "{state:?}");
        }
    });
}

/// GIT-1: the lines that differ from the base are marked in the strip before the numbers: a bar from the
/// top of the first line to the bottom of the last, a short mark between two lines for a deletion.
#[gpui_kit::test]
fn git1_the_changed_lines_are_marked_before_the_numbers(cx: &mut TestAppContext) {
    let (running, vcs) = started(cx);
    running.open_file(NOTES);
    // With the base, the annotations for the line of the caret (UI-22).
    assert_eq!(
        vcs.take_log(),
        [format!("base {NOTES}"), format!("annotations {NOTES}")]
    );
    assert_eq!(running.shown(NOTES), expected());
    let tab = running.editor_tab(NOTES);
    assert_eq!(running.read(|cx| tab.read(cx).strip_width()), CHANGES_WIDTH);
    let drawn = running.drawn(NOTES);
    let bars: Vec<_> = drawn.bars.iter().map(|bar| (bar.group, bar.kind)).collect();
    assert_eq!(
        bars,
        [(0, Kind::Added), (1, Kind::Modified), (2, Kind::Deleted)]
    );
    let (left, top) = running.line_top(NOTES, 1);
    let (_, next) = running.line_top(NOTES, 2);
    let added = drawn.bars[0].bounds;
    assert_eq!(added.origin.x, left + gpui_kit::px(1.));
    assert_eq!(added.size.width, BAR);
    assert_eq!(added.origin.y, top);
    assert_eq!(added.bottom(), next, "to the bottom of the line");
    let (_, fifth) = running.line_top(NOTES, 5);
    let deleted = drawn.bars[2].bounds;
    assert!(
        deleted.origin.y < fifth && fifth < deleted.bottom(),
        "{deleted:?} at {fifth:?}"
    );
    assert!(deleted.right() <= left + CHANGES_WIDTH);
}

/// GIT-1, AR-4: an edit moves the marks at once, before the text is compared again; the comparison that
/// comes after it says what changed.
#[gpui_kit::test]
fn git1_ar4_an_edit_moves_the_marks_at_once(cx: &mut TestAppContext) {
    let (running, _vcs) = started(cx);
    running.open_file(NOTES);
    running.put_caret(NOTES, 0);
    let changes = running.changes(NOTES);
    running.update(|window, cx| window.input("\n", cx));
    // The edit is handled, the comparison it started has not run yet.
    let before_the_comparison = running.read(|cx| changes.read(cx).shown());
    assert_eq!(
        before_the_comparison,
        [
            change(2..3, Kind::Added),
            change(4..5, Kind::Modified),
            change(6..6, Kind::Deleted)
        ],
        "moved by the edit"
    );
    running.settle();
    assert_eq!(
        running.shown(NOTES),
        [
            change(0..1, Kind::Added),
            change(2..3, Kind::Added),
            change(4..5, Kind::Modified),
            change(6..6, Kind::Deleted)
        ],
        "compared"
    );
    // Typing the old text back: the change is gone.
    running.put_caret(NOTES, 0);
    running.press("delete");
    running.put_caret(NOTES, 3);
    running.update(|window, cx| {
        for _ in 0..3 {
            window.press("shift-end", cx);
        }
    });
    running.input_at_once("let c = 3;");
    assert_eq!(
        running.shown(NOTES),
        [change(1..2, Kind::Added), change(5..5, Kind::Deleted)]
    );
}

/// GIT-1: a click on a bar opens the panel of its change with the old lines; Revert puts them back in one
/// edit that one undo takes back; the panel goes.
#[gpui_kit::test]
fn git1_the_panel_of_a_change_reverts_it_in_one_step(cx: &mut TestAppContext) {
    let (running, vcs) = started(cx);
    running.open_file(NOTES);
    let drawn = running.drawn(NOTES);
    running.click_point(drawn.bars[1].bounds.center());
    let changes = running.changes(NOTES);
    let open = running.read(|cx| changes.read(cx).open_panel());
    assert_eq!(
        open,
        Some((change(3..4, Kind::Modified), "let c = 3;\n".to_owned()))
    );
    assert!(running.is_shown(CHANGE_PANEL_ID));
    assert_eq!(
        running.caret_line(NOTES),
        0,
        "the click does not move the caret"
    );
    running.click_id(REVERT_ID);
    assert_eq!(running.text(NOTES), TEXT.replace("30", "3"));
    assert!(!running.is_shown(CHANGE_PANEL_ID));
    assert_eq!(
        running.shown(NOTES),
        [change(1..2, Kind::Added), change(5..5, Kind::Deleted)]
    );
    running.press("cmd-z");
    assert_eq!(running.text(NOTES), TEXT, "one step of undo");
    // Show Diff: the command of the provider with the file and the line of the change.
    let drawn = running.drawn(NOTES);
    running.click_point(drawn.bars[0].bounds.center());
    running.click_id(SHOW_DIFF_ID);
    running.settle();
    let log = vcs.take_log();
    assert!(
        log.contains(&format!("{SHOW_DIFF} path={NOTES} line=1")),
        "{log:?}"
    );
    assert!(!running.is_shown(CHANGE_PANEL_ID));
}

/// GIT-1: without a command of the provider for it, the panel has no Show Diff; a deleted change shows the
/// lines that went, an added one says that they are new.
#[gpui_kit::test]
fn git1_the_panel_without_a_command_of_the_difference(cx: &mut TestAppContext) {
    let profile = Profile::new();
    std::fs::write(profile.project().join(NOTES), TEXT).unwrap();
    let running = profile.start(cx);
    let vcs = SampleVcs::new();
    vcs.set_base(NOTES, BASE);
    vcs.register(&running, false);
    running.open_file(NOTES);
    let drawn = running.drawn(NOTES);
    running.click_point(drawn.bars[2].bounds.center());
    let changes = running.changes(NOTES);
    let open = running.read(|cx| changes.read(cx).open_panel());
    assert_eq!(
        open,
        Some((change(5..5, Kind::Deleted), "let e = 5;\n".into()))
    );
    assert!(running.is_shown(REVERT_ID));
    assert!(!running.is_shown(SHOW_DIFF_ID));
    // A click elsewhere closes it.
    running.click_point(gpui_kit::point(gpui_kit::px(600.), gpui_kit::px(400.)));
    assert!(!running.is_shown(CHANGE_PANEL_ID));
    // So does Escape (step 11 of stage 3), and only it: the text and its caret stay.
    let drawn = running.drawn(NOTES);
    running.click_point(drawn.bars[2].bounds.center());
    assert!(running.is_shown(CHANGE_PANEL_ID));
    let (text, caret) = (running.text(NOTES), running.caret_line(NOTES));
    running.press("escape");
    assert!(!running.is_shown(CHANGE_PANEL_ID), "Escape closes it");
    assert_eq!(
        (running.text(NOTES), running.caret_line(NOTES)),
        (text, caret)
    );
}

/// GIT-1, UI-1: Next Change and Previous Change go round the changes; Revert Change takes back the one at
/// the caret, by their keys.
#[gpui_kit::test]
fn git1_ui1_the_keys_go_to_the_changes_and_revert_one(cx: &mut TestAppContext) {
    let (running, _vcs) = started(cx);
    running.open_file(NOTES);
    running.put_caret(NOTES, 0);
    let mut lines = Vec::new();
    for _ in 0..4 {
        running.press_shortcut(NEXT_CHANGE);
        lines.push(running.caret_line(NOTES));
    }
    assert_eq!(lines, [1, 3, 5, 1]);
    lines.clear();
    for _ in 0..3 {
        running.press_shortcut(PREVIOUS_CHANGE);
        lines.push(running.caret_line(NOTES));
    }
    assert_eq!(lines, [5, 3, 1]);
    running.press_shortcut(REVERT_CHANGE);
    assert_eq!(running.text(NOTES), TEXT.replace("let added = 0;\n", ""));
    running.put_caret(NOTES, 4);
    running.press_shortcut(REVERT_CHANGE);
    assert_eq!(
        running.text(NOTES),
        BASE.replace("let c = 3;", "let c = 30;")
    );
    assert_eq!(running.shown(NOTES), [change(2..3, Kind::Modified)]);
}

/// GIT-1, ED-5: the base is read as the document: CRLF of both is no change, a last line without its line
/// break is one; a new file is all added; a binary or a huge base, or none, has no marks.
#[gpui_kit::test]
fn git1_the_line_breaks_and_the_kinds_of_bases(cx: &mut TestAppContext) {
    let profile = Profile::new();
    let crlf = TEXT.replace('\n', "\r\n");
    let files = [
        ("crlf.txt", crlf.clone()),
        ("no-break.txt", "a\nb\n".to_owned()),
        ("new.txt", "a\nb\n".to_owned()),
        ("binary.txt", "a\n".to_owned()),
        ("huge.txt", "a\n".to_owned()),
        ("none.txt", "a\n".to_owned()),
    ];
    for (name, text) in &files {
        std::fs::write(profile.project().join(name), text).unwrap();
    }
    let running = profile.start(cx);
    let vcs = SampleVcs::new();
    vcs.set_base("crlf.txt", BASE.replace('\n', "\r\n"));
    vcs.set_base("no-break.txt", "a\nb");
    vcs.set_base("new.txt", "");
    vcs.set_base("binary.txt", b"a\0b\n".to_vec());
    vcs.set_base("huge.txt", vec![b'a'; LARGEST + 1]);
    vcs.register(&running, true);
    let shown = |name: &str| {
        running.open_file(name);
        running.shown(name)
    };
    assert_eq!(shown("crlf.txt"), expected(), "CRLF on both sides");
    assert_eq!(shown("no-break.txt"), [change(1..2, Kind::Modified)]);
    assert_eq!(shown("new.txt"), [change(0..2, Kind::Added)]);
    for name in ["binary.txt", "huge.txt", "none.txt"] {
        assert_eq!(shown(name), [], "{name}");
        let changes = running.changes(name);
        assert!(!running.read(|cx| changes.read(cx).has_base()), "{name}");
    }
    // Reverting in a CRLF file: the document keeps its line breaks, the editor has `\n`.
    running.open_file("crlf.txt");
    running.put_caret("crlf.txt", 3);
    running.press_shortcut(REVERT_CHANGE);
    assert_eq!(running.text("crlf.txt"), TEXT.replace("30", "3"));
}

/// GIT-1: after `bases-changed` the core asks the base again, for the file or for all.
#[gpui_kit::test]
fn git1_the_bases_are_asked_again_when_they_change(cx: &mut TestAppContext) {
    let (running, vcs) = started(cx);
    running.open_file(NOTES);
    vcs.take_log();
    vcs.set_base(NOTES, TEXT);
    let store = running.app.services.vcs.clone();
    store
        .bases_changed(
            crate::sample_vcs::PROVIDER,
            Some(vec!["src/other.ts".into()]),
        )
        .unwrap();
    running.settle();
    assert_eq!(vcs.take_log(), Vec::<String>::new(), "not this file");
    store
        .bases_changed(crate::sample_vcs::PROVIDER, Some(vec![NOTES.into()]))
        .unwrap();
    running.settle();
    // The annotations are of the base: asked again with it for the line of the caret (UI-22), in any order.
    let mut log = vcs.take_log();
    log.sort();
    assert_eq!(
        log,
        [format!("annotations {NOTES}"), format!("base {NOTES}")]
    );
    assert_eq!(running.shown(NOTES), [], "committed");
    vcs.set_base(NOTES, BASE);
    store
        .bases_changed(crate::sample_vcs::PROVIDER, None)
        .unwrap();
    running.settle();
    assert_eq!(running.shown(NOTES), expected());
}

/// AR-4: a provider that does not answer holds nothing: typing works, there are no marks, and the
/// question ends at its limit.
#[gpui_kit::test]
fn ar4_git1_a_provider_that_hangs_holds_nothing(cx: &mut TestAppContext) {
    let profile = Profile::new();
    std::fs::write(profile.project().join(NOTES), TEXT).unwrap();
    let running = profile.start(cx);
    let vcs = SampleVcs::new();
    vcs.set_base(NOTES, BASE);
    vcs.hang(true);
    vcs.register(&running, true);
    running.open_file(NOTES);
    running.put_caret(NOTES, 0);
    running.type_text("x");
    assert_eq!(running.text(NOTES), format!("x{TEXT}"));
    assert_eq!(running.shown(NOTES), []);
    running.advance_by(BASE_LIMIT);
    let stats = running.app.registry.stats(PLUGIN).unwrap();
    assert_eq!(stats.errors, 1, "{stats:?}");
    assert_eq!(
        running.messages(),
        Vec::<String>::new(),
        "the user is not told"
    );
}

/// GIT-6: the column of annotations: who changed each line of the base and when, a changed line without
/// one; the column is as wide as its widest label; a click runs the command of the provider with the
/// revision; the action puts the column away again.
#[gpui_kit::test]
fn git6_the_column_of_annotations(cx: &mut TestAppContext) {
    let (running, vcs) = started(cx);
    // 2026-11-30 12:00 UTC and 2025-01-02 12:00 UTC: the same date in every time zone of the user.
    vcs.set_annotations(
        NOTES,
        &[(0, 2, "Ольга", 1_796_040_000), (2, 5, "Max", 1_735_819_200)],
    );
    running.open_file(NOTES);
    let tab = running.editor_tab(NOTES);
    let without = running.read(|cx| tab.read(cx).strip_width());
    running.execute(TOGGLE_ANNOTATIONS, Vec::new());
    let drawn = running.drawn(NOTES);
    let labels: Vec<_> = drawn
        .annotations
        .iter()
        .map(|annotation| (annotation.row, annotation.text.as_str()))
        .collect();
    assert_eq!(
        labels,
        [
            (0, "2026-11-30  Ольга"),
            (2, "2026-11-30  Ольга"),
            (4, "2025-01-02  Max"),
        ],
        "the added and the changed lines have none"
    );
    let with = running.read(|cx| tab.read(cx).strip_width());
    let column = with - without;
    let widest = drawn
        .annotations
        .iter()
        .map(|annotation| annotation.bounds.size.width);
    let widest = widest.fold(gpui_kit::px(0.), Pixels::max);
    assert_eq!(column, widest + ANNOTATION_GAP, "as wide as its content");
    let (left, _) = running.line_top(NOTES, 0);
    assert_eq!(
        drawn.annotations[0].bounds.origin.x, left,
        "the first column"
    );
    assert_eq!(
        drawn.bars[0].bounds.origin.x,
        left + column + gpui_kit::px(1.),
        "the bar after the annotations"
    );
    vcs.take_log();
    running.click_point(drawn.annotations[2].bounds.center());
    assert_eq!(
        vcs.take_log(),
        [format!("{SHOW_COMMIT} path={NOTES} revision={REVISION}2")]
    );
    assert_eq!(
        running.caret_line(NOTES),
        0,
        "the click does not move the caret"
    );
    running.execute(TOGGLE_ANNOTATIONS, Vec::new());
    assert_eq!(running.drawn(NOTES).annotations, []);
    assert_eq!(running.read(|cx| tab.read(cx).strip_width()), without);
}

/// GIT-6: the date is the one of the time zone of the user, in the form of the resources.
#[test]
fn git6_the_core_writes_the_date() {
    assert_eq!(webcyclone_editor::date(1_796_040_000), "2026-11-30");
    assert_eq!(webcyclone_editor::date(i64::MAX), "");
}

/// GIT-1, GIT-6: the provider that goes takes the marks, the panel and the column with it; the strip goes.
#[gpui_kit::test]
fn git1_git6_the_provider_that_goes_takes_the_marks_and_the_column(cx: &mut TestAppContext) {
    let (running, vcs) = started(cx);
    vcs.set_annotations(NOTES, &[(0, 5, "Max", 1_735_819_200)]);
    running.open_file(NOTES);
    running.execute(TOGGLE_ANNOTATIONS, Vec::new());
    let drawn = running.drawn(NOTES);
    running.click_point(drawn.bars[0].bounds.center());
    assert!(running.is_shown(CHANGE_PANEL_ID));
    running.app.registry.unregister(PLUGIN).unwrap();
    running.settle();
    assert_eq!(running.shown(NOTES), []);
    assert_eq!(running.drawn(NOTES), Drawn::default());
    assert!(!running.is_shown(CHANGE_PANEL_ID));
    let tab = running.editor_tab(NOTES);
    assert_eq!(
        running.read(|cx| tab.read(cx).strip_width()),
        gpui_kit::px(0.)
    );
    // It comes back: the base is asked again.
    vcs.register(&running, true);
    assert_eq!(running.shown(NOTES), expected());
}

/// GIT-1, ED-4: a change inside a fold is marked on the row of the fold; the marks follow the scroll.
#[gpui_kit::test]
fn git1_ed4_the_marks_follow_the_folds_and_the_scroll(cx: &mut TestAppContext) {
    let profile = Profile::new();
    let base: String = (0..200)
        .map(|line| match line % 10 {
            0 => format!("function f{line}() {{\n"),
            9 => "}\n".to_owned(),
            _ => format!("  let v{line} = {line};\n"),
        })
        .collect();
    let text = base
        .replace("let v13 = 13;", "let v13 = 14;")
        .replace("let v155 = 155;", "let v155 = 0;");
    std::fs::write(profile.project().join("src/folds.ts"), &text).unwrap();
    let running = profile.start(cx);
    let vcs = SampleVcs::new();
    vcs.set_base("src/folds.ts", base);
    vcs.register(&running, true);
    running.open_file("src/folds.ts");
    assert_eq!(
        running.shown("src/folds.ts"),
        [
            change(13..14, Kind::Modified),
            change(155..156, Kind::Modified)
        ]
    );
    let tab = running.editor_tab("src/folds.ts");
    running.update(|_, cx| {
        let editor = tab.read(cx).editor().clone();
        editor.update(cx, |editor, cx| assert!(editor.set_folded(10, true, cx)));
    });
    running.settle();
    let drawn = running.drawn("src/folds.ts");
    let (_, fold) = running.line_top("src/folds.ts", 10);
    assert_eq!(drawn.bars.len(), 1, "{drawn:?}");
    assert_eq!(
        drawn.bars[0].bounds.origin.y, fold,
        "on the row of the fold"
    );
    // Scrolled down to the other change: its bar is where its line is in that frame.
    running.put_caret("src/folds.ts", 160);
    let drawn = running.drawn("src/folds.ts");
    let (_, line) = running.line_top("src/folds.ts", 155);
    let bars: Vec<_> = drawn
        .bars
        .iter()
        .map(|bar| (bar.group, bar.bounds.origin.y))
        .collect();
    assert_eq!(bars, [(1, line)]);
}

/// The order of the columns is decided in one place: the left of each is the sum of the ones before it. The
/// icons of plugins are left of the marks of the core (PL-8, docs/decisions/0075).
#[test]
fn git1_git6_nav8_pl8_the_columns_are_in_their_order() {
    let widths = Widths {
        annotations: gpui_kit::px(100.),
        decorations: gpui_kit::px(14.),
        marks: gpui_kit::px(28.),
        changes: CHANGES_WIDTH,
    };
    assert_eq!(
        ORDER,
        [
            Column::Annotations,
            Column::Decorations,
            Column::Marks,
            Column::Changes
        ]
    );
    assert_eq!(widths.left(Column::Annotations), gpui_kit::px(0.));
    assert_eq!(widths.left(Column::Decorations), gpui_kit::px(100.));
    assert_eq!(widths.left(Column::Marks), gpui_kit::px(114.));
    assert_eq!(widths.left(Column::Changes), gpui_kit::px(142.));
    assert_eq!(widths.total(), gpui_kit::px(148.));
}

/// AR-4, GIT-1: a big text is compared when the typing pauses, at the latest a while after the first edit
/// the marks have not seen; the marks move with the edits meanwhile.
#[gpui_kit::test]
fn ar4_git1_a_big_text_is_compared_when_the_typing_pauses(cx: &mut TestAppContext) {
    let (running, _vcs) = started(cx);
    running.open_file(NOTES);
    let changes = running.changes(NOTES);
    running.update(|_, cx| changes.update(cx, |changes, _| changes.compare_as_a_big_text()));
    running.put_caret(NOTES, 0);
    running.type_text("\n");
    let moved = [
        change(2..3, Kind::Added),
        change(4..5, Kind::Modified),
        change(6..6, Kind::Deleted),
    ];
    assert_eq!(running.shown(NOTES), moved, "moved, not compared yet");
    running.advance_by(TYPING_PAUSE);
    assert_eq!(
        running.shown(NOTES)[0],
        change(0..1, Kind::Added),
        "compared in the pause"
    );
    // Typing on in the next line, a key every half of a pause: the comparison waits for a pause, but not
    // longer than the longest wait.
    let mut typed = Duration::ZERO;
    while typed < LONGEST_WAIT + TYPING_PAUSE {
        running.type_text("x");
        running.advance_by(TYPING_PAUSE / 2);
        typed += TYPING_PAUSE / 2;
        if typed < TYPING_PAUSE * 2 {
            let first = running.shown(NOTES)[0].clone();
            assert_eq!(first, change(0..1, Kind::Added), "not compared yet");
        }
    }
    assert_eq!(
        running.shown(NOTES)[0],
        change(0..3, Kind::Modified),
        "compared while typing on, without a pause: the typed line is a change"
    );
}

/// AR-4: the scroll bar has at most a few hundred marks of the changes: near groups are one mark.
#[test]
fn ar4_git1_the_marks_of_the_scroll_bar_are_few() {
    use webcyclone_core::line_changes::Group;
    let group = |new: std::ops::Range<usize>, old: std::ops::Range<usize>| Group { old, new };
    let groups: Vec<Group> = (0..2_000)
        .map(|index| group(index * 50..index * 50 + 1, index * 50..index * 50 + 1))
        .collect();
    let runs = ruler_runs(&groups, 100_000);
    assert!(runs.len() <= RULER_MARKS, "{}", runs.len());
    assert_eq!(runs[0].0.start, 0);
    let far = [group(10..11, 10..10), group(5_000..5_000, 4_000..4_001)];
    assert_eq!(
        ruler_runs(&far, 10_000),
        [(10..11, Kind::Added), (5_000..5_000, Kind::Deleted)]
    );
    let near = [group(10..11, 10..10), group(20..21, 19..20)];
    assert_eq!(ruler_runs(&near, 10_000), [(10..21, Kind::Modified)]);
}

/// Selects `range` (offsets of the text) of the document at `path`.
fn select_in(running: &Running, path: &str, range: std::ops::Range<usize>) {
    let tab = running.editor_tab(path);
    running.update(|_, cx| {
        let editor = tab.read(cx).editor().clone();
        editor.update(cx, |editor, cx| editor.set_selected_range(range, cx));
    });
    running.settle();
}

/// GIT-1 (review A, finding 19): an edit that takes the unchanged line above a change and the one below it, and
/// Revert Change of the change before the text is compared again: the lines of the base that the edit took come
/// back with the change, nothing of the base is lost.
#[gpui_kit::test]
fn git1_a_revert_before_the_comparison_brings_back_the_lines_an_edit_took(cx: &mut TestAppContext) {
    let (running, _vcs) = started(cx);
    running.open_file(NOTES);
    let changes = running.changes(NOTES);
    running.update(|_, cx| changes.update(cx, |changes, _| changes.compare_as_a_big_text()));
    // `let b = 2;` (unchanged), `let c = 30;` (the change) and `let d = 4;` (unchanged) become one line.
    let start = TEXT.find("let b").unwrap();
    let end = TEXT.find("let d = 4;").unwrap() + "let d = 4;".len();
    select_in(&running, NOTES, start..end);
    running.input_at_once("Y");
    assert_eq!(
        running.text(NOTES),
        "let a = 1;\nlet added = 0;\nY\n",
        "the edit, not compared yet"
    );
    running.put_caret(NOTES, 2);
    running.execute(REVERT_CHANGE, Vec::new());
    assert_eq!(
        running.text(NOTES),
        "let a = 1;\nlet added = 0;\nlet b = 2;\nlet c = 3;\nlet d = 4;\n",
        "the change goes back with the unchanged lines the edit took"
    );
}
