//! Stage 0, step 5: live probes of the gpui-component 0.11.0 editor against
//! the requirements ED-1…ED-7.
//!
//! Every test runs the real editor in a headless window (or the real
//! highlighter) and pins what it does today:
//!
//! - `ed_N_<behaviour>`: something that works, checked by assertion;
//! - `ed_N_gap_<what>`: something that is missing; the test shows the absence;
//! - `ed_N_workaround_<what>`: a sketch of the cheapest fix made from outside,
//!   through the public API only. The sketches are in the `sketch` module.
//!   They exist to tell "days of work outside" from "needs a fork", and are
//!   not the stage 2 implementation.
//!
//! What these tests cannot show: pixels (see the window snapshots in
//! `docs/plans/stage-0/evidence/step-5-*.png`) and the operating system's
//! input method. The ED-7 tests drive the editor's input handler directly,
//! the same entry point the platform calls, but no system IME takes part.
//!
//! The report is `docs/plans/stage-0/report-editor-gaps.md`.

use std::{
    cell::RefCell,
    path::{Path, PathBuf},
    rc::Rc,
    sync::Mutex,
    time::Duration,
};

use gpui_kit::component::highlighter::{HighlightTheme, LanguageRegistry, SyntaxHighlighter};
use gpui_kit::component::input::{
    Editor, EditorState, HighlightStyleResolver, InputEvent, Position, RangeDecoration, Rope,
    RopeExt as _, TabSize, Undo,
};
use gpui_kit::test::{TestEventExt as _, TestInput, TestSupportExt as _, TestWindowExt as _};
use gpui_kit::{
    AnyWindowHandle, App, AppContext as _, Bounds, Context, ElementInputHandler, Entity,
    FocusHandle, Focusable as _, HighlightStyle, InputHandler as _, InteractiveElement as _,
    IntoElement, Modifiers, MouseButton, ParentElement as _, Pixels, Point, Render, Styled as _,
    Subscription, TestAppContext, VisualTestContext, Window, WindowBounds, WindowOptions, div,
    hsla, point, px, size,
};
use lsp_types::TextEdit;

use crate::{editor_panel::EditorPanel, syntax_ext};

const TSX_SAMPLE: &str = include_str!("probe_samples/Card.tsx");
const JSX_SAMPLE: &str = include_str!("probe_samples/List.jsx");
const SCSS_SAMPLE: &str = include_str!("probe_samples/theme.scss");

// ---------------------------------------------------------------------------
// Harness
// ---------------------------------------------------------------------------

/// The editor under test above a second focusable element, so focus can leave it.
struct Probe {
    editor: Entity<EditorState>,
    other: FocusHandle,
}

impl Render for Probe {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(
                div()
                    .id("probe-editor")
                    .test_support()
                    .flex_1()
                    .min_h_0()
                    .child(Editor::new(&self.editor).appearance(false).size_full()),
            )
            .child(
                div()
                    .id("probe-other")
                    .test_support()
                    .track_focus(&self.other)
                    .h(px(40.)),
            )
    }
}

struct ProbeWindow {
    handle: AnyWindowHandle,
    editor: Entity<EditorState>,
    /// Focus target outside the editor.
    other: FocusHandle,
}

impl ProbeWindow {
    /// Runs `f` inside the window, as an event handler of the application would.
    fn update<R>(&self, cx: &mut TestAppContext, f: impl FnOnce(&mut Window, &mut App) -> R) -> R {
        cx.update_window(self.handle, |_, window, cx| f(window, cx))
            .expect("the probe window is open")
    }

    fn text(&self, cx: &mut TestAppContext) -> String {
        cx.read(|cx| self.editor.read(cx).value().to_string())
    }
}

/// Opens a 900×600 window with a focused code editor showing `text`.
///
/// The window is activated: GPUI delivers focus and blur events only for the
/// active window, and a headless test window does not start active.
fn open_probe(cx: &mut TestAppContext, language: &'static str, text: &str) -> ProbeWindow {
    let text = text.to_string();
    let (handle, probe) = cx.update(|cx| {
        gpui_kit::init(cx);
        let bounds = Bounds {
            origin: Point::default(),
            size: size(px(900.), px(600.)),
        };
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            ..Default::default()
        };
        gpui_kit::open_window(options, cx, |window, cx| {
            cx.new(|cx| Probe {
                editor: cx.new(|cx| {
                    EditorState::new(window, cx)
                        .language(language)
                        .line_number(true)
                        .folding(true)
                        .default_value(text)
                }),
                other: cx.focus_handle(),
            })
        })
        .expect("open the probe window")
    });
    let (editor, other) = cx.read(|cx| {
        let probe = probe.read(cx);
        (probe.editor.clone(), probe.other.clone())
    });
    let probe = ProbeWindow {
        handle,
        editor,
        other,
    };
    probe.update(cx, |window, cx| {
        window.activate_window();
        window.render_frame(cx);
        probe.editor.update(cx, |state, cx| state.focus(window, cx));
        window.render_frame(cx);
    });
    settle(cx);
    probe.update(cx, |window, cx| window.render_frame(cx));
    probe
}

/// Lets background work finish, including the highlighter's debounced parse (150 ms).
fn settle(cx: &mut TestAppContext) {
    cx.run_until_parked();
    cx.executor().advance_clock(Duration::from_millis(300));
    cx.run_until_parked();
}

fn value(editor: &Entity<EditorState>, cx: &App) -> String {
    editor.read(cx).value().to_string()
}

/// Replaces the document and puts the caret at `caret` (a byte offset).
fn reset(
    editor: &Entity<EditorState>,
    text: &str,
    caret: usize,
    window: &mut Window,
    cx: &mut App,
) {
    editor.update(cx, |state, cx| {
        state.set_value(text.to_string(), window, cx);
        state.set_selected_range(caret..caret, cx);
    });
    window.render_frame(cx);
}

/// A point inside the glyph that starts at byte `offset`, in window coordinates.
fn glyph_point(editor: &Entity<EditorState>, offset: usize, cx: &App) -> Point<Pixels> {
    let bounds = editor
        .read(cx)
        .range_to_bounds(&(offset..offset + 1))
        .expect("the offset is laid out");
    point(bounds.left() + px(1.), bounds.center().y)
}

/// Names of every action registered in the application, lower-cased.
fn action_names(cx: &App) -> Vec<String> {
    cx.all_action_names()
        .iter()
        .map(|name| name.to_lowercase())
        .collect()
}

fn lsp_edit(start: (u32, u32), end: (u32, u32), new_text: &str) -> TextEdit {
    TextEdit {
        range: lsp_types::Range::new(Position::new(start.0, start.1), Position::new(end.0, end.1)),
        new_text: new_text.to_string(),
    }
}

/// 300 numbered lines: enough to scroll in a 600 px window.
fn long_source() -> String {
    (0..300)
        .map(|line| format!("const value{line} = {line};\n"))
        .collect()
}

// ---------------------------------------------------------------------------
// Highlight capture helper (ED-1)
// ---------------------------------------------------------------------------

/// A theme that remembers which capture name produced each style, so a test
/// can read back "this token was captured as `keyword`".
#[derive(Default)]
struct CaptureNames(Mutex<Vec<String>>);

impl HighlightStyleResolver for CaptureNames {
    fn style(&self, name: &str) -> Option<HighlightStyle> {
        let mut names = self.0.lock().unwrap();
        let index = names
            .iter()
            .position(|known| known == name)
            .unwrap_or_else(|| {
                names.push(name.to_string());
                names.len() - 1
            });
        Some(HighlightStyle {
            color: Some(hsla(index as f32 / 1000., 1., 0.5, 1.)),
            ..Default::default()
        })
    }
}

struct Highlighted {
    /// Language the highlighter ended up with; `text` when the query failed to compile.
    language: String,
    has_parse_error: bool,
    /// `(token text, capture name)` in document order.
    captures: Vec<(String, String)>,
}

impl Highlighted {
    /// Capture names given to the exact token `text`, wherever it occurs.
    fn of(&self, text: &str) -> Vec<&str> {
        let mut names: Vec<&str> = self
            .captures
            .iter()
            .filter(|(token, _)| token == text)
            .map(|(_, name)| name.as_str())
            .collect();
        names.sort_unstable();
        names.dedup();
        names
    }

    fn has(&self, text: &str, name: &str) -> bool {
        self.of(text).contains(&name)
    }
}

/// Parses `source` with the highlighter the editor uses and lists its captures.
fn highlight(language: &str, source: &str) -> Highlighted {
    let rope = Rope::from(source);
    let mut highlighter = SyntaxHighlighter::new(language);
    highlighter.update(None, &rope, None);
    let has_parse_error = highlighter
        .tree()
        .is_none_or(|tree| tree.root_node().has_error());

    let names = CaptureNames::default();
    let styles = highlighter.styles(&(0..source.len()), &names);
    let table = names.0.lock().unwrap();
    let captures = styles
        .into_iter()
        .filter_map(|(range, style)| {
            let index = (style.color?.h * 1000.).round() as usize;
            Some((source[range].to_string(), table[index].clone()))
        })
        .collect();

    Highlighted {
        language: highlighter.language().to_string(),
        has_parse_error,
        captures,
    }
}

/// Whether the default themes give `capture` a colour at all.
fn themed(capture: &str) -> bool {
    HighlightTheme::default_dark().style(capture).is_some()
        || HighlightTheme::default_light().style(capture).is_some()
}

/// Registers the improved grammars under probe-only names, next to the bundled
/// ones: tests run in parallel and share one process-wide registry.
fn register_probe_languages() {
    let missing = syntax_ext::register_as(
        LanguageRegistry::singleton(),
        "probe-scss",
        "probe-tsx",
        "probe-jsx",
    );
    assert!(missing.is_empty(), "bundled languages missing: {missing:?}");
}

// ---------------------------------------------------------------------------
// Sketches of outside workarounds. Public API of gpui-kit 0.11.0 only.
// ---------------------------------------------------------------------------

mod sketch {
    use std::{
        cell::Cell,
        io::{Read as _, Write as _},
        ops::Range,
        path::PathBuf,
        process::{Command, Stdio},
        rc::Rc,
        time::{Duration, Instant},
    };

    use gpui_kit::component::highlighter::SyntaxHighlighter;
    use gpui_kit::component::input::{
        EditorState, InputEvent, Position, Rope, RopeExt as _, TabSize,
    };
    use gpui_kit::{App, AppContext as _, Context, Entity, Subscription, Window};

