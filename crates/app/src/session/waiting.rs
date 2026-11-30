//! What the window of a project of the last run shows until the user looks at it (REL-3, decision 7 of
//! the plan of stage 2a): its name and path, and that it opens then. The window is in front for the first
//! time — it is active — and the project is put together in it once its directory is found there
//! (`session::show`). A directory that cannot be reached — a disk that is away — is said, with a button
//! that tries again; the project keeps waiting (docs/decisions/0044). Its title bar has the button of the
//! project, as the window of a project put together has (UI-9).

use std::path::Path;

use gpui_kit::{
    AnyView, Context, InteractiveElement as _, IntoElement, ParentElement as _, Render,
    SharedString, StatefulInteractiveElement as _, Styled as _, SystemWindowTabController,
    TestSupportExt as _, Window,
    component::{
        ActiveTheme as _,
        button::{Button, ButtonVariants as _},
        v_flex,
    },
};
use rust_i18n::t;
use webcyclone_ui::title_bar::title_bar;

use crate::switcher;

/// Element id of what the window of a project that waits shows; its label is the line about it.
pub const WAITING_ID: &str = "project-waiting";
/// The button that looks for the directory of the project again, when it could not be reached.
pub const WAITING_RETRY_ID: &str = "project-waiting-retry";

pub(crate) struct Waiting {
    name: SharedString,
    path: SharedString,
    /// The directory is being looked for, or the project put together: the window is in front.
    is_opening: bool,
    /// Why the directory could not be reached the last time it was looked for.
    unreachable: Option<SharedString>,
    /// The button of the project in the title bar (UI-9).
    button: AnyView,
}

impl Waiting {
    pub(crate) fn new(root: &Path, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let here = window.window_handle();
        cx.observe_window_activation(window, move |this, window, cx| {
            if window.is_window_active() {
                this.open(here, cx);
            }
        })
        .detach();
        // The tab bar of the system may have come or gone: the title bar leaves room for it (UI-9).
        cx.observe_global::<SystemWindowTabController>(|_, cx| cx.notify())
            .detach();
        let button = switcher::button(root, window, cx);
        Self {
            button: switcher::title_content(&button),
            name: super::name_of(root).into(),
            path: root.display().to_string().into(),
            is_opening: false,
            unreachable: None,
        }
    }

    /// Looks for the directory, and puts the project together in the window if it is there.
    fn open(&mut self, here: gpui_kit::AnyWindowHandle, cx: &mut Context<Self>) {
        if self.is_opening {
            return;
        }
        self.is_opening = true;
        self.unreachable = None;
        cx.notify();
        // Not inside the update of the window: the project goes into it.
        cx.spawn(async move |_, cx| cx.update(|cx| super::show(here, cx)))
            .detach();
    }

    /// The directory could not be reached: why. The window waits for the user to try again.
    pub(crate) fn unreachable(&mut self, reason: String, cx: &mut Context<Self>) {
        self.is_opening = false;
        self.unreachable = Some(reason.into());
        cx.notify();
    }
}

impl Render for Waiting {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let line = match (&self.unreachable, self.is_opening) {
            (Some(reason), _) => t!("session.unreachable", reason = reason),
            (None, true) => t!("session.opening"),
            (None, false) => t!("session.waiting"),
        };
        let line = SharedString::from(line.into_owned());
        let retry = self.unreachable.is_some().then(|| {
            let here = window.window_handle();
            Button::new(WAITING_RETRY_ID)
                .label(t!("session.try_again").into_owned())
                .primary()
                .on_click(cx.listener(move |this, _, _, cx| this.open(here, cx)))
        });
        let theme = cx.theme();
        let title = title_bar(Some(self.button.clone().into_any_element()), window, cx);
        let content = v_flex()
            .flex_1()
            .min_h_0()
            .w_full()
            .items_center()
            .justify_center()
            .gap_2()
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
            .children(retry);
        v_flex()
            .size_full()
            .bg(theme.background)
            .text_color(theme.foreground)
            .child(title)
            .child(content)
    }
}

fn div_text(text: SharedString) -> gpui_kit::Div {
    gpui_kit::div().child(text)
}
