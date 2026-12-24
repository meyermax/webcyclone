//! `status-bar.items` (docs/decisions/0107; review B of stage 5, finding A3): the items of the status bar of the
//! third-party plugins of the project, from the store the status bar draws (`StatusItems::items`), with the items that
//! show nothing. On the main thread: a few dozen items in memory (AR-4). No code of a plugin runs.

use webcyclone_control_api::{
    Call, Handlers,
    notifications::refusals,
    status_bar::{
        ItemCommand, Level, Side, StatusBarItems, StatusBarItemsAnswer, StatusBarItemsInput,
        StatusItem,
    },
};
use webcyclone_core::api::{
    commands::Command,
    errors::ApiError,
    status_bar::{self as contract, StatusItem as Contributed},
};
use webcyclone_ui::State;

use super::{project, shown};

pub(super) fn register(handlers: &mut Handlers<State>) {
    handlers.main::<StatusBarItems>(items);
}

fn items(
    cx: &mut State,
    call: &Call,
    input: StatusBarItemsInput,
) -> Result<StatusBarItemsAnswer, ApiError> {
    let app = project::of_call(cx, call)?;
    let plugins = shown::plugins_named(&app, input.plugin.as_deref(), |plugin| {
        refusals::built_in("status-bar.items", plugin)
    })?;
    let locale = rust_i18n::locale().to_string();
    let drawn = app.services.status_items.items(&locale);
    let registry = &app.registry;
    let entries = registry.all::<Contributed>();
    let mut items: Vec<StatusItem> = entries
        .iter()
        .filter(|entry| plugins.contains(entry.plugin.as_str()))
        .filter(|entry| shown::is_theirs(&app, entry.plugin.as_str()))
        .map(|entry| {
            let item = &entry.value;
            let shown = drawn.iter().find(|shown| shown.id == item.id);
            let command = shown.and_then(|shown| shown.command.clone()).map(|id| {
                let found = registry.find::<Command>(&id);
                let title = found.map(|command| {
                    registry.text(command.plugin.as_str(), &command.value.title_key, &locale)
                });
                ItemCommand { id, title }
            });
            StatusItem {
                id: item.id.clone(),
                plugin: entry.plugin.to_string(),
                side: side(item.side),
                order: item.order,
                visible: shown.is_some(),
                text: shown.map(|shown| shown.text.clone()),
                tooltip: shown.and_then(|shown| shown.tooltip.clone()),
                level: shown.map(|shown| match shown.level {
                    contract::StatusLevel::Normal => Level::Normal,
                    contract::StatusLevel::Busy => Level::Busy,
                    contract::StatusLevel::Warning => Level::Warning,
                    contract::StatusLevel::Error => Level::Error,
                }),
                icon: shown
                    .and_then(|shown| shown.icon.as_ref())
                    .map(webcyclone_ui::reading::icon_name),
                command,
            }
        })
        .collect();
    // As the bar has them: a side from the edge of the window.
    items.sort_by_key(|item| (item.side == Side::Right, item.order));
    Ok(StatusBarItemsAnswer { items })
}

fn side(side: contract::Side) -> Side {
    match side {
        contract::Side::Left => Side::Left,
        contract::Side::Right => Side::Right,
    }
}
