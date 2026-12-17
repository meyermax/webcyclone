//! UI-22: who last changed the line of the caret, when and why, written after the end of the line
//! (docs/decisions/0146-inline-blame.md). The answer of the provider is the one of the column of annotations
//! (GIT-6): one for the document, asked when it is first needed. The provider is the sample of `sample_vcs.rs`;
//! the authors and the messages are made up.

use gpui_kit::{Focusable as _, TestAppContext, component::input::RopeExt as _};
use webcyclone_core::SettingsLayer;
use webcyclone_editor::{
    INLINE_ANNOTATIONS, INLINE_PAUSE, TOGGLE_ANNOTATIONS, date_time, gutter::DrawnAnnotation,
};
use webcyclone_ui::look::INLINE_ANNOTATION_GAP;

use super::{BASE, NOTES, TEXT};
use crate::{
    sample_vcs::{REVISION, SHOW_COMMIT, SampleVcs},
    support::{HAS_TREE, Profile, Running, TREE},
};

/// 2026-11-30 12:00 UTC and 2025-01-02 12:00 UTC.
const LATER: i64 = 1_796_040_000;
const EARLIER: i64 = 1_735_819_200;

/// [`NOTES`] with [`TEXT`] over [`BASE`]: line 0 and line 2 are lines of the base, line 1 is added, line 3 is
/// changed; the base has annotations of two made-up authors.
fn started(cx: &TestAppContext) -> (Running, SampleVcs) {
    let (running, vcs) = super::started(cx);
    vcs.set_annotations(NOTES, &[(0, 2, "Ольга", LATER), (2, 5, "Max", EARLIER)]);
    (running, vcs)
}

/// The file is open, its editor has the focus, the base is there and the provider was asked nothing else.
fn opened(running: &Running, vcs: &SampleVcs) {
    running.open_file(NOTES);
    focus_the_editor(running);
    assert_eq!(vcs.take_log(), [format!("base {NOTES}")]);
}

fn focus_the_editor(running: &Running) {
    let tab = running.editor_tab(NOTES);
    running.update(|window, cx| {
        let focus = tab.read(cx).editor().read(cx).focus_handle(cx);
        window.focus(&focus, cx);
    });
    running.settle();
}

/// What the line of the caret writes after its end in a new frame.
fn inline(running: &Running) -> Option<DrawnAnnotation> {
    running.drawn(NOTES).inline
}

fn inline_text(running: &Running) -> Option<(usize, String)> {
    inline(running).map(|drawn| (drawn.row, drawn.text))
}

fn questions(vcs: &SampleVcs) -> Vec<String> {
    let log = vcs.take_log().into_iter();
    log.filter(|line| line.starts_with("annotations")).collect()
}

fn of_olga() -> String {
    format!("Ольга, {} • Change of Ольга", date_time(LATER))
}

fn of_max() -> String {
    format!("Max, {} • Change of Max", date_time(EARLIER))
}

fn set_setting(running: &Running, on: bool) {
    let set = running
        .app
        .settings
        .set(SettingsLayer::User, INLINE_ANNOTATIONS, on);
    set.unwrap().detach();
    running.settle();
}

/// The end of a line, where the editor laid it out.
fn line_end(running: &Running, line: usize) -> gpui_kit::Bounds<gpui_kit::Pixels> {
    let tab = running.editor_tab(NOTES);
    running.read(|cx| {
        let editor = tab.read(cx).editor().read(cx);
        let end = editor.text().line_end_offset(line);
        editor.range_to_bounds(&(end..end)).expect("laid out")
    })
}

/// UI-22: after the caret stayed on a line of the base for the pause, the author, the date and the time and the
/// first line of the message are written after the end of that line and of no other, a gap after the last
/// character, one line high; before the pause nothing is written. The provider is asked once.
#[gpui_kit::test]
fn ui22_the_annotation_is_written_after_the_line_of_the_caret(cx: &mut TestAppContext) {
    let (running, vcs) = started(cx);
    opened(&running, &vcs);
    running.put_caret(NOTES, 2);
    assert_eq!(inline(&running), None, "not before the pause");
    assert_eq!(questions(&vcs), Vec::<String>::new(), "not asked yet");
    running.advance_by(INLINE_PAUSE);
    assert_eq!(questions(&vcs), [format!("annotations {NOTES}")]);
    let drawn = inline(&running).expect("written after the line of the caret");
    assert_eq!((drawn.row, drawn.text.as_str()), (2, of_olga().as_str()));
    let end = line_end(&running, 2);
    assert_eq!(drawn.bounds.origin.x, end.origin.x + INLINE_ANNOTATION_GAP);
    assert_eq!(drawn.bounds.origin.y, end.origin.y);
    assert_eq!(drawn.bounds.size.height, end.size.height, "one line high");
    let annotations = running.drawn(NOTES).annotations;
    assert_eq!(annotations, [], "the column stays off");
    // Arrows along the line keep it: it is the same line.
    running.press("right");
    assert_eq!(inline_text(&running), Some((2, of_olga())));
    assert_eq!(running.text(NOTES), TEXT, "the text is the file's");
}

