//! How the code beside a list looks (N7, N9): the name of the file with its directory, and under it the code with the
//! numbers of the lines, as an editor has them; the line of the place stands out and what was found is marked.

use std::ops::Range;

use rune::{
    El, GrowthSpec, Key, KeyEvent, Mods, ScrollPos, TextHighlight, TextStyle, Tx, col, el, row,
    text,
};
use rune_kit::CodeEditor;
use rust_i18n::t;
use webcyclone_core::api::themes::ColorRole;
use webcyclone_view_api::{Look, UI_TEXT_SIZE};

use super::{File, Jump, Preview, Shown};
use crate::{
    color_schemes,
    editor::{code, view::PAD_Y, words},
    icons,
    look::{ICON_GAP, ICON_SIZE},
    scroll_bars,
    window::State,
};

/// The key context of the code: a list around it leaves the keys of a text to it.
pub const CONTEXT: &str = "code-preview";

/// The row with the name of the file.
const TITLE_HEIGHT: f32 = 30.;
/// Before the text, before and after the numbers of the lines.
const PAD_X: f32 = 8.;
const DIGITS: usize = 3;
/// How much of the color of the text lies over the line of the place, and of the color of a match under it.
const LINE_SHARE: f32 = 0.06;
const MATCH_SHARE: f32 = 0.35;
/// The lines whose words have their colors: the ones in sight, and as many before and after them.
const AROUND: usize = 48;
/// The words are found anew when the first line in sight is another multiple of this.
const STEP: usize = 24;
/// A few columns after the beginning of what was found have to be seen too.
const COLUMNS_AFTER: f32 = 24.;

const TEXT: TextStyle = TextStyle::new(UI_TEXT_SIZE, 400.);

/// The preview in the place its list gives it: it fills it.
pub fn view(s: &State, preview: &Preview) -> El {
    let look = &s.look;
    let frame = col()
        .key(preview.key)
        // The keys of the list around it are not for its text.
        .key_context(CONTEXT)
        .role("group")
        .label(t!("code_preview.title").into_owned())
        .w_full()
        .min_h(0.);
    let says = |says: String| {
        row().w_full().grow(1.).center().child(
            text(says.clone())
                .label(says)
                .role("status")
                .font(TEXT)
                .color(look.muted()),
        )
    };
    match &preview.shown {
        Shown::Nothing => frame.child(says(t!("code_preview.nothing").into_owned())),
        Shown::Reading => frame.child(says(t!("code_preview.reading").into_owned())),
        Shown::Failed(why) => frame.child(says(why.clone())),
        Shown::File(file) => frame
            .child(title(preview, file, look))
            .child(code_of(s, preview, file)),
    }
}

/// The icon and the name of the file, and its directory after them; at the right, that nothing can be typed in it.
fn title(preview: &Preview, file: &File, look: &Look) -> El {
    let (directory, name) = file.path.rsplit_once('/').unwrap_or(("", &file.path));
    let mut says = match directory.is_empty() {
        true => name.to_owned(),
        false => format!("{name} {directory}"),
    };
    let is_locked = file.is_locked && preview.editing.is_some();
    let locked = is_locked.then(|| t!("code_preview.locked").into_owned());
    if let Some(locked) = &locked {
        says = format!("{says}, {locked}");
    }
    let icon = icons::file_picture(name).element(look.dark, ICON_SIZE, None);
    let word = |of: &str| text(of).font(TEXT).truncate();
    row()
        .key(preview.title_key())
        .role("heading")
        .label(says)
        .w_full()
        .h(TITLE_HEIGHT)
        .px(12.)
        .gap(ICON_GAP)
        .center_y()
        .border_sides([0., 0., 1., 0.], look.border())
        .child(icon.a11y_hidden())
        .child(word(name).color(look.text()).a11y_hidden())
        .child(word(directory).color(look.muted()).shrink().a11y_hidden())
        .children(locked.map(|locked| {
            let locked = word(&locked).color(look.muted()).a11y_hidden();
            row().grow(1.).justify_end().child(locked)
        }))
}

