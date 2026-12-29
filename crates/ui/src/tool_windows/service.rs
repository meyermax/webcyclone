//! The service `tool-windows` of the host. Plugins call it on background threads; the window takes the
//! requests on the main thread.

use std::{
    collections::{BTreeMap, BTreeSet},
    sync::{Arc, Mutex, MutexGuard, PoisonError},
};

use async_channel::{Receiver, Sender};
use webcyclone_core::{
    Entry, ErrorCode, Registry, TrustLevel,
    api::{
        errors::ApiError,
        tool_windows::{ContentKind, ToolWindow, ToolWindows},
    },
};

/// The service, the requests it collects, for the window of the project (`crate::window`), and what tells the window that
/// a person pressed the button of a window of a third-party plugin.
pub fn tool_windows(registry: Registry) -> (Arc<dyn ToolWindows>, ToolWindowRequests, Presses) {
    // One signal is enough: whoever takes it takes everything that is pending.
    let (signal, signals) = async_channel::bounded(1);
    let pending = Arc::<Mutex<Pending>>::default();
    let service = Service {
        registry,
        pending: pending.clone(),
        signal,
    };
    let service = Arc::new(service);
    let presses = Presses(service.clone());
    (service, ToolWindowRequests { pending, signals }, presses)
}

/// The person runs the command that shows and hides a window of a third-party plugin: by its button, its keys, from
/// Find Action. The window does so at once and does not wait for the code of the plugin, which may have to be loaded
/// first, may hang or may have fallen (docs/decisions/0213). A clone tells the same window.
#[derive(Clone)]
pub struct Presses(Arc<Service>);

impl Presses {
    /// The person runs `command`, which `start` begins: when it is the one of a window of a third-party plugin, the window
    /// opens or closes. The window hears of it first: a plugin may be so quick that its `toggle` would come before the
    /// press, and the window would move twice.
    pub(crate) fn press<T>(
        &self,
        command: &str,
        start: impl FnOnce() -> Result<T, ApiError>,
    ) -> Result<(T, Option<Press>), ApiError> {
        let press = self.of(command);
        match start() {
            Ok(started) => Ok((started, press)),
            Err(error) => {
                if let Some(press) = press {
                    press.refused();
                }
                Err(error)
            }
        }
    }

    fn of(&self, command: &str) -> Option<Press> {
        let windows = self.0.registry.all::<ToolWindow>().into_iter();
        let mut windows = windows.filter(|entry| entry.value.toggle_command == command);
        let entry = windows.find(|entry| self.0.is_third_party(entry))?;
        let window = entry.value.id.clone();
        let pressed = Move::Pressed {
            window: window.clone(),
        };
        self.0.request(|pending| pending.moves.push(pressed));
        Some(Press {
            service: self.0.clone(),
            window,
        })
    }
}

/// A command of a window that runs since the person pressed its button.
pub(crate) struct Press {
    service: Arc<Service>,
    window: String,
}

impl Press {
    /// The command ended, with the error or without one: the window says what went wrong, when it does not show it.
    pub(crate) fn ended(self, error: Option<ApiError>) {
        let window = self.window;
        let ended = Move::Ended { window, error };
        self.service.request(|pending| pending.moves.push(ended));
    }

    /// The command cannot run: the window stays as it is, or goes back when it has moved meanwhile.
    fn refused(self) {
        let window = self.window;
        self.service.request(|pending| {
            let is_it = |it: &Move| matches!(it, Move::Pressed { window: of } if *of == window);
            if let Some(at) = pending.moves.iter().rposition(is_it) {
                pending.moves.remove(at);
                return;
            }
            let ended = Move::Ended {
                window: window.clone(),
                error: None,
            };
            let back = Move::Toggle {
                window: window.clone(),
                focus: true,
            };
            pending.moves.extend([ended, back]);
        });
    }
}