/// UI-22: the caret goes to another line: the text after the line it left goes at once; after the pause the new
/// line has its own, from the same answer.
#[gpui_kit::test]
fn ui22_the_text_goes_at_once_when_the_caret_leaves_the_line(cx: &mut TestAppContext) {
    let (running, vcs) = started(cx);
    opened(&running, &vcs);
    running.put_caret(NOTES, 0);
    running.advance_by(INLINE_PAUSE);
    assert_eq!(inline_text(&running), Some((0, of_olga())));
    running.press("down down");
    assert_eq!(running.caret_line(NOTES), 2);
    assert_eq!(inline(&running), None, "at once, before any pause");
    running.press("down down");
    running.advance_by(INLINE_PAUSE);
    assert_eq!(inline_text(&running), Some((4, of_max())));
    assert_eq!(
        questions(&vcs),
        [format!("annotations {NOTES}")],
        "one answer"
    );
}

/// UI-22: an added and a changed line have no commit: nothing is written and nothing is asked for them; a line
/// the user types on is changed and loses its text at once.
#[gpui_kit::test]
fn ui22_a_line_that_is_not_of_the_base_has_none(cx: &mut TestAppContext) {
    let (running, vcs) = started(cx);
    opened(&running, &vcs);
    for line in [1, 3] {
        running.put_caret(NOTES, line);
        running.advance_by(INLINE_PAUSE);
        assert_eq!(inline(&running), None, "line {line}");
    }
    assert_eq!(questions(&vcs), Vec::<String>::new(), "nothing to ask for");
    running.put_caret(NOTES, 4);
    running.advance_by(INLINE_PAUSE);
    assert_eq!(inline_text(&running), Some((4, of_max())));
    running.type_text("x");
    assert_eq!(inline(&running), None, "at once");
    running.advance_by(INLINE_PAUSE);
    assert_eq!(inline(&running), None, "the line is changed now");
}

/// UI-22: several carets: the text is after the line of the main one only.
#[gpui_kit::test]
fn ui22_only_the_main_caret_has_it(cx: &mut TestAppContext) {
    let (running, vcs) = started(cx);
    opened(&running, &vcs);
    let tab = running.editor_tab(NOTES);
    running.update(|_, cx| {
        let editor = tab.read(cx).editor().clone();
        editor.update(cx, |editor, cx| {
            let first = editor.text().line_start_offset(0);
            editor.set_selected_range(first..first, cx);
            let other = editor.text().line_start_offset(4);
            editor.add_selection(other..other, cx);
        });
    });
    running.settle();
    let carets = running.read(|cx| tab.read(cx).editor().read(cx).selected_ranges().len());
    assert_eq!(carets, 2);
    running.advance_by(INLINE_PAUSE);
    let main = running.caret_line(NOTES);
    assert_eq!(inline_text(&running).map(|(row, _)| row), Some(main));
}

/// UI-22: an editor without the focus writes nothing and asks nothing; with the focus back, it does.
#[gpui_kit::test]
fn ui22_an_editor_without_the_focus_has_none(cx: &mut TestAppContext) {
    let (running, vcs) = started(cx);
    opened(&running, &vcs);
    running.put_caret(NOTES, 0);
    // The field of the find panel of the tab takes the focus.
    running.press("cmd-f");
    running.advance_by(INLINE_PAUSE);
    assert_eq!(inline(&running), None);
    assert_eq!(questions(&vcs), Vec::<String>::new(), "not asked");
    // Back in the text, the caret still on its line: asked and written at once.
    running.press("escape");
    let tab = running.editor_tab(NOTES);
    assert!(running.update(|window, cx| {
        tab.read(cx)
            .editor()
            .read(cx)
            .focus_handle(cx)
            .is_focused(window)
    }));
    assert_eq!(inline_text(&running), Some((0, of_olga())));
    assert_eq!(questions(&vcs), [format!("annotations {NOTES}")]);
    if HAS_TREE {
        running.focus_tool_window(TREE);
        assert_eq!(inline(&running), None, "the focus is in the tree");
    }
}

