//! The tab Console of the window Git (UI-25, decision 48 of docs/plans/stage-6b.md, docs/decisions/0150): the lines
//! of [`Console`] in the monospace font of the editor. At the left a column of buttons — soft wrap, scroll to the end,
//! clear — each running its command of the registry (UI-4); at the right the lines: a command with its time and the
//! folder of the repository muted, what the run wrote, the errors in the color of an error of the theme. The whole
//! command of a line is its tooltip.
//!
//! - The list follows its end while the lines come, until the person scrolls up; at the end again, or with Scroll to
//!   the End, it follows again (the tail mode of the list of GPUI). Only the lines in sight are made.
//! - Without soft wrap a line is one line, and the lines scroll sideways together; with it a long line wraps.
//! - The text is selected with the mouse — a press, a drag, Shift with a press to extend — and Copy from Git Console
//!   (Cmd+C) puts what is selected on the clipboard as it is shown.
//! - An empty console says what comes into it and what does not.

use std::{
    cell::RefCell,
    collections::{HashMap, VecDeque},
    ops::Range,
    rc::Rc,
    sync::Arc,
};

use gpui_kit::{
    AnyElement, App, ClipboardItem, Context, ElementId, FocusHandle, Focusable, FollowMode,
    HighlightStyle, Hsla, InteractiveElement as _, IntoElement, ListAlignment, ListState,
    MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement as _, Pixels, Point,
    Render, Role, ScrollHandle, SharedString, StatefulInteractiveElement as _, Styled as _,
    StyledText, Task, TestSupportExt as _, TextLayout, Window, canvas,
    component::{
        ActiveTheme as _, Icon, IconName, Selectable as _, Sizable as _,
        button::{Button, ButtonVariants as _},
        h_flex,
        tooltip::Tooltip,
        v_flex,
    },
    div, font, list,
    prelude::FluentBuilder as _,
    px,
};
use webcyclone_view_api::{ViewHost, guarded, guarded_listener};

use crate::console::{CLEAR, Console, Line, LineKind, SCROLL_TO_END, SOFT_WRAP};

/// Element id of the tab: the column of buttons and the lines.
pub const CONSOLE_ID: &str = "git-console";
/// Element id of the lines, a log for assistive technology.
pub const LINES_ID: &str = "git-console-lines";
/// Element id of what an empty console says.
pub const EMPTY_ID: &str = "git-console-empty";
/// Element ids of the buttons.
pub const WRAP_ID: &str = "git-console-wrap";
pub const END_ID: &str = "git-console-end";
pub const CLEAR_ID: &str = "git-console-clear";

/// Element id of a line by its number in the console.
pub fn line_id(number: u64) -> ElementId {
    ElementId::NamedInteger("git-console-line".into(), number)
}

/// Where a panic of a listener of the view is said to be (REL-1).
const PLACE: &str = "views/console.rs listener";

/// How far the list makes lines beyond the ones in sight.
const OVERDRAW: Pixels = px(200.);

/// The width of the column of buttons.
const COLUMN: Pixels = px(32.);

/// The picture of Soft-Wrap: lines, the middle one turning back under itself. A drawing of our own, in the form of the
/// icons of gpui-kit.
const WRAP_ICON: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M3 5h18"/><path d="M3 11h14a3 3 0 0 1 0 6h-5"/><path d="m14 15-2 2 2 2"/><path d="M3 17h5"/></svg>"#;

/// A place in the text of the console: a line by its number, a byte of its text as it is shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Spot {
    pub line: u64,
    pub at: usize,
}

/// The view of the tab.
pub struct ConsoleView {
    console: Arc<Console>,
    host: Rc<dyn ViewHost>,
    focus: FocusHandle,
    /// The lines the view has, the oldest first.
    lines: VecDeque<Arc<Line>>,
    list: ListState,
    wrap: bool,
    /// Where a selection started and where it ends now.
    selection: Option<(Spot, Spot)>,
    /// The left button is down after a press in the lines.
    selecting: bool,
    /// The text of each line that the last frame drew, by its number: where a press or a drag is in the text.
    drawn: Rc<RefCell<HashMap<u64, TextLayout>>>,
    /// The most characters of a line: how wide the lines are without soft wrap.
    widest: usize,
    sideways: ScrollHandle,
    _news: Task<()>,
}

