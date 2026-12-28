//! The text of a tab under its bars (RU-5, UI-16, docs/decisions/0142, 0158, 0175): the code editor of rune-kit with the
//! numbers of the lines, the line of the caret, the colors of the code and the font of the code (`0141`), and the marks
//! of the changes at the right edge. What the parts of the editor add to the field comes through [`parts`].

use std::{borrow::Cow, rc::Rc};

use rune::{
    Anim, Cursor, Curve, Easing, El, GrowthSpec, InputCause, InputPress, Key, KeyEvent, Mods,
    MultiCaretClick, PointerPress, TextStyle, Tx, col, el, row, text,
};
use rune_kit::CodeEditor;
use webcyclone_core::{SettingsStore, api::themes::ColorRole};
use webcyclone_view_api::Look;

use super::{
    Tab, beside, blame, bookmarks, changes_view, code,
    code_view::{
        corner,
        folding::view::{LANE, arrows, placeholders},
        hints, lines,
        margin::{self, Numbers},
        marks,
        rows::Rows,
        settings::is_on,
        sticky, stripe, vision, whitespaces, wraps, zoom,
    },
    grey, guides, parts, plugin_marks, run_marks, runs,
    splits::view::enter_tab,
    test_runs, words,
};
use crate::{color_schemes, editor::debugger, scroll_bars, window::State};

/// The text of a tab, the marks at its right edge and the corner with what is wrong in it.
pub fn view(s: &State, tab: &Tab) -> El {
    let rows = Rc::new(tab.rows());
    let line = s.code_font.style().line_px();
    let height = s.editor.height.points_of(tab.id);
    let body = col()
        .key("editor-body")
        .w_full()
        .grow(1.)
        .min_h(0.)
        .clip_y()
        .children(super::background::view(s))
        .child(code(s, tab, &rows))
        .children(
            changes_view::Marks::of(s.editor.link.as_ref().map(|link| &link.settings))
                .and_then(|_| changes_view::ruler(tab, &rows, &s.look, line, height)),
        )
        .children(stripe::stripe(s, tab, &rows, line, height))
        .children(corner::widget(s, tab));
    // The card behind it has the ground of the theme.
    match color_schemes::on_code(&s.look) {
        Cow::Owned(look) => body.fill(look.editor_card()),
        Cow::Borrowed(_) => body,
    }
}

/// The key of the code editor of a tab.
pub fn text_key(id: u64) -> String {
    format!("editor-text-{id}")
}

/// The space above the first line and below the last one, and before the text.
pub const PAD_Y: f32 = 8.;

pub const PAD_X: f32 = 10.;

/// Before the marks of the changes, and between them and the numbers of the lines.
pub(super) const GUTTER_LEFT: f32 = 6.;

pub(super) const STRIP_GAP: f32 = 4.;

/// The numbers have room for as many digits at least.
const DIGITS: usize = 3;

/// Before the text: the place of the arrows that fold, 18 with the gap of 6 after it less what the text keeps off its
/// field.
const GUTTER_RIGHT: f32 = LANE;

/// Between the numbers and the marks after them, when there are any.
pub(super) const GAP_AFTER_NUMBERS: f32 = 6.;

/// How long the line of a jump goes out, in seconds.
const FLASH_OUT: f32 = 0.35;

/// A key that the field of Rune takes with a modifier: the keymap sees it before the field does. Ctrl+Right is the next tab
/// and Ctrl+Alt+Shift+Down the next change (UI-1); Ctrl+H is Type Hierarchy (N28), though it deletes a letter in every
/// field of macOS. What the keymap has no action for stays the field's.
fn is_of_the_field(event: &KeyEvent) -> bool {
    let moves = matches!(
        event.key,
        Key::Left | Key::Right | Key::Up | Key::Down | Key::Home | Key::End
    );
    let mods = event.mods;
    let is_a_control_letter = mods.ctrl
        && !(mods.alt || mods.cmd || mods.logo)
        && matches!(&event.key, Key::Text(letter) if letter.len() == 1 && "abdefhknp".contains(letter.as_str()));
    is_a_control_letter || moves && (mods.ctrl || mods.alt || mods.cmd || mods.logo)
}

/// The key of the scroll viewport of a tab.
pub fn scroll_key(id: u64) -> String {
    format!("editor-scroll-{id}")
}