/// UI-22: a file without a base — outside the repository, new or ignored — writes nothing and asks nothing.
#[gpui_kit::test]
fn ui22_a_file_without_a_base_asks_nothing(cx: &mut TestAppContext) {
    let profile = Profile::new();
    std::fs::write(profile.project().join(NOTES), TEXT).unwrap();
    let running = profile.start(cx);
    let vcs = SampleVcs::new();
    vcs.set_annotations(NOTES, &[(0, 5, "Max", EARLIER)]);
    vcs.register(&running, true);
    opened(&running, &vcs);
    running.put_caret(NOTES, 0);
    running.advance_by(INLINE_PAUSE);
    assert_eq!(inline(&running), None);
    assert_eq!(questions(&vcs), Vec::<String>::new());
}

/// UI-22, GIT-6: the column and the line share one answer and one question: the column after the line asks
/// nothing more; the answer stays when the column goes off.
#[gpui_kit::test]
fn ui22_git6_the_column_and_the_line_share_one_question(cx: &mut TestAppContext) {
    let (running, vcs) = started(cx);
    opened(&running, &vcs);
    running.put_caret(NOTES, 0);
    running.advance_by(INLINE_PAUSE);
    assert_eq!(questions(&vcs), [format!("annotations {NOTES}")]);
    running.execute(TOGGLE_ANNOTATIONS, Vec::new());
    let rows: Vec<_> = running
        .drawn(NOTES)
        .annotations
        .iter()
        .map(|a| a.row)
        .collect();
    assert_eq!(rows, [0, 2, 4], "the column has the answer of the line");
    assert_eq!(questions(&vcs), Vec::<String>::new(), "asked once");
    running.execute(TOGGLE_ANNOTATIONS, Vec::new());
    assert_eq!(inline_text(&running), Some((0, of_olga())), "kept");
    assert_eq!(questions(&vcs), Vec::<String>::new());
}

/// UI-22, GIT-6: the column asks first; the line takes its answer and asks nothing more.
#[gpui_kit::test]
fn ui22_git6_the_line_takes_the_answer_of_the_column(cx: &mut TestAppContext) {
    let (running, vcs) = started(cx);
    opened(&running, &vcs);
    running.execute(TOGGLE_ANNOTATIONS, Vec::new());
    assert_eq!(questions(&vcs), [format!("annotations {NOTES}")]);
    running.put_caret(NOTES, 4);
    running.advance_by(INLINE_PAUSE);
    assert_eq!(inline_text(&running), Some((4, of_max())));
    assert_eq!(questions(&vcs), Vec::<String>::new());
}

/// UI-22: after `bases-changed` (a commit, a checkout) the annotations are asked again, once, and the line writes
/// the new answer.
#[gpui_kit::test]
fn ui22_the_annotations_are_asked_again_when_the_bases_change(cx: &mut TestAppContext) {
    let (running, vcs) = started(cx);
    opened(&running, &vcs);
    running.put_caret(NOTES, 0);
    running.advance_by(INLINE_PAUSE);
    assert_eq!(questions(&vcs), [format!("annotations {NOTES}")]);
    vcs.set_annotations(NOTES, &[(0, 5, "Max", EARLIER)]);
    let store = running.app.services.vcs.clone();
    store
        .bases_changed(crate::sample_vcs::PROVIDER, Some(vec![NOTES.into()]))
        .unwrap();
    running.settle();
    assert_eq!(
        questions(&vcs),
        [format!("annotations {NOTES}")],
        "again, once"
    );
    assert_eq!(inline_text(&running), Some((0, of_max())));
}

/// UI-22: a provider that refuses the annotations: the line writes nothing and the user is not told, nor asked
/// again for every line; the column, which the user turns on, still says what went wrong.
#[gpui_kit::test]
fn ui22_a_refusal_says_nothing(cx: &mut TestAppContext) {
    let (running, vcs) = started(cx);
    vcs.refuse_annotations(true);
    opened(&running, &vcs);
    running.put_caret(NOTES, 0);
    running.advance_by(INLINE_PAUSE);
    assert_eq!(questions(&vcs), [format!("annotations {NOTES}")]);
    assert_eq!(inline(&running), None);
    assert_eq!(
        running.messages(),
        Vec::<String>::new(),
        "the user is not told"
    );
    running.put_caret(NOTES, 4);
    running.advance_by(INLINE_PAUSE);
    assert_eq!(
        questions(&vcs),
        Vec::<String>::new(),
        "not asked for every line"
    );
    running.execute(TOGGLE_ANNOTATIONS, Vec::new());
    assert_eq!(questions(&vcs), [format!("annotations {NOTES}")]);
    let messages = running.messages();
    assert_eq!(messages.len(), 1, "{messages:?}");
    assert!(messages[0].contains("history"), "{messages:?}");
}