impl ConsoleView {
    pub fn new(
        console: Arc<Console>,
        host: Rc<dyn ViewHost>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let news = {
            let console = console.clone();
            cx.spawn(async move |this, cx| {
                let mut seen = console.seen();
                loop {
                    let generation = console.after(seen).await;
                    let news = console.news(seen);
                    seen = generation.max(news.generation);
                    if !news.lines {
                        continue;
                    }
                    if this.update(cx, |this, cx| this.take_lines(cx)).is_err() {
                        return;
                    }
                }
            })
        };
        let list = ListState::new(0, ListAlignment::Top, OVERDRAW);
        list.set_follow_mode(FollowMode::Tail);
        let mut view = Self {
            console,
            host,
            focus: cx.focus_handle().tab_stop(true),
            lines: VecDeque::new(),
            list,
            wrap: false,
            selection: None,
            selecting: false,
            drawn: Rc::default(),
            widest: 0,
            sideways: ScrollHandle::new(),
            _news: news,
        };
        view.take_lines(cx);
        view
    }

    /// The lines of the console that came and went since the view looked last.
    fn take_lines(&mut self, cx: &mut Context<Self>) {
        let last = self.lines.back().map(|line| line.number);
        let (oldest, newer) = self.console.since(last);
        let gone = self
            .lines
            .iter()
            .take_while(|line| line.number < oldest)
            .count();
        if gone > 0 {
            self.lines.drain(..gone);
            self.list.splice(0..gone, 0);
            if self.lines.is_empty() {
                self.widest = 0;
            }
        }
        if !newer.is_empty() {
            let start = self.lines.len();
            for line in &newer {
                self.widest = self.widest.max(self.text_of(line).chars().count());
            }
            self.lines.extend(newer);
            self.list.splice(start..start, self.lines.len() - start);
        }
        // A selection whose lines went goes too.
        let first = self.lines.front().map(|line| line.number);
        if let Some((anchor, head)) = self.selection
            && first.is_none_or(|first| anchor.line.min(head.line) < first)
        {
            self.selection = None;
        }
        cx.notify();
    }

    /// The text of a line as it is shown and copied.
    fn text_of(&self, line: &Line) -> SharedString {
        match &line.ending {
            Some(ending) => self.host.message(ending),
            None => line.text.clone().into(),
        }
    }

    /// Soft-Wrap Git Console.
    pub fn toggle_wrap(&mut self, cx: &mut Context<Self>) {
        self.wrap = !self.wrap;
        self.list.remeasure();
        cx.notify();
    }

    /// Scroll Git Console to the End: at the last line, and following the lines that come again.
    pub fn scroll_to_end(&mut self, cx: &mut Context<Self>) {
        self.list.set_follow_mode(FollowMode::Tail);
        cx.notify();
    }

    /// Clear Git Console: the lines of the console go, for the view and for the console.
    pub fn clear(&mut self, cx: &mut Context<Self>) {
        self.console.clear();
        self.selection = None;
        self.take_lines(cx);
    }

    /// Copy from Git Console: what is selected, on the clipboard; nothing when nothing is.
    pub fn copy(&mut self, cx: &mut Context<Self>) {
        if let Some(text) = self.selected_text() {
            cx.write_to_clipboard(ClipboardItem::new_string(text));
        }
    }

    // What the tests and the pictures look at.

    /// The lines as they are shown, the oldest first.
    pub fn texts(&self) -> Vec<String> {
        let texts = self.lines.iter().map(|line| self.text_of(line).to_string());
        texts.collect()
    }

    /// The lines with what they are.
    pub fn kinds(&self) -> Vec<LineKind> {
        self.lines.iter().map(|line| line.kind).collect()
    }

    pub fn is_wrapped(&self) -> bool {
        self.wrap
    }

    /// The list follows the lines that come: it is at its end.
    pub fn follows_the_end(&self) -> bool {
        self.list.is_following_tail()
    }

