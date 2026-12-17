//! UI-22: who last changed the line of the caret, when and why, written after the end of the line
//! (docs/decisions/0146-inline-blame.md). The answer of the provider is the one of the column of annotations
//! (GIT-6): one for the document, asked as soon as a tab in front has the base of its file, so the text is there in
//! the frame in which the caret comes to a line. The provider is the sample of `sample_vcs.rs`; the authors and the
//! messages are made up.

use gpui_kit::{
    Focusable as _, TestAppContext, component::input::RopeExt as _, test::TestWindowExt as _,
};
use webcyclone_core::SettingsLayer;
use webcyclone_editor::{
    INLINE_ANNOTATIONS, TOGGLE_ANNOTATIONS, TYPING_PAUSE, date_time, gutter::DrawnAnnotation,
};
use webcyclone_ui::{SPLIT_AND_MOVE_RIGHT, look::INLINE_ANNOTATION_GAP};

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

/// The file is open, its editor has the focus; the provider was asked the base and, with the first frame of the tab,
/// the annotations.
fn opened(running: &Running, vcs: &SampleVcs) {
    running.open_file(NOTES);
    focus_the_editor(running);
    assert_eq!(
        vcs.take_log(),
        [format!("base {NOTES}"), format!("annotations {NOTES}")]
    );
}

fn focus_the_editor(running: &Running) {
    let tab = running.editor_tab(NOTES);
    running.update(|window, cx| {
        let focus = tab.read(cx).editor().read(cx).focus_handle(cx);
        window.focus(&focus, cx);
    });
    running.settle();
}

fn editor_has_the_focus(running: &Running) -> bool {
    let tab = running.editor_tab(NOTES);
    running.update(|window, cx| {
        let editor = tab.read(cx).editor().read(cx);
        editor.focus_handle(cx).is_focused(window)
    })
}

/// What the line of the caret writes after its end in a new frame.
fn inline(running: &Running) -> Option<DrawnAnnotation> {
    running.drawn(NOTES).inline
}

fn inline_text(running: &Running) -> Option<(usize, String)> {
    inline(running).map(|drawn| (drawn.row, drawn.text))
}

/// The caret goes to the start of a line, and the next frame is drawn at once: nothing else runs between them.
fn caret_to(running: &Running, line: usize) -> Option<(usize, String)> {
    let tab = running.editor_tab(NOTES);
    running.update(|_, cx| {
        let editor = tab.read(cx).editor().clone();
        editor.update(cx, |editor, cx| {
            let offset = editor.text().line_start_offset(line);
            editor.set_selected_range(offset..offset, cx);
        });
    });
    inline_text(running)
}