/// UI-22: a click on the text runs the command of the provider with the file and the revision, as a click on the
/// column; the caret stays where it was.
#[gpui_kit::test]
fn ui22_a_click_runs_the_command_of_the_provider(cx: &mut TestAppContext) {
    let (running, vcs) = started(cx);
    opened(&running, &vcs);
    running.put_caret(NOTES, 4);
    running.advance_by(INLINE_PAUSE);
    let drawn = inline(&running).expect("written");
    vcs.take_log();
    running.click_point(drawn.bounds.center());
    assert_eq!(
        vcs.take_log(),
        [format!("{SHOW_COMMIT} path={NOTES} revision={REVISION}2")]
    );
    assert_eq!(running.caret_line(NOTES), 4, "the caret does not move");
    let tab = running.editor_tab(NOTES);
    let caret = running.read(|cx| tab.read(cx).editor().read(cx).cursor());
    assert_eq!(caret, TEXT.match_indices('\n').nth(3).unwrap().0 + 1);
}

/// UI-22: the setting turns the text off with its question, and on again, without a restart.
#[gpui_kit::test]
fn ui22_the_setting_turns_off_the_text_and_the_question(cx: &mut TestAppContext) {
    let (running, vcs) = started(cx);
    set_setting(&running, false);
    opened(&running, &vcs);
    running.put_caret(NOTES, 0);
    running.advance_by(INLINE_PAUSE);
    assert_eq!(inline(&running), None);
    assert_eq!(
        questions(&vcs),
        Vec::<String>::new(),
        "nothing asked for it"
    );
    set_setting(&running, true);
    assert_eq!(inline(&running), None, "after the pause");
    running.advance_by(INLINE_PAUSE);
    assert_eq!(inline_text(&running), Some((0, of_olga())));
    assert_eq!(questions(&vcs), [format!("annotations {NOTES}")]);
    set_setting(&running, false);
    assert_eq!(inline(&running), None, "at once");
    running.advance_by(INLINE_PAUSE);
    assert_eq!(inline(&running), None);
}

/// UI-22: the text is not a part of the document: Select All and Copy take the file only, the search of the
/// file does not find it, and the text of the editor is the file's.
#[gpui_kit::test]
fn ui22_the_text_is_not_a_part_of_the_document(cx: &mut TestAppContext) {
    let (running, vcs) = started(cx);
    opened(&running, &vcs);
    running.put_caret(NOTES, 0);
    running.advance_by(INLINE_PAUSE);
    assert_eq!(inline_text(&running), Some((0, of_olga())));
    running.press("cmd-a cmd-c");
    assert_eq!(running.clipboard().as_deref(), Some(TEXT));
    let tab = running.editor_tab(NOTES);
    let selected = running.read(|cx| tab.read(cx).editor().read(cx).selected_ranges());
    assert_eq!(selected, [(0..TEXT.len(), false)]);
    running.press("cmd-f");
    running.type_text("Ольга");
    let find = running.read(|cx| tab.read(cx).state(cx).find);
    let find = find.expect("the find panel is open");
    assert_eq!(find.query.text, "Ольга");
    assert_eq!(find.counter, "0 results", "the search does not see it");
    assert_eq!(running.text(NOTES), TEXT);
    assert!(!BASE.contains("Ольга"));
}

/// UI-22: a tab behind another one has no focus, though it draws no frame that would see the focus go: its caret
/// that moves there asks nothing.
#[gpui_kit::test]
fn ui22_a_tab_behind_another_asks_nothing(cx: &mut TestAppContext) {
    let (running, vcs) = started(cx);
    std::fs::write(running.project().join("src/other.txt"), "other\n").unwrap();
    opened(&running, &vcs);
    // On the added line: nothing to ask yet.
    running.put_caret(NOTES, 1);
    running.advance_by(INLINE_PAUSE);
    running.open_file("src/other.txt");
    vcs.take_log();
    running.put_caret(NOTES, 0);
    running.advance_by(INLINE_PAUSE);
    assert_eq!(questions(&vcs), Vec::<String>::new());
}