/// Escape that no popup at the caret took: it closes the panel of a change (GIT-1); without one the rest of the window
/// hears it, and the text keeps the focus, which Rune's field would give up. Several carets are the field's own Escape.
fn escape(s: &mut State, event: &KeyEvent, tx: &mut Tx) -> bool {
    let front = s.editor.front_mut();
    if front.is_some_and(|tab| tab.changes.close_panel()) {
        return true;
    }
    let front = s.editor.front();
    if front.is_none_or(|tab| tab.edit.has_extra_carets()) {
        return false;
    }
    crate::window::on_key(s, event, tx);
    true
}

/// How wide the parts of what stands before the text of a tab are.
pub(super) struct Gutter {
    /// Before all of it, when the text stands in the middle of its place (U58).
    lead: f32,
    /// Who last changed the lines (G16).
    blame: f32,
    /// The marks of the changes.
    strip: f32,
    numbers: f32,
    /// After the numbers, as in the reference: the arrows of the tests and of the scripts (R4, R13).
    arrows: f32,
    /// The marks of inheritance (E15) or of what a line runs.
    marks: f32,
    /// The icons of plugins (PL-8).
    plugins: f32,
}

impl Gutter {
    pub(super) fn of(settings: Option<&SettingsStore>, tab: &Tab, style: TextStyle) -> Self {
        let digits = match Self::numbers_of(settings, tab) {
            Numbers::Hidden => 0.,
            _ => {
                let digits = tab.lines.max(1).ilog10() as usize + 1;
                (digits.max(DIGITS) as f32 * rune::text::advance("0", style)).ceil()
            }
        };
        let when = |is_there: bool, width: f32| if is_there { width } else { 0. };
        let centered = tab.parts.code_view.centered;
        Self {
            lead: centered.map_or(0., |centered| centered.lead),
            blame: blame::column::width(&tab.parts.blame, style),
            arrows: when(
                tab.parts.test_runs.has_marks() || tab.parts.runs.has_marks(),
                runs::margin::LANE,
            ),
            marks: when(
                tab.parts.code_view.marks.is_on() || run_marks::has_a_lane(tab),
                marks::LANE,
            ),
            plugins: when(tab.parts.plugin_marks.has_a_lane(), plugin_marks::LANE),
            strip: when(
                tab.changes.is_on() && changes_view::Marks::of(settings).is_some(),
                changes_view::STRIP + STRIP_GAP,
            ),
            numbers: digits,
        }
    }

    pub(super) fn width(&self) -> f32 {
        self.end_of_the_numbers() + self.after_the_numbers()
    }

    fn before_the_strip(&self) -> f32 {
        self.lead + self.blame + GUTTER_LEFT
    }

    fn end_of_the_numbers(&self) -> f32 {
        self.before_the_strip() + self.strip + self.numbers
    }

    /// The gap between the numbers and what a line has after its number.
    fn gap(&self) -> f32 {
        match self.arrows + self.marks + self.plugins > 0. {
            true => GAP_AFTER_NUMBERS,
            false => 0.,
        }
    }

    fn after_the_numbers(&self) -> f32 {
        self.gap() + self.arrows + self.marks + self.plugins + GUTTER_RIGHT
    }

    fn before_the_arrows(&self) -> f32 {
        self.end_of_the_numbers() + self.gap()
    }

    fn before_the_marks(&self) -> f32 {
        self.before_the_arrows() + self.arrows
    }

    fn before_the_plugins(&self) -> f32 {
        self.before_the_marks() + self.marks
    }

    /// The numbers the lines have; a text in the middle of its place has none.
    fn numbers_of(settings: Option<&SettingsStore>, tab: &Tab) -> Numbers {
        match tab.parts.code_view.centered {
            Some(_) => Numbers::Hidden,
            None => settings.map(Numbers::of).unwrap_or_default(),
        }
    }
}

