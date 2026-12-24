//! The probe that chose the base of the editor of stage R (RU-5, docs/decisions/0158): the code editor of rune-kit
//! (`CodeEditor` over a `TextEdit`) against the multi-line text field of Rune (`text_input` with
//! `return_inserts_newline`, the colors of the code given as spans), on TypeScript of 10 000, 100 000 and 200 000 lines,
//! without a window, on the virtual clock.
//!
//! ```sh
//! cargo run --release -p webcyclone-ui --example editor_bases [lines…]
//! ```
//!
//! Each base is measured in its own runtime: the open (from the runtime to the first frame with the text), the scroll
//! (wheel steps of 120 points, one a frame: the event and the frame after it), the typing (a character and the frame
//! after it, in the middle of the file). The times are of this thread, in milliseconds. `scrolled` is how far the wheel
//! moved the text, to see that it did.

use std::time::Instant;

use rune::{
    Cx, El, Env, GrowthSpec, Key, KeyEvent, Mods, Runtime, ScrollSpec, Span, TextEdit, TextStyle,
    col, row, text, text_input,
};
use rune_kit::{
    CodeEditor, Kit,
    syntax::{Highlighter, SyntaxTheme},
};
use webcyclone_ui::editor::sample::typescript;

/// The bases measured.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Base {
    /// The code editor as the tabs use it: colors, numbers of lines, line of the caret, brackets.
    CodeEditor,
    /// Without the colors.
    CodeNoColors,
    /// Without the numbers of the lines, the line of the caret and the brackets.
    CodeNoGutter,
    /// With the numbers of the lines only.
    CodeNumbers,
    /// With the line of the caret only.
    CodeCaretLine,
    /// With the brackets only.
    CodeBrackets,
    /// Colors and the line of the caret, in a viewport of the view that scrolls both ways (`internal_scroll(false)`).
    CodeOuter,
    /// The same with the numbers of the lines as virtual rows beside it: what the tabs draw.
    CodeOuterGutter,
    /// The text field with the colors the highlighter of rune-kit gives the whole text (the first 128 KiB of it).
    TextInput,
    /// The text field without colors.
    TextPlain,
}

struct State {
    base: Base,
    edit: TextEdit,
}

const HEIGHT: f32 = 760.;

fn view(s: &State, _cx: &mut Cx<State>) -> El {
    let kit = Kit::neutral(true);
    let style = TextStyle::new(13., 400.).mono();
    let code = |colors: bool, numbers: bool, caret_line: bool, brackets: bool| {
        let mut editor = CodeEditor::new(&s.edit)
            .syntax_theme(SyntaxTheme::neutral(true))
            .style(style)
            .plain()
            .height(HEIGHT)
            .key("code")
            .line_numbers(numbers)
            .highlight_active_line(caret_line)
            .highlight_matching_brackets(brackets)
            .on_edit(|s: &mut State| &mut s.edit);
        if colors {
            editor = editor.language("typescript");
        }
        col().w_full().h_full().child(editor.build(&kit))
    };
    let field = |spans: Vec<Span>| {
        col().w_full().h_full().child(
            col()
                .key("scroll")
                .scroll(ScrollSpec::default())
                .h(HEIGHT)
                .child(
                    text_input(&s.edit, style)
                        .return_inserts_newline(true)
                        .spans(spans)
                        .key("field")
                        .on_edit(|s: &mut State| &mut s.edit),
                ),
        )
    };
    match s.base {
        Base::CodeEditor => code(true, true, true, true),
        Base::CodeNoColors => code(false, true, true, true),
        Base::CodeNoGutter => code(true, false, false, false),
        Base::CodeNumbers => code(true, true, false, false),
        Base::CodeCaretLine => code(true, false, true, false),
        Base::CodeBrackets => code(true, false, false, true),
        Base::CodeOuter | Base::CodeOuterGutter => {
            let editor = CodeEditor::new(&s.edit)
                .language("typescript")
                .syntax_theme(SyntaxTheme::neutral(true))
                .style(style)
                .plain()
                .line_numbers(false)
                .internal_scroll(false)
                .key("code")
                .on_edit(|s: &mut State| &mut s.edit)
                .build(&kit)
                .grow(1.)
                .min_w(0.);
            let mut content = row().items_start().min_w_frac(1.);
            if s.base == Base::CodeOuterGutter {
                let lines = s.edit.text.bytes().filter(|&byte| byte == b'\n').count() + 1;
                let line = style.line_px();
                content = content.child(
                    col()
                        .w(60.)
                        .sticky_left(0.)
                        .growth(GrowthSpec::default())
                        .virtual_rows(
                            lines,
                            line,
                            |_: &State, at| format!("line-{at}").into(),
                            move |_: &State, at| {
                                row()
                                    .h(line)
                                    .justify_end()
                                    .child(text((at + 1).to_string()).font(style))
                            },
                        )
                        .virtual_rows_version(lines),
                );
            }
            col().w_full().h(HEIGHT).child(
                col()
                    .key("scroll")
                    .w_full()
                    .h_full()
                    .scroll_xy()
                    .child(content.child(editor)),
            )
        }
        Base::TextInput => field(
            Highlighter::builtin()
                .shared_spans(
                    Some("typescript"),
                    &s.edit.text,
                    &SyntaxTheme::neutral(true),
                    0,
                )
                .to_vec(),
        ),
        Base::TextPlain => field(Vec::new()),
    }
}

