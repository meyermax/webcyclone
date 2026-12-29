//! What a third-party plugin asks for and may not do, under the title of its windows (S7, PL-15, docs/decisions/0213): a
//! person who refused something, or took it back while the plugin worked, sees why its window does not do what it should,
//! and allows it from there. The registry says it, not the plugin, so it is true whatever the plugin makes of the refusal,
//! and it is there as soon as the answer is.

use rune::{El, TextStyle, Tx, TxHandler, row, text};
use rust_i18n::t;
use webcyclone_core::{
    Allowed, Permission, Registry, Scope,
    api::{
        commands::{Argument, Command},
        diagnostics::Severity,
        icons::Icon,
    },
};
use webcyclone_view_api::Look;

use super::{Panel, trouble::trouble_key};
use crate::{
    icons,
    look::{ICON_SIZE, PADDING},
    remedy::REVIEW_PERMISSIONS,
    surface::{self, Face},
    window::State,
};

/// So many are named, the others are counted.
const NAMED: usize = 3;

/// The parts that the tests and the scenarios find, after the key of the window (`trouble_key`).
pub const REFUSED_ID: &str = "refused";
pub const REVIEW_ID: &str = "review";
const CLOSE_ID: &str = "refused-close";

/// What a plugin asks for in its manifest and a person has not allowed.
fn refused(registry: &Registry, plugin: &str) -> Vec<Permission> {
    let Some(Allowed::Granted { granted, asked }) = registry.allowed(plugin) else {
        return Vec::new();
    };
    let granted = Permission::all(&granted);
    let asked = Permission::all(&asked).into_iter();
    asked.filter(|it| !it.is_in(&granted)).collect()
}

/// A permission as the end of "Not allowed: …".
fn words(permission: &Permission) -> String {
    let place = |scope: &Scope| match scope {
        Scope::Project => t!("tool_windows.refused.project").into_owned(),
        Scope::Path(path) => path.clone(),
    };
    match permission {
        Permission::ReadFiles(it) => t!("tool_windows.refused.read", what = place(it)),
        Permission::WriteFiles(it) => t!("tool_windows.refused.write", what = place(it)),
        Permission::Network(host) => t!("tool_windows.refused.network", what = host),
        Permission::Process(program) => t!("tool_windows.refused.run", what = program),
        Permission::ReadClipboard => t!("tool_windows.refused.clipboard_read"),
        Permission::WriteClipboard => t!("tool_windows.refused.clipboard_write"),
        Permission::Secrets => t!("tool_windows.refused.secrets"),
        Permission::Command(command) => t!("tool_windows.refused.command", what = command),
    }
    .into_owned()
}

/// Programs first: without one a plugin does nothing at all, without a file it does less.
fn sentence(refused: &[Permission]) -> String {
    let mut refused: Vec<&Permission> = refused.iter().collect();
    refused.sort_by_key(|it| !matches!(it, Permission::Process(_)));
    let named: Vec<String> = refused.iter().take(NAMED).map(|it| words(it)).collect();
    let named = named.join(", ");
    match refused.len().saturating_sub(NAMED) {
        0 => t!("tool_windows.refused.these", what = named),
        more => t!("tool_windows.refused.and_more", what = named, count = more),
    }
    .into_owned()
}

/// What the bar of a window has to say; `None`: the plugin may do all it asks for, or the person closed the bar and the
/// answer is still the same.
pub(super) fn to_say(registry: &Registry, panel: &Panel) -> Option<Vec<Permission>> {
    let refused = refused(registry, panel.entry.plugin.as_str());
    let is_closed = panel.closed_refusal.as_ref() == Some(&refused);
    (!refused.is_empty() && !is_closed).then_some(refused)
}

/// The bar, for a window of a plugin that may not do all it asks for.
pub(super) fn bar(registry: &Registry, panel: &Panel, look: &Look) -> Option<El> {
    let refused = to_say(registry, panel)?;
    let id = panel.id();
    let said = sentence(&refused);
    // A build without the window Plugins has nobody to ask.
    let review = registry.find::<Command>(REVIEW_PERMISSIONS).map(|_| {
        let window = id.to_owned();
        let pressed = TxHandler::new(move |s: &mut State, _: &mut Tx| ask(s, &window));
        let title = t!("remedy.permissions").into_owned();
        let key = trouble_key(id, REVIEW_ID);
        surface::small(surface::button(&key, title, Face::Plain, look, pressed))
    });
    let window = id.to_owned();
    let close = TxHandler::new(move |s: &mut State, _: &mut Tx| {
        if let Some(panel) = s.tool_windows.panels.get_mut(&window) {
            panel.closed_refusal = Some(refused.clone());
        }
    });
    let label = t!("tool_windows.refused.close").into_owned();
    let cross = surface::cross(&trouble_key(id, CLOSE_ID), label, look, close);
    let bar = row()
        .key(trouble_key(id, REFUSED_ID))
        .role("status")
        .label(said.clone())
        .w_full()
        .items_start()
        .flex_wrap()
        .gap(6.)
        .pl(PADDING)
        // The cross lies in the corner.
        .pr(36.)
        .py(6.)
        .border_sides([0., 0., 1., 0.], look.border())
        .child(icons::element(
            &Icon::Severity(Severity::Warning),
            look.dark,
            ICON_SIZE,
        ))
        .child(
            text(said)
                .font(TextStyle::new(12., 400.))
                .color(look.panel_text())
                .wrap_anywhere()
                .shrink()
                .a11y_hidden(),
        )
        .children(review)
        .child(cross);
    Some(bar)
}

/// The person looks at what the plugin asks for again.
fn ask(s: &mut State, window: &str) {
    let panel = s.tool_windows.panels.get(window);
    let plugin = panel.map(|panel| panel.entry.plugin.to_string());
    if let (Some(plugin), Some(project)) = (plugin, &s.project) {
        let plugin = vec![Argument::new("plugin", plugin)];
        project.runner.run_with(REVIEW_PERMISSIONS, plugin);
    }
}
