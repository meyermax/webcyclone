//! The strip of the margin before the line numbers and the one layer over it (docs/decisions/0050, 0054,
//! 0075): the column of annotations (GIT-6), the icons of the decorations of plugins (PL-8,
//! `crate::decorations`), the marks of inheritance (NAV-8, `crate::language`) and the bar of the changes
//! against the base (GIT-1), without a change of the fork; and the annotation after the end of the line of the
//! caret (UI-22, docs/decisions/0146), which the editor of gpui-kit has no place for either: the layer covers the
//! text too.
//!
//! The editor of gpui-kit keeps a strip before its numbers while it has a collection of gutter decorations;
//! an empty one keeps it as wide as the columns that are on, so the text does not move when their data come.
//! The layer is an element of the tab after the editor in the tree: GPUI prepaints the elements in their
//! order, so it draws with the lines, the scroll, the folds and the wrapping of the frame of the editor, and
//! it looks only at the lines on the screen.

use std::{cell::RefCell, rc::Rc};

use gpui_kit::{
    AnyElement, App, Bounds, ContentMask, Element, ElementId, Entity, Focusable as _,
    GlobalElementId, HighlightStyle, Hsla, InspectorElementId, InteractiveElement as _,
    IntoElement as _, LayoutId, MouseButton, ParentElement as _, Pixels, Role, SharedString,
    StatefulInteractiveElement as _, Style, Styled as _, StyledText, TestSupportExt as _, TextRun,
    Window, anchored,
    component::{
        ActiveTheme as _, Sizable as _,
        button::Button,
        h_flex,
        input::{EditorState, GutterDecorationCollection, RopeExt as _},
        tooltip::Tooltip,
        v_flex,
    },
    deferred, div, point,
    prelude::FluentBuilder as _,
    px, relative, size,
};
use rust_i18n::t;
use webcyclone_core::line_changes::{Group, Kind};

use webcyclone_ui::look::{self, AnnotationPart};

use crate::{
    changes::{self, Changes, PANEL_LINES},
    decorations::{self as plugin_decorations, ICON_SLOT, PluginDecorations},
    language::{Marks, marks_width, prepaint_marks},
};

/// A column of the strip.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Column {
    /// Who last changed each line and when (GIT-6).
    Annotations,
    /// The icons of the decorations of plugins (PL-8).
    Decorations,
    /// The marks of inheritance (NAV-8).
    Marks,
    /// The bar of the changes against the base (GIT-1).
    Changes,
}

/// The columns from the left to the numbers: the one place that decides their order. The reference has the
/// bar of the changes between the numbers and the text; the editor of gpui-kit has no place there that we
/// could draw in without a change of the fork, so it is the last column before the numbers (question 6 of
/// docs/decisions/0050). The icons of plugins are left of the marks of the core, which stay next to the
/// numbers where the user knows them (docs/decisions/0075).
pub const ORDER: [Column; 4] = [
    Column::Annotations,
    Column::Decorations,
    Column::Marks,
    Column::Changes,
];

/// The bar of the changes, and its column: a gap before and after it.
pub const BAR: Pixels = px(3.);
pub const CHANGES_WIDTH: Pixels = px(6.);
/// Between the text of an annotation and the next column.
pub const ANNOTATION_GAP: Pixels = px(8.);
/// Where the panel of a change opens, right of its bar.
const PANEL_OFFSET: Pixels = px(4.);

/// Element ids of the layer: `change-bar-<group>`, `annotation-<line from one>`, and of the panel.
pub const CHANGE_BAR_ID: &str = "change-bar";
pub const ANNOTATION_ID: &str = "annotation";
/// Element id of the annotation after the end of the line of the caret (UI-22).
pub const INLINE_ANNOTATION_ID: &str = "inline-annotation";
pub const CHANGE_PANEL_ID: &str = "change-panel";
pub const REVERT_ID: &str = "change-revert";
pub const SHOW_DIFF_ID: &str = "change-show-diff";