struct Service {
    registry: Registry,
    pending: Arc<Mutex<Pending>>,
    signal: Sender<()>,
}

impl Service {
    fn window(&self, id: &str) -> Result<Arc<Entry<ToolWindow>>, ApiError> {
        self.registry.find::<ToolWindow>(id).ok_or_else(|| {
            ErrorCode::ToolWindowsUnknown.error(
                format!("tool window {id}"),
                "there is no such tool window",
                "the id of a registered tool window",
                "correct the id or enable the plugin that has the tool window",
            )
        })
    }

    /// Whether a show or a toggle that the plugin with the window asks for may move the focus into it: a third-party
    /// plugin only while a person waits for it (`ASKED_BY_PERSON_WITHIN` after they started its command or did
    /// something in its window). Otherwise the window is shown without the focus: what a person types never goes into
    /// a field of a plugin they did not open (docs/decisions/0087).
    fn may_focus(&self, entry: &Entry<ToolWindow>) -> bool {
        let owner = entry.plugin.as_str();
        !self.is_third_party(entry)
            || self
                .registry
                .asked_by_person(owner, webcyclone_core::ASKED_BY_PERSON_WITHIN)
    }

    fn is_third_party(&self, entry: &Entry<ToolWindow>) -> bool {
        let info = self.registry.plugin(entry.plugin.as_str());
        info.is_some_and(|info| info.trust == TrustLevel::ThirdParty)
    }

    fn request(&self, add: impl FnOnce(&mut Pending)) {
        if self.signal.is_closed() {
            return; // together with the window: nobody will take the request
        }
        add(&mut lock(&self.pending));
        // The channel is full when a signal is there already.
        let _ = self.signal.try_send(());
    }
}

impl ToolWindows for Service {
    fn refresh(&self, window: String, parent: Option<String>) -> Result<(), ApiError> {
        let entry = self.window(&window)?;
        if let ContentKind::Native(_) = entry.value.content {
            return Err(ErrorCode::ToolWindowsWrongContent.error(
                format!("plugin {}, tool window {window}", entry.plugin),
                "the plugin draws the window itself: there is no content to ask for",
                "a window whose content is Tree, List or Text",
                "update the view of the window instead",
            ));
        }
        if parent.is_some() && entry.value.content != ContentKind::Tree {
            return Err(ErrorCode::ToolWindowsWrongContent.error(
                format!("plugin {}, tool window {window}", entry.plugin),
                format!("the content of the window is {:?}", entry.value.content),
                "a window whose content is Tree",
                "refresh the whole window, without `parent`",
            ));
        }
        self.request(|pending| pending.refresh(window, parent));
        Ok(())
    }

    fn show(&self, window: String, focus: bool) -> Result<(), ApiError> {
        let entry = self.window(&window)?;
        let focus = focus && self.may_focus(&entry);
        self.request(|pending| pending.moved(Move::Show { window, focus }));
        Ok(())
    }

    fn toggle(&self, window: String) -> Result<(), ApiError> {
        let entry = self.window(&window)?;
        let focus = self.may_focus(&entry);
        self.request(|pending| pending.moved(Move::Toggle { window, focus }));
        Ok(())
    }

    fn select(&self, window: String, node: String) -> Result<(), ApiError> {
        let entry = self.window(&window)?;
        // A row of a table by its id too (`tool-windows.wit`): selected when its page comes.
        let content = match entry.value.content {
            ContentKind::Tree | ContentKind::List | ContentKind::Table(_) => None,
            ContentKind::Text => Some("Text"),
            ContentKind::Native(_) => Some("Native"),
            ContentKind::Form => Some("Form"),
        };
        if let Some(content) = content {
            return Err(ErrorCode::ToolWindowsWrongContent.error(
                format!("plugin {}, tool window {window}", entry.plugin),
                format!("the content of the window is {content}"),
                "a window whose content is Tree, List or Table",
                "select nothing in a window without nodes",
            ));
        }
        self.request(|pending| {
            pending.selections.insert(window, node);
        });
        Ok(())
    }
}

