//! Go to Line (NAV-7): a field above the text for `line` or `line:column`, counted from 1. The column is
//! a grapheme cluster, as in the column selection.

use gpui_kit::{
    App, AppContext as _, Context, Entity, EventEmitter, FocusHandle, Focusable as _,
    InteractiveElement as _, IntoElement, ParentElement as _, Render, SharedString,
    StatefulInteractiveElement as _, Styled as _, Subscription, TestSupportExt as _, Window,
    component::{
        ActiveTheme as _, Sizable as _, h_flex,
        input::{EditorState, Escape, Input, InputEvent, InputState, Rope, RopeExt as _},
    },
    div,
};
use rust_i18n::t;

use crate::selection::Column;

/// Element ids of the bar and of its field.
pub const GO_TO_LINE_ID: &str = "go-to-line";
pub const GO_TO_LINE_FIELD_ID: &str = "go-to-line-field";

/// The bar is done: the tab closes it and gives the focus back to the text.
pub(crate) struct Done;

pub struct GoToLine {
    editor: Entity<EditorState>,
    field: Entity<InputState>,
    _subscription: Subscription,
}

impl EventEmitter<Done> for GoToLine {}

/// Where `line[:column]` is in `text`, if it is a place.
pub(crate) fn place(text: &Rope, wanted: &str) -> Option<usize> {
    let mut parts = wanted.trim().splitn(2, [':', ',']);
    let line: usize = parts.next()?.trim().parse().ok()?;
    let column: usize = match parts.next() {
        Some(column) => column.trim().parse().ok()?,
        None => 1,
    };
    let last = text.lines_len().saturating_sub(1);
    let line = line.max(1).min(last + 1) - 1;
    Some(
        Column {
            line,
            column: column.max(1) - 1,
        }
        .offset(text),
    )
}

impl GoToLine {
    pub(crate) fn new(
        editor: Entity<EditorState>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let (row, column) = {
            let editor = editor.read(cx);
            let caret = editor.selected_range().end;
            let column = Column::of(editor.text(), caret);
            (column.line + 1, column.column + 1)
        };
        let field = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(t!("go_to_line.placeholder").into_owned())
                .default_value(format!("{row}:{column}"))
        });
        field.update(cx, |field, cx| {
            field.select_all(window, cx);
            field.focus(window, cx);
        });
        let subscription = cx.subscribe_in(&field, window, Self::on_field);
        Self {
            editor,
            field,
            _subscription: subscription,
        }
    }

    pub(crate) fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.field.read(cx).focus_handle(cx)
    }

    fn on_field(
        &mut self,
        _: &Entity<InputState>,
        event: &InputEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !matches!(event, InputEvent::PressEnter { .. }) {
            return;
        }
        let wanted = self.field.read(cx).value().to_string();
        let found = place(self.editor.read(cx).text(), &wanted);
        if let Some(offset) = found {
            self.editor.update(cx, |editor, cx| {
                editor.set_selected_range(offset..offset, cx);
            });
            cx.emit(Done);
        }
    }
}

impl Render for GoToLine {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let this = cx.weak_entity();
        h_flex()
            .id(GO_TO_LINE_ID)
            .test_support()
            .aria_label(SharedString::from(t!("go_to_line.title").into_owned()))
            .w_full()
            .px_2()
            .py_1()
            .gap_2()
            .border_b_1()
            .border_color(cx.theme().border)
            .bg(cx.theme().background)
            .capture_action(move |_: &Escape, _, cx| {
                let _ = this.update(cx, |_, cx| cx.emit(Done));
                cx.stop_propagation();
            })
            .child(
                div()
                    .text_size(webcyclone_ui::look::TEXT_SIZE)
                    .child(SharedString::from(t!("go_to_line.title").into_owned())),
            )
            .child(
                div()
                    .id(GO_TO_LINE_FIELD_ID)
                    .test_support()
                    .w(gpui_kit::px(160.))
                    .child(
                        Input::new(&self.field)
                            .small()
                            .aria_label(t!("go_to_line.title").into_owned()),
                    ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// NAV-7, ED-7: a line and a column of grapheme clusters, both from 1; past the end is the end.
    #[test]
    fn nav7_a_place_is_a_line_and_a_column() {
        let text = Rope::from("one\nдва 👩‍👩‍👧x\nthree");
        let at = |wanted| place(&text, wanted);
        assert_eq!(at("2"), Some(4));
        let x = text.to_string().find('x').unwrap();
        assert_eq!(at("2:6"), Some(x));
        assert_eq!(at(" 2 , 6 "), Some(x));
        assert_eq!(at("9"), Some(text.line_start_offset(2)));
        assert_eq!(at("1:99"), Some(3));
        assert_eq!(at("0"), Some(0));
        assert_eq!(at("x"), None);
        assert_eq!(at(""), None);
    }
}