/// The first and the last line of the text that the last frame of the editor showed. The visible rows of
/// the editor are as many as fit in its height, also where the folded text has fewer; a row past the last one
/// would be taken for the first line.
pub(crate) fn lines_on_screen(editor: &EditorState) -> Option<(usize, usize)> {
    let rows = editor.visible_row_range()?;
    let display = editor.display_map();
    let last_row = display.display_row_count().saturating_sub(1);
    let first = display.display_row_to_buffer_line(rows.start.min(last_row));
    let last = rows.end.saturating_sub(1).max(rows.start).min(last_row);
    Some((first, display.display_row_to_buffer_line(last)))
}

/// How wide each column is now.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Widths {
    pub annotations: Pixels,
    pub decorations: Pixels,
    pub marks: Pixels,
    pub changes: Pixels,
}

impl Widths {
    pub fn of(&self, column: Column) -> Pixels {
        match column {
            Column::Annotations => self.annotations,
            Column::Decorations => self.decorations,
            Column::Marks => self.marks,
            Column::Changes => self.changes,
        }
    }

    pub fn total(&self) -> Pixels {
        ORDER
            .iter()
            .map(|column| self.of(*column))
            .fold(px(0.), |a, b| a + b)
    }

    /// From the left of the strip to the left of a column.
    pub fn left(&self, column: Column) -> Pixels {
        let before = ORDER.iter().take_while(|other| **other != column);
        before
            .map(|other| self.of(*other))
            .fold(px(0.), |a, b| a + b)
    }
}

/// The widths of the columns that are on.
pub(crate) fn widths(marks: &Marks, changes: &Changes, decorations: &PluginDecorations) -> Widths {
    let annotations = changes
        .annotated()
        .and_then(|annotated| annotated.width())
        .map_or(px(0.), |width| width + ANNOTATION_GAP);
    Widths {
        annotations,
        decorations: if decorations.is_on() {
            ICON_SLOT
        } else {
            px(0.)
        },
        marks: if marks.is_on() { marks_width() } else { px(0.) },
        changes: if changes.is_on() {
            CHANGES_WIDTH
        } else {
            px(0.)
        },
    }
}

/// The empty collection that keeps the strip of a tab, and its width.
#[derive(Default)]
pub(crate) struct Strip {
    collection: Option<GutterDecorationCollection>,
    width: Pixels,
}

impl Strip {
    /// As wide as the columns that are on; none without them.
    pub(crate) fn fit(&mut self, editor: &Entity<EditorState>, width: Pixels, cx: &mut App) {
        if width <= px(0.) {
            if let Some(collection) = self.collection.take() {
                collection.dispose(cx);
            }
            self.width = px(0.);
            return;
        }
        if self.collection.is_some() && self.width == width {
            return;
        }
        self.width = width;
        let collection = editor.update(cx, |editor, cx| {
            editor.set_gutter_decorations_width(width, cx);
            match self.collection.is_some() {
                true => None,
                false => Some(editor.create_gutter_decorations_collection(Vec::new(), cx)),
            }
        });
        if let Some(collection) = collection {
            self.collection = Some(collection);
        }
    }

    pub(crate) fn width(&self) -> Pixels {
        self.width
    }
}

