//! What the window of a project of the last run shows until the user looks at it (REL-3, decision 7 of
//! the plan of stage 2a): its name and path, and that it opens then. The window is in front for the first
//! time — it is active — and the project is put together in it (`session::build`).

use std::path::Path;

use gpui_kit::{
    Context, InteractiveElement as _, IntoElement, ParentElement as _, Render, SharedString,
    StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, Window,
    component::{ActiveTheme as _, v_flex},
};
use rust_i18n::t;

/// Element id of what the window of a project that waits shows; its label is the line about it.
pub const WAITING_ID: &str = "project-waiting";

pub(crate) struct Waiting {
    name: SharedString,
    path: SharedString,
    /// The project is being put together: the window is in front.
    is_opening: bool,
}

impl Waiting {
    pub(crate) fn new(root: &Path, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let here = window.window_handle();
        cx.observe_window_activation(window, move |this, window, cx| {
            if !window.is_window_active() || this.is_opening {
                return;
            }
            this.is_opening = true;
            cx.notify();
            // Not inside the update of the window: the project goes into it.
            cx.spawn(async move |_, cx| cx.update(|cx| super::build(here, cx)))
                .detach();
        })
        .detach();
        Self {
            name: super::name_of(root).into(),
            path: root.display().to_string().into(),
            is_opening: false,
        }
    }
}

impl Render for Waiting {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let line = match self.is_opening {
            true => t!("session.opening"),
            false => t!("session.waiting"),
        };
        let line = SharedString::from(line.into_owned());
        let theme = cx.theme();
        v_flex()
            .size_full()
            .items_center()
            .justify_center()
            .gap_2()
            .bg(theme.background)
            .text_color(theme.foreground)
            .child(div_text(self.name.clone()).text_xl())
            .child(
                div_text(self.path.clone())
                    .text_sm()
                    .text_color(theme.muted_foreground),
            )
            .child(
                div_text(line.clone())
                    .id(WAITING_ID)
                    .aria_label(line)
                    .test_support()
                    .text_sm()
                    .text_color(theme.muted_foreground),
            )
    }
}

fn div_text(text: SharedString) -> gpui_kit::Div {
    gpui_kit::div().child(text)
}