    /// Applies disjoint edits (byte ranges of the current text) as ONE undo
    /// step and keeps the caret and the scroll position.
    ///
    /// `EditorState::apply_lsp_edits` cannot do this: it records one undo step
    /// per edit, moves the caret to the last edit and scrolls there. The
    /// atomic `replace_text_in_ranges` is `pub(crate)`. The public way to get
    /// one atomic step is one replacement: select the span from the first edit
    /// to the last and `replace` it with the rebuilt text.
    ///
    /// Cost: the span between the first and the last edit is rewritten, so
    /// the highlighter reparses that span, and every decoration inside it is
    /// stretched over the whole span and has to be set anew. Extra cursors
    /// are dropped. A public `replace_text_in_ranges` would remove these costs.
    pub fn apply_edits_as_one_step(
        state: &mut EditorState,
        mut edits: Vec<(Range<usize>, String)>,
        window: &mut Window,
        cx: &mut Context<EditorState>,
    ) {
        edits.retain(|(range, text)| !range.is_empty() || !text.is_empty());
        edits.sort_by_key(|(range, _)| range.start);
        let (Some(first), Some(last)) = (edits.first(), edits.last()) else {
            return;
        };
        let span = first.0.start..last.0.end;

        let caret = state.cursor();
        let scroll = state.scroll_offset();
        let mut new_caret = caret as isize;
        let mut replacement = String::new();
        let mut copied_to = span.start;
        for (range, text) in &edits {
            replacement.push_str(&state.text().slice(copied_to..range.start).to_string());
            replacement.push_str(text);
            copied_to = range.end;
            if caret >= range.end {
                new_caret += text.len() as isize - range.len() as isize;
            } else if caret > range.start {
                // The caret was inside replaced text: put it after the replacement.
                new_caret += (range.start + text.len()) as isize - caret as isize;
            }
        }
        let new_caret = new_caret.max(0) as usize;

        state.set_selected_range(span, cx);
        state.replace(replacement, window, cx);
        state.set_selected_range(new_caret..new_caret, cx);
        state.set_scroll_offset(scroll, cx);
    }

    /// The line-level differences between `old` and `new` as edits of `old`
    /// (byte ranges). `similar` is already in the tree through gpui-component.
    ///
    /// Line granularity keeps the caret mapping simple: a caret on a changed
    /// line ends up after that line's replacement.
    pub fn line_edits(old: &str, new: &str) -> Vec<(Range<usize>, String)> {
        let diff = similar::TextDiff::from_lines(old, new);
        let new_lines = diff.new_slices();
        let mut old_starts = Vec::with_capacity(diff.old_slices().len() + 1);
        let mut offset = 0;
        for line in diff.old_slices() {
            old_starts.push(offset);
            offset += line.len();
        }
        old_starts.push(offset);

        diff.ops()
            .iter()
            .filter_map(|op| {
                let (tag, old_lines, new_range) = op.as_tag_tuple();
                if tag == similar::DiffTag::Equal {
                    return None;
                }
                Some((
                    old_starts[old_lines.start]..old_starts[old_lines.end],
                    new_lines[new_range].concat(),
                ))
            })
            .collect()
    }

    /// ED-3: regex search done outside the editor. Returns the matches as
    /// byte ranges; case folding here is Unicode-aware, so Cyrillic works.
    pub fn regex_matches(
        text: &str,
        pattern: &str,
        case_insensitive: bool,
    ) -> Result<Vec<Range<usize>>, regex::Error> {
        let regex = regex::RegexBuilder::new(pattern)
            .case_insensitive(case_insensitive)
            .multi_line(true)
            .build()?;
        Ok(regex
            .find_iter(text)
            .map(|found| found.range())
            .filter(|range| !range.is_empty())
            .collect())
    }

    /// ED-3: the edits of "replace all" with `$1`-style groups in `replacement`.
    pub fn regex_replacements(
        text: &str,
        pattern: &str,
        case_insensitive: bool,
        replacement: &str,
    ) -> Result<Vec<(Range<usize>, String)>, regex::Error> {
        let regex = regex::RegexBuilder::new(pattern)
            .case_insensitive(case_insensitive)
            .multi_line(true)
            .build()?;
        Ok(regex
            .captures_iter(text)
            .filter_map(|captures| {
                let whole = captures.get(0)?;
                let mut expanded = String::new();
                captures.expand(replacement, &mut expanded);
                Some((whole.range(), expanded))
            })
            .collect())
    }

    /// ED-2: the next larger syntax node around `range`, found with a parse
    /// of our own: the editor does not hand out its tree.
    ///
    /// The parse is synchronous here. On a large file it has to run in the
    /// background or reuse a tree kept in step with the edits (AR-4).
    pub fn enclosing_syntax_range(
        language: &str,
        text: &Rope,
        range: &Range<usize>,
    ) -> Option<Range<usize>> {
        let mut highlighter = SyntaxHighlighter::new(language);
        highlighter.update(None, text, None);
        let tree = highlighter.tree()?;
        let mut node = tree
            .root_node()
            .descendant_for_byte_range(range.start, range.end)?;
        loop {
            let candidate = node.byte_range();
            if candidate.start <= range.start && candidate.end >= range.end && candidate != *range {
                return Some(candidate);
            }
            node = node.parent()?;
        }
    }

    /// ED-2: "expand selection" and "shrink selection" for the single active
    /// selection. Shrinking replays the ranges that expanding went through.
    #[derive(Default)]
    pub struct SyntaxSelection {
        history: Vec<Range<usize>>,
    }

    impl SyntaxSelection {
        pub fn expand(
            &mut self,
            language: &str,
            state: &mut EditorState,
            cx: &mut Context<EditorState>,
        ) -> bool {
            let current = state.selected_range();
            let Some(larger) = enclosing_syntax_range(language, state.text(), &current) else {
                return false;
            };
            self.history.push(current);
            state.set_selected_range(larger, cx);
            true
        }

        pub fn shrink(&mut self, state: &mut EditorState, cx: &mut Context<EditorState>) -> bool {
            let Some(previous) = self.history.pop() else {
                return false;
            };
            state.set_selected_range(previous, cx);
            true
        }
    }

    /// ED-4: indentation for `file_name` from the text of one `.editorconfig`.
    ///
    /// A sketch: only `*`, `*.ext` and `*.{a,b}` sections; no `**`, no parent
    /// directories, no `root`. The other properties (`end_of_line`,
    /// `trim_trailing_whitespace`, `insert_final_newline`, `charset`) belong
    /// to our save path, not to the editor widget.
    pub fn tab_size_from_editorconfig(config: &str, file_name: &str) -> Option<TabSize> {
        let mut applies = false;
        let mut hard_tabs = None;
        let mut indent_size = None;
        let mut tab_width = None;
        for line in config.lines().map(str::trim) {
            if line.is_empty() || line.starts_with(['#', ';']) {
                continue;
            }
            if let Some(section) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
                applies = section_matches(section, file_name);
                continue;
            }
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            if !applies {
                continue;
            }
            let value = value.trim().to_ascii_lowercase();
            match key.trim().to_ascii_lowercase().as_str() {
                "indent_style" => hard_tabs = Some(value == "tab"),
                "indent_size" => indent_size = value.parse::<usize>().ok(),
                "tab_width" => tab_width = value.parse::<usize>().ok(),
                _ => {}
            }
        }
        if hard_tabs.is_none() && indent_size.is_none() && tab_width.is_none() {
            return None;
        }
        let hard_tabs = hard_tabs.unwrap_or(false);
        let tab_size = if hard_tabs {
            tab_width.or(indent_size)
        } else {
            indent_size.or(tab_width)
        };
        Some(TabSize {
            tab_size: tab_size.unwrap_or(TabSize::default().tab_size),
            hard_tabs,
        })
    }

    fn section_matches(section: &str, file_name: &str) -> bool {
        if section == "*" {
            return true;
        }
        let Some(extensions) = section.strip_prefix("*.") else {
            return section == file_name;
        };
        let extension = file_name.rsplit_once('.').map(|(_, extension)| extension);
        match extensions
            .strip_prefix('{')
            .and_then(|list| list.strip_suffix('}'))
        {
            Some(list) => list.split(',').any(|item| Some(item.trim()) == extension),
            None => Some(extensions) == extension,
        }
    }

    /// ED-5: saves the document to `path` when the editor loses focus, if it
    /// changed since the last save. The write runs off the main thread (AR-4).
    ///
    /// A sketch: write errors are dropped, and nothing guards against a save
    /// racing with an external change.
    pub fn autosave_on_blur(
        editor: &Entity<EditorState>,
        path: PathBuf,
        cx: &mut App,
    ) -> Subscription {
        let dirty = Rc::new(Cell::new(false));
        cx.subscribe(editor, move |editor, event: &InputEvent, cx| match event {
            InputEvent::Change => dirty.set(true),
            InputEvent::Blur if dirty.replace(false) => {
                // Cloning a rope is cheap: the text itself is shared.
                let text = editor.read(cx).text().clone();
                let path = path.clone();
                cx.background_spawn(async move {
                    std::fs::write(path, text.to_string()).ok();
                })
                .detach();
            }
            _ => {}
        })
    }

    /// ED-5: brings the editor to `disk_text` after an external change, as one
    /// undoable step that keeps the caret and the scroll position.
    ///
    /// The diff runs on the main thread here; on a large file it belongs to
    /// the background task that read the file (AR-4).
    pub fn reload_from_disk(
        state: &mut EditorState,
        disk_text: &str,
        window: &mut Window,
        cx: &mut Context<EditorState>,
    ) {
        let current = state.text().to_string();
        let edits = line_edits(&current, disk_text);
        apply_edits_as_one_step(state, edits, window, cx);
    }

    /// ED-6: LSP positions count UTF-16 code units; the editor counts chars.
    pub fn utf16_position_to_offset(text: &Rope, position: Position) -> usize {
        let row = position.line as usize;
        let line = text.slice_line(row).to_string();
        let mut units = 0;
        let mut column = line.len();
        for (index, ch) in line.char_indices() {
            if units >= position.character as usize {
                column = index;
                break;
            }
            units += ch.len_utf16();
        }
        text.line_start_offset(row) + column
    }

    /// ED-6: runs an external formatter: text to stdin, formatted text from
    /// stdout, killed after `timeout`. Blocking: call it from a background task.
    ///
    /// A sketch: the output is read after the process exits, which is only
    /// safe while it fits into the pipe buffer.
    pub fn run_formatter(
        program: &str,
        args: &[&str],
        input: &str,
        timeout: Duration,
    ) -> std::io::Result<String> {
        let mut child = Command::new(program)
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        if let Some(mut stdin) = child.stdin.take() {
            stdin.write_all(input.as_bytes())?;
        }
        let deadline = Instant::now() + timeout;
        let status = loop {
            if let Some(status) = child.try_wait()? {
                break status;
            }
            if Instant::now() >= deadline {
                child.kill()?;
                child.wait()?;
                return Err(std::io::Error::new(
                    std::io::ErrorKind::TimedOut,
                    "the formatter did not finish in time",
                ));
            }
            std::thread::sleep(Duration::from_millis(5));
        };
        if !status.success() {
            return Err(std::io::Error::other(format!(
                "formatter exited with {status}"
            )));
        }
        let mut output = String::new();
        if let Some(mut stdout) = child.stdout.take() {
            stdout.read_to_string(&mut output)?;
        }
        Ok(output)
    }
}

// ---------------------------------------------------------------------------
// ED-1. Highlighting through tree-sitter
// ---------------------------------------------------------------------------

