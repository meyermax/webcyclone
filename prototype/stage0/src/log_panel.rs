//! Bottom tool window: a plain event log of what the prototype did.

use gpui_kit::component::dock::{BasePanel, Panel, PanelEvent};
use gpui_kit::*;

/// Oldest lines are dropped beyond this many, so the log cannot grow without bound.
const MAX_LINES: usize = 500;

pub struct LogPanel {
    focus: FocusHandle,
    lines: Vec<SharedString>,
    /// Keeps the newest line in view: the log reports states as they change.
    scroll: ScrollHandle,
}

impl LogPanel {
    pub fn new(cx: &mut Context<Self>) -> Self {
        Self {
            focus: cx.focus_handle(),
            lines: Vec::new(),
            scroll: ScrollHandle::new(),
        }
    }

    pub fn push(&mut self, line: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.lines.push(line.into());
        if self.lines.len() > MAX_LINES {
            let overflow = self.lines.len() - MAX_LINES;
            self.lines.drain(..overflow);
        }
        self.scroll.scroll_to_bottom();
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
            .track_scroll(&self.scroll)
            .p_2()
            .text_xs()
            .children(self.lines.iter().cloned().map(|line| div().child(line)))
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::test::TestWindowExt as _;
    // Explicit imports: a glob of `gpui_kit` would shadow Rust's `#[test]`.
    use gpui_kit::{
        AppContext as _, Bounds, Point, TestAppContext, WindowBounds, WindowOptions, px, size,
    };

    use super::{LogPanel, MAX_LINES};

    /// REL-1: the state of the language server is reported in the log, so the
    /// newest line has to be on screen without scrolling by hand.
    #[gpui_kit::test]
    async fn rel_1_the_log_keeps_its_newest_line_in_view(cx: &mut TestAppContext) {
        let (handle, log) = cx.update(|cx| {
            gpui_kit::init(cx);
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds {
                    origin: Point::default(),
                    size: size(px(600.), px(200.)),
                })),
                ..Default::default()
            };
            gpui_kit::open_window(options, cx, |_, cx| cx.new(LogPanel::new))
                .expect("open test window")
        });

        let scrolled_to_end = |cx: &mut TestAppContext| {
            cx.update_window(handle, |_, window, cx| {
                // The first frame applies the request, the second one shows it.
                window.render_frame(cx);
                window.render_frame(cx);
                let scroll = &log.read(cx).scroll;
                (scroll.offset().y, scroll.max_offset().y)
            })
            .unwrap()
        };

        cx.update(|cx| log.update(cx, |log, cx| log.push("first", cx)));
        let (offset, max) = scrolled_to_end(cx);
        assert_eq!((offset, max), (px(0.), px(0.)), "one line fits");

        cx.update(|cx| {
            log.update(cx, |log, cx| {
                for index in 0..MAX_LINES + 20 {
                    log.push(format!("lsp: line {index}"), cx);
                }
            })
        });
        let (offset, max) = scrolled_to_end(cx);
        assert!(max > px(1000.), "the lines overflow the panel: {max:?}");
        assert_eq!(offset, -max, "scrolled to the last line");
        cx.update(|cx| {
            let lines = log.read(cx).lines();
            assert_eq!(lines.len(), MAX_LINES);
            assert_eq!(lines.last().unwrap().as_ref(), "lsp: line 519");
        });
    }
}