/// A key is pressed, and the next frame is drawn at once.
fn press_and_draw(running: &Running, key: &str) -> Option<(usize, String)> {
    running.update(|window, cx| window.press(key, cx));
    inline_text(running)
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

fn set_setting(
    running: &Running,
    key: &str,
    value: impl Into<webcyclone_core::api::values::Value>,
) {
    let set = running.app.settings.set(SettingsLayer::User, key, value);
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

/// UI-22: the annotations are asked with the first frame of the tab; in the frame in which the caret comes to a line
/// of the base, the author, the date and the time and the first line of the message are written after the end of that
/// line and of no other, a gap after the last character, one line high. The provider is asked once.
#[gpui_kit::test]
fn ui22_the_annotation_is_written_after_the_line_of_the_caret(cx: &mut TestAppContext) {
    let (running, vcs) = started(cx);
    opened(&running, &vcs);
    assert_eq!(
        caret_to(&running, 2),
        Some((2, of_olga())),
        "in the same frame"
    );
    let drawn = inline(&running).expect("written after the line of the caret");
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
    assert_eq!(questions(&vcs), Vec::<String>::new(), "asked once");
}

/// UI-22: the annotations are asked when the file opens, with its first frame, wherever the caret is: here on a line
/// that is not of the base, so the text after the line wants nothing yet. The question waits for the base, not for the
/// caret; the opening does not wait for the answer.
#[gpui_kit::test]
fn ui22_the_annotations_are_asked_when_the_file_opens(cx: &mut TestAppContext) {
    let (running, vcs) = started(cx);
    // The added line.
    running.open_place(NOTES, 1, 0);
    assert_eq!(running.caret_line(NOTES), 1);
    assert_eq!(
        vcs.take_log(),
        [format!("base {NOTES}"), format!("annotations {NOTES}")],
        "the base first, then the annotations"
    );
    assert_eq!(inline(&running), None, "nothing on the added line");
    assert_eq!(caret_to(&running, 0), Some((0, of_olga())));
    assert_eq!(questions(&vcs), Vec::<String>::new());
}

/// UI-22: the caret goes to another line: the text after the line it left goes and the one of the new line comes in
/// the same frame, from the same answer.
#[gpui_kit::test]
fn ui22_the_text_goes_at_once_when_the_caret_leaves_the_line(cx: &mut TestAppContext) {
    let (running, vcs) = started(cx);
    opened(&running, &vcs);
    assert_eq!(caret_to(&running, 0), Some((0, of_olga())));
    assert_eq!(press_and_draw(&running, "down"), None, "the added line");
    assert_eq!(press_and_draw(&running, "down"), Some((2, of_olga())));
    assert_eq!(press_and_draw(&running, "down"), None, "the changed line");
    assert_eq!(press_and_draw(&running, "down"), Some((4, of_max())));
    assert_eq!(running.caret_line(NOTES), 4);
    assert_eq!(questions(&vcs), Vec::<String>::new(), "one answer");
}

/// UI-22: an added and a changed line have no commit: nothing is written for them; a line the user types on is changed
/// and loses its text in the frame of the key, before the comparison with the base says so.
#[gpui_kit::test]
fn ui22_a_line_that_is_not_of_the_base_has_none(cx: &mut TestAppContext) {
    let (running, vcs) = started(cx);
    opened(&running, &vcs);
    for line in [1, 3] {
        assert_eq!(caret_to(&running, line), None, "line {line}");
    }
    running.settle();
    assert_eq!(inline(&running), None);
    assert_eq!(caret_to(&running, 4), Some((4, of_max())));
    running.update(|window, cx| window.input("x", cx));
    assert_eq!(inline(&running), None, "in the frame of the key");
    running.settle();
    assert_eq!(inline(&running), None, "the line is changed now");
    // The comparison of a big text waits for a pause of the typing: until it ends, the line is still edited.
    let changes = running.changes(NOTES);
    running.update(|_, cx| changes.update(cx, |changes, _| changes.compare_as_a_big_text()));
    assert_eq!(caret_to(&running, 2), Some((2, of_olga())));
    running.update(|window, cx| window.input("y", cx));
    running.cx.borrow().run_until_parked();
    assert_eq!(inline(&running), None, "before the comparison");
    running.advance_by(TYPING_PAUSE);
    assert_eq!(inline(&running), None, "after it");
    assert_eq!(questions(&vcs), Vec::<String>::new());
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
    let main = running.caret_line(NOTES);
    assert_eq!(inline_text(&running).map(|(row, _)| row), Some(main));
}

/// UI-22: an editor without the focus writes nothing; with the focus back it writes the answer it has, asking nothing.
#[gpui_kit::test]
fn ui22_an_editor_without_the_focus_has_none(cx: &mut TestAppContext) {
    let (running, vcs) = started(cx);
    opened(&running, &vcs);
    running.put_caret(NOTES, 0);
    // The field of the find panel of the tab takes the focus.
    running.press("cmd-f");
    assert!(!editor_has_the_focus(&running));
    assert_eq!(inline(&running), None);
    // Back in the text, the caret still on its line: written at once.
    running.press("escape");
    assert!(editor_has_the_focus(&running));
    assert_eq!(inline_text(&running), Some((0, of_olga())));
    assert_eq!(questions(&vcs), Vec::<String>::new());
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
    running.open_file(NOTES);
    focus_the_editor(&running);
    assert_eq!(vcs.take_log(), [format!("base {NOTES}")]);
    assert_eq!(caret_to(&running, 0), None);
    running.settle();
    assert_eq!(inline(&running), None);
    assert_eq!(questions(&vcs), Vec::<String>::new());
}

/// UI-22, GIT-6: the column and the line share one answer and one question: the column after the line asks
/// nothing more; the answer stays when the column goes off.
#[gpui_kit::test]
fn ui22_git6_the_column_and_the_line_share_one_question(cx: &mut TestAppContext) {
    let (running, vcs) = started(cx);
    opened(&running, &vcs);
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
    assert_eq!(caret_to(&running, 0), Some((0, of_olga())), "kept");
    assert_eq!(questions(&vcs), Vec::<String>::new());
}

/// UI-22, GIT-6: the column asks first, while the text after the line is off; the line, turned on, takes its answer
/// and asks nothing more.
#[gpui_kit::test]
fn ui22_git6_the_line_takes_the_answer_of_the_column(cx: &mut TestAppContext) {
    let (running, vcs) = started(cx);
    set_setting(&running, INLINE_ANNOTATIONS, false);
    running.open_file(NOTES);
    focus_the_editor(&running);
    assert_eq!(vcs.take_log(), [format!("base {NOTES}")]);
    running.execute(TOGGLE_ANNOTATIONS, Vec::new());
    assert_eq!(questions(&vcs), [format!("annotations {NOTES}")]);
    set_setting(&running, INLINE_ANNOTATIONS, true);
    assert_eq!(caret_to(&running, 4), Some((4, of_max())));
    assert_eq!(questions(&vcs), Vec::<String>::new());
}

/// UI-22: after `bases-changed` (a commit, a checkout) a tab in front asks the annotations again at once, once,
/// wherever its caret is and without the focus; the line writes the new answer.
#[gpui_kit::test]
fn ui22_the_annotations_are_asked_again_when_the_bases_change(cx: &mut TestAppContext) {
    let (running, vcs) = started(cx);
    opened(&running, &vcs);
    // The added line, the focus in the field of the find panel.
    running.put_caret(NOTES, 1);
    running.press("cmd-f");
    assert!(!editor_has_the_focus(&running));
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
    running.press("escape");
    assert_eq!(caret_to(&running, 0), Some((0, of_max())));
    assert_eq!(questions(&vcs), Vec::<String>::new());
}

/// UI-22: a provider that refuses the annotations: the line writes nothing and the user is not told, nor asked
/// again for another line or when the tab comes to the front again; the column, which the user turns on, still says
/// what went wrong.
#[gpui_kit::test]
fn ui22_a_refusal_says_nothing(cx: &mut TestAppContext) {
    let (running, vcs) = started(cx);
    std::fs::write(running.project().join("src/other.txt"), "other\n").unwrap();
    vcs.refuse_annotations(true);
    opened(&running, &vcs);
    assert_eq!(caret_to(&running, 0), None);
    assert_eq!(
        running.messages(),
        Vec::<String>::new(),
        "the user is not told"
    );
    running.put_caret(NOTES, 4);
    assert_eq!(inline(&running), None);
    running.open_file("src/other.txt");
    running.open_file(NOTES);
    assert_eq!(
        questions(&vcs),
        Vec::<String>::new(),
        "not asked for another line, nor in front again"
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
    let drawn = inline(&running).expect("written");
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

/// UI-22: the setting turns the text off with its question, and on again, without a restart: on, the tab in front
/// asks at once and writes the answer.
#[gpui_kit::test]
fn ui22_the_setting_turns_off_the_text_and_the_question(cx: &mut TestAppContext) {
    let (running, vcs) = started(cx);
    set_setting(&running, INLINE_ANNOTATIONS, false);
    running.open_file(NOTES);
    focus_the_editor(&running);
    running.put_caret(NOTES, 0);
    assert_eq!(inline(&running), None);
    assert_eq!(
        vcs.take_log(),
        [format!("base {NOTES}")],
        "nothing asked for it"
    );
    set_setting(&running, INLINE_ANNOTATIONS, true);
    assert_eq!(questions(&vcs), [format!("annotations {NOTES}")]);
    assert_eq!(inline_text(&running), Some((0, of_olga())));
    set_setting(&running, INLINE_ANNOTATIONS, false);
    assert_eq!(inline(&running), None, "at once");
    assert_eq!(caret_to(&running, 4), None);
    assert_eq!(questions(&vcs), Vec::<String>::new());
}

/// UI-22: the text is not a part of the document: Select All and Copy take the file only, the search of the
/// file does not find it, and the text of the editor is the file's.
#[gpui_kit::test]
fn ui22_the_text_is_not_a_part_of_the_document(cx: &mut TestAppContext) {
    let (running, vcs) = started(cx);
    opened(&running, &vcs);
    assert_eq!(caret_to(&running, 0), Some((0, of_olga())));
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

/// UI-22: a tab behind another one asks nothing, also when the bases change; when it comes to the front, it asks at
/// once, also without the focus: here the tab in front of it goes to a split of its own and takes the focus there.
#[gpui_kit::test]
fn ui22_a_tab_behind_another_asks_nothing(cx: &mut TestAppContext) {
    let (running, vcs) = started(cx);
    std::fs::write(running.project().join("src/other.txt"), "other\n").unwrap();
    opened(&running, &vcs);
    running.open_file("src/other.txt");
    vcs.take_log();
    vcs.set_annotations(NOTES, &[(0, 5, "Max", EARLIER)]);
    let store = running.app.services.vcs.clone();
    store
        .bases_changed(crate::sample_vcs::PROVIDER, None)
        .unwrap();
    running.settle();
    assert_eq!(questions(&vcs), Vec::<String>::new(), "behind");
    running.execute(SPLIT_AND_MOVE_RIGHT, Vec::new());
    assert_eq!(running.layout(), format!("[{NOTES}*] | [src/other.txt*!]"));
    assert!(!editor_has_the_focus(&running));
    assert_eq!(
        questions(&vcs),
        [format!("annotations {NOTES}")],
        "in front, without the focus"
    );
    focus_the_editor(&running);
    assert_eq!(caret_to(&running, 0), Some((0, of_max())));
    assert_eq!(questions(&vcs), Vec::<String>::new());
}

/// UI-22: the parts of the text have their colors, which the theme has already: the author the purple of the graph of
/// the log, the date and the time the color of a property of the code, the message the color of a string of the code,
/// the comma and the dot the muted foreground; in the light theme and in the dark one, each stands out from the
/// background of the editor at least as much as a comment of the code.
#[cfg(feature = "builtin-themes")]
#[gpui_kit::test]
fn ui22_the_parts_of_the_text_have_their_colors(cx: &mut TestAppContext) {
    use gpui_kit::{Hsla, Rgba, component::Theme};
    use webcyclone_ui::{ThemeRoles, look::AnnotationPart};

    fn hex(color: Hsla) -> u32 {
        let rgba = Rgba::from(color);
        let channel = |value: f32| u32::from((value * 255.).round() as u8);
        (channel(rgba.r) << 16) | (channel(rgba.g) << 8) | channel(rgba.b)
    }
    /// The contrast of WCAG 2 of two colors.
    fn contrast(one: Hsla, other: Hsla) -> f32 {
        let luminance = |color: Hsla| {
            let rgba = Rgba::from(color);
            let linear = |value: f32| match value <= 0.039_28 {
                true => value / 12.92,
                false => ((value + 0.055) / 1.055).powf(2.4),
            };
            0.2126 * linear(rgba.r) + 0.7152 * linear(rgba.g) + 0.0722 * linear(rgba.b)
        };
        let (one, other) = (luminance(one), luminance(other));
        (one.max(other) + 0.05) / (one.min(other) + 0.05)
    }

    let (running, vcs) = started(cx);
    opened(&running, &vcs);
    let when = date_time(LATER);
    let pieces = [
        (AnnotationPart::Author, "Ольга"),
        (AnnotationPart::Separator, ", "),
        (AnnotationPart::Time, when.as_str()),
        (AnnotationPart::Separator, " • "),
        (AnnotationPart::Summary, "Change of Ольга"),
    ];
    // The author, the separators, the time, the message: in the dark theme and in the light one.
    let themes = [
        ("themes.dark", [0xa894f6, 0x9fa2a8, 0xc77dbb, 0x6aab73]),
        ("themes.light", [0x8a4fb8, 0x506166, 0x333333, 0x036a07]),
    ];
    for (theme, [author, separator, time, summary]) in themes {
        set_setting(&running, "ui.theme", theme);
        assert_eq!(caret_to(&running, 0), Some((0, of_olga())), "{theme}");
        let parts = inline(&running).expect("written").parts;
        let texts: Vec<_> = parts
            .iter()
            .map(|drawn| (drawn.part, drawn.text.as_str()))
            .collect();
        assert_eq!(texts, pieces, "{theme}");
        let colors: Vec<_> = parts.iter().map(|drawn| hex(drawn.color)).collect();
        assert_eq!(
            colors,
            [author, separator, time, separator, summary],
            "{theme}: {colors:06x?}"
        );
        running.read(|cx| {
            let kit = Theme::global(cx);
            let style = &kit.highlight_theme.style;
            let code = |name: &str| style.syntax.style(name).and_then(|style| style.color);
            let roles = ThemeRoles::global(cx);
            let of = |part: AnnotationPart| {
                let drawn = parts
                    .iter()
                    .find(|drawn| drawn.part == part)
                    .expect("drawn");
                drawn.color
            };
            assert_eq!(of(AnnotationPart::Author), roles.graph[3], "{theme}");
            assert_eq!(
                of(AnnotationPart::Separator),
                kit.muted_foreground,
                "{theme}"
            );
            assert_eq!(Some(of(AnnotationPart::Time)), code("property"), "{theme}");
            assert_eq!(Some(of(AnnotationPart::Summary)), code("string"), "{theme}");
            let background = style.editor_background.unwrap_or(kit.background);
            let comment = code("comment").expect("a color of the comments");
            let least = contrast(comment, background);
            for drawn in &parts {
                let seen = contrast(drawn.color, background);
                assert!(seen >= least, "{theme}: {drawn:?} {seen:.2} < {least:.2}");
            }
        });
    }
    assert_eq!(questions(&vcs), Vec::<String>::new());
}