/// ED-1: six of the nine languages are covered by the bundled grammars and
/// queries, including the injections HTML → JS, CSS and Markdown → code.
#[test]
fn ed_1_bundled_grammars_highlight_ts_js_json_css_html_and_markdown() {
    /// `(token, capture name)` pairs a language must produce.
    type Expected = &'static [(&'static str, &'static str)];
    let cases: [(&str, &str, Expected); 6] = [
        (
            "typescript",
            "const total: number = 1; // сумма\n",
            &[
                ("const", "keyword"),
                ("number", "type.builtin"),
                ("1", "number"),
                ("// сумма", "comment"),
            ],
        ),
        (
            "javascript",
            "export function f() { return 'x'; }\n",
            &[("return", "keyword"), ("'x'", "string"), ("f", "function")],
        ),
        (
            "json",
            "{\"a\": [1, true, \"x\"]}",
            &[("\"a\"", "property"), ("1", "number"), ("true", "boolean")],
        ),
        (
            "css",
            ".card { color: red; } /* c */",
            &[
                ("card", "property"),
                ("color", "property"),
                ("/* c */", "comment"),
            ],
        ),
        (
            "html",
            "<div class=\"a\"><script>let a = 1;</script><style>.a{color:red}</style></div>",
            &[
                ("div", "tag"),
                ("class", "attribute"),
                ("let", "keyword"),
                ("color", "property"),
            ],
        ),
        (
            "markdown",
            "# Title\n\nSome *em* text.\n\n```ts\nconst a = 1;\n```\n",
            &[("Title", "title"), ("em", "emphasis"), ("const", "keyword")],
        ),
    ];

    for (language, source, expected) in cases {
        let result = highlight(language, source);
        assert_eq!(result.language, language);
        assert!(!result.has_parse_error, "{language}: parse error");
        for (token, capture) in expected {
            assert!(
                result.has(token, capture),
                "{language}: {token:?} should be {capture}, got {:?}",
                result.of(token)
            );
            assert!(themed(capture), "{capture} has no colour in the theme");
        }
    }
}

/// ED-1 gap: the bundled `tsx` language uses the query of
/// tree-sitter-typescript alone. That query only adds TypeScript rules on top
/// of a JavaScript query, which is not there: types are coloured, while
/// keywords, strings, numbers, comments, calls and JSX are left as plain text.
/// Snapshot: `evidence/step-5-tsx-bundled.png`.
#[test]
fn ed_1_gap_bundled_tsx_leaves_keywords_strings_comments_and_jsx_unstyled() {
    let result = highlight("tsx", TSX_SAMPLE);
    assert_eq!(result.language, "tsx");
    assert!(
        !result.has_parse_error,
        "the TSX grammar itself parses the file"
    );

    // What the TypeScript-only query does colour.
    assert!(result.has("interface", "keyword"));
    assert!(result.has("CardProps", "type"));
    assert!(result.has("string", "type.builtin"));

    // What it leaves out.
    for token in [
        "import",
        "const",
        "return",
        "function",
        "'react'",
        "10",
        "useState",
        "section",
        "className",
    ] {
        let captures = result.of(token);
        assert!(captures.is_empty(), "{token:?} captured as {captures:?}");
    }
    assert!(
        result.captures.iter().all(|(_, name)| name != "comment"),
        "no comment capture at all"
    );
}

/// ED-1 gap: there is no `jsx` language. The JavaScript grammar parses JSX
/// without errors, attributes are captured as properties, but tag names only
/// get the scope-tracking captures `local.*`, which no theme colours.
/// Snapshot: `evidence/step-5-jsx-bundled.png`.
#[test]
fn ed_1_gap_bundled_javascript_parses_jsx_but_gives_tags_no_colour() {
    assert!(LanguageRegistry::singleton().language("jsx").is_none());

    let result = highlight("javascript", JSX_SAMPLE);
    assert_eq!(result.language, "javascript");
    assert!(!result.has_parse_error);
    assert!(result.has("return", "keyword"));
    assert!(result.has("className", "property"));

    for tag in ["ul", "Item", "footer"] {
        let captures = result.of(tag);
        assert!(
            captures.iter().all(|capture| capture.starts_with("local.")),
            "tag {tag:?} unexpectedly captured as {captures:?}"
        );
    }
    assert!(!themed("local.reference") && !themed("local.scope"));
}

/// ED-1 gap: `scss` is an alias of the CSS grammar, and CSS does not parse
/// SCSS: the sample is full of parse errors, `//` comments and `$variables`
/// are not recognised. Snapshot: `evidence/step-5-scss-bundled.png`.
#[test]
fn ed_1_gap_bundled_scss_is_the_css_grammar_and_fails_on_scss_syntax() {
    let config = LanguageRegistry::singleton()
        .language("scss")
        .expect("scss resolves to something");
    assert_eq!(config.name, "css");

    let result = highlight("scss", SCSS_SAMPLE);
    assert_eq!(result.language, "css");
    assert!(result.has_parse_error);
    assert!(
        result
            .captures
            .iter()
            .all(|(token, name)| !(token.starts_with("//") && name == "comment")),
        "the line comment is not a comment for the CSS grammar"
    );
    assert!(result.of("$primary").is_empty());
    assert!(result.of("$gap").is_empty());
}

/// ED-1 workaround: a TSX query built from the bundled TypeScript query plus
/// seven JSX rules, and the same rules added to JavaScript, registered through
/// `LanguageRegistry`. No fork. Snapshots: `evidence/step-5-tsx-registered.png`
/// and `evidence/step-5-jsx-registered.png`.
#[test]
fn ed_1_workaround_tsx_and_jsx_queries_registered_from_outside() {
    register_probe_languages();

    let tsx = highlight("probe-tsx", TSX_SAMPLE);
    assert_eq!(tsx.language, "probe-tsx", "the combined query compiles");
    assert!(!tsx.has_parse_error);
    for (token, capture) in [
        ("import", "keyword"),
        ("const", "keyword"),
        ("return", "keyword"),
        ("interface", "keyword"),
        ("'react'", "string"),
        ("10", "number"),
        ("CardProps", "type"),
        ("useState", "function"),
        ("section", "tag"),
        ("Header", "tag"),
        ("className", "attribute"),
        ("data-tone", "attribute"),
    ] {
        assert!(
            tsx.has(token, capture),
            "tsx: {token:?} should be {capture}, got {:?}",
            tsx.of(token)
        );
    }
    assert!(tsx.captures.iter().any(|(_, name)| name == "comment"));

    let jsx = highlight("probe-jsx", JSX_SAMPLE);
    assert_eq!(jsx.language, "probe-jsx");
    assert!(!jsx.has_parse_error);
    for (token, capture) in [
        ("ul", "tag"),
        ("Item", "tag"),
        ("footer", "tag"),
        ("className", "attribute"),
        ("aria-label", "attribute"),
        ("return", "keyword"),
    ] {
        assert!(
            jsx.has(token, capture),
            "jsx: {token:?} should be {capture}, got {:?}",
            jsx.of(token)
        );
    }
}

/// ED-1 open question, answered: tree-sitter-scss 1.0.0 (grammar ABI 14)
/// loads into tree-sitter 0.26.13 and registers through `LanguageRegistry`.
/// The CSS query of tree-sitter-css 0.23.2 compiles against it, so the SCSS
/// query can be layered on top. Snapshot: `evidence/step-5-scss-registered.png`.
#[test]
fn ed_1_workaround_tree_sitter_scss_registers_through_language_registry() {
    assert_eq!(tree_sitter_scss::language().abi_version(), 14);
    register_probe_languages();

    let result = highlight("probe-scss", SCSS_SAMPLE);
    assert_eq!(result.language, "probe-scss", "the combined query compiles");
    for (token, capture) in [
        (
            "// Переменные темы: строчный комментарий с кириллицей",
            "comment",
        ),
        ("@use", "keyword"),
        ("@each", "keyword.repeat"),
        ("@if", "keyword"),
        ("@include", "keyword.import"),
        ("rounded", "function"),
        ("darken", "function"),
        ("hover", "attribute"),
        ("color", "property"),
    ] {
        assert!(
            result.has(token, capture),
            "scss: {token:?} should be {capture}, got {:?}",
            result.of(token)
        );
        assert!(themed(capture), "{capture} has no colour in the theme");
    }
    assert!(
        result
            .of("$primary")
            .iter()
            .any(|capture| capture.starts_with("variable")),
        "variables are recognised: {:?}",
        result.of("$primary")
    );
}

/// ED-1 gap that stays after the workaround: the grammar of tree-sitter-scss
/// 1.0.0 (the newest on crates.io) does not know Sass maps, `@extend` of a
/// placeholder and interpolation inside a value. Around such a construct the
/// highlighting degrades until the parser recovers.
#[test]
fn ed_1_gap_tree_sitter_scss_1_0_0_rejects_maps_placeholder_extend_and_value_interpolation() {
    register_probe_languages();
    let has_error = |source: &str| highlight("probe-scss", source).has_parse_error;

    for source in [
        "$primary: #3366ff;\n.a { color: $primary; }",
        "@mixin rounded($radius: 4px) { border-radius: $radius; }",
        ".a { &:hover { color: red; } &__title { color: blue; } }",
        ".a { width: math.div(100%, 3); }",
        ".card--#{$name} { display: block; }",
        "@if $gap > 4px { .a { b: c; } } @else { .a { b: d; } }",
        "%muted { color: red; }",
        "// comment\n.a { b: c; }",
    ] {
        assert!(!has_error(source), "should parse: {source}");
    }

    for source in [
        "$breakpoints: (small: 480px, wide: 1200px);",
        ".a { @extend %muted; }",
        ".a { padding: 0 #{$gap}; }",
    ] {
        assert!(has_error(source), "known grammar limit: {source}");
    }
    assert!(highlight("probe-scss", SCSS_SAMPLE).has_parse_error);
}

// ---------------------------------------------------------------------------
// ED-2. Multi-cursor, column selection, syntax selection
// ---------------------------------------------------------------------------

/// ED-2: Cmd+Option+Down adds a cursor on the next line, typing goes to every
/// cursor, and one undo takes the whole multi-cursor edit back.
#[gpui_kit::test]
async fn ed_2_multicursor_by_keyboard_types_at_every_cursor_and_undoes_as_one_step(
    cx: &mut TestAppContext,
) {
    let probe = open_probe(cx, "typescript", "one\ntwo\nthree\n");
    probe.update(cx, |window, cx| {
        window.press("cmd-alt-down", cx);
        window.press("cmd-alt-down", cx);
        window.input("// ", cx);
        assert_eq!(value(&probe.editor, cx), "// one\n// two\n// three\n");

        window.press("cmd-z", cx);
        assert_eq!(value(&probe.editor, cx), "one\ntwo\nthree\n");
        window.press("cmd-shift-z", cx);
        assert_eq!(value(&probe.editor, cx), "// one\n// two\n// three\n");

        // Backspace also works at every cursor.
        window.press("backspace", cx);
        assert_eq!(value(&probe.editor, cx), "//one\n//two\n//three\n");
    });
}

