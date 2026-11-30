//! The tab of a diff: a native view in the editor area. The diff itself is probed by the station of the
//! editor (`s3-probe-editor`); here it is a stand-in with changes to step through, to show the tab, its
//! focus and its command with the condition `view == git.diff`.

use gpui_kit::{
    App, Context, FocusHandle, Focusable, InteractiveElement as _, IntoElement, ParentElement as _,
    Render, SharedString, Styled as _, Window,
    component::{ActiveTheme as _, h_flex, v_flex},
    div,
    prelude::FluentBuilder as _,
};
use rust_i18n::t;

pub struct DiffTab {
    focus: FocusHandle,
    key: SharedString,
    /// The lines that differ.
    changes: Vec<usize>,
    current: usize,
}

const LINES: usize = 40;

impl DiffTab {
    pub fn new(key: &str, cx: &mut Context<Self>) -> Self {
        Self {
            focus: cx.focus_handle(),
            key: key.to_owned().into(),
            changes: vec![4, 11, 12, 27, 35],
            current: 0,
        }
    }

    pub fn key(&self) -> &SharedString {
        &self.key
    }

    pub fn current(&self) -> usize {
        self.current
    }

    /// F7: the next change, round.
    pub fn next_change(&mut self, cx: &mut Context<Self>) {
        self.current = (self.current + 1) % self.changes.len();
        cx.notify();
    }
}

impl Focusable for DiffTab {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for DiffTab {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let current = self.changes[self.current];
        let side = |left: bool| {
            let lines = (0..LINES).map(move |line| {
                let changed = [4, 11, 12, 27, 35].contains(&line);
                let text = match (changed, left) {
                    (true, true) => format!("{:>3}  const value = old({line});", line + 1),
                    (true, false) => {
                        format!("{:>3}  const value = new({line}, options);", line + 1)
                    }
                    (false, _) => format!("{:>3}  // unchanged line {line}", line + 1),
                };
                (line, changed, text)
            });
            v_flex()
                .flex_1()
                .min_w_0()
                .font_family(theme.mono_font_family.clone())
                .text_sm()
                .children(lines.map(|(line, changed, text)| {
                    let color = if left { theme.danger } else { theme.success };
                    div()
                        .px_2()
                        .when(changed, |row| row.bg(color.opacity(0.15)))
                        .when(line == current, |row| {
                            row.border_l_2().border_color(theme.primary)
                        })
                        .child(text)
                }))
        };
        v_flex()
            .id("git-diff")
            .track_focus(&self.focus)
            .size_full()
            .bg(theme.background)
            .text_color(theme.foreground)
            .child(
                div()
                    .px_2()
                    .h_6()
                    .text_sm()
                    .text_color(theme.muted_foreground)
                    .child(
                        t!(
                            "diff.stand_in",
                            key = self.key.as_ref(),
                            current = self.current + 1
                        )
                        .to_string(),
                    ),
            )
            .child(
                h_flex()
                    .flex_1()
                    .min_h_0()
                    .child(side(true))
                    .child(side(false)),
            )
    }
}
