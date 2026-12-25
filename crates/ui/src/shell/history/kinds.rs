//! How the person wants to hear of each kind of notification (U40, UI-87, docs/decisions/0188): as a card, only in the
//! window Notifications, or not at all. Every notification a plugin contributes is a kind. The choices are the tab Kinds of
//! the window and one setting of the person: neither a project, which comes with somebody's repository, nor an agent may
//! silence what WebCyclone says.

use std::collections::{BTreeMap, BTreeSet};

use rune::{El, TextStyle, Tx, col, row, text};
use rust_i18n::t;
use webcyclone_core::{
    SettingsLayer, SettingsStore,
    api::{
        manifest::Contribution,
        notifications::Notification,
        settings::{Setting, Settings as _},
        values::{Value, ValueKind},
    },
};
use webcyclone_view_api::{Look, Says as _};

use super::{PADDING, heading};
use crate::{project::Project, shell, surface::CONTROL_RADIUS, window::State};

/// The kinds that are no cards: `git.pushed: window`, `git.pushed: off`.
pub const SETTING: &str = "ui.quiet-notifications";

/// How the person hears of a kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum How {
    Card,
    Window,
    Off,
}

impl How {
    const ALL: [Self; 3] = [Self::Card, Self::Window, Self::Off];

    /// The word of the setting.
    fn word(self) -> &'static str {
        match self {
            Self::Card => "card",
            Self::Window => "window",
            Self::Off => "off",
        }
    }

    fn title(self) -> String {
        match self {
            Self::Card => t!("notifications.as_a_card"),
            Self::Window => t!("notifications.in_the_window"),
            Self::Off => t!("notifications.off"),
        }
        .into_owned()
    }
}

/// What the person hears of only in the window unless they choose otherwise: the bell of a program (U40), which a card
/// would repeat beside the mark of its tab.
const QUIET_BY_THEMSELVES: [&str; 1] = [shell::signals::RANG];

/// The kinds that are no cards, by their ids.
pub type Quiet = BTreeMap<String, How>;

/// A kind for the tab.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Kind {
    pub id: String,
    /// The name of its plugin.
    pub plugin: String,
    /// What it says, with "…" for what differs from time to time.
    pub text: String,
    pub how: How,
}

/// The setting, for the plugin `ui`.
pub(super) fn contribution() -> Contribution {
    Setting {
        key: SETTING.into(),
        kind: ValueKind::Texts,
        default: Value::Texts(Vec::new()),
        description_key: "settings.quiet_notifications".into(),
        choices: Vec::new(),
        program: false,
    }
    .into()
}

fn lines(settings: &SettingsStore) -> Vec<String> {
    let is_the_persons = matches!(settings.origin(SETTING), Ok(Some(SettingsLayer::User)));
    match settings.get(SETTING.into()) {
        Ok(Value::Texts(lines)) if is_the_persons => lines,
        _ => Vec::new(),
    }
}

/// What the person has chosen; a line that says nothing known changes nothing.
pub(crate) fn quiet(settings: &SettingsStore) -> Quiet {
    read(&lines(settings))
}

fn read(lines: &[String]) -> Quiet {
    let chosen = lines.iter().filter_map(|line| {
        let (id, word) = line.rsplit_once(':')?;
        let how = How::ALL.into_iter().find(|how| how.word() == word.trim())?;
        Some((id.trim().to_owned(), how))
    });
    let by_themselves = QUIET_BY_THEMSELVES.map(|id| (id.to_owned(), by_itself(id)));
    let mut kinds: Quiet = by_themselves.into_iter().chain(chosen).collect();
    kinds.retain(|_, how| *how != How::Card);
    kinds
}

/// How a kind is heard of that the person did not choose for.
fn by_itself(id: &str) -> How {
    match QUIET_BY_THEMSELVES.contains(&id) {
        true => How::Window,
        false => How::Card,
    }
}

/// The lines of the setting with another choice for a kind; what is not understood in them stays.
fn with(lines: Vec<String>, id: &str, how: How) -> Vec<String> {
    let is_of_it = |line: &String| line.rsplit_once(':').is_some_and(|(of, _)| of.trim() == id);
    let mut lines: Vec<String> = lines.into_iter().filter(|line| !is_of_it(line)).collect();
    if how != by_itself(id) {
        lines.push(format!("{id}: {}", how.word()));
    }
    lines
}

/// The kinds of the plugins of the project, by the name of the plugin.
pub(super) fn all(project: &Project, quiet: &Quiet) -> Vec<Kind> {
    let registry = &project.registry;
    let locale = rust_i18n::locale();
    let kinds = registry.all::<Notification>().into_iter().map(|entry| {
        let plugin = entry.plugin.as_str();
        let name = registry.plugin_name(plugin, &locale);
        let id = entry.value.id.clone();
        Kind {
            plugin: name.unwrap_or_else(|| plugin.to_owned()),
            text: without_arguments(&registry.text(plugin, &entry.value.text_key, &locale)),
            how: quiet.get(&id).copied().unwrap_or(How::Card),
            id,
        }
    });
    let mut kinds: Vec<Kind> = kinds.collect();
    kinds.sort_by(|a, b| (&a.plugin, &a.text, &a.id).cmp(&(&b.plugin, &b.text, &b.id)));
    kinds
}

