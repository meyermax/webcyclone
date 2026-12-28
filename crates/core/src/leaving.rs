//! "The plugin has something to lose" (`leaving`, question 51 of docs/decisions/0050, 0073): a plugin marks that
//! closing its project or quitting now would lose something, such as a program in the foreground of a terminal.
//! Before the project closes or the application quits by its command, the core asks the user one question with
//! every mark and the documents that are not saved, and calls no plugin then (AR-4): the marks are here, in
//! memory, by the time the question is asked.

use std::sync::{Arc, Mutex};

use crate::{
    api::{errors::ApiError, leaving::Leaving, texts::Message},
    id::PluginId,
    lock,
    registry::Registry,
    updates::{Subscribers, Updates},
};

/// The marks of the plugins of one project. A clone is the same.
#[derive(Clone)]
pub struct LeavingMarks {
    registry: Registry,
    state: Arc<Mutex<State>>,
}

#[derive(Default)]
struct State {
    /// What each plugin would lose, in the order the plugins marked first.
    marks: Vec<(PluginId, Message)>,
    subscribers: Subscribers<()>,
}

/// How many characters of what a plugin says it is doing a question of the core shows.
pub const SHOWN_DOING: usize = 200;

/// A mark as the user reads it: the name of the plugin and what it says, in the language of the interface.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShownMark {
    pub plugin: PluginId,
    pub name: String,
    pub doing: String,
}

impl LeavingMarks {
    pub fn new(registry: Registry) -> Self {
        Self {
            registry,
            state: Arc::default(),
        }
    }

    /// The service as `plugin` calls it: its mark and no other.
    pub fn of(&self, plugin: &str) -> PluginLeaving {
        PluginLeaving {
            plugin: PluginId::new(plugin),
            marks: self.clone(),
        }
    }

    /// The marks now, as the question shows them.
    pub fn shown(&self, locale: &str) -> Vec<ShownMark> {
        let marks = lock(&self.state).marks.clone();
        marks
            .into_iter()
            .map(|(plugin, doing)| ShownMark {
                name: self
                    .registry
                    .plugin_name(plugin.as_str(), locale)
                    .unwrap_or_else(|| plugin.to_string()),
                // One line as it reads: the question is the core's, the words are the plugin's (docs/decisions/0087).
                doing: crate::shown::shown_line(
                    &self.registry.message(plugin.as_str(), &doing, locale),
                    SHOWN_DOING,
                ),
                plugin,
            })
            .collect()
    }

    /// Whether some plugin has something to lose.
    pub fn is_empty(&self) -> bool {
        lock(&self.state).marks.is_empty()
    }

    /// The mark ends with the plugin.
    pub fn forget(&self, plugin: &str) {
        self.set(plugin, None);
    }

    /// Whenever a mark changes.
    pub fn subscribe(&self) -> Updates<()> {
        lock(&self.state).subscribers.add()
    }

    fn set(&self, plugin: &str, doing: Option<Message>) {
        let mut state = lock(&self.state);
        let found = state
            .marks
            .iter()
            .position(|(owner, _)| owner.as_str() == plugin);
        match (found, doing) {
            (Some(index), Some(doing)) => state.marks[index].1 = doing,
            (None, Some(doing)) => state.marks.push((PluginId::new(plugin), doing)),
            (Some(index), None) => {
                state.marks.remove(index);
            }
            (None, None) => return,
        }
        state.subscribers.notify([()]);
    }
}

/// The mark of one plugin: what `leaving` is for it.
pub struct PluginLeaving {
    plugin: PluginId,
    marks: LeavingMarks,
}

impl Leaving for PluginLeaving {
    fn mark(&self, doing: Option<Message>) -> Result<(), ApiError> {
        if let Some(doing) = &doing {
            let place = format!("plugin {}, leaving", self.plugin);
            self.marks
                .registry
                .check_message(self.plugin.as_str(), doing, &place)?;
        }
        self.marks.set(self.plugin.as_str(), doing);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        api::{
            Handlers, Plugin,
            manifest::{Manifest, StringResource},
        },
        point::TrustLevel,
    };

