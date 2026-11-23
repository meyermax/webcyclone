//! Bottom tool window: a plain event log of what the prototype did.

use gpui_kit::component::dock::{BasePanel, Panel, PanelEvent};
use gpui_kit::*;

/// Oldest lines are dropped beyond this many, so the log cannot grow without bound.
const MAX_LINES: usize = 500;

pub struct LogPanel {
    focus: FocusHandle,
    lines: Vec<SharedString>,
}

impl LogPanel {
    pub fn new(cx: &mut Context<Self>) -> Self {
        Self {
            focus: cx.focus_handle(),
            lines: Vec::new(),
        }
    }

    pub fn push(&mut self, line: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.lines.push(line.into());
        if self.lines.len() > MAX_LINES {
            let overflow = self.lines.len() - MAX_LINES;
            self.lines.drain(..overflow);
        }
        cx.notify();
    }

    #[cfg(test)]
    pub fn lines(&self) -> &[SharedString] {
        &self.lines
    }
}

impl EventEmitter<PanelEvent> for LogPanel {}

impl Focusable for LogPanel {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl BasePanel for LogPanel {
    fn panel_name(&self) -> &'static str {
        "LogPanel"
    }

    fn closable(&self, _: &App) -> bool {
        false
    }
}

impl Panel for LogPanel {
    fn title(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        "Log"
    }
}

impl Render for LogPanel {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("log-panel")
            .test_support()
            .size_full()
            .track_focus(&self.focus)
            .overflow_y_scroll()
            .p_2()
            .text_xs()
            .children(self.lines.iter().cloned().map(|line| div().child(line)))
    }
}