/// `Pushed %{count} commits` as `Pushed … commits`.
fn without_arguments(text: &str) -> String {
    let mut parts = text.split("%{");
    let mut shown = parts.next().unwrap_or_default().to_owned();
    for part in parts {
        shown.push('…');
        shown.push_str(part.split_once('}').map_or("", |(_, rest)| rest));
    }
    shown
}

/// The key of a choice of a kind.
pub fn choice_key(id: &str, how: How) -> String {
    format!("notification-kind-{id}-{}", how.word())
}

/// The content of the tab: the kinds under the names of their plugins, each with its three choices.
pub(super) fn view(kinds: &[Kind], look: &Look) -> Vec<El> {
    let mut rows = Vec::new();
    let mut plugins = BTreeSet::new();
    for kind in kinds {
        if plugins.insert(&kind.plugin) {
            let key = format!("notification-kinds-of-{}", kind.plugin);
            rows.push(heading(key, &kind.plugin, look));
        }
        let choices = How::ALL.map(|how| choice(kind, how, look));
        let words = text(kind.text.clone())
            .wrap()
            .font(TextStyle::new(13., 400.))
            .color(look.panel_text());
        let row = col()
            .key(format!("notification-kind-{}", kind.id))
            .w_full()
            .px(PADDING)
            .py(6.)
            .gap(4.)
            .child(words)
            .child(
                row()
                    .key("choices")
                    .role("radiogroup")
                    .label(kind.text.clone())
                    .gap(4.)
                    .children(choices),
            );
        rows.push(row);
    }
    rows
}

fn choice(kind: &Kind, how: How, look: &Look) -> El {
    let (id, title, is_on) = (kind.id.clone(), how.title(), kind.how == how);
    let choice = row()
        .key(choice_key(&kind.id, how))
        .role("radio")
        .label(title.clone())
        .says_checked(is_on)
        .h(22.)
        .px(8.)
        .center()
        .radius(CONTROL_RADIUS)
        .focusable(true)
        .press_on_return()
        .on_press(move |s: &mut State, _: &mut Tx| choose(s, &id, how));
    let (color, choice) = match is_on {
        true => (look.text(), choice.fill(look.button_on())),
        false => (look.muted(), choice.hover(look.button_hover())),
    };
    choice.child(
        text(title)
            .font(TextStyle::new(12., 400.))
            .color(color)
            .a11y_hidden(),
    )
}

/// The person chose how they hear of a kind.
pub(super) fn choose(s: &mut State, id: &str, how: How) {
    let Some(project) = &s.project else {
        return;
    };
    let value = Value::Texts(with(lines(&project.settings), id, how));
    match project.settings.set(SettingsLayer::User, SETTING, value) {
        Ok(call) => call.detach(),
        Err(error) => shell::said(s, error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texts(lines: &[&str]) -> Vec<String> {
        lines.iter().map(|line| (*line).to_owned()).collect()
    }

    /// U40: a line of the setting names a kind and how it is heard of; what is not understood changes nothing and stays.
    #[test]
    fn u40_the_setting_is_read_and_one_kind_changed() {
        let lines = texts(&[
            "a.x: window",
            "a.y:off",
            "a.z: loud",
            "no word",
            "a.w: card",
        ]);
        let quiet: Vec<_> = read(&lines).into_iter().collect();
        let expected = [
            ("a.x", How::Window),
            ("a.y", How::Off),
            // The bell is no card by itself.
            ("terminal.rang", How::Window),
        ];
        assert_eq!(quiet, expected.map(|(id, how)| (id.to_owned(), how)));

        let lines = with(
            texts(&["a.x: window", "no word", "a.y: off"]),
            "a.x",
            How::Off,
        );
        assert_eq!(lines, ["no word", "a.y: off", "a.x: off"]);
        assert_eq!(with(lines, "a.y", How::Card), ["no word", "a.x: off"]);
        let as_a_card = with(Vec::new(), "terminal.rang", How::Card);
        assert_eq!(as_a_card, ["terminal.rang: card"]);
        assert!(read(&as_a_card).is_empty());
        assert!(with(as_a_card, "terminal.rang", How::Window).is_empty());
    }

    /// U40: a kind is called by what it says, without what differs.
    #[test]
    fn u40_a_kind_is_called_by_its_text() {
        assert_eq!(
            without_arguments("Pushed %{count} commits"),
            "Pushed … commits"
        );
        assert_eq!(without_arguments("%{a}, %{b}"), "…, …");
        assert_eq!(without_arguments("Done"), "Done");
    }
}
