//! The title bar the window draws itself (UI-9, RU-3, docs/decisions/0048): the row after the controls of the system
//! ("traffic lights", `Cx::chrome_insets`), which moves the window when it is dragged, with the button of the project
//! (`crate::switcher`).

use std::path::{Path, PathBuf};

use rune::{El, TextStyle, row, text};

use crate::{look, switcher, window::State};

/// The row of the window's title bar.
pub fn view(s: &State, leading: f32) -> El {
    let bar = row()
        .key("title-bar")
        .h(look::TITLE_BAR_HEIGHT)
        .w_full()
        .pl(leading.max(12.) + 6.)
        .pr(10.)
        .gap(6.)
        .center_y()
        .window_drag();
    if s.project.is_some() || s.projects.waiting_root().is_some() {
        return bar.child(switcher::button(s));
    }
    // The window without a project: the name of the application.
    let title = s.title();
    bar.child(
        text(title.clone())
            .key(TITLE_ID)
            .role("heading")
            .label(title)
            .px(6.)
            .font(TextStyle::new(13., 600.))
            .color(s.look.text()),
    )
}

/// The title of a window without a project put together.
pub const TITLE_ID: &str = "window-title";

/// A path as the person reads it: `~` for their home.
pub fn home_relative(path: &Path) -> String {
    let home = std::env::var_os("HOME").map(PathBuf::from);
    match home
        .as_deref()
        .and_then(|home| path.strip_prefix(home).ok())
    {
        Some(rest) if !rest.as_os_str().is_empty() => format!("~/{}", rest.display()),
        Some(_) => "~".into(),
        None => path.display().to_string(),
    }
}