/// What the layer drew in the last frame: for the tests and the readers of the screen.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Drawn {
    pub bars: Vec<DrawnBar>,
    pub annotations: Vec<DrawnAnnotation>,
    /// After the end of the line of the caret, with what of it is in sight: `bounds` are cut at the edges of the
    /// text.
    pub inline: Option<DrawnAnnotation>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct DrawnBar {
    pub group: usize,
    pub kind: Kind,
    pub bounds: Bounds<Pixels>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct DrawnAnnotation {
    /// The line of the editor, from zero.
    pub row: usize,
    pub text: String,
    pub bounds: Bounds<Pixels>,
    /// The pieces of the text after the line of the caret with their colors, in their order; none in the column, which
    /// has one color.
    pub parts: Vec<DrawnPart>,
}

/// A piece of the text after the line of the caret and the color it is drawn with: the pictures of GPUI do not keep
/// colors.
#[derive(Clone, Debug, PartialEq)]
pub struct DrawnPart {
    pub part: AnnotationPart,
    pub text: String,
    pub color: Hsla,
}

/// The layer of a tab.
pub(crate) fn element(
    marks: &Entity<Marks>,
    changes: &Entity<Changes>,
    decorations: &Entity<PluginDecorations>,
    drawn: &Rc<RefCell<Drawn>>,
) -> GutterElement {
    GutterElement {
        marks: marks.clone(),
        changes: changes.clone(),
        decorations: decorations.clone(),
        drawn: drawn.clone(),
        built: Vec::new(),
        inline: None,
    }
}

pub(crate) struct GutterElement {
    marks: Entity<Marks>,
    changes: Entity<Changes>,
    decorations: Entity<PluginDecorations>,
    drawn: Rc<RefCell<Drawn>>,
    built: Vec<AnyElement>,
    /// The annotation after the line of the caret and the part of the text it is cut to.
    inline: Option<(Bounds<Pixels>, AnyElement)>,
}

/// The rows of the editor that this frame shows, and how they are laid out.
struct Frame {
    first: usize,
    last: usize,
    line_height: Pixels,
    left: Pixels,
}

impl Element for GutterElement {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        Some("gutter-layer".into())
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    /// Over the whole text of the tab, taking no place.
    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let style = Style {
            position: gpui_kit::Position::Absolute,
            inset: gpui_kit::Edges {
                top: px(0.).into(),
                left: px(0.).into(),
                ..Default::default()
            },
            size: gpui_kit::Size {
                width: relative(1.).into(),
                height: relative(1.).into(),
            },
            ..Style::default()
        };
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        self.built.clear();
        self.inline = None;
        let mut drawn = Drawn::default();
        self.tell_shown(cx);
        let widths = widths(
            self.marks.read(cx),
            self.changes.read(cx),
            self.decorations.read(cx),
        );
        let frame = {
            let editor = self.changes.read(cx).editor().read(cx);
            let (Some((first, last)), Some(line_height)) =
                (lines_on_screen(editor), editor.line_height())
            else {
                *self.drawn.borrow_mut() = drawn;
                return;
            };
            Frame {
                first,
                last,
                line_height,
                left: editor.input_bounds().origin.x,
            }
        };
        let mut items: Vec<(Bounds<Pixels>, AnyElement)> = Vec::new();
        self.annotations(&frame, &widths, &mut items, &mut drawn, window, cx);
        self.bars(&frame, &widths, &mut items, &mut drawn, cx);
        let marks_left = frame.left + widths.left(Column::Marks);
        let icons_left = frame.left + widths.left(Column::Decorations);
        window.with_content_mask(Some(ContentMask { bounds }), |window| {
            for (place, mut element) in items {
                element.prepaint_as_root(place.origin, place.size.into(), window, cx);
                self.built.push(element);
            }
            self.built
                .extend(prepaint_marks(&self.marks, marks_left, window, cx));
            self.built.extend(plugin_decorations::prepaint(
                &self.decorations,
                icons_left,
                window,
                cx,
            ));
        });
        if let Some((text, place, mut element, shown)) = self.inline(&frame, window, cx) {
            window.with_content_mask(Some(ContentMask { bounds: text }), |window| {
                element.prepaint_as_root(place.origin, place.size.into(), window, cx);
            });
            self.inline = Some((text, element));
            drawn.inline = Some(shown);
        }
        *self.drawn.borrow_mut() = drawn;
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        window.with_content_mask(Some(ContentMask { bounds }), |window| {
            for element in &mut self.built {
                element.paint(window, cx);
            }
            if let Some((text, element)) = &mut self.inline {
                window.with_content_mask(Some(ContentMask { bounds: *text }), |window| {
                    element.paint(window, cx);
                });
            }
        });
    }
}