    /// The index of the first line in sight.
    pub fn first_in_sight(&self) -> usize {
        self.list.logical_scroll_top().item_ix
    }

    /// The selection as a range of places, the earlier first; `None` without one or when it is empty.
    pub fn selected(&self) -> Option<(Spot, Spot)> {
        let (anchor, head) = self.selection?;
        match anchor.cmp(&head) {
            std::cmp::Ordering::Equal => None,
            std::cmp::Ordering::Less => Some((anchor, head)),
            std::cmp::Ordering::Greater => Some((head, anchor)),
        }
    }

    /// What is selected, as Copy puts it on the clipboard: the lines joined with new lines.
    pub fn selected_text(&self) -> Option<String> {
        let (start, end) = self.selected()?;
        let lines = self.lines.iter();
        let lines = lines.filter(|line| line.number >= start.line && line.number <= end.line);
        let parts: Vec<String> = lines
            .map(|line| {
                let text = self.text_of(line);
                let range = part(&text, line.number, start, end);
                text[range].to_owned()
            })
            .collect();
        Some(parts.join("\n"))
    }

    /// The color of an error of the theme, which the errors have: for the tests, the snapshots of GPUI have no colors.
    pub fn color_of(kind: LineKind, cx: &App) -> Hsla {
        match kind {
            LineKind::Error => cx.theme().danger,
            LineKind::Command | LineKind::Output => cx.theme().foreground,
        }
    }

    /// Where in the text a point of the window is: on the line drawn there, before the first line or after the last.
    fn spot_at(&self, position: Point<Pixels>) -> Option<Spot> {
        let drawn = self.drawn.borrow();
        let mut lines: Vec<(&u64, &TextLayout)> = drawn.iter().collect();
        lines.sort_by_key(|(number, _)| **number);
        let (first, last) = (lines.first()?, lines.last()?);
        let found = lines.iter().find(|(_, layout)| {
            let bounds = layout.bounds();
            position.y >= bounds.top() && position.y < bounds.bottom()
        });
        let (number, layout) = match found {
            Some(found) => *found,
            None if position.y < first.1.bounds().top() => {
                return Some(Spot {
                    line: *first.0,
                    at: 0,
                });
            }
            None => {
                let at = last.1.len();
                return Some(Spot { line: *last.0, at });
            }
        };
        let at = match layout.index_for_position(position) {
            Ok(at) | Err(at) => at,
        };
        Some(Spot {
            line: *number,
            at: at.min(layout.len()),
        })
    }