const ALL: [Base; 10] = [
    Base::CodeOuter,
    Base::CodeOuterGutter,
    Base::CodeEditor,
    Base::CodeNoColors,
    Base::CodeNoGutter,
    Base::CodeNumbers,
    Base::CodeCaretLine,
    Base::CodeBrackets,
    Base::TextInput,
    Base::TextPlain,
];

fn main() {
    let lines: Vec<usize> = std::env::args()
        .skip(1)
        .filter_map(|arg| arg.parse().ok())
        .collect();
    let lines = if lines.is_empty() {
        vec![10_000, 100_000, 200_000]
    } else {
        lines
    };
    println!(
        "base           lines   open ms  scroll p50  scroll p99  scrolled  type p50  type p99  type max"
    );
    for lines in lines {
        let source = typescript(lines);
        let bases: Vec<Base> = match std::env::var("BASES") {
            Ok(names) => ALL
                .into_iter()
                .filter(|base| names.split(',').any(|name| name == format!("{base:?}")))
                .collect(),
            Err(_) => ALL.to_vec(),
        };
        for base in bases {
            measure(base, &source, lines);
        }
    }
}

fn measure(base: Base, source: &str, lines: usize) {
    let mut edit = TextEdit::new(source.to_owned());
    edit.set_return_inserts_newline(true);
    // The caret in the middle of the file, at the start of a line.
    let middle = source[..source.len() / 2]
        .rfind('\n')
        .map_or(0, |at| at + 1);
    edit.set_caret(middle);
    edit.focused = true;
    let state = State { base, edit };

    let started = Instant::now();
    let mut rt = Runtime::new(state, view, (1100., 780.), Env::new(true, 2.));
    rt.frame(0.);
    let open = ms(started);
    rt.frame(1. / 60.);

    let before = rt.scroll_offset_f64("scroll").map_or(0., |(_, y)| y);
    let mut scroll = Vec::new();
    for _ in 0..120 {
        let started = Instant::now();
        // A negative delta moves the content up: the text scrolls down.
        rt.wheel(500., 400., -120.);
        rt.frame(1. / 60.);
        scroll.push(ms(started));
    }
    let after = rt.scroll_offset_f64("scroll").map_or(0., |(_, y)| y);

    let mut typing = Vec::new();
    for (at, character) in "const текст = `${value}`; // 🚀\n"
        .chars()
        .cycle()
        .take(300)
        .enumerate()
    {
        let key = match character {
            '\n' => Key::Enter,
            other => Key::Text(other.to_string()),
        };
        let started = Instant::now();
        rt.key(KeyEvent {
            key,
            mods: Mods::default(),
        });
        rt.frame(1. / 60.);
        if at >= 10 {
            typing.push(ms(started));
        }
    }
    let changed = rt.state.edit.text.len() != source.len();
    println!(
        "{:<13} {lines:>7} {open:>9.1} {:>11.3} {:>11.3} {:>9.0} {:>9.3} {:>9.3} {:>9.3}{}",
        format!("{base:?}"),
        quantile(&mut scroll, 0.5),
        quantile(&mut scroll, 0.99),
        after - before,
        quantile(&mut typing, 0.5),
        quantile(&mut typing, 0.99),
        quantile(&mut typing, 1.),
        if changed {
            ""
        } else {
            "  (the typing did not reach the text)"
        },
    );
}

fn ms(started: Instant) -> f64 {
    started.elapsed().as_secs_f64() * 1000.
}

fn quantile(values: &mut [f64], q: f64) -> f64 {
    values.sort_by(f64::total_cmp);
    values[((values.len() - 1) as f64 * q).round() as usize]
}
