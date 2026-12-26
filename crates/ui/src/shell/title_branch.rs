//! The branch in the title bar beside the project (G36, UI-14, GT-01, docs/decisions/0195), and at the root of the tree
//! Project (GT-25): what the built-in plugin of git shows in the status bar, so both say the same: `main ↑2 ↓1`,
//! `Merging main`.
//!
//! The lists of the branch open under it. After a press of the item of the status bar they open over that one, until the
//! branch of the title is pressed again: a list that follows a list stays where the person is.

use rune::{El, Side, TextStyle, Tx, el, row, text};
use webcyclone_core::{
    ShownStatusItem,
    api::{status_bar::StatusLevel, themes::ColorRole},
};

use super::{status_bar::item_key, title_menu};
use crate::{icons, own_menus, surface::CONTROL_RADIUS, window::State};

/// The key of the branch in the title bar.
pub const KEY: &str = "title-branch";
/// The item of the status bar that the plugin shows while the project has a repository.
pub const ITEM: &str = "git.branch";

/// A longer name is cut; the tooltip has all of it.
const WIDTH: f32 = 280.;

fn item(s: &State) -> Option<&ShownStatusItem> {
    s.shell.status.items.iter().find(|item| item.id == ITEM)
}

/// What the root of the project says after its name.
pub(crate) fn words(s: &State) -> Option<&str> {
    item(s).map(|item| item.text.as_str())
}

/// The branch, beside the button of the project; `None` without a repository.
pub(super) fn view(s: &State) -> Option<El> {
    let item = item(s)?;
    let look = &s.look;
    let color = match item.level {
        StatusLevel::Normal | StatusLevel::Busy => look.text(),
        StatusLevel::Warning => look.color(ColorRole::Warning),
        StatusLevel::Error => look.color(ColorRole::Error),
    };
    let mut button = row()
        .key(KEY)
        .h(24.)
        .px(8.)
        .gap(6.)
        .center_y()
        .radius(CONTROL_RADIUS)
        .hover(look.button_hover())
        .role("button")
        .label(item.text.clone())
        .keyboard_focus_only()
        // The focus of before is what the list gives back.
        .preserve_focus_on_press(true);
    if let Some(tooltip) = &item.tooltip
        && !super::has_a_list(s)
    {
        button = button.help(tooltip.clone());
    }
    if let Some(command) = item.command.clone() {
        button = button.on_press(move |s: &mut State, _tx: &mut Tx| {
            s.shell.branch_is_below = false;
            super::run_command(s, &command);
        });
    }
    if let Some(icon) = &item.icon {
        let icon = icons::picture(icon).element(look.dark, 14., Some(color));
        button = button.child(icon.a11y_hidden());
    }
    let words = text(item.text.clone())
        .max_w(WIDTH)
        .truncate()
        .font(TextStyle::new(13., 400.))
        .color(color);
    let arrow = icons::project_arrow().element(look.dark, 14., Some(look.muted()));
    Some(
        button
            .child(words.a11y_hidden())
            .child(el().child(arrow).a11y_hidden()),
    )
}

/// The element that a list for an item of the status bar opens at, and on which side of it.
pub(crate) fn place_of_a_list(s: &State, item: &str) -> (String, Side) {
    let is_in_the_bar = s.view_modes.has_title_bar() && title_menu::has(s, own_menus::BRANCH);
    let is_here = item == ITEM && is_in_the_bar && !s.shell.branch_is_below;
    match is_here {
        true => (KEY.to_owned(), Side::Bottom),
        false => (item_key(item), Side::Top),
    }
}