    fn press(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus, cx);
        let Some(spot) = self.spot_at(event.position) else {
            return;
        };
        let anchor = match (event.modifiers.shift, self.selection) {
            (true, Some((anchor, _))) => anchor,
            _ => spot,
        };
        self.selection = Some((anchor, spot));
        self.selecting = true;
        cx.notify();
    }

    fn drag(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        if !self.selecting || event.pressed_button != Some(MouseButton::Left) {
            return;
        }
        let (Some((anchor, _)), Some(spot)) = (self.selection, self.spot_at(event.position)) else {
            return;
        };
        self.selection = Some((anchor, spot));
        cx.notify();
    }

    fn release(&mut self, cx: &mut Context<Self>) {
        if std::mem::take(&mut self.selecting) {
            cx.notify();
        }
    }

    fn render_line(&self, index: usize, cx: &mut Context<Self>) -> AnyElement {
        let Some(line) = self.lines.get(index) else {
            return div().into_any_element();
        };
        let text = self.text_of(line);
        let theme = cx.theme();
        let selected = self
            .selected()
            .map(|(start, end)| part(&text, line.number, start, end));
        let selected = selected.filter(|range| !range.is_empty());
        let muted = line.muted.min(text.len());
        let highlights = highlights(
            text.len(),
            muted,
            theme.muted_foreground,
            selected,
            theme.selection,
        );
        let styled = StyledText::new(text.clone()).with_highlights(highlights);
        let layout = styled.layout().clone();
        let (drawn, number) = (self.drawn.clone(), line.number);
        // Kept when the line is laid out in sight, not when the list only measures it.
        let keep = canvas(
            move |_, _, _| {
                drawn.borrow_mut().insert(number, layout);
            },
            |_, _, _, _| {},
        )
        .absolute()
        .size_0();
        let whole = line.whole.clone();
        div()
            .id(line_id(line.number))
            .test_support()
            .relative()
            .role(Role::ListItem)
            .aria_label(text)
            .px_2()
            .text_color(Self::color_of(line.kind, cx))
            .when(!self.wrap, |line| line.whitespace_nowrap())
            .when_some(whole, |line, whole| {
                let tooltip = SharedString::from(whole);
                line.aria_description(tooltip.clone())
                    .tooltip(move |window, cx| Tooltip::new(tooltip.clone()).build(window, cx))
            })
            .child(styled)
            .child(keep)
            .into_any_element()
    }

    fn render_buttons(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let host = self.host.clone();
        let button = |id: &'static str, command: &'static str, icon: Icon| {
            let host = host.clone();
            let title = host.text(&format!("commands.{}", command.trim_start_matches("git.")));
            Button::new(id)
                .icon(icon)
                .ghost()
                .small()
                .tab_stop(false)
                .accessibility_label(title.clone())
                .tooltip(title)
                .on_click(guarded(
                    "views/console.rs on_click",
                    move |_: &gpui_kit::ClickEvent, window: &mut Window, cx: &mut App| {
                        host.run(command, window, cx)
                    },
                ))
        };
        v_flex()
            .id("git-console-buttons")
            .role(Role::Toolbar)
            .flex_none()
            .w(COLUMN)
            .h_full()
            .py_1()
            .gap_1()
            .items_center()
            .border_r_1()
            .border_color(cx.theme().border)
            .child(button(WRAP_ID, SOFT_WRAP, Icon::default().data(WRAP_ICON)).selected(self.wrap))
            .child(button(
                END_ID,
                SCROLL_TO_END,
                Icon::new(IconName::ArrowDown),
            ))
            .child(button(CLEAR_ID, CLEAR, Icon::new(IconName::Delete)))
    }

    fn render_lines(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme();
        if self.lines.is_empty() {
            return div()
                .id(EMPTY_ID)
                .test_support()
                .role(Role::Status)
                .aria_label(self.host.text("console.empty"))
                .size_full()
                .p_4()
                .flex()
                .justify_center()
                .text_color(theme.muted_foreground)
                .child(self.host.text("console.empty"))
                .into_any_element();
        }
        let rows = cx.processor(|this, index: usize, _, cx| this.render_line(index, cx));
        let lines = list(self.list.clone(), rows).size_full();
        let lines = match self.wrap {
            true => div().size_full().child(lines).into_any_element(),
            // One line a line: as wide as the widest, the lines scroll sideways together.
            false => {
                let family = theme.mono_font_family.clone();
                let size = theme.mono_font_size;
                let text = window.text_system();
                let advance = text.advance(text.resolve_font(&font(family)), size, 'm');
                let advance = advance.map_or(size * 0.6, |advance| advance.width);
                let width = advance * self.widest as f32 + px(32.);
                div()
                    .id("git-console-sideways")
                    .size_full()
                    .overflow_x_scroll()
                    .track_scroll(&self.sideways)
                    .child(div().h_full().min_w_full().w(width).child(lines))
                    .into_any_element()
            }
        };
        div()
            .id(LINES_ID)
            .test_support()
            .role(Role::Log)
            .aria_label(self.host.text("console.label"))
            .flex_1()
            .min_w_0()
            .h_full()
            .py_1()
            .on_mouse_down(
                MouseButton::Left,
                guarded_listener(cx, PLACE, |this, event: &MouseDownEvent, window, cx| {
                    this.press(event, window, cx);
                }),
            )
            .on_mouse_move(guarded_listener(
                cx,
                PLACE,
                |this, event: &MouseMoveEvent, _, cx| this.drag(event, cx),
            ))
            .on_mouse_up(
                MouseButton::Left,
                guarded_listener(cx, PLACE, |this, _: &MouseUpEvent, _, cx| {
                    this.release(cx);
                }),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                guarded_listener(cx, PLACE, |this, _: &MouseUpEvent, _, cx| {
                    this.release(cx);
                }),
            )
            .child(lines)
            .into_any_element()
    }
}