/// ED-2: Option+click adds a cursor at the click, Escape goes back to one.
#[gpui_kit::test]
async fn ed_2_multicursor_option_click_adds_a_cursor_and_escape_collapses_them(
    cx: &mut TestAppContext,
) {
    let probe = open_probe(cx, "typescript", "abcdef\nabcdef\nabcdef\n");
    probe.update(cx, |window, cx| {
        let first = glyph_point(&probe.editor, 2, cx);
        window.pointer_down(first, MouseButton::Left, cx);
        window.pointer_up(first, MouseButton::Left, cx);
        assert_eq!(probe.editor.read(cx).cursor(), 2);

        let second = glyph_point(&probe.editor, 7 + 4, cx);
        window.change_modifiers(
            Modifiers {
                alt: true,
                ..Default::default()
            },
            cx,
        );
        window.pointer_down(second, MouseButton::Left, cx);
        window.pointer_up(second, MouseButton::Left, cx);
        window.change_modifiers(Modifiers::default(), cx);

        window.input("X", cx);
        assert_eq!(value(&probe.editor, cx), "abXcdef\nabcdXef\nabcdef\n");

        window.press("escape", cx);
        window.input("Z", cx);
        assert_eq!(value(&probe.editor, cx), "abXZcdef\nabcdXef\nabcdef\n");
    });
}

/// ED-2: column selection is Option+Shift+drag. It is a set of cursors, one
/// per row: a row shorter than the block is clipped to its end, typing
/// replaces the block in every row, one undo restores it. There is no
/// persistent block mode and no keyboard way to grow a block sideways.
#[gpui_kit::test]
async fn ed_2_column_selection_by_option_shift_drag_selects_a_block_of_rows(
    cx: &mut TestAppContext,
) {
    let source = "abcdef\nab\nabcdef\nabcdef\n";
    let probe = open_probe(cx, "typescript", source);
    probe.update(cx, |window, cx| {
        let from = glyph_point(&probe.editor, 1, cx); // row 0, column 1
        let to = glyph_point(&probe.editor, 10 + 4, cx); // row 2, column 4
        let middle = point((from.x + to.x) / 2., (from.y + to.y) / 2.);

        window.change_modifiers(
            Modifiers {
                alt: true,
                shift: true,
                ..Default::default()
            },
            cx,
        );
        window.pointer_down(from, MouseButton::Left, cx);
        window.pointer_move(middle, Some(MouseButton::Left), cx);
        window.pointer_move(to, Some(MouseButton::Left), cx);
        window.pointer_up(to, MouseButton::Left, cx);
        window.change_modifiers(Modifiers::default(), cx);

        assert_eq!(probe.editor.read(cx).selected_value(), "bcd");
        window.input("_", cx);
        assert_eq!(value(&probe.editor, cx), "a_ef\na_\na_ef\nabcdef\n");
        window.press("cmd-z", cx);
        assert_eq!(value(&probe.editor, cx), source);
    });
}

/// ED-2: cursors can be added from code with `add_selection`. This is what a
/// "select next occurrence" command of ours would build on.
///
/// Gap: only the ACTIVE selection can be read back. `selected_range` covers
/// one selection and there is no accessor for the rest, so outside code
/// cannot inspect or transform a multi-cursor state it did not create.
#[gpui_kit::test]
async fn ed_2_gap_add_selection_works_but_only_the_active_selection_is_readable(
    cx: &mut TestAppContext,
) {
    let probe = open_probe(cx, "typescript", "foo bar foo baz foo\n");
    probe.update(cx, |window, cx| {
        probe.editor.update(cx, |state, cx| {
            state.set_selected_range(0..3, cx);
            state.add_selection(8..11, cx);
            state.add_selection(16..19, cx);
        });
        let state = probe.editor.read(cx);
        assert_eq!(state.selected_range().len(), 3, "one range, not three");
        assert_eq!(state.selected_value(), "foo");

        window.input("qux", cx);
        assert_eq!(value(&probe.editor, cx), "qux bar qux baz qux\n");
    });
}

/// ED-2 gap: nothing in the application's action list expands or shrinks the
/// selection by syntax, selects the next occurrence or toggles a column mode.
#[gpui_kit::test]
async fn ed_2_gap_no_action_for_syntax_selection_next_occurrence_or_column_mode(
    cx: &mut TestAppContext,
) {
    let _probe = open_probe(cx, "typescript", "const a = 1;\n");
    cx.read(|cx| {
        // The editor's actions live in the `input` namespace.
        let names: Vec<_> = action_names(cx)
            .into_iter()
            .filter(|name| name.starts_with("input::"))
            .collect();
        assert!(names.len() > 40, "the editor registers its actions");
        // Control: the multi-cursor actions are there under these names.
        assert!(names.contains(&"input::addcursorabove".to_string()));
        assert!(names.contains(&"input::addcursorbelow".to_string()));

        for word in [
            "syntax",
            "expand",
            "shrink",
            "larger",
            "smaller",
            "enclosing",
            "occurrence",
            "selectnext",
            "column",
            "block",
        ] {
            let found: Vec<_> = names.iter().filter(|name| name.contains(word)).collect();
            assert!(
                found.is_empty(),
                "unexpected actions for {word:?}: {found:?}"
            );
        }
    });
}

/// ED-2 workaround: expand and shrink the selection by syntax with a parse of
/// our own (`SyntaxHighlighter` is public) and `set_selected_range`.
/// Works for one selection; with several cursors it cannot, see the gap above.
#[gpui_kit::test]
async fn ed_2_workaround_expand_and_shrink_selection_by_syntax_with_a_separate_parse(
    cx: &mut TestAppContext,
) {
    let source = "function total(цена: number): number {\n  return цена + 1;\n}\n";
    let probe = open_probe(cx, "typescript", source);
    probe.update(cx, |_, cx| {
        let caret = source.rfind("цена").unwrap() + "це".len();
        let mut selection = sketch::SyntaxSelection::default();
        let mut steps = Vec::new();
        probe.editor.update(cx, |state, cx| {
            state.set_selected_range(caret..caret, cx);
            while selection.expand("typescript", state, cx) {
                steps.push(state.selected_value().to_string());
            }
        });
        assert_eq!(
            steps,
            [
                "цена",
                "цена + 1",
                "return цена + 1;",
                "{\n  return цена + 1;\n}",
                "function total(цена: number): number {\n  return цена + 1;\n}",
                source,
            ]
        );

        probe.editor.update(cx, |state, cx| {
            assert!(selection.shrink(state, cx));
            assert!(selection.shrink(state, cx));
            assert_eq!(state.selected_value(), "{\n  return цена + 1;\n}");
            while selection.shrink(state, cx) {}
            assert_eq!(state.selected_range(), caret..caret);
        });
    });
}

// ---------------------------------------------------------------------------
// ED-3. Undo, redo, search and replace
// ---------------------------------------------------------------------------

/// ED-3: undo and redo work from the keyboard; a run of typed characters is
/// one step, and moving the caret starts a new one.
#[gpui_kit::test]
async fn ed_3_undo_and_redo_by_keys_with_typing_coalesced_into_steps(cx: &mut TestAppContext) {
    let probe = open_probe(cx, "typescript", "");
    probe.update(cx, |window, cx| {
        window.input("let", cx);
        window.press("left", cx);
        window.press("right", cx);
        window.input(" x", cx);
        assert_eq!(value(&probe.editor, cx), "let x");

        window.press("cmd-z", cx);
        assert_eq!(value(&probe.editor, cx), "let");
        window.press("cmd-z", cx);
        assert_eq!(value(&probe.editor, cx), "");
        window.press("cmd-z", cx);
        assert_eq!(value(&probe.editor, cx), "", "nothing left to undo");

        window.press("cmd-shift-z", cx);
        window.press("cmd-shift-z", cx);
        assert_eq!(value(&probe.editor, cx), "let x");
    });
}

/// ED-3: `EditorState` has no public `undo()` or `redo()`. From code they are
/// reachable only as the actions `Undo` and `Redo` dispatched to the focused
/// editor, which is enough for a menu item or a toolbar button of ours.
#[gpui_kit::test]
async fn ed_3_undo_from_code_is_reachable_by_dispatching_the_action(cx: &mut TestAppContext) {
    let probe = open_probe(cx, "typescript", "");
    probe.update(cx, |window, cx| {
        window.input("abc", cx);
        window.dispatch_action(Box::new(Undo), cx);
    });
    cx.run_until_parked();
    assert_eq!(probe.text(cx), "");
}

/// ED-3: literal search and replace work, through the API a custom panel
/// would use and through the built-in panel (Cmd+F opens it, Escape closes
/// it). "Replace all" is one undo step.
#[gpui_kit::test]
async fn ed_3_literal_search_and_replace_all_work_and_replace_all_is_one_undo_step(
    cx: &mut TestAppContext,
) {
    let source = "foo Foo food\nbar foo\n";
    let probe = open_probe(cx, "typescript", source);
    probe.update(cx, |window, cx| {
        probe.editor.update(cx, |state, cx| {
            state.set_search_query("foo", false, cx);
            let matcher = &state.search_session().matcher;
            assert_eq!(*matcher.matched_ranges(), [0..3, 8..11, 17..20]);
            assert_eq!(state.next_search_match(cx), Some(8..11));
            assert_eq!(state.next_search_match(cx), Some(17..20));
            assert_eq!(state.next_search_match(cx), Some(0..3), "wraps around");
            assert_eq!(state.previous_search_match(cx), Some(17..20));

            // ASCII case folding is the default of the built-in panel.
            state.set_search_query("foo", true, cx);
            assert_eq!(state.search_session().matcher.len(), 4);

            assert_eq!(state.replace_all_search_matches("x", window, cx), 4);
        });
        assert_eq!(value(&probe.editor, cx), "x x xd\nbar x\n");
        window.press("cmd-z", cx);
        assert_eq!(value(&probe.editor, cx), source);

        probe.editor.update(cx, |state, cx| state.close_search(cx));
        window.press("cmd-f", cx);
        assert!(probe.editor.read(cx).search_session().open);
        window.press("escape", cx);
        assert!(!probe.editor.read(cx).search_session().open);
    });
}

/// ED-3 gap: the search is literal (Aho-Corasick). A regular expression is
/// searched as plain text, and there is no "whole word" option: `foo` matches
/// inside `food`.
#[gpui_kit::test]
async fn ed_3_gap_search_has_no_regex_and_no_whole_word_mode(cx: &mut TestAppContext) {
    let probe = open_probe(cx, "typescript", "foo fooo fo+ food\n");
    probe.update(cx, |_, cx| {
        probe.editor.update(cx, |state, cx| {
            state.set_search_query("fo+", false, cx);
            let literal = 9..12;
            assert_eq!(
                *state.search_session().matcher.matched_ranges(),
                [literal],
                "only the literal text `fo+`"
            );
            state.set_search_query(r"\bfoo\b", false, cx);
            assert!(state.search_session().matcher.is_empty());
            state.set_search_query("foo", false, cx);
            assert_eq!(state.search_session().matcher.len(), 3, "`food` included");
        });
    });
}

