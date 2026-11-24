//! The editor tabs of a window.

use std::collections::HashMap;

use async_channel::{Receiver, Sender};
use gpui_kit::{
    App, AppContext as _, Context, Entity, SharedString, WeakEntity, Window,
    component::dock::{PanelId, panel_handle},
};
use webcyclone_ui::MainWindow;

use crate::tab::EditorTab;

/// What the commands of the editor ask the main thread for. The answer is sent when it is done.
pub(crate) enum TabRequest {
    /// Bring the tab of a file to the front; the answer says whether there is one.
    Select(String, Sender<bool>),
    /// Open a tab with this text, unless the file has got one meanwhile.
    Open(String, SharedString, Sender<()>),
}

/// The requests of the plugin, for [`EditorTabs::serve`].
pub struct TabRequests(Receiver<TabRequest>);

pub(crate) fn requests() -> (Sender<TabRequest>, TabRequests) {
    let (sender, receiver) = async_channel::unbounded();
    (sender, TabRequests(receiver))
}

/// Which file is in which tab.
pub struct EditorTabs {
    main_window: WeakEntity<MainWindow>,
    by_path: HashMap<String, Entity<EditorTab>>,
}

impl EditorTabs {
    /// Opens the tabs the plugin asks for in this window, as long as the window is there.
    pub fn serve(
        requests: TabRequests,
        main_window: &Entity<MainWindow>,
        window: &mut Window,
        cx: &mut App,
    ) -> Entity<Self> {
        let tabs = cx.new(|_| Self {
            main_window: main_window.downgrade(),
            by_path: HashMap::new(),
        });
        // The task keeps the tabs: nobody else has to.
        let kept = tabs.clone();
        window
            .spawn(cx, async move |cx| {
                while let Ok(request) = requests.0.recv().await {
                    let done =
                        kept.update_in(cx, |tabs, window, cx| tabs.handle(request, window, cx));
                    if done.is_err() {
                        return; // the window is closed
                    }
                }
            })
            .detach();
        tabs
    }

    /// The tab of a file, if it is open.
    pub fn tab(&self, path: &str) -> Option<&Entity<EditorTab>> {
        self.by_path.get(path)
    }

    fn handle(&mut self, request: TabRequest, window: &mut Window, cx: &mut Context<Self>) {
        // Whoever asked may have given up already.
        match request {
            TabRequest::Select(path, answer) => {
                let selected = self.select(&path, window, cx);
                let _ = answer.try_send(selected);
            }
            TabRequest::Open(path, text, answer) => {
                if !self.select(&path, window, cx) {
                    self.open(path, text, window, cx);
                }
                let _ = answer.try_send(());
            }
        }
    }

    fn select(&mut self, path: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(tab) = self.by_path.get(path) else {
            return false;
        };
        let panel = PanelId::from(tab.entity_id());
        let selected = self.main_window.update(cx, |main_window, cx| {
            main_window.select_tab(panel, window, cx)
        });
        let selected = selected.unwrap_or(false);
        if !selected {
            self.by_path.remove(path);
        }
        selected
    }

    fn open(
        &mut self,
        path: String,
        text: SharedString,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let tab = cx.new(|cx| EditorTab::new(path.clone(), text, window, cx));
        let panel = panel_handle(tab.clone());
        let opened = self.main_window.update(cx, |main_window, cx| {
            main_window.open_tab(panel, window, cx);
        });
        if opened.is_ok() {
            self.by_path.insert(path, tab);
        }
    }
}