fn code_of(s: &State, preview: &Preview, file: &File) -> El {
    // The code has the ground of its color scheme, as in the editor.
    let look = &*color_schemes::on_code(&s.look);
    let count = file.lines.count();
    let style = s.code_font.style_of(count);
    let line = style.line_px();
    let digit = rune::text::advance("0", style);
    let digits = (count.max(1).ilog10() as usize + 1).max(DIGITS);
    let margin = (digits as f32 * digit).ceil() + 2. * PAD_X;
    let (of_the_line, muted, at) = (look.text(), color_schemes::line_number(look), file.line);
    let numbers = col()
        .key(format!("{}-numbers", preview.key))
        .w(margin)
        .py(PAD_Y)
        .sticky_left(0.)
        .fill(look.editor_card())
        .a11y_hidden()
        .growth(GrowthSpec::default())
        .virtual_rows(
            count,
            line,
            |_: &State, at| format!("line-{at}").into(),
            move |_: &State, number| {
                let color = if number == at { of_the_line } else { muted };
                let number = text((number + 1).to_string()).font(style).color(color);
                row().h(line).w_full().justify_end().pr(PAD_X).child(number)
            },
        )
        // The number of the line of the place has the color of the text.
        .virtual_rows_version((count << 24) + at);
    let top = PAD_Y + at as f32 * line;
    let band = el()
        .key(format!("{}-line", preview.key))
        .pin(Some(0.), Some(top), Some(0.), None)
        .h(line)
        .fill(of_the_line.alpha(LINE_SHARE))
        .a11y_hidden();
    let place = preview.jump.is_some_and(|jump| jump == Jump::Going);
    let place = place.then(|| {
        let before = file.lines.line(&file.text, at).unwrap_or_default().start;
        let before = file.text.get(before..file.edit.focus).unwrap_or_default();
        el().key(preview.place_key())
            .pin(
                Some(rune::text::advance(before, style)),
                Some(top),
                None,
                None,
            )
            .w(margin + PAD_X + COLUMNS_AFTER * digit)
            .h(line)
            .a11y_hidden()
    });
    let mut highlights = words::of_parts(
        &file.text,
        &file.language,
        vec![in_sight(preview, file, line)],
        look,
        |_| false,
    );
    let ground = look.color(ColorRole::Warning).alpha(MATCH_SHARE);
    let marks = file.marks.iter();
    highlights
        .extend(marks.map(|mark| TextHighlight::new(mark.clone(), ground).pad(0.).radius(2.)));
    let (mine, is_editable) = (preview.mine, preview.is_editable());
    let editor = CodeEditor::new(&file.edit)
        .language_opt(code::lexer_of(&file.language).map(str::to_owned))
        .syntax_theme(code::syntax_theme(look, &file.language))
        .style(style)
        .plain()
        .line_numbers(false)
        .highlight_active_line(false)
        .internal_scroll(false)
        .padding(PAD_X, PAD_Y)
        .key(preview.text_key())
        .label(file.path.clone())
        .read_only(!preview.is_editable())
        .caret_color(look.color(ColorRole::Caret))
        .selection_color(look.color(ColorRole::Selection))
        .on_edit_opt(move |s: &mut State| match &mut mine(s)?.shown {
            Shown::File(file) => Some(&mut file.edit),
            _ => None,
        })
        .on_change(move |s: &mut State, _: &mut Tx| super::editing::typed(s, mine))
        // The keymap before the field, which would take Escape and Enter; the keys that edit are the field's.
        .on_key(move |s: &mut State, event: &KeyEvent, tx: &mut Tx| {
            !(is_editable && edits(event)) && crate::palettes::on_key(s, event, tx)
        })
        .text_highlights(highlights)
        .build(&code::kit(look, &file.language))
        .grow(1.)
        .min_w(0.);
    let (sight, bell) = (preview.sight.clone(), s.bell.clone());
    let viewport = col()
        .key(preview.scroll_key())
        .w_full()
        .grow(1.)
        .min_h(0.)
        .fill(look.editor_card())
        .scroll_xy()
        .no_scroll_anchor()
        .on_scroll_offset(move |at: ScrollPos| {
            let was = (step(sight.scroll.get(), line), sight.height.get());
            sight.scroll.set(at.offset[1]);
            sight.height.set(at.viewport[1]);
            if was != (step(at.offset[1], line), at.viewport[1]) {
                bell.ring();
            }
        })
        .child(
            row()
                .items_start()
                .min_w_frac(1.)
                .child(band)
                .children(place)
                .child(numbers)
                .child(editor),
        );
    scroll_bars::both(viewport, 0., look)
}

/// Whether a key without Cmd, Ctrl and Alt changes a text or moves the caret in it.
fn edits(event: &KeyEvent) -> bool {
    matches!(event.mods, Mods::NONE | Mods::SHIFT) && event.key != Key::Escape
}

/// The step a scroll is at: the words in sight are colored anew when it changes.
fn step(scroll: f32, line: f32) -> usize {
    ((scroll - PAD_Y).max(0.) / line) as usize / STEP
}

/// The part of the text whose words have their colors; before the first frame, what is around the place.
fn in_sight(preview: &Preview, file: &File, line: f32) -> Range<usize> {
    let sight = &preview.sight;
    let first = match preview.jump {
        // The scroll is still the one of the last place.
        Some(_) => file.line,
        None => step(sight.scroll.get(), line) * STEP,
    };
    let height = (sight.height.get() / line).ceil() as usize;
    let start = |line: usize| match file.lines.line(&file.text, line) {
        Some(line) => line.start,
        None => file.text.len(),
    };
    start(first.saturating_sub(AROUND))..start(first + STEP + height + AROUND)
}