/// ED-3 open question, answered: case-insensitive search folds ASCII only.
/// With Cyrillic text it finds the exact-case occurrence alone.
#[gpui_kit::test]
async fn ed_3_gap_case_insensitive_search_does_not_fold_cyrillic(cx: &mut TestAppContext) {
    let source = "Привет привет ПРИВЕТ hello Hello";
    let probe = open_probe(cx, "typescript", source);
    probe.update(cx, |_, cx| {
        probe.editor.update(cx, |state, cx| {
            state.set_search_query("привет", true, cx);
            let start = source.find("привет").unwrap();
            let lower_case_word = start..start + "привет".len();
            assert_eq!(
                *state.search_session().matcher.matched_ranges(),
                [lower_case_word],
                "one of three: only the lower-case word"
            );
            state.set_search_query("hello", true, cx);
            assert_eq!(state.search_session().matcher.len(), 2, "ASCII does fold");
        });
    });
}

/// ED-3 workaround: regex search of our own. Matches come from the `regex`
/// crate, are shown with a range-decoration collection (it follows edits by
/// itself), and "replace all" with capture groups goes in as one undo step
/// that keeps the caret. The built-in panel is switched off with
/// `set_searchable(false)` so Cmd+F reaches our handler.
#[gpui_kit::test]
async fn ed_3_workaround_regex_search_with_decorations_and_one_step_replace_all(
    cx: &mut TestAppContext,
) {
    let source = "Привет, мир!\nlet цена1 = 10;\nlet цена2 = 20;\nпривет ПРИВЕТ\n";
    let probe = open_probe(cx, "typescript", source);
    probe.update(cx, |window, cx| {
        // Unicode-aware case folding and a real regular expression.
        let greetings = sketch::regex_matches(source, "привет", true).unwrap();
        assert_eq!(greetings.len(), 3);
        let prices = sketch::regex_matches(source, r"цена\d+", false).unwrap();
        assert_eq!(prices.len(), 2);
        assert!(sketch::regex_matches(source, "(", false).is_err());

        // Highlight the matches; the collection tracks later edits.
        let decorations = probe.editor.update(cx, |state, cx| {
            state.set_searchable(false, cx);
            state.create_range_decorations_collection(
                prices.iter().cloned().map(RangeDecoration::new).collect(),
                cx,
            )
        });
        assert_eq!(decorations.get_ranges(cx), prices);
        probe
            .editor
            .update(cx, |state, cx| state.set_selected_range(0..0, cx));
        window.input("// ", cx);
        let shifted: Vec<_> = prices.iter().map(|r| r.start + 3..r.end + 3).collect();
        assert_eq!(decorations.get_ranges(cx), shifted);
        window.press("cmd-z", cx);
        assert_eq!(decorations.get_ranges(cx), prices);

        // Cmd+F no longer opens the built-in panel.
        window.press("cmd-f", cx);
        assert!(!probe.editor.read(cx).search_session().open);

        // Replace all, with a capture group, as one undo step.
        let caret = source.find("привет ПРИВЕТ").unwrap();
        probe.editor.update(cx, |state, cx| {
            state.set_selected_range(caret..caret, cx);
            let text = state.text().to_string();
            let edits = sketch::regex_replacements(&text, r"цена(\d+)", false, "price_$1").unwrap();
            sketch::apply_edits_as_one_step(state, edits, window, cx);
        });
        let replaced = "Привет, мир!\nlet price_1 = 10;\nlet price_2 = 20;\nпривет ПРИВЕТ\n";
        assert_eq!(value(&probe.editor, cx), replaced);
        assert_eq!(
            probe.editor.read(cx).cursor(),
            replaced.find("привет ПРИВЕТ").unwrap(),
            "the caret stays on its text"
        );

        // Side effect of the one-replacement trick: decorations inside the
        // rewritten span are stretched over all of it, so they must be set anew.
        let span = replaced.find("price_1").unwrap()..replaced.find(" = 20").unwrap();
        assert_eq!(
            decorations.get_ranges(cx),
            [span.clone(), span],
            "both marks now cover the whole rewritten span"
        );
        let found = sketch::regex_matches(replaced, r"price_\d+", false).unwrap();
        decorations.set(
            found.iter().cloned().map(RangeDecoration::new).collect(),
            cx,
        );
        assert_eq!(decorations.get_ranges(cx), found);

        window.press("cmd-z", cx);
        assert_eq!(
            value(&probe.editor, cx),
            source,
            "one undo takes it all back"
        );
    });
}

/// ED-3 and ED-6 open question, answered: `apply_lsp_edits` with several
/// edits records one undo step PER EDIT, leaves the caret at the end of the
/// last applied edit and scrolls there.
#[gpui_kit::test]
async fn ed_3_apply_lsp_edits_makes_one_undo_step_per_edit_and_moves_caret_and_scroll(
    cx: &mut TestAppContext,
) {
    let probe = open_probe(cx, "typescript", &long_source());
    probe.update(cx, |window, cx| {
        probe.editor.update(cx, |state, cx| {
            let offset = state.text().to_string().find("value150").unwrap();
            state.set_selected_range(offset..offset, cx);
        });
        window.render_frame(cx);
        window.render_frame(cx);
        let caret_before = probe.editor.read(cx).cursor_position();
        let scroll_before = probe.editor.read(cx).scroll_offset();
        assert_eq!(caret_before, Position::new(150, 6));
        assert!(
            scroll_before.y < px(-1000.),
            "scrolled down: {scroll_before:?}"
        );

        // Bottom to top, the order that keeps earlier positions valid.
        let edits = vec![
            lsp_edit((290, 6), (290, 14), "renamedC"),
            lsp_edit((10, 6), (10, 13), "renamedB"),
            lsp_edit((2, 6), (2, 12), "renamedA"),
        ];
        probe
            .editor
            .update(cx, |state, cx| state.apply_lsp_edits(&edits, window, cx));
        window.render_frame(cx);
        window.render_frame(cx);

        let has = |name: &str, cx: &App| value(&probe.editor, cx).contains(name);
        assert!(has("renamedA", cx) && has("renamedB", cx) && has("renamedC", cx));
        let state = probe.editor.read(cx);
        assert_eq!(state.cursor_position(), Position::new(2, 14), "caret moved");
        assert_eq!(state.scroll_offset().y, px(0.), "view jumped to the top");

        // Three edits, three undo steps.
        window.press("cmd-z", cx);
        assert!(!has("renamedA", cx) && has("renamedB", cx) && has("renamedC", cx));
        window.press("cmd-z", cx);
        assert!(!has("renamedB", cx) && has("renamedC", cx));
        window.press("cmd-z", cx);
        assert!(!has("renamedC", cx));
        assert_eq!(probe.editor.read(cx).cursor_position(), caret_before);
    });
}

/// ED-6: `apply_lsp_edits` applies each edit to the text already changed by
/// the previous ones. LSP ranges all refer to the original document, so edits
/// passed top to bottom land in the wrong place. Bottom to top is correct.
#[gpui_kit::test]
async fn ed_3_apply_lsp_edits_is_sequential_so_ascending_edits_corrupt_the_text(
    cx: &mut TestAppContext,
) {
    let probe = open_probe(cx, "typescript", "aaa bbb ccc\n");
    probe.update(cx, |window, cx| {
        let first = lsp_edit((0, 0), (0, 3), "A");
        let second = lsp_edit((0, 8), (0, 11), "C");

        let ascending = vec![first.clone(), second.clone()];
        probe.editor.update(cx, |state, cx| {
            state.apply_lsp_edits(&ascending, window, cx)
        });
        assert_eq!(value(&probe.editor, cx), "A bbb ccC\n", "not `A bbb C`");

        reset(&probe.editor, "aaa bbb ccc\n", 0, window, cx);
        let descending = vec![second, first];
        probe.editor.update(cx, |state, cx| {
            state.apply_lsp_edits(&descending, window, cx)
        });
        assert_eq!(value(&probe.editor, cx), "A bbb C\n");
    });
}

/// ED-6 and ED-7: `apply_lsp_edits` reads `Position::character` as a count of
/// characters, while LSP counts UTF-16 code units. After an emoji the two
/// differ, so server positions must be converted before they reach the editor.
#[gpui_kit::test]
async fn ed_3_apply_lsp_edits_counts_columns_in_chars_not_utf16_units(cx: &mut TestAppContext) {
    let probe = open_probe(cx, "typescript", "a👋b c\n");
    probe.update(cx, |window, cx| {
        // `b` is character 2, but UTF-16 unit 3 (the emoji takes two units).
        let edits = vec![lsp_edit((0, 2), (0, 3), "X")];
        probe
            .editor
            .update(cx, |state, cx| state.apply_lsp_edits(&edits, window, cx));
        assert_eq!(value(&probe.editor, cx), "a👋X c\n");

        let state = probe.editor.read(cx);
        let after_emoji = "a👋".len();
        assert_eq!(
            state.text().offset_to_position(after_emoji),
            Position::new(0, 2)
        );
        assert_eq!(
            sketch::utf16_position_to_offset(state.text(), Position::new(0, 3)),
            after_emoji
        );
    });
}

/// ED-3, ED-5, ED-6 workaround: many edits as ONE undo step that keeps the
/// caret and the scroll position, by rebuilding the span between the first
/// and the last edit and replacing it once. This is the building block for
/// "replace all", formatting and reload.
#[gpui_kit::test]
async fn ed_3_workaround_many_edits_as_one_undo_step_keeping_caret_and_scroll(
    cx: &mut TestAppContext,
) {
    let source = long_source();
    let probe = open_probe(cx, "typescript", &source);
    probe.update(cx, |window, cx| {
        probe.editor.update(cx, |state, cx| {
            let offset = state.text().to_string().find("value150").unwrap();
            state.set_selected_range(offset..offset, cx);
        });
        window.render_frame(cx);
        window.render_frame(cx);
        let scroll_before = probe.editor.read(cx).scroll_offset();

        let range_of = |name: &str| {
            let start = source.find(name).unwrap();
            start..start + name.len()
        };
        // In no particular order, all against the original text.
        let edits = vec![
            (range_of("value10 "), "renamedB ".to_string()),
            (range_of("value290"), "renamedC".to_string()),
            (range_of("value2 "), "a ".to_string()),
        ];
        probe.editor.update(cx, |state, cx| {
            sketch::apply_edits_as_one_step(state, edits, window, cx);
        });
        window.render_frame(cx);
        window.render_frame(cx);

        let expected = source
            .replace("value2 ", "a ")
            .replace("value10 ", "renamedB ")
            .replace("value290", "renamedC");
        assert_eq!(value(&probe.editor, cx), expected);
        let state = probe.editor.read(cx);
        assert_eq!(state.cursor_position(), Position::new(150, 6));
        assert_eq!(state.cursor(), expected.find("value150").unwrap());
        assert_eq!(state.scroll_offset(), scroll_before);

        window.press("cmd-z", cx);
        assert_eq!(value(&probe.editor, cx), source, "one undo step");
        window.press("cmd-shift-z", cx);
        assert_eq!(value(&probe.editor, cx), expected);
    });
}