/// The text of a tab: Rune's field under the code editor of rune-kit — the brackets, the colors of the lexer of its
/// language — beside the numbers of its lines, over the line of the caret, in one viewport that scrolls both ways.
///
/// The numbers are rows of their own that Rune builds only where they are seen (`virtual_rows`): the gutter of rune-kit
/// is one text of every number, which a keystroke builds again — 32 ms a keystroke in 10 000 lines (the probe
/// `examples/editor_bases.rs`, docs/decisions/0158).
fn code(s: &State, tab: &Tab, rows: &Rc<Rows>) -> El {
    let look = color_schemes::on_code(&s.look);
    let look: &Look = &look;
    let id = tab.id;
    let kit = code::kit(look, &tab.language);
    let style = s.code_font.style_of(tab.lines);
    let line = style.line_px();
    let digit = rune::text::advance("0", style);
    let settings = s.editor.link.as_ref().map(|link| &link.settings);
    let numbered = Gutter::numbers_of(settings, tab);
    let gutter = Gutter::of(settings, tab, style);
    let gutter_width = gutter.width();
    // A press on what is after a number is one on the number, where nothing else is.
    let after_the_numbers = gutter.after_the_numbers();
    let numbers_width = gutter.numbers + after_the_numbers;
    // What a fold hides has the row of the line the fold begins on.
    let caret_line = rows.shown(tab.caret_line);
    let caret_row = rows.of(caret_line);
    let caret_height = rows.height_of(caret_line) as f32 * line;
    let shown = rows.clone();
    // A bookmark stands in the place of the number of its line (N39).
    let bookmarks = bookmarks::margin::of(s, tab);
    let marked = bookmarks.clone();
    // So does a breakpoint (R8).
    let breakpoints = debugger::margin::of(s, tab);
    let stopped_at = breakpoints.by_line.clone();
    let name = tab.name.clone();
    let (text_color, muted) = (look.text(), color_schemes::line_number(look));
    // Before the numbers, the marks of the lines that differ from the base of version control (GIT-1).
    let marks = changes_view::Marks::of(settings);
    let strip = changes_view::strip(tab, rows, marks, look, line);
    let numbers = col()
        .key(format!("editor-gutter-{id}"))
        .w(numbers_width)
        .pt(PAD_Y)
        .pb(PAD_Y)
        .a11y_hidden()
        .growth(GrowthSpec::default())
        .virtual_rows(
            rows.count(),
            line,
            |_: &State, at| format!("line-{at}").into(),
            move |_: &State, at| {
                let (at, part) = shown.line_at(at);
                // Only the first row of a line that wraps has its number.
                let number = match part {
                    0 if !marked.contains_key(&at) && !stopped_at.contains_key(&at) => {
                        numbered.before(at, caret_line)
                    }
                    _ => String::new(),
                };
                let color = if at == caret_line { text_color } else { muted };
                let number = row()
                    .h(line)
                    .w_full()
                    .justify_end()
                    .pr(after_the_numbers)
                    .child(text(number).font(style).color(color));
                debugger::margin::pressed(number, id, &name, at)
            },
        )
        // The keys of the rows there were do not change when rows are added: without this Rune compares the key of
        // every row on each Enter.
        .virtual_rows_append_only()
        .virtual_rows_prefix_version(0_u8)
        .virtual_rows_version(rows.count());
    // The line of the caret, behind the text: the one of rune-kit makes it plan the rows of the whole document on every
    // build of the view (docs/decisions/0158).
    let band = |key: String| {
        el().key(key)
            .pin(
                Some(0.),
                Some(PAD_Y + caret_row as f32 * line),
                Some(0.),
                None,
            )
            .h(caret_height)
            .fill(color_schemes::caret_row(look))
            .a11y_hidden()
    };
    let caret_band = band(format!("editor-caret-line-{id}"));
    let lane_of_arrows = runs::margin::Lane {
        left: gutter.before_the_arrows(),
        line,
        height: s.editor.height.points_of(id),
    };
    // What stands before the text stays when the text is scrolled sideways, over it; the line of the caret goes through.
    let margin = row()
        .key(format!("editor-margin-{id}"))
        .items_start()
        .w(gutter_width)
        .pl(gutter.before_the_strip())
        .gap(STRIP_GAP)
        .sticky_left(0.)
        // The arrows that fold are seen while the pointer is here.
        .hover_group_pointer()
        .fill(look.editor_card())
        .child(band(format!("editor-caret-number-{id}")))
        .children(strip)
        .child(numbers)
        .children(blame::column::view(tab, rows, look, style, gutter.lead))
        .on_secondary_press(move |s: &mut State, at: PointerPress, _: &mut Tx| {
            enter_tab(&mut s.editor, id);
            margin::open_menu(s, at, None);
        })
        .children(settings.map_or_else(Vec::new, |settings| {
            marks::view(
                settings,
                tab,
                rows,
                look,
                gutter.before_the_marks(),
                line,
                s.editor.height.points_of(id),
            )
        }))
        .children(test_runs::margin::view(tab, rows, look, &lane_of_arrows))
        .children(runs::margin::view(s, tab, rows, look, &lane_of_arrows))
        .children(s.project.iter().flat_map(|project| {
            let root = project.tests.root();
            test_runs::margin::coverage(tab, rows, look, &root, gutter_width, &lane_of_arrows)
        }))
        .children(plugin_marks::icons_of(
            tab,
            rows,
            look,
            gutter.before_the_plugins(),
            line,
            s.editor.height.points_of(id),
        ))
        .children(run_marks::view(
            s,
            tab,
            rows,
            look,
            gutter.before_the_marks(),
            line,
            s.editor.height.points_of(id),
        ))
        .children(bookmarks::margin::view(
            &debugger::margin::without_breakpoints(&bookmarks, &breakpoints),
            tab,
            rows,
            look,
            &bookmarks::margin::Numbers {
                right: gutter.end_of_the_numbers(),
                line,
                height: s.editor.height.points_of(id),
            },
        ))
        .children(debugger::margin::view(
            &breakpoints,
            tab,
            rows,
            look,
            &debugger::margin::Numbers {
                right: gutter.end_of_the_numbers(),
                line,
                height: s.editor.height.points_of(id),
            },
        ))
        .children(arrows(s, tab, rows, gutter_width - GUTTER_RIGHT, line))
        .children(super::problems::bulb::view(
            s,
            tab,
            rows,
            gutter_width - GUTTER_RIGHT,
            GUTTER_RIGHT,
            line,
        ));
    let has_guides = settings.is_none_or(|settings| is_on(settings, margin::INDENT_GUIDES));
    let guides = has_guides.then(|| guides::view(tab, rows, look, gutter_width, digit, line));
    // The line a jump landed on: lit at once, it goes out by itself.
    let flash = s.editor.flash.filter(|flash| flash.tab == id).map(|flash| {
        el().key(format!("editor-flash-{id}"))
            .pin(
                Some(0.),
                Some(PAD_Y + rows.of(flash.line) as f32 * line),
                Some(0.),
                None,
            )
            .h(rows.height_of(flash.line) as f32 * line)
            .fill(look.accent().alpha(0.42))
            .shadow(0., 22., look.accent().alpha(0.55))
            .transition_motion(Anim::INSTANT, Curve::tween(FLASH_OUT, Easing::EASE_OUT))
            .a11y_hidden()
    });
    let height = s.editor.height.points_of(id);
    let thin_lines = settings.and_then(|settings| {
        let place = (gutter_width, digit, line);
        lines::view(settings, tab, rows, look, place, height)
    });
    let blanks = settings
        .and_then(whitespaces::Shown::of)
        .map(|shown| whitespaces::view(shown, tab, rows, look, style, gutter_width));
    let drawn = sticky::Drawn {
        style,
        numbers: numbered,
        caret_line,
        margin: gutter_width,
        after_the_numbers,
    };
    let sticky = settings.map_or_else(Vec::new, |settings| {
        sticky::view(settings, tab, rows, look, &drawn)
    });
    let place = super::sight::place(&s.editor, tab, rows, style, gutter_width);
    let problems = super::splits::tabs::problems_of(&s.editor, tab);
    // A name whose declaration a click goes to, while Cmd is held.
    let link = s.editor.language.link.decoration(look);
    let pointer = match link.is_some() {
        true => Cursor::Pointer,
        false => Cursor::Text,
    };
    let mut decorations = problems.decorations(&tab.snapshot, look);
    decorations.extend(link);
    decorations.extend(parts::decorations(s, tab));
    let mut words = words::painted(
        tab,
        rows,
        look,
        line,
        s.editor.height.points_of(id),
        &problems.unused(),
    );
    words.extend(parts::highlights(s, tab));
    let editor = CodeEditor::new(&tab.edit)
        .language_opt(code::lexer_of(&tab.language).map(str::to_owned))
        .syntax_theme(code::syntax_theme(look, &tab.language))
        .style(style)
        .plain()
        .line_numbers(false)
        .highlight_active_line(false)
        .internal_scroll(false)
        .padding(PAD_X, PAD_Y)
        .key(text_key(id))
        .label(tab.name.clone())
        .caret_color(look.color(ColorRole::Caret))
        .selection_color(look.color(ColorRole::Selection))
        .tab_width(tab.indentation.size as usize)
        .use_tabs(tab.indentation.tabs)
        .on_edit_opt(move |s: &mut State| s.editor.tab_mut(id).map(|tab| &mut tab.edit))
        .on_change(move |s: &mut State, tx: &mut Tx| {
            s.editor.touched();
            if tx.input_cause() == Some(InputCause::Undo) {
                super::groups::undone(&mut s.editor, id);
            }
        })
        .on_input_selection(|s: &mut State, _tx: &mut Tx| {
            super::carets::rectangle::dragged(&mut s.editor);
            s.editor.touched();
        })
        // What is shown at the caret takes its keys before the field does (NAV-2).
        .on_key(|s: &mut State, event: &KeyEvent, tx: &mut Tx| {
            // The field takes Enter with every modifier, so the keymap sees it here first: Alt+Enter is Show Context
            // Actions.
            super::language::key(&mut s.editor, event)
                || parts::key(s, event, tx)
                || event.key == Key::Enter
                    && event.mods != Mods::default()
                    && crate::palettes::on_key(s, event, tx)
                || event.key == Key::Escape && escape(s, event, tx)
                || is_of_the_field(event) && crate::palettes::on_key(s, event, tx)
        })
        // Cmd+click goes to the declaration, so another caret is Alt+click's.
        .multi_caret_click(MultiCaretClick::Alt)
        .on_input_press(move |s: &mut State, press: &InputPress, tx: &mut Tx| {
            super::splits::view::enter_tab(&mut s.editor, id);
            super::clicks::press(s, press, tx) || parts::press(s, press, tx)
        })
        .text_decorations(decorations)
        .text_highlights(words)
        .spans(problems.spans(look))
        .on_hover_offset(move |s: &mut State, at, tx: &mut Tx| {
            // What a name says is asked about the text the person works in.
            let at = at.filter(|_| s.editor.front == Some(id));
            super::language::pointer_at(&mut s.editor, at, tx);
        });
    let wrapped = tab.parts.code_view.wraps.width_of_the_field();
    let editor = match wrapped {
        Some(width) => editor
            .wrap_anywhere(true)
            .wrap_width(Some(width - 2. * PAD_X))
            .wrap_to_indent(tab.parts.code_view.wraps.is_indented()),
        None => editor,
    };
    let editor = parts::field(s, tab, editor).build(&kit).cursor(pointer);
    let editor = super::markdown::edit::dropped::takes(tab, editor);
    let editor = super::carets::rectangle::with_the_middle_button(editor, id);
    let editor = match wrapped {
        Some(width) => editor.w(width).shrink_by(0.),
        None => editor.grow(1.).min_w(0.),
    };
    let viewport = col()
        .key(scroll_key(id))
        .w_full()
        .h_full()
        .scroll_xy()
        // The editor keeps the text in its place itself (`sight::keep`). Each list in here would do it once more when the
        // lines get another height.
        .no_scroll_anchor()
        .on_scroll_offset(super::sight::follow(tab, &s.editor.height, line))
        .child(
            row()
                .items_start()
                .min_w_frac(1.)
                .child(caret_band)
                .children(debugger::point(
                    s,
                    tab,
                    rows,
                    look,
                    line,
                    gutter_width + PAD_X,
                ))
                .children(beside::view::grounds(tab, rows, look, line))
                .children(flash)
                .children(place)
                .children(thin_lines)
                .children(guides)
                .children(blanks)
                .child(margin)
                .child(editor)
                .children(placeholders(s, tab, rows, gutter_width, style))
                .children(hints::view(tab, rows, look, style, gutter_width, height))
                .children(wraps::signs(tab, rows, look, style, gutter_width))
                .children(vision::view(tab, rows, look, style, gutter_width, height))
                .children(grey::view(s, tab, rows, style, gutter_width))
                .children(blame::inline::view(s, tab, rows, look, style, gutter_width))
                .children(debugger::margin::inside(
                    &breakpoints,
                    tab,
                    rows,
                    look,
                    style,
                    gutter_width,
                ))
                .children(debugger::inline::view(
                    s,
                    tab,
                    rows,
                    look,
                    style,
                    gutter_width,
                    height,
                ))
                .children(sticky),
        );
    let viewport = zoom::by_the_wheel(viewport, settings);
    let viewport = super::carets::rectangle::scrolls_at_its_edges(tab, viewport);
    // The marks at the right edge keep their presses: the bar stands before them.
    scroll_bars::both(viewport, stripe::WIDTH, look)
}
