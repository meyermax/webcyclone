//! The main window and its root view.

use std::path::{Path, PathBuf};

use gpui_kit::{
    AnyWindowHandle, App, AppContext as _, Bounds, Context, Entity, InteractiveElement as _,
    IntoElement, Pixels, Render, Result, Size, Styled as _, TestSupportExt as _, TitlebarOptions,
    Window, WindowBounds, WindowOptions, component::ActiveTheme as _, div, px, size,
};
use rust_i18n::t;

/// Element id of the root view.
pub const MAIN_WINDOW_ID: &str = "main-window";

const INITIAL_SIZE: Size<Pixels> = size(px(1440.), px(900.));

/// The root view of a project window. Empty until the registry and tool windows exist.
pub struct MainWindow {
    project: PathBuf,
}

impl MainWindow {
    pub fn new(project: PathBuf) -> Self {
        Self { project }
    }

    /// The directory of the project shown in this window.
    pub fn project(&self) -> &Path {
        &self.project
    }
}

impl Render for MainWindow {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id(MAIN_WINDOW_ID)
            .test_support()
            .size_full()
            .bg(cx.theme().background)
    }
}

/// Opens a window for `project`. Call after [`gpui_kit::init`].
pub fn open_main_window(
    project: PathBuf,
    cx: &mut App,
) -> Result<(AnyWindowHandle, Entity<MainWindow>)> {
    gpui_kit::open_window(window_options(cx), cx, |_, cx| {
        cx.new(|_| MainWindow::new(project))
    })
}

fn window_options(cx: &App) -> WindowOptions {
    let bounds = Bounds::centered(None, INITIAL_SIZE, cx);
    WindowOptions {
        app_id: Some(webcyclone_core::APP_ID.into()),
        titlebar: Some(TitlebarOptions {
            title: Some(t!("main_window.title").into()),
            ..Default::default()
        }),
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        ..Default::default()
    }
}

#[cfg(test)]
mod tests {
    // Explicit imports: a glob of `gpui_kit` would shadow Rust's `#[test]`.
    use gpui_kit::{TestAppContext, WindowBounds, px, size};

    use super::window_options;

    /// QA-4: the title comes from the string resources; the id is the product's one.
    #[gpui_kit::test]
    fn main_window_options_carry_the_title_the_size_and_the_app_id(cx: &mut TestAppContext) {
        let options = cx.update(|cx| window_options(cx));

        let titlebar = options.titlebar.expect("the window has a title bar");
        assert_eq!(titlebar.title.as_deref(), Some("WebCyclone"));
        assert_eq!(options.app_id.as_deref(), Some("dev.webcyclone.app"));
        let Some(WindowBounds::Windowed(bounds)) = options.window_bounds else {
            panic!("the window opens neither maximized nor fullscreen");
        };
        assert_eq!(bounds.size, size(px(1440.), px(900.)));
    }
}