// ---------------------------------------------------------------------------
// ED-4. Folding, line numbers, indentation
// ---------------------------------------------------------------------------

/// ED-4: fold candidates come from the syntax tree; folding hides the lines
/// inside a block; `fold_all` and `unfold_all` work.
#[gpui_kit::test]
async fn ed_4_folding_takes_candidates_from_the_syntax_tree_and_hides_lines(
    cx: &mut TestAppContext,
) {
    let source = "function a() {\n  if (x) {\n    y();\n  }\n}\nconst o = {\n  k: 1,\n};\n";
    let probe = open_probe(cx, "typescript", source);
    probe.update(cx, |window, cx| {
        let candidates: Vec<_> = probe
            .editor
            .read(cx)
            .fold_candidates()
            .iter()
            .map(|fold| (fold.start_line, fold.end_line))
            .collect();
        assert_eq!(candidates, [(0, 4), (1, 3), (5, 7)]);
        let rows_unfolded = probe.editor.read(cx).display_map().display_row_count();

        assert!(
            probe
                .editor
                .update(cx, |state, cx| state.set_folded(0, true, cx))
        );
        window.render_frame(cx);
        let state = probe.editor.read(cx);
        let map = state.display_map();
        assert!(map.is_folded_at(0));
        assert!(map.is_buffer_line_hidden(1) && map.is_buffer_line_hidden(3));
        assert!(!map.is_buffer_line_hidden(0) && !map.is_buffer_line_hidden(5));
        assert!(map.display_row_count() < rows_unfolded);
        assert_eq!(
            value(&probe.editor, cx),
            source,
            "folding does not touch the text"
        );

        // A line that starts no block cannot be folded.
        assert!(
            !probe
                .editor
                .update(cx, |state, cx| state.set_folded(2, true, cx))
        );

        probe.editor.update(cx, |state, cx| state.unfold_all(cx));
        assert!(
            probe
                .editor
                .read(cx)
                .display_map()
                .folded_ranges()
                .is_empty()
        );
        probe.editor.update(cx, |state, cx| state.fold_all(cx));
        assert!(
            !probe
                .editor
                .read(cx)
                .display_map()
                .folded_ranges()
                .is_empty()
        );
        probe.editor.update(cx, |state, cx| state.unfold_all(cx));
        window.render_frame(cx);
        assert_eq!(
            probe.editor.read(cx).display_map().display_row_count(),
            rows_unfolded
        );
    });
}

/// ED-4 gap: folding has no actions and no key bindings: it is the gutter
/// icon or the API. Commands "fold", "unfold", "fold all" are ours to add on
/// top of `set_folded`, `fold_all`, `unfold_all`.
#[gpui_kit::test]
async fn ed_4_gap_folding_has_no_actions_or_key_bindings(cx: &mut TestAppContext) {
    let _probe = open_probe(cx, "typescript", "function a() {\n  b();\n}\n");
    cx.read(|cx| {
        let folding: Vec<_> = action_names(cx)
            .into_iter()
            .filter(|name| name.contains("fold"))
            .collect();
        assert!(
            folding.is_empty(),
            "unexpected folding actions: {folding:?}"
        );
    });
}

/// ED-4: line numbers take a gutter to the left of the text and can be
/// switched at run time.
#[gpui_kit::test]
async fn ed_4_line_numbers_reserve_a_gutter_and_can_be_switched_off(cx: &mut TestAppContext) {
    let probe = open_probe(cx, "typescript", "a\nb\nc\n");
    probe.update(cx, |window, cx| {
        let with_numbers = glyph_point(&probe.editor, 0, cx).x;
        probe
            .editor
            .update(cx, |state, cx| state.set_line_number(false, window, cx));
        window.render_frame(cx);
        window.render_frame(cx);
        let without_numbers = glyph_point(&probe.editor, 0, cx).x;
        assert!(
            with_numbers > without_numbers + px(10.),
            "text starts at {with_numbers:?} with numbers, {without_numbers:?} without"
        );
    });
}

/// ED-4: indentation is `TabSize { tab_size, hard_tabs }`. The default is two
/// spaces; `set_tab_size` changes what Tab inserts and what Enter indents
/// with, at run time.
#[gpui_kit::test]
async fn ed_4_tab_size_defaults_to_two_spaces_and_set_tab_size_drives_tab_and_enter(
    cx: &mut TestAppContext,
) {
    let probe = open_probe(cx, "typescript", "");
    probe.update(cx, |window, cx| {
        window.press("tab", cx);
        assert_eq!(value(&probe.editor, cx), "  ");

        reset(&probe.editor, "", 0, window, cx);
        probe.editor.update(cx, |state, cx| {
            state.set_tab_size(
                TabSize {
                    tab_size: 4,
                    hard_tabs: false,
                },
                cx,
            )
        });
        window.press("tab", cx);
        assert_eq!(value(&probe.editor, cx), "    ");

        let block = "if (a) {";
        reset(&probe.editor, block, block.len(), window, cx);
        window.press("enter", cx);
        window.input("x", cx);
        assert_eq!(value(&probe.editor, cx), "if (a) {\n    x");

        reset(&probe.editor, block, block.len(), window, cx);
        probe.editor.update(cx, |state, cx| {
            state.set_tab_size(
                TabSize {
                    tab_size: 8,
                    hard_tabs: true,
                },
                cx,
            )
        });
        window.press("enter", cx);
        window.input("x", cx);
        assert_eq!(value(&probe.editor, cx), "if (a) {\n\tx");
    });
}

/// ED-4 gap: nothing reads `.editorconfig`. A file opened by the prototype
/// next to a config asking for tabs still indents with the default two spaces.
#[gpui_kit::test]
async fn ed_4_gap_editorconfig_next_to_the_file_is_ignored(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join(".editorconfig"),
        "root = true\n[*]\nindent_style = tab\n",
    )
    .unwrap();
    let path = dir.path().join("a.ts");
    std::fs::write(&path, "").unwrap();

    let (handle, panel) = cx.update(|cx| {
        gpui_kit::init(cx);
        gpui_kit::open_window(WindowOptions::default(), cx, |window, cx| {
            cx.new(|cx| EditorPanel::new(path, String::new(), window, cx))
        })
        .expect("open the editor panel")
    });
    cx.update_window(handle, |_, window, cx| {
        window.activate_window();
        window.render_frame(cx);
        let focus = panel.focus_handle(cx);
        window.focus(&focus, cx);
        window.render_frame(cx);
        window.press("tab", cx);
        assert_eq!(panel.read(cx).text(cx), "  ");
    })
    .unwrap();
}

/// ED-4 workaround: read `.editorconfig` ourselves and pass the result to
/// `set_tab_size`. The editor needs nothing else for indentation.
#[gpui_kit::test]
async fn ed_4_workaround_editorconfig_parsed_outside_drives_set_tab_size(cx: &mut TestAppContext) {
    let config = "\
# comment
root = true

[*]
indent_style = space
indent_size = 4

[*.{ts,tsx}]
indent_size = 2

[Makefile]
indent_style = tab
tab_width = 8
";
    let tab = |file: &str| {
        sketch::tab_size_from_editorconfig(config, file).map(|tab| (tab.tab_size, tab.hard_tabs))
    };
    assert_eq!(tab("main.rs"), Some((4, false)));
    assert_eq!(tab("App.tsx"), Some((2, false)));
    assert_eq!(tab("Makefile"), Some((8, true)));
    assert!(sketch::tab_size_from_editorconfig("[*.md]\nindent_size = 3\n", "a.ts").is_none());

    let probe = open_probe(cx, "typescript", "");
    probe.update(cx, |window, cx| {
        let from_config = sketch::tab_size_from_editorconfig(config, "main.rs").unwrap();
        probe
            .editor
            .update(cx, |state, cx| state.set_tab_size(from_config, cx));
        window.press("tab", cx);
        assert_eq!(value(&probe.editor, cx), "    ");

        reset(&probe.editor, "", 0, window, cx);
        let makefile = sketch::tab_size_from_editorconfig(config, "Makefile").unwrap();
        probe
            .editor
            .update(cx, |state, cx| state.set_tab_size(makefile, cx));
        window.press("tab", cx);
        assert_eq!(value(&probe.editor, cx), "\t");
    });
}

// ---------------------------------------------------------------------------
// ED-5. Autosave and external changes
// ---------------------------------------------------------------------------

type EventLog = Rc<RefCell<Vec<&'static str>>>;

fn record_events(
    editor: &Entity<EditorState>,
    cx: &mut TestAppContext,
) -> (EventLog, Subscription) {
    let log = EventLog::default();
    let subscription = cx.update(|cx| {
        let log = log.clone();
        cx.subscribe(editor, move |_, event: &InputEvent, _| {
            log.borrow_mut().push(match event {
                InputEvent::Change => "change",
                InputEvent::Focus => "focus",
                InputEvent::Blur => "blur",
                InputEvent::PressEnter { .. } => "enter",
            });
        })
    });
    (log, subscription)
}

fn deactivate_window(probe: &ProbeWindow, cx: &mut TestAppContext) {
    let mut window_cx = VisualTestContext::from_window(probe.handle, cx);
    window_cx.deactivate_window();
    window_cx.update(|window, cx| window.render_frame(cx));
    window_cx.run_until_parked();
}

/// ED-5: the editor is a text widget. It knows nothing about files and has no
/// "modified" flag; what it gives a document layer of ours are the events
/// `Change`, `Blur` and `Focus`. `Blur` comes both when focus moves to another
/// element and when the whole window is deactivated.
#[gpui_kit::test]
async fn ed_5_editor_reports_change_blur_and_focus_including_window_deactivation(
    cx: &mut TestAppContext,
) {
    let probe = open_probe(cx, "typescript", "");
    let (log, _subscription) = record_events(&probe.editor, cx);

    probe.update(cx, |window, cx| window.input("a", cx));
    cx.run_until_parked();
    assert_eq!(*log.borrow(), ["change"]);

    probe.update(cx, |window, cx| {
        window.focus(&probe.other, cx);
        window.render_frame(cx);
    });
    cx.run_until_parked();
    assert_eq!(*log.borrow(), ["change", "blur"]);

    probe.update(cx, |window, cx| {
        probe.editor.update(cx, |state, cx| state.focus(window, cx));
        window.render_frame(cx);
    });
    cx.run_until_parked();
    assert_eq!(*log.borrow(), ["change", "blur", "focus"]);

    // The user switches to another application.
    deactivate_window(&probe, cx);
    assert_eq!(*log.borrow(), ["change", "blur", "focus", "blur"]);
}