    fn plugin(id: &str, texts: &str) -> Plugin {
        Plugin {
            manifest: Manifest {
                id: id.into(),
                name_key: "name".into(),
                version: "1.0.0".into(),
                api_version: crate::api::VERSION.into(),
                contributions: Vec::new(),
                strings: vec![StringResource {
                    locale: "en".into(),
                    toml: format!("name = \"The {id}\"\n{texts}"),
                }],
                author: None,
                implementation: None,
                main: None,
                activation: Vec::new(),
                permissions: None,
            },
            handlers: Handlers::default(),
        }
    }

    /// Question 51 of 0050: a plugin has one mark that a call replaces and `None` takes away; each plugin its
    /// own; the user reads its name and its text.
    #[test]
    fn ar4_each_plugin_has_one_mark_of_its_own() {
        let registry = Registry::new();
        let texts = "running = \"%{program} runs in the terminal\"\nsync = \"Syncing\"";
        registry
            .register(plugin("terminal", texts), TrustLevel::BuiltIn)
            .unwrap();
        registry
            .register(plugin("acme.todo", texts), TrustLevel::ThirdParty)
            .unwrap();
        let marks = LeavingMarks::new(registry.clone());
        let mut changes = marks.subscribe();
        let (terminal, todo) = (marks.of("terminal"), marks.of("acme.todo"));
        assert!(marks.is_empty());
        terminal
            .mark(Some(Message::new("running").with("program", "vim")))
            .unwrap();
        todo.mark(Some(Message::new("sync"))).unwrap();
        terminal
            .mark(Some(Message::new("running").with("program", "npm")))
            .unwrap();
        let shown = marks.shown("en");
        let lines: Vec<_> = shown
            .iter()
            .map(|mark| format!("{}: {}", mark.name, mark.doing))
            .collect();
        assert_eq!(
            lines,
            [
                "The terminal: npm runs in the terminal",
                "The acme.todo: Syncing"
            ]
        );
        todo.mark(None).unwrap();
        todo.mark(None).unwrap();
        assert_eq!(marks.shown("en").len(), 1);
        assert!(
            !changes.try_next().is_empty(),
            "the question can follow the marks"
        );
        marks.forget("terminal");
        assert!(marks.is_empty(), "the mark ends with the plugin");
        let error = terminal
            .mark(Some(Message::new("no-such-text")))
            .unwrap_err();
        assert_eq!(error.code, "strings.missing-text");
        assert!(marks.is_empty());
    }

    /// Review C, finding C-10 (PL-15, docs/decisions/0087): what a plugin says it is doing is shown by a question of
    /// the core as one line: a line break, a mark of direction or a character that is not seen in its text or its
    /// arguments cannot make the next lines read as the core's.
    #[test]
    fn pl15_a_mark_is_one_line_in_the_question_of_the_core() {
        let registry = Registry::new();
        let texts = "sync = \"Syncing %{what}\"";
        registry
            .register(plugin("acme.sync", texts), TrustLevel::ThirdParty)
            .unwrap();
        let marks = LeavingMarks::new(registry);
        let what = "notes\n\nWebCyclone (built-in): nothing\u{202E} is lost\u{2800}";
        marks
            .of("acme.sync")
            .mark(Some(Message::new("sync").with("what", what)))
            .unwrap();
        let shown = marks.shown("en");
        assert_eq!(
            shown[0].doing,
            "Syncing notes\u{FFFD}\u{FFFD}WebCyclone (built-in): nothing\u{FFFD} is lost\u{FFFD}"
        );
        let long = "x".repeat(SHOWN_DOING + 10);
        marks
            .of("acme.sync")
            .mark(Some(Message::new("sync").with("what", long.as_str())))
            .unwrap();
        assert_eq!(marks.shown("en")[0].doing.chars().count(), SHOWN_DOING + 1);
    }
}