impl GutterElement {
    /// The changes hear that the tab is in front, after its first frame there: the annotations are asked then for the
    /// text after the line of the caret (UI-22), and the opening of a file does not wait for the question. A tab
    /// behind another one draws no frames; it hears that it went behind from the dock.
    fn tell_shown(&self, cx: &mut App) {
        if self.changes.read(cx).is_shown() {
            return;
        }
        let changes = self.changes.downgrade();
        cx.defer(move |cx| {
            let _ = changes.update(cx, |changes, cx| changes.came_to_the_front(cx));
        });
    }

    /// The annotation after the end of the line of the main caret (UI-22): italic text of the code font, each part
    /// in its color ([`look::annotation_color`]), underlined under the pointer, [`look::INLINE_ANNOTATION_GAP`] after
    /// the last character, cut at the right edge of the text. Only in an editor with the focus. Not a part of the
    /// document: the editor does not select it, copy it, search it or put the caret in it; a click on it is the click
    /// on an annotation of the column. Returns the part of the text it is cut to, where it is, the element and what a
    /// test sees of it.
    fn inline(
        &self,
        frame: &Frame,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<(Bounds<Pixels>, Bounds<Pixels>, AnyElement, DrawnAnnotation)> {
        let changes = self.changes.read(cx);
        let (line, label) = changes.inline_annotation()?;
        let editor = changes.editor().read(cx);
        if !editor.focus_handle(cx).is_focused(window) || line < frame.first || line > frame.last {
            return None;
        }
        let display = editor.display_map();
        // A folded line ends inside its fold, which the editor writes over.
        let folded = display
            .folded_ranges()
            .iter()
            .any(|fold| fold.start_line == line);
        if display.is_buffer_line_hidden(line) || folded {
            return None;
        }
        let end = editor.text().line_end_offset(line);
        let row = editor.range_to_bounds(&(end..end))?;
        let input = editor.input_bounds();
        let text_left = input.left() + editor.text_origin_offset()?;
        let text = Bounds::from_corners(point(text_left, input.top()), input.bottom_right());
        let (family, font_size) = {
            let theme = cx.theme();
            (theme.mono_font_family.clone(), theme.mono_font_size)
        };
        let parts: Vec<DrawnPart> = label
            .inline_parts
            .iter()
            .map(|(range, part)| DrawnPart {
                part: *part,
                text: label.inline[range.clone()].to_owned(),
                color: look::annotation_color(*part, cx),
            })
            .collect();
        let highlights: Vec<_> = (label.inline_parts.iter().zip(&parts))
            .map(|((range, _), drawn)| {
                let style = HighlightStyle {
                    color: Some(drawn.color),
                    ..HighlightStyle::default()
                };
                (range.clone(), style)
            })
            .collect();
        let left = row.origin.x + look::INLINE_ANNOTATION_GAP;
        let width = shaped_width(&label.inline, family.clone(), font_size, true, window);
        let place = Bounds::new(point(left, row.origin.y), size(width, frame.line_height));
        let seen = place.intersect(&text);
        if seen.size.width <= px(0.) || seen.size.height <= px(0.) {
            return None;
        }
        let clicked = self.changes.downgrade();
        let (tooltip, revision) = (label.tooltip.clone(), label.revision.clone());
        let reader = t!(
            "annotations.inline_reader",
            line = line + 1,
            text = label.inline
        );
        let element = div()
            .id(INLINE_ANNOTATION_ID)
            .test_support()
            .role(Role::Button)
            .aria_label(reader.into_owned())
            .aria_description(label.tooltip.clone())
            .size_full()
            .overflow_hidden()
            .whitespace_nowrap()
            .font_family(family)
            .italic()
            .text_size(font_size)
            .line_height(frame.line_height)
            .hover(|this| this.underline())
            .cursor_pointer()
            .block_mouse_except_scroll()
            .tooltip(move |window, cx| Tooltip::new(tooltip.clone()).build(window, cx))
            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                cx.stop_propagation();
                let _ = clicked.update(cx, |changes, cx| changes.annotation_clicked(&revision, cx));
            })
            .child(StyledText::new(label.inline.clone()).with_highlights(highlights))
            .into_any_element();
        let shown = DrawnAnnotation {
            row: line,
            text: label.inline.to_string(),
            bounds: seen,
            parts,
        };
        Some((text, place, element, shown))
    }

    /// The bars of the groups on the screen: from the top of the first line to the bottom of the last (of a
    /// wrapped line, its last row); a group in a fold marks the row of the fold; a deletion is a short mark
    /// on the boundary of two lines.
    fn bars(
        &self,
        frame: &Frame,
        widths: &Widths,
        items: &mut Vec<(Bounds<Pixels>, AnyElement)>,
        drawn: &mut Drawn,
        cx: &App,
    ) {
        let changes = self.changes.read(cx);
        if widths.changes <= px(0.) {
            return;
        }
        let editor = changes.editor().read(cx);
        let display = editor.display_map();
        let text = editor.text();
        let last_line = text.lines_len().saturating_sub(1);
        let top_of = |line: usize| {
            let start = text.line_start_offset(line.min(last_line));
            editor
                .range_to_bounds(&(start..start))
                .map(|row| row.origin.y)
        };
        // The bottom of the last row of a line; the end of the first line of a fold is in the fold.
        let bottom_of = |line: usize| {
            let end = text.line_end_offset(line.min(last_line));
            let end = editor.range_to_bounds(&(end..end)).map(|row| row.bottom());
            end.or_else(|| top_of(line).map(|top| top + frame.line_height))
        };
        // The line a hidden line is shown in: the first line of its fold.
        let shown_line = |line: usize| -> usize {
            if !display.is_buffer_line_hidden(line) {
                return line;
            }
            let folds = display.folded_ranges().iter();
            let fold = folds
                .filter(|fold| fold.start_line < line && line <= fold.end_line)
                .min_by_key(|fold| fold.start_line);
            fold.map_or(line, |fold| fold.start_line)
        };
        let colors = webcyclone_ui::ThemeRoles::global(cx).vcs;
        let bar_left = frame.left + widths.left(Column::Changes) + px(1.);
        let groups = changes.groups();
        let from =
            groups.partition_point(|group| group.new.end.max(group.new.start + 1) <= frame.first);
        for (index, group) in groups.iter().enumerate().skip(from) {
            if group.new.start > frame.last + 1 {
                break;
            }
            let kind = group.kind();
            let place = match kind {
                Kind::Deleted => {
                    let line = shown_line(group.new.start.min(frame.last));
                    let y = match group.new.start > frame.last || group.new.start > last_line {
                        true => bottom_of(line),
                        false => top_of(line),
                    };
                    let Some(y) = y else { continue };
                    Bounds::new(
                        point(bar_left - px(1.), y - px(3.)),
                        size(BAR + px(2.), px(6.)),
                    )
                }
                Kind::Added | Kind::Modified => {
                    let start = shown_line(group.new.start).max(frame.first);
                    let end = shown_line(group.new.end - 1).min(frame.last);
                    let (Some(top), Some(bottom)) = (top_of(start), bottom_of(end)) else {
                        continue;
                    };
                    Bounds::new(point(bar_left, top), size(BAR, (bottom - top).max(px(2.))))
                }
            };
            let label = bar_label(group);
            let changed = self.changes.downgrade();
            let at = point(place.right() + PANEL_OFFSET, place.origin.y);
            let element = div()
                .id((CHANGE_BAR_ID, index))
                .test_support()
                .role(Role::Button)
                .aria_label(label)
                .size_full()
                .bg(changes::color(kind, &colors))
                .cursor_pointer()
                .block_mouse_except_scroll()
                .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                    cx.stop_propagation();
                    let _ = changed.update(cx, |changes, cx| changes.toggle_panel(index, at, cx));
                })
                .into_any_element();
            drawn.bars.push(DrawnBar {
                group: index,
                kind,
                bounds: place,
            });
            items.push((place, element));
        }
    }

    /// The annotation of each line on the screen whose line of the base has one; a changed line has none.
    fn annotations(
        &self,
        frame: &Frame,
        widths: &Widths,
        items: &mut Vec<(Bounds<Pixels>, AnyElement)>,
        drawn: &mut Drawn,
        window: &mut Window,
        cx: &mut App,
    ) {
        let Some(annotated) = self.changes.read(cx).annotated().cloned() else {
            return;
        };
        let (family, font_size, muted, foreground) = {
            let theme = cx.theme();
            let font = (theme.mono_font_family.clone(), theme.mono_font_size);
            (font.0, font.1, theme.muted_foreground, theme.foreground)
        };
        if annotated.width().is_none() {
            // The first frame with them measures them; the strip takes the width with the next one.
            let width = widest(&annotated.labels, family.clone(), font_size, window);
            annotated.set_width(width);
            let changed = self.changes.downgrade();
            cx.defer(move |cx| {
                let _ = changed.update(cx, |_, cx| cx.notify());
            });
            return;
        }
        if widths.annotations <= px(0.) {
            return;
        }
        let changes = self.changes.read(cx);
        let editor = changes.editor().read(cx);
        let display = editor.display_map();
        let text = editor.text();
        let left = frame.left + widths.left(Column::Annotations);
        let width = widths.annotations - ANNOTATION_GAP;
        for line in frame.first..=frame.last.min(text.lines_len().saturating_sub(1)) {
            if display.is_buffer_line_hidden(line) {
                continue;
            }
            let Some(label) = changes.annotation(line) else {
                continue;
            };
            let start = text.line_start_offset(line);
            let Some(row) = editor.range_to_bounds(&(start..start)) else {
                continue;
            };
            let place = Bounds::new(point(left, row.origin.y), size(width, frame.line_height));
            let clicked = self.changes.downgrade();
            let (tooltip, revision) = (label.tooltip.clone(), label.revision.clone());
            let element = div()
                .id((ANNOTATION_ID, line + 1))
                .test_support()
                .role(Role::Button)
                .aria_label(label.tooltip.clone())
                .size_full()
                .overflow_hidden()
                .whitespace_nowrap()
                .font_family(family.clone())
                .text_size(font_size)
                .line_height(frame.line_height)
                .text_color(muted)
                .hover(move |this| this.text_color(foreground))
                .cursor_pointer()
                .block_mouse_except_scroll()
                .tooltip(move |window, cx| Tooltip::new(tooltip.clone()).build(window, cx))
                .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                    cx.stop_propagation();
                    let _ =
                        clicked.update(cx, |changes, cx| changes.annotation_clicked(&revision, cx));
                })
                .child(label.text.clone())
                .into_any_element();
            drawn.annotations.push(DrawnAnnotation {
                row: line,
                text: label.text.to_string(),
                bounds: place,
                parts: Vec::new(),
            });
            items.push((place, element));
        }
    }
}