/// What plugins asked for and the window has not done yet.
pub struct ToolWindowRequests {
    pending: Arc<Mutex<Pending>>,
    signals: Receiver<()>,
}

impl ToolWindowRequests {
    /// Waits for requests and takes all of them. `None` when the service is gone.
    pub async fn next(&mut self) -> Option<Pending> {
        self.signals.recv().await.ok()?;
        Some(std::mem::take(&mut *lock(&self.pending)))
    }

    /// Takes what is pending without waiting: the window does it when it polls (Rune's `poll`). Empty when nothing is.
    pub fn try_take(&mut self) -> Pending {
        let _ = self.signals.try_recv();
        std::mem::take(&mut *lock(&self.pending))
    }
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Pending {
    /// In the order they came.
    pub moves: Vec<Move>,
    /// By the window.
    pub refreshes: BTreeMap<String, Refresh>,
    /// The node to select, by the window: the last one asked for.
    pub selections: BTreeMap<String, String>,
}

/// How many moves wait for one frame at most.
const MOST_MOVES: usize = 200;

impl Pending {
    /// A window that is shown again and again is shown once; past [`MOST_MOVES`] a plugin asks in a loop, and the rest of
    /// what it asks before the next frame is left out (docs/decisions/0216).
    fn moved(&mut self, asked: Move) {
        let again = matches!(asked, Move::Show { .. }) && self.moves.last() == Some(&asked);
        if !again && self.moves.len() < MOST_MOVES {
            self.moves.push(asked);
        }
    }