/// ED-5: `Blur` also fires when the editor's own search panel takes focus.
/// An autosave on blur therefore saves on Cmd+F too: harmless, but the rule
/// "save on focus loss" is not the same as "save when leaving the tab".
#[gpui_kit::test]
async fn ed_5_blur_also_fires_when_the_built_in_search_panel_opens(cx: &mut TestAppContext) {
    let probe = open_probe(cx, "typescript", "abc");
    let (log, _subscription) = record_events(&probe.editor, cx);
    probe.update(cx, |window, cx| {
        window.press("cmd-f", cx);
        window.render_frame(cx);
    });
    cx.run_until_parked();
    assert_eq!(*log.borrow(), ["blur"]);
}

/// ED-5 workaround: autosave on `InputEvent::Blur`, written in the
/// background, only when the text changed since the last save.
#[gpui_kit::test]
async fn ed_5_workaround_autosave_on_blur_writes_the_file_in_the_background(
    cx: &mut TestAppContext,
) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("note.ts");
    std::fs::write(&path, "old").unwrap();

    let probe = open_probe(cx, "typescript", "old");
    let _autosave = cx.update(|cx| sketch::autosave_on_blur(&probe.editor, path.clone(), cx));
    let blur = |cx: &mut TestAppContext| {
        probe.update(cx, |window, cx| {
            window.focus(&probe.other, cx);
            window.render_frame(cx);
        });
        cx.run_until_parked();
    };
    let focus = |cx: &mut TestAppContext| {
        probe.update(cx, |window, cx| {
            probe.editor.update(cx, |state, cx| state.focus(window, cx));
            window.render_frame(cx);
        });
        cx.run_until_parked();
    };

    // Nothing changed: losing focus must not touch the file.
    std::fs::write(&path, "changed outside").unwrap();
    blur(cx);
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "changed outside");

    focus(cx);
    probe.update(cx, |window, cx| {
        probe
            .editor
            .update(cx, |state, cx| state.set_selected_range(3..3, cx));
        window.input(" + новое 👋", cx);
    });
    cx.run_until_parked();
    assert_eq!(
        std::fs::read_to_string(&path).unwrap(),
        "changed outside",
        "typing alone does not save"
    );
    blur(cx);
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "old + новое 👋");

    // Deactivating the window saves as well.
    focus(cx);
    probe.update(cx, |window, cx| window.input("!", cx));
    deactivate_window(&probe, cx);
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "old + новое 👋!");
}

/// ED-5: why a reload cannot simply call `set_value`: it clears the undo
/// history and resets the caret and the scroll position.
#[gpui_kit::test]
async fn ed_5_set_value_drops_undo_history_caret_and_scroll(cx: &mut TestAppContext) {
    let source = long_source();
    let probe = open_probe(cx, "typescript", &source);
    probe.update(cx, |window, cx| {
        probe.editor.update(cx, |state, cx| {
            let offset = state.text().to_string().find("value150").unwrap();
            state.set_selected_range(offset..offset, cx);
        });
        window.input("X", cx);
        window.render_frame(cx);
        window.render_frame(cx);
        assert!(probe.editor.read(cx).scroll_offset().y < px(-1000.));

        let edited = value(&probe.editor, cx);
        probe
            .editor
            .update(cx, |state, cx| state.set_value(edited.clone(), window, cx));
        window.render_frame(cx);
        window.render_frame(cx);
        let state = probe.editor.read(cx);
        assert_eq!(state.cursor(), 0);
        assert_eq!(state.scroll_offset().y, px(0.));

        probe.editor.update(cx, |state, cx| state.focus(window, cx));
        window.press("cmd-z", cx);
        assert_eq!(
            value(&probe.editor, cx),
            edited,
            "the typed X can no longer be undone"
        );
    });
}

/// ED-5 workaround: pick up an external change without losing the caret, the
/// scroll position or the undo history: read the file in the background,
/// reduce the difference to one replacement and apply it as one undo step.
#[gpui_kit::test]
async fn ed_5_workaround_reload_of_an_external_change_keeps_caret_scroll_and_undo(
    cx: &mut TestAppContext,
) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("big.ts");
    let source = long_source();
    std::fs::write(&path, &source).unwrap();

    let probe = open_probe(cx, "typescript", &source);
    probe.update(cx, |window, cx| {
        probe.editor.update(cx, |state, cx| {
            let offset = state.text().to_string().find("value150").unwrap();
            state.set_selected_range(offset..offset, cx);
        });
        window.render_frame(cx);
        window.render_frame(cx);
    });
    let scroll_before = cx.read(|cx| probe.editor.read(cx).scroll_offset());

    // Another program changes a line and drops a line above the caret, and
    // renames something below it.
    let on_disk = source
        .replace(
            "const value10 = 10;\n",
            "const value10 = 10; // изменено снаружи 👋\n",
        )
        .replace("const value20 = 20;\n", "")
        .replace("value200", "renamed200");
    std::fs::write(&path, &on_disk).unwrap();

    // Read off the main thread (AR-4), apply on it.
    let read_path = path.clone();
    let disk_text = cx
        .background_spawn(async move { std::fs::read_to_string(read_path) })
        .await
        .unwrap();
    probe.update(cx, |window, cx| {
        probe.editor.update(cx, |state, cx| {
            sketch::reload_from_disk(state, &disk_text, window, cx);
        });
        window.render_frame(cx);
        window.render_frame(cx);

        assert_eq!(value(&probe.editor, cx), on_disk);
        let state = probe.editor.read(cx);
        assert_eq!(
            state.cursor(),
            on_disk.find("value150").unwrap(),
            "the caret is still in front of value150"
        );
        assert_eq!(
            state.cursor_position(),
            Position::new(149, 6),
            "one line above the caret is gone"
        );
        assert_eq!(state.scroll_offset(), scroll_before);

        window.press("cmd-z", cx);
        assert_eq!(
            value(&probe.editor, cx),
            source,
            "the reload is one undo step"
        );
    });

    assert!(sketch::line_edits("same\n", "same\n").is_empty());
    assert_eq!(
        sketch::line_edits("а\nб 👋\nв\n", "а\nб 👍\nв\n"),
        [("а\n".len().."а\nб 👋\n".len(), "б 👍\n".to_string())]
    );
}

/// ED-5 workaround: noticing the external change. `notify` (already in the
/// dependency tree, CC0) reports a write to a watched directory; the watcher
/// lives on its own thread and only sends a message.
///
/// Checked on macOS (FSEvents) only; the debounce, renames by "safe write"
/// editors and network drives are stage 2 work.
#[test]
fn ed_5_workaround_notify_reports_an_external_write() {
    use notify::Watcher as _;

    let dir = tempfile::tempdir().unwrap();
    // FSEvents reports real paths; on macOS the temp dir is behind a symlink.
    let root = dir.path().canonicalize().unwrap();
    let path = root.join("watched.ts");
    std::fs::write(&path, "before").unwrap();

    let (sender, receiver) = std::sync::mpsc::channel();
    let mut watcher = notify::recommended_watcher(move |event| {
        sender.send(event).ok();
    })
    .unwrap();
    watcher
        .watch(&root, notify::RecursiveMode::NonRecursive)
        .unwrap();

    std::thread::sleep(Duration::from_millis(200));
    std::fs::write(&path, "after").unwrap();

    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    let mut seen = false;
    while !seen {
        let left = deadline.saturating_duration_since(std::time::Instant::now());
        match receiver.recv_timeout(left) {
            Ok(Ok(event)) => seen = touches(&event.paths, &path),
            Ok(Err(error)) => panic!("watcher error: {error}"),
            Err(_) => panic!("no file event within 10 s"),
        }
    }
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "after");
}

fn touches(paths: &[PathBuf], target: &Path) -> bool {
    paths.iter().any(|path| path == target)
}

/// ED-5 open question, answered: CRLF. The editor keeps `\r\n` of the loaded
/// text and treats it as one unit for the caret and Backspace, but Enter
/// always inserts a bare `\n`. Editing a CRLF file therefore mixes line
/// endings; our load and save path has to normalise them.
#[gpui_kit::test]
async fn ed_5_crlf_is_kept_as_loaded_but_enter_inserts_lf_so_endings_get_mixed(
    cx: &mut TestAppContext,
) {
    let probe = open_probe(cx, "typescript", "one\r\ntwo\r\nthree");
    probe.update(cx, |window, cx| {
        assert_eq!(value(&probe.editor, cx), "one\r\ntwo\r\nthree");
        assert_eq!(probe.editor.read(cx).text().lines_len(), 3);

        probe
            .editor
            .update(cx, |state, cx| state.set_selected_range(3..3, cx));
        window.press("right", cx);
        assert_eq!(probe.editor.read(cx).cursor(), 5, "over \\r\\n in one step");

        window.press("enter", cx);
        assert_eq!(
            value(&probe.editor, cx),
            "one\r\n\ntwo\r\nthree",
            "the new line ending is LF"
        );

        window.press("backspace", cx);
        window.press("backspace", cx);
        assert_eq!(
            value(&probe.editor, cx),
            "onetwo\r\nthree",
            "Backspace removes \\r\\n as one unit"
        );
    });
}

// ---------------------------------------------------------------------------
// ED-6. Formatting
// ---------------------------------------------------------------------------

/// ED-6 gap: the editor has no formatting action, and its `Lsp` struct has no
/// formatting provider (completion, code actions, hover, definition, colours
/// and semantic tokens only).
#[gpui_kit::test]
async fn ed_6_gap_no_formatting_action_exists(cx: &mut TestAppContext) {
    let _probe = open_probe(cx, "typescript", "const a=1\n");
    cx.read(|cx| {
        let formatting: Vec<_> = action_names(cx)
            .into_iter()
            .filter(|name| name.contains("format") || name.contains("prettier"))
            .collect();
        assert!(formatting.is_empty(), "unexpected actions: {formatting:?}");
    });
}

/// ED-6 workaround, language server path: the edits of
/// `textDocument/formatting` (UTF-16 positions, all against the original
/// text, in any order) are converted to byte ranges and applied as one undo
/// step. The server itself is step 3 of the plan; the edits here are written
/// by hand in the shape a server returns.
#[gpui_kit::test]
async fn ed_6_workaround_formatting_edits_from_a_server_apply_as_one_undo_step(
    cx: &mut TestAppContext,
) {
    let source = "const s='👋';const n=1\nfunction f(){return n}\n";
    let formatted = "const s = '👋';\nconst n = 1;\nfunction f() { return n; }\n";
    let probe = open_probe(cx, "typescript", source);
    probe.update(cx, |window, cx| {
        // The emoji takes two UTF-16 units: columns after it are shifted by one.
        let server_edits = [
            lsp_edit((1, 21), (1, 21), "; "),
            lsp_edit((0, 7), (0, 8), " = "),
            lsp_edit((0, 13), (0, 13), "\n"),
            lsp_edit((0, 20), (0, 21), " = "),
            lsp_edit((0, 22), (0, 22), ";"),
            lsp_edit((1, 12), (1, 13), " { "),
        ];
        let caret = source.find("return").unwrap();
        probe.editor.update(cx, |state, cx| {
            state.set_selected_range(caret..caret, cx);
            let edits = server_edits
                .iter()
                .map(|edit| {
                    let start = sketch::utf16_position_to_offset(state.text(), edit.range.start);
                    let end = sketch::utf16_position_to_offset(state.text(), edit.range.end);
                    (start..end, edit.new_text.clone())
                })
                .collect();
            sketch::apply_edits_as_one_step(state, edits, window, cx);
        });
        assert_eq!(value(&probe.editor, cx), formatted);
        assert_eq!(
            probe.editor.read(cx).cursor(),
            formatted.find("return").unwrap(),
            "the caret stays in front of `return`"
        );
        window.press("cmd-z", cx);
        assert_eq!(value(&probe.editor, cx), source);
    });
}