/// The widest label, shaped with the font of the column: the column is as wide as its content.
fn widest(
    labels: &[changes::Label],
    family: SharedString,
    font_size: Pixels,
    window: &mut Window,
) -> Pixels {
    let mut texts: Vec<&SharedString> = labels.iter().map(|label| &label.text).collect();
    texts.sort();
    texts.dedup();
    texts
        .into_iter()
        .map(|text| shaped_width(text, family.clone(), font_size, false, window))
        .fold(px(0.), Pixels::max)
}

/// How wide a text is in a font of the code, upright or italic.
fn shaped_width(
    text: &SharedString,
    family: SharedString,
    font_size: Pixels,
    italic: bool,
    window: &mut Window,
) -> Pixels {
    let font = gpui_kit::Font {
        family,
        style: match italic {
            true => gpui_kit::FontStyle::Italic,
            false => gpui_kit::FontStyle::Normal,
        },
        ..Default::default()
    };
    let run = TextRun {
        len: text.len(),
        font,
        color: gpui_kit::black(),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let line = window
        .text_system()
        .shape_line(text.clone(), font_size, &[run], None);
    line.width
}

/// What a reader of the screen hears of a bar and the title of its panel: what changed, in which lines (from
/// one).
fn bar_label(group: &Group) -> SharedString {
    let (first, last) = (group.new.start + 1, group.new.end.max(group.new.start + 1));
    let one = first == last;
    let label = match (group.kind(), one) {
        (Kind::Added, true) => t!("gutter.added_one", line = first),
        (Kind::Added, false) => t!("gutter.added", first = first, last = last),
        (Kind::Modified, true) => t!("gutter.modified_one", line = first),
        (Kind::Modified, false) => t!("gutter.modified", first = first, last = last),
        (Kind::Deleted, _) => t!("gutter.deleted", line = first),
    };
    label.into_owned().into()
}

/// The panel of a change (GIT-1): its old lines, Revert, Show Diff when the provider has a command for it.
/// Over everything, next to its bar; a click elsewhere closes it, as an edit does.
pub(crate) fn panel(changes: &Entity<Changes>, cx: &App) -> Option<AnyElement> {
    let state = changes.read(cx);
    let open = state.panel()?;
    let group = state.groups().get(open.group)?.clone();
    let theme = cx.theme();
    let old = state.old_text(&group);
    let mut lines: Vec<SharedString> = old
        .split_inclusive('\n')
        .map(|line| SharedString::from(line.trim_end_matches(['\n', '\r']).to_owned()))
        .collect();
    let more = lines.len().saturating_sub(PANEL_LINES);
    lines.truncate(PANEL_LINES);
    let index = open.group;
    let reverted = changes.downgrade();
    let revert = Button::new(REVERT_ID)
        .label(t!("gutter.revert").into_owned())
        .xsmall()
        .outline()
        .tab_stop(false)
        .on_click(move |_, window, cx| {
            let _ = reverted.update(cx, |changes, cx| changes.revert(&[index], window, cx));
        });
    let shown = changes.downgrade();
    let show_diff = state.diff_command().map(|_| {
        Button::new(SHOW_DIFF_ID)
            .label(t!("gutter.show_diff").into_owned())
            .xsmall()
            .outline()
            .tab_stop(false)
            .on_click(move |_, _, cx| {
                let _ = shown.update(cx, |changes, cx| changes.show_diff(index, cx));
            })
    });
    let closed = changes.downgrade();
    let title = bar_label(&group);
    let nothing_before = group.old.is_empty();
    let panel = v_flex()
        .id(CHANGE_PANEL_ID)
        .test_support()
        .role(Role::Dialog)
        .aria_label(title.clone())
        .occlude()
        .min_w(px(320.))
        .max_w(px(720.))
        .p_2()
        .gap_1()
        .bg(theme.popover)
        .text_color(theme.popover_foreground)
        .border_1()
        .border_color(theme.border)
        .rounded_md()
        .shadow_md()
        .on_mouse_down_out(move |_, _, cx| {
            let _ = closed.update(cx, |changes, cx| changes.close_panel(cx));
        })
        .child(
            h_flex()
                .gap_2()
                .child(
                    div()
                        .flex_1()
                        .text_size(webcyclone_ui::look::TEXT_SIZE)
                        .child(title),
                )
                .child(revert)
                .children(show_diff),
        )
        .child(
            v_flex()
                .font_family(theme.mono_font_family.clone())
                .text_size(theme.mono_font_size)
                .when(nothing_before, |this| {
                    this.child(
                        div()
                            .text_color(theme.muted_foreground)
                            .child(t!("gutter.nothing_before").into_owned()),
                    )
                })
                .children(lines.into_iter().map(|line| {
                    div()
                        .whitespace_nowrap()
                        .overflow_hidden()
                        .bg(theme.danger.opacity(0.12))
                        .child(line)
                }))
                .when(more > 0, |this| {
                    this.child(
                        div()
                            .text_color(theme.muted_foreground)
                            .child(t!("gutter.more_lines", count = more).into_owned()),
                    )
                }),
        );
    let panel = deferred(
        anchored()
            .position(open.at)
            .snap_to_window_with_margin(px(8.))
            .child(panel),
    )
    .with_priority(1);
    Some(panel.into_any_element())
}
