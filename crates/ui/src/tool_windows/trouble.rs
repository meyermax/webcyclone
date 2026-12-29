//! What a window of a third-party plugin shows when its plugin gave no content (docs/decisions/0213): what went wrong,
//! which plugin it is and where in its files, and what a person can do about it — start the plugin anew, look into its log,
//! trust the project where it wants to run a program ([`crate::remedy`]). The commands are the ones of the window Plugins; a
//! build without them has none of the buttons. What the plugin may not do is said over the page ([`super::allowed`]); the
//! button about it is here only when the person closed that bar.

use rune::{El, TextStyle, Tx, TxHandler, col, row, text};
use rust_i18n::t;
use webcyclone_core::{
    Registry,
    api::{
        commands::{Argument, Command},
        errors::ApiError,
        themes::ColorRole,
    },
};
use webcyclone_view_api::Look;

use super::{Panel, text::SharedString};
use crate::{
    look::PADDING,
    remedy, scroll_bars,
    surface::{self, Face},
    whose,
    window::State,
};

/// The commands of the window Plugins about one plugin, which they get as `plugin`.
const RELOAD: &str = "plugins.reload";
const SHOW_LOG: &str = "plugins.show-log";

/// The parts that the tests and the scenarios find, after the key of the page.
pub const TROUBLE_ID: &str = "trouble";
pub const RESTART_ID: &str = "restart";
const LOG_ID: &str = "log";
/// The button that helps with this error.
pub const REMEDY_ID: &str = "remedy";
const WHERE_ID: &str = "where";

/// The key of a part of the page of the window `id`: [`TROUBLE_ID`] is the page itself.
pub fn trouble_key(id: &str, part: &str) -> String {
    format!("tool-window-{part}-{id}")
}

/// The page, for a window of a third-party plugin that has nothing else to show.
pub(super) fn page(registry: &Registry, panel: &Panel, look: &Look) -> Option<El> {
    let reason = panel.failure()?;
    let whose = whose::full(registry, panel.entry.plugin.as_str())?;
    let id = panel.id();
    let place = match panel.trouble().and_then(|error| error.source.as_ref()) {
        Some(at) => format!("{whose}, {}:{}", at.path, at.position.line + 1),
        None => whose,
    };
    let page = col()
        .key(trouble_key(id, TROUBLE_ID))
        .w_full()
        .grow(1.)
        .min_h(0.)
        .padding(PADDING)
        .gap(6.)
        .scroll(rune::ScrollSpec::default())
        .child(words(reason, look))
        .child(
            text(place.clone())
                .key(trouble_key(id, WHERE_ID))
                .role("status")
                .label(place)
                .font(TextStyle::new(12., 400.))
                .color(look.muted())
                .wrap_anywhere(),
        )
        .child(buttons(registry, panel, look));
    Some(scroll_bars::down(page, look))
}

fn words(reason: &SharedString, look: &Look) -> El {
    text(reason.to_string())
        .role("alert")
        .label(reason.to_string())
        .color(look.color(ColorRole::Error))
        .wrap_anywhere()
}

fn buttons(registry: &Registry, panel: &Panel, look: &Look) -> El {
    let mut parts = vec![
        (
            RESTART_ID,
            RELOAD,
            t!("tool_windows.trouble.restart").into_owned(),
        ),
        (
            LOG_ID,
            SHOW_LOG,
            t!("tool_windows.trouble.log").into_owned(),
        ),
    ];
    parts.retain(|(_, command, _)| registry.find::<Command>(command).is_some());
    let plugin = panel.entry.plugin.as_str();
    let helps = panel.trouble();
    let helps = helps.and_then(|error| remedy::of(error, plugin, registry));
    // The bar over the page has this one.
    let is_said = |helps: &remedy::Remedy| {
        helps.command == remedy::REVIEW_PERMISSIONS
            && super::allowed::to_say(registry, panel).is_some()
    };
    if let Some(helps) = helps.filter(|helps| !is_said(helps)) {
        parts.insert(0, (REMEDY_ID, helps.command, helps.title));
    }
    let buttons = parts
        .into_iter()
        .enumerate()
        .map(|(index, (part, command, title))| {
            let face = match index {
                0 => Face::Main,
                _ => Face::Plain,
            };
            let window = panel.id().to_owned();
            let pressed = TxHandler::new(move |s: &mut State, _: &mut Tx| run(s, &window, command));
            let key = trouble_key(panel.id(), part);
            surface::small(surface::button(&key, title, face, look, pressed))
        });
    row()
        .w_full()
        .flex_wrap()
        .gap(8.)
        .pt(4.)
        .children(buttons.collect::<Vec<_>>())
}

/// Runs a command about the plugin of the window. After a restart the window asks the plugin for its content again.
fn run(s: &mut State, window: &str, command: &'static str) {
    let Some(project) = s.project.clone() else {
        return;
    };
    let Some(panel) = s.tool_windows.panels.get_mut(window) else {
        return;
    };
    let plugin = panel.entry.plugin.to_string();
    let helps = panel.trouble();
    let helps = helps.and_then(|error| remedy::of(error, &plugin, &project.registry));
    let args = match helps.filter(|helps| helps.command == command) {
        Some(helps) => helps.arguments,
        None => vec![Argument::new("plugin", plugin)],
    };
    if command != RELOAD {
        project.runner.run_with(command, args);
        return;
    }
    panel.restart();
    let (tool_windows, id) = (project.host.tool_windows.clone(), window.to_owned());
    let ended = move |_: Option<&ApiError>| {
        // The window went meanwhile with its plugin: there is nothing to ask for.
        let _ = tool_windows.refresh(id, None);
    };
    let runner = &project.runner;
    if let Err(error) = runner.execute_by_person_then(command.into(), args, ended) {
        project.messages.command_failed(error);
        let _ = project.host.tool_windows.refresh(window.to_owned(), None);
    }
}