/// ED-6 workaround, external tool path (Prettier): the text goes to a process
/// in the background with a timeout, the result comes back as one undo step,
/// and "format on save" is the same chain followed by a write.
///
/// The process here is `sed` trimming trailing spaces, standing in for
/// Prettier: Prettier itself was NOT run in this step.
#[gpui_kit::test]
async fn ed_6_workaround_external_formatter_runs_in_the_background_with_a_timeout(
    cx: &mut TestAppContext,
) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a.ts");
    let source = "const a = 1;   \nconst b = 'ю';\t\nconst c = 3;\n";
    let formatted = "const a = 1;\nconst b = 'ю';\nconst c = 3;\n";
    let probe = open_probe(cx, "typescript", source);
    let caret = source.find("const c").unwrap();
    probe.update(cx, |_, cx| {
        probe
            .editor
            .update(cx, |state, cx| state.set_selected_range(caret..caret, cx));
    });

    // "Format on save": snapshot, format off the main thread, apply, write.
    let editor = probe.editor.clone();
    let save_path = path.clone();
    probe.update(cx, |window, cx| {
        let snapshot = editor.read(cx).text().clone();
        window
            .spawn(cx, async move |cx| {
                let input = snapshot.to_string();
                let output = cx
                    .background_spawn(async move {
                        sketch::run_formatter(
                            "/usr/bin/sed",
                            &["-e", "s/[[:space:]]*$//"],
                            &input,
                            Duration::from_secs(5),
                        )
                    })
                    .await;
                let Ok(output) = output else { return };
                let to_write = editor
                    .update_in(cx, |state, window, cx| {
                        // The user may have typed meanwhile: a real implementation
                        // re-checks the document version here.
                        sketch::reload_from_disk(state, &output, window, cx);
                        state.text().clone()
                    })
                    .ok();
                if let Some(text) = to_write {
                    cx.background_spawn(async move {
                        std::fs::write(save_path, text.to_string()).ok();
                    })
                    .await;
                }
            })
            .detach();
    });
    cx.run_until_parked();

    assert_eq!(probe.text(cx), formatted);
    assert_eq!(std::fs::read_to_string(&path).unwrap(), formatted);
    probe.update(cx, |window, cx| {
        assert_eq!(
            probe.editor.read(cx).cursor(),
            formatted.find("const c").unwrap()
        );
        window.press("cmd-z", cx);
        assert_eq!(
            value(&probe.editor, cx),
            source,
            "formatting is one undo step"
        );
    });

    // A formatter that hangs is killed and reported; the text is not touched.
    let hung = cx
        .background_spawn(async {
            sketch::run_formatter("/bin/sleep", &["5"], "", Duration::from_millis(200))
        })
        .await;
    assert_eq!(hung.unwrap_err().kind(), std::io::ErrorKind::TimedOut);
    let missing = sketch::run_formatter("/nonexistent/prettier", &[], "", Duration::from_secs(1));
    assert!(missing.is_err());
    assert_eq!(probe.text(cx), source);
}

// ---------------------------------------------------------------------------
// ED-7. IME and Unicode
// ---------------------------------------------------------------------------

/// ED-7: Cyrillic, emoji with a skin tone and a ZWJ family typed through the
/// keyboard path arrive unchanged.
#[gpui_kit::test]
async fn ed_7_typed_cyrillic_and_emoji_sequences_arrive_unchanged(cx: &mut TestAppContext) {
    let probe = open_probe(cx, "typescript", "");
    let typed = "Привет, мир 👋🏽 👨\u{200d}👩\u{200d}👧 и\u{306}!";
    probe.update(cx, |window, cx| {
        window.input(typed, cx);
        assert_eq!(value(&probe.editor, cx), typed);
    });
}

/// ED-7: the caret, Shift+arrow, Backspace and Delete work by grapheme
/// cluster: a combining accent, a ZWJ family, a flag and a skin-tone emoji
/// each behave as one character.
#[gpui_kit::test]
async fn ed_7_caret_selection_and_deletion_work_by_grapheme_cluster(cx: &mut TestAppContext) {
    let probe = open_probe(cx, "typescript", "");
    let samples = [
        "e\u{301}",               // e + combining acute
        "й",                      // precomposed
        "и\u{306}",               // и + combining breve
        "👨\u{200d}👩\u{200d}👧", // family joined by ZWJ
        "🇺🇿",                     // flag: two regional indicators
        "👋🏽",                     // emoji + skin tone
        "が",
    ];
    probe.update(cx, |window, cx| {
        for sample in samples {
            let text = format!("a{sample}b");
            let after = 1 + sample.len();

            reset(&probe.editor, &text, after, window, cx);
            window.press("backspace", cx);
            assert_eq!(value(&probe.editor, cx), "ab", "backspace over {sample:?}");

            reset(&probe.editor, &text, 1, window, cx);
            window.press("right", cx);
            assert_eq!(
                probe.editor.read(cx).cursor(),
                after,
                "right over {sample:?}"
            );
            window.press("left", cx);
            assert_eq!(probe.editor.read(cx).cursor(), 1, "left over {sample:?}");

            window.press("shift-right", cx);
            assert_eq!(probe.editor.read(cx).selected_value(), sample);
            window.press("escape", cx);

            reset(&probe.editor, &text, 1, window, cx);
            window.press("delete", cx);
            assert_eq!(value(&probe.editor, cx), "ab", "delete of {sample:?}");
        }
    });
}

/// ED-7: composition through the editor's input handler, the entry point the
/// platform's IME uses. Marked text is tracked, ranges are reported in UTF-16
/// units (an emoji before the caret counts as two), the commit replaces the
/// marked text.
///
/// This is NOT a test of a system input method: no IME process, candidate
/// window or key translation of macOS takes part.
#[gpui_kit::test]
async fn ed_7_composition_through_the_input_handler_marks_and_commits_text(
    cx: &mut TestAppContext,
) {
    let probe = open_probe(cx, "typescript", "");
    probe.update(cx, |window, cx| {
        reset(&probe.editor, "x👋", "x👋".len(), window, cx);
        let bounds = window.find("probe-editor").bounds();
        let mut ime = TestInput::new(
            ElementInputHandler::new(bounds, probe.editor.clone()),
            window,
        );

        let selection = ime
            .selected_text_range(cx)
            .expect("a selection is reported");
        assert_eq!(selection.range, 3..3, "x is one unit, the emoji two");
        assert_eq!(ime.marked_text_range(cx), None);

        ime.compose_text(None, "n", Some(1..1), cx);
        ime.compose_text(None, "に", Some(1..1), cx);
        ime.compose_text(None, "にほん", Some(3..3), cx);
        assert_eq!(ime.marked_text_range(cx), Some(3..6));
        assert_eq!(value(&probe.editor, cx), "x👋にほん");

        ime.compose_text(None, "日本", Some(2..2), cx);
        assert_eq!(ime.marked_text_range(cx), Some(3..5));
        ime.commit_text("日本", cx);
        assert_eq!(ime.marked_text_range(cx), None);
        assert_eq!(value(&probe.editor, cx), "x👋日本");
        assert_eq!(ime.selected_text_range(cx).unwrap().range, 5..5);

        // A dead key: the accent is marked first, then replaced by the letter.
        ime.compose_text(None, "´", Some(1..1), cx);
        assert_eq!(value(&probe.editor, cx), "x👋日本´");
        ime.commit_text("é", cx);
        assert_eq!(value(&probe.editor, cx), "x👋日本é");
    });
}

/// ED-7: a cancelled composition leaves the text as it was, and a committed
/// composition is one undo step however many preedit updates it took.
#[gpui_kit::test]
async fn ed_7_cancelled_composition_restores_the_text_and_a_commit_is_one_undo_step(
    cx: &mut TestAppContext,
) {
    let probe = open_probe(cx, "typescript", "");
    probe.update(cx, |window, cx| {
        reset(&probe.editor, "ab", 2, window, cx);
        let bounds = window.find("probe-editor").bounds();
        {
            let mut ime = TestInput::new(
                ElementInputHandler::new(bounds, probe.editor.clone()),
                window,
            );
            ime.compose_text(None, "п", Some(1..1), cx);
            ime.compose_text(None, "при", Some(3..3), cx);
            ime.compose_text(None, "", None, cx);
            assert_eq!(ime.marked_text_range(cx), None);
        }
        assert_eq!(value(&probe.editor, cx), "ab", "cancel restores the text");
        assert_eq!(probe.editor.read(cx).cursor(), 2);

        {
            let mut ime = TestInput::new(
                ElementInputHandler::new(bounds, probe.editor.clone()),
                window,
            );
            ime.compose_text(None, "k", Some(1..1), cx);
            ime.compose_text(None, "か", Some(1..1), cx);
            ime.compose_text(None, "かな", Some(2..2), cx);
            ime.commit_text("仮名", cx);
        }
        assert_eq!(value(&probe.editor, cx), "ab仮名");
        window.press("cmd-z", cx);
        assert_eq!(
            value(&probe.editor, cx),
            "ab",
            "the composition undoes as a whole"
        );
    });
}

/// ED-7: the rectangle the platform asks for to place the candidate window
/// follows the marked text: it is on the caret's line and moves down with it.
#[gpui_kit::test]
async fn ed_7_candidate_window_rectangle_follows_the_marked_text(cx: &mut TestAppContext) {
    let probe = open_probe(cx, "typescript", "");
    probe.update(cx, |window, cx| {
        let editor_bounds = window.find("probe-editor").bounds();
        let handler = || ElementInputHandler::new(editor_bounds, probe.editor.clone());
        let rectangle_at = |text: &str, window: &mut Window, cx: &mut App| {
            reset(&probe.editor, text, text.len(), window, cx);
            let mut ime = TestInput::new(handler(), window);
            ime.compose_text(None, "にほん", Some(3..3), cx);
            let marked = ime.marked_text_range(cx).expect("text is marked");
            let rectangle = handler()
                .bounds_for_range(marked, window, cx)
                .expect("a rectangle for the candidate window");
            TestInput::new(handler(), window).compose_text(None, "", None, cx);
            rectangle
        };

        let first_line = rectangle_at("ab", window, cx);
        let third_line = rectangle_at("ab\ncd\nef", window, cx);
        assert!(editor_bounds.contains(&first_line.origin));
        assert!(first_line.size.width > px(1.), "spans the marked text");
        assert!(
            third_line.top() > first_line.top() + px(30.),
            "two lines lower: {first_line:?} vs {third_line:?}"
        );
        assert_eq!(first_line.left(), third_line.left());
    });
}