/// The part of the text of the line `number` between two places, at the bounds of its characters.
fn part(text: &str, number: u64, start: Spot, end: Spot) -> Range<usize> {
    let at = |spot: Spot| {
        let mut at = spot.at.min(text.len());
        while !text.is_char_boundary(at) {
            at -= 1;
        }
        at
    };
    let from = if number == start.line { at(start) } else { 0 };
    let to = if number == end.line {
        at(end)
    } else {
        text.len()
    };
    from..to.max(from)
}

/// The colors of the parts of a line: the time and the folder of a command muted, what is selected on the color of a
/// selection of the theme. The ranges are in order and do not overlap.
fn highlights(
    len: usize,
    muted: usize,
    muted_color: Hsla,
    selected: Option<Range<usize>>,
    selection: Hsla,
) -> Vec<(Range<usize>, HighlightStyle)> {
    let mut bounds = vec![0, muted, len];
    if let Some(selected) = &selected {
        bounds.extend([selected.start, selected.end]);
    }
    bounds.sort_unstable();
    bounds.dedup();
    let pieces = bounds.windows(2).filter_map(|pair| {
        let range = pair[0]..pair[1];
        let is_muted = range.end <= muted;
        let is_selected = selected
            .as_ref()
            .is_some_and(|selected| selected.start <= range.start && range.end <= selected.end);
        (is_muted || is_selected).then(|| {
            let style = HighlightStyle {
                color: is_muted.then_some(muted_color),
                background_color: is_selected.then_some(selection),
                ..HighlightStyle::default()
            };
            (range, style)
        })
    });
    pieces.collect()
}

impl Focusable for ConsoleView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for ConsoleView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // The lines of this frame say again where they are.
        self.drawn.borrow_mut().clear();
        let theme = cx.theme();
        let (family, size) = (theme.mono_font_family.clone(), theme.mono_font_size);
        let background = theme.background;
        h_flex()
            .id(CONSOLE_ID)
            .test_support()
            .track_focus(&self.focus)
            .size_full()
            .bg(background)
            .font_family(family)
            .text_size(size)
            .child(self.render_buttons(cx))
            .child(self.render_lines(window, cx))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// UI-25: the time and the folder of a command are muted, the selection has its background, and the pieces are
    /// in order without overlapping, also where the two meet.
    #[test]
    fn ui25_the_parts_of_a_line_have_their_colors() {
        let (muted, selection) = (Hsla::red(), Hsla::blue());
        let none = highlights(30, 0, muted, None, selection);
        assert!(none.is_empty());
        let pieces = highlights(30, 10, muted, Some(5..20), selection);
        let ranges: Vec<_> = pieces.iter().map(|(range, _)| range.clone()).collect();
        assert_eq!(ranges, [0..5, 5..10, 10..20]);
        assert_eq!(pieces[0].1.color, Some(muted));
        assert_eq!(pieces[0].1.background_color, None);
        assert_eq!(pieces[1].1.color, Some(muted));
        assert_eq!(pieces[1].1.background_color, Some(selection));
        assert_eq!(pieces[2].1.color, None);
        assert_eq!(pieces[2].1.background_color, Some(selection));
    }

    /// UI-25: a selection over lines takes the end of the first, the whole lines between and the start of the last, at
    /// the bounds of characters.
    #[test]
    fn ui25_a_selection_takes_its_part_of_each_line() {
        let start = Spot { line: 3, at: 2 };
        let end = Spot { line: 5, at: 4 };
        assert_eq!(part("abcdef", 3, start, end), 2..6);
        assert_eq!(part("abcdef", 4, start, end), 0..6);
        assert_eq!(part("abcdef", 5, start, end), 0..4);
        // In the middle of a letter of two bytes: at its start.
        assert_eq!(
            part("жук", 3, Spot { line: 3, at: 1 }, Spot { line: 3, at: 5 }),
            0..4
        );
    }
}