    fn refresh(&mut self, window: String, parent: Option<String>) {
        let refresh = self.refreshes.entry(window);
        match parent {
            None => {
                refresh.insert_entry(Refresh::Window);
            }
            Some(parent) => {
                let refresh = refresh.or_insert_with(|| Refresh::Nodes(BTreeSet::new()));
                if let Refresh::Nodes(parents) = refresh {
                    parents.insert(parent);
                }
            }
        }
    }
}

/// `window` is the id of a window; `focus`: whether the focus may move into it.
#[derive(Debug, PartialEq, Eq)]
pub enum Move {
    Show {
        window: String,
        focus: bool,
    },
    Toggle {
        window: String,
        focus: bool,
    },
    /// The person pressed the button of a window of a third-party plugin; its command begins now.
    Pressed {
        window: String,
    },
    /// That command ended.
    Ended {
        window: String,
        error: Option<ApiError>,
    },
}

impl Move {
    pub fn window(&self) -> &str {
        match self {
            Self::Show { window, .. }
            | Self::Toggle { window, .. }
            | Self::Pressed { window }
            | Self::Ended { window, .. } => window,
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Refresh {
    Window,
    /// The children of these nodes.
    Nodes(BTreeSet<String>),
}

fn lock(pending: &Mutex<Pending>) -> MutexGuard<'_, Pending> {
    pending.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A plugin outlives the window: its requests must not be kept for ever.
    #[test]
    fn rel1_nothing_is_collected_without_a_window() {
        let (signal, signals) = async_channel::bounded(1);
        let pending = Arc::<Mutex<Pending>>::default();
        let service = Service {
            registry: Registry::new(),
            pending: pending.clone(),
            signal,
        };
        let toggle = || {
            let toggle = Move::Toggle {
                window: "a.b".into(),
                focus: true,
            };
            service.request(|pending| pending.moves.push(toggle));
        };
        toggle();
        assert_eq!(lock(&pending).moves.len(), 1);
        drop(signals);
        toggle();
        assert_eq!(lock(&pending).moves.len(), 1);
    }

    /// UI-19: the window hears of the press before the plugin that is started by it, however quick that is: what the
    /// plugin asks for is not a second press. A command that cannot run moves nothing, and what has moved goes back.
    #[test]
    fn s7_ui19_the_press_comes_before_what_the_plugin_asks_for() {
        use webcyclone_core::testing::{command, handlers, plugin, tool_window};
        const WINDOW: &str = "acme.tool.tree";
        const COMMAND: &str = "acme.tool.command";
        let registry = Registry::new();
        let contributions = vec![
            command(COMMAND).into(),
            tool_window(WINDOW, ContentKind::Tree).into(),
        ];
        let mut acme = plugin("acme.tool", contributions);
        acme.handlers = handlers(|_| std::future::ready(Ok(())));
        registry.register(acme, TrustLevel::ThirdParty).unwrap();
        let (service, requests, presses) = tool_windows(registry);
        let taken = || std::mem::take(&mut lock(&requests.pending).moves);
        let window = || WINDOW.to_owned();
        let pressed = || Move::Pressed { window: window() };
        let ended = || Move::Ended {
            window: window(),
            error: None,
        };
        let toggle = |focus| Move::Toggle {
            window: window(),
            focus,
        };

        let ran = presses.press(COMMAND, || service.toggle(window()));
        let ((), press) = ran.unwrap();
        press.expect("it is the command of the window").ended(None);
        assert_eq!(taken(), [pressed(), toggle(false), ended()]);

        let refused = || ErrorCode::ToolWindowsUnknown.error("a", "b", "c", "d");
        assert!(presses.press::<()>(COMMAND, || Err(refused())).is_err());
        assert!(taken().is_empty(), "nothing moved yet");
        let late = presses.press::<()>(COMMAND, || {
            assert_eq!(taken(), [pressed()]);
            Err(refused())
        });
        assert!(late.is_err());
        assert_eq!(taken(), [ended(), toggle(true)]);

        let other = presses.press("acme.other", || Ok(())).unwrap();
        assert!(other.1.is_none() && taken().is_empty());
    }

    #[test]
    fn pl9_repeated_refreshes_are_joined() {
        let mut pending = Pending::default();
        for parent in ["b", "a", "b"] {
            pending.refresh("p.tree".into(), Some(parent.into()));
        }
        pending.refresh("p.list".into(), None);
        pending.refresh("p.list".into(), None);
        let nodes = BTreeSet::from(["a".to_owned(), "b".to_owned()]);
        assert_eq!(
            pending.refreshes,
            BTreeMap::from([
                ("p.list".to_owned(), Refresh::Window),
                ("p.tree".to_owned(), Refresh::Nodes(nodes)),
            ])
        );

        pending.refresh("p.tree".into(), None);
        pending.refresh("p.tree".into(), Some("c".into()));
        assert_eq!(pending.refreshes["p.tree"], Refresh::Window);
    }

    /// PL-16, AR-4 (docs/decisions/0216): a window that is shown in a loop is shown once, and a loop of other moves keeps
    /// no queue for the next frame.
    #[test]
    fn s7_pl16_moves_asked_for_in_a_loop_keep_no_queue() {
        let show = |focus| Move::Show {
            window: "p.tree".into(),
            focus,
        };
        let toggle = || Move::Toggle {
            window: "p.tree".into(),
            focus: false,
        };
        let mut pending = Pending::default();
        for _ in 0..1000 {
            pending.moved(show(false));
        }
        assert_eq!(pending.moves, [show(false)]);
        pending.moved(show(true));
        pending.moved(toggle());
        pending.moved(toggle());
        assert_eq!(
            pending.moves,
            [show(false), show(true), toggle(), toggle()],
            "another focus and each toggle count"
        );
        pending.moved(show(true));
        assert_eq!(
            pending.moves.last(),
            Some(&show(true)),
            "the window was hidden since it was shown the same way"
        );
        for _ in 0..1000 {
            pending.moved(toggle());
        }
        assert_eq!(pending.moves.len(), MOST_MOVES);
    }
}
