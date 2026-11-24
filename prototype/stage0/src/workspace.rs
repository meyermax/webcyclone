//! The main window content: a dock layout with the project tree on the left,
//! editors in the center and the log at the bottom.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    rc::Rc,
    time::Instant,
};

use gpui_kit::component::dock::{
    DockArea, DockLayout, DockPlacement, DockSkin, PanelId, panel_handle,
};
use gpui_kit::*;

use crate::{
    editor_panel::EditorPanel,
    log_panel::LogPanel,
    lsp::{
        self,
        client::ClientConfig,
        service::{LanguageService, LspLogLine},
    },
    project_panel::{OpenFile, ProjectPanel, ScanFinished},
};

/// Bumped whenever the default layout changes, so a saved layout is not reused.
const LAYOUT_VERSION: usize = 1;

/// Milestones of the workspace that other modules can wait for. The bench
/// mode times them.
#[derive(Debug, Clone)]
pub enum WorkspaceEvent {
    /// The project tree finished its background scan.
    ProjectScanned,
    /// A file got its editor tab.
    EditorOpened { panel: Entity<EditorPanel> },
}

impl EventEmitter<WorkspaceEvent> for Workspace {}

pub struct Workspace {
    dock_area: Entity<DockArea>,
    _skin: Rc<DockSkin>,
    log: Entity<LogPanel>,
    lsp: Entity<LanguageService>,
    editors: HashMap<PathBuf, Entity<EditorPanel>>,
    _subscriptions: Vec<Subscription>,
}

impl Workspace {
    pub fn new(root: PathBuf, window: &mut Window, cx: &mut Context<Self>) -> Self {
        // Tests never start the developer's real language server by accident:
        // those that need one pass a configuration explicitly.
        let language_server = if cfg!(test) {
            None
        } else {
            lsp::ts_server::command_from_env()
                .map(|command| ClientConfig::new(command, lsp::absolute(&root)))
        };
        Self::with_language_server(root, language_server, window, cx)
    }

    /// Like [`Self::new`], with an explicit language server (`None`: no server).
    pub fn with_language_server(
        root: PathBuf,
        language_server: Option<ClientConfig>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let (dock_area, skin) = DockSkin::dock_area("main", Some(LAYOUT_VERSION), window, cx);

        let project = cx.new(|cx| ProjectPanel::new(root.clone(), cx));
        let log = cx.new(LogPanel::new);
        // Go to definition lands here: the service asks the workspace for a tab.
        let workspace = cx.weak_entity();
        let lsp = cx.new(|cx| {
            LanguageService::new(
                language_server,
                Rc::new(move |path, position, window, cx| {
                    workspace
                        .update(cx, |this, cx| this.open_file_at(path, position, window, cx))
                        .ok();
                }),
                cx,
            )
        });

        let left = DockLayout::v_split().child(
            DockLayout::tabs().panel_view(panel_handle(project.clone()), cx),
            None,
        );
        let bottom = DockLayout::v_split().child(
            DockLayout::tabs().panel_view(panel_handle(log.clone()), cx),
            None,
        );
        dock_area.update(cx, |area, cx| {
            area.set_dock(DockPlacement::Left, left, window, cx);
            area.set_dock_size(DockPlacement::Left, px(280.), window, cx);
            area.set_dock(DockPlacement::Bottom, bottom, window, cx);
            area.set_dock_size(DockPlacement::Bottom, px(180.), window, cx);
        });

        let subscriptions = vec![
            cx.subscribe_in(&project, window, |this, _, event: &OpenFile, window, cx| {
                this.open_file(event.0.clone(), window, cx);
            }),
            cx.subscribe(&project, |this, _, event: &ScanFinished, cx| {
                let line = match event {
                    ScanFinished::Loaded { entries, truncated } => {
                        let suffix = if *truncated {
                            " (entry limit reached)"
                        } else {
                            ""
                        };
                        format!("project tree: {entries} entries{suffix}")
                    }
                    ScanFinished::Failed(error) => format!("project tree failed: {error}"),
                };
                this.log(line, cx);
                cx.emit(WorkspaceEvent::ProjectScanned);
            }),
            // The language server reports its state and failures into the log (REL-1).
            cx.subscribe(&lsp, |this, _, line: &LspLogLine, cx| {
                this.log(line.0.clone(), cx);
            }),
        ];

        let mut this = Self {
            dock_area,
            _skin: skin,
            log,
            lsp,
            editors: HashMap::new(),
            _subscriptions: subscriptions,
        };
        this.log(format!("opened project {}", root.display()), cx);
        this
    }

    pub fn log(&mut self, line: impl Into<SharedString>, cx: &mut Context<Self>) {
        let line = line.into();
        self.log.update(cx, |log, cx| log.push(line, cx));
    }

    /// Opens `path` in an editor tab, or selects its tab when it is already open.
    pub fn open_file(&mut self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        self.open_file_at(path, None, window, cx);
    }

    /// Like [`Self::open_file`], then puts the caret at `position`: a
    /// position from the language server, with the column in UTF-16 units.
    pub fn open_file_at(
        &mut self,
        path: PathBuf,
        position: Option<lsp_types::Position>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // One spelling per file: the server answers with absolute paths.
        let path = lsp::absolute(&path);
        if let Some(editor) = self.editors.get(&path) {
            let id = PanelId::from(editor.entity_id());
            if self.dock_area.read(cx).panel(id).is_some() {
                self.dock_area
                    .update(cx, |area, cx| area.select_panel(id, window, cx));
                if let Some(position) = position {
                    let editor_state = editor.read(cx).editor().clone();
                    lsp::reveal(&editor_state, position, window, cx);
                }
                return;
            }
            // The tab was closed by the user: forget it and open the file again.
            self.editors.remove(&path);
        }

        let started = Instant::now();
        cx.spawn_in(window, async move |this, cx| {
            // Reading the file touches the disk, so it runs off the main thread (AR-4).
            let read_path = path.clone();
            let text = cx
                .background_spawn(async move { std::fs::read_to_string(&read_path) })
                .await;
            this.update_in(cx, |this, window, cx| match text {
                Ok(text) => this.show_editor(path, text, started, position, window, cx),
                Err(error) => this.log(format!("cannot open {}: {error}", path.display()), cx),
            })
            .ok();
        })
        .detach();
    }

    /// The language service of this project: tests and the bench mode look
    /// at the server behind it.
    pub fn language_service(&self) -> &Entity<LanguageService> {
        &self.lsp
    }

    /// Closes the editor tab of `path`, if there is one.
    pub fn close_file(&mut self, path: &Path, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(editor) = self.editors.remove(path) {
            self.dock_area
                .update(cx, |area, cx| area.remove_panel(editor, window, cx));
        }
    }

    fn show_editor(
        &mut self,
        path: PathBuf,
        text: String,
        started: Instant,
        position: Option<lsp_types::Position>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let lines = text.lines().count();
        let bytes = text.len();
        let editor = cx.new(|cx| EditorPanel::new(path.clone(), text, window, cx));
        let editor_state = editor.read(cx).editor().clone();
        self.lsp
            .update(cx, |lsp, cx| lsp.attach(&path, &editor_state, cx));
        self.dock_area.update(cx, |area, cx| {
            area.add_panel_view(
                panel_handle(editor.clone()),
                DockPlacement::Center,
                None,
                window,
                cx,
            );
        });
        window.focus(&editor.focus_handle(cx), cx);
        if let Some(position) = position {
            lsp::reveal(&editor_state, position, window, cx);
        }
        self.editors.insert(path.clone(), editor.clone());
        cx.emit(WorkspaceEvent::EditorOpened { panel: editor });
        self.log(
            format!(
                "opened {}: {lines} lines, {bytes} bytes, {} ms until the editor was built",
                path.display(),
                started.elapsed().as_millis()
            ),
            cx,
        );
    }
}

/// What the language server tests need to see of the workspace.
#[cfg(test)]
impl Workspace {
    pub fn log_lines(&self, cx: &App) -> Vec<String> {
        let lines = self.log.read(cx).lines();
        lines.iter().map(|line| line.to_string()).collect()
    }

    pub fn editor_panel(&self, path: &std::path::Path) -> Option<&Entity<EditorPanel>> {
        self.editors.get(path)
    }
}

impl Render for Workspace {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(div().flex_1().min_h_0().child(self.dock_area.clone()))
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use gpui_kit::test::{TestAppContextExt, TestWindowExt};
    // Explicit imports: a glob of `gpui_kit` would shadow Rust's `#[test]`
    // with GPUI's test macro, which then expands into itself.
    use gpui_kit::{
        AnyWindowHandle, App, AppContext as _, Bounds, Entity, Point, TestAppContext, WindowBounds,
        WindowOptions, px, size,
    };

    use super::{DockPlacement, PathBuf, Workspace};

    const SOURCE: &str = "const привет = '👋';\nexport default привет;\n";

    fn open_workspace(
        cx: &mut TestAppContext,
        root: PathBuf,
    ) -> (AnyWindowHandle, Entity<Workspace>) {
        cx.update(|cx| {
            gpui_kit::init(cx);
            let bounds = Bounds {
                origin: Point::default(),
                size: size(px(1200.), px(800.)),
            };
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                ..Default::default()
            };
            gpui_kit::open_window(options, cx, |window, cx| {
                cx.new(|cx| Workspace::new(root, window, cx))
            })
            .expect("open test window")
        })
    }

    fn log_lines(workspace: &Entity<Workspace>, cx: &App) -> Vec<String> {
        workspace
            .read(cx)
            .log
            .read(cx)
            .lines()
            .iter()
            .map(|line| line.to_string())
            .collect()
    }

    /// Stage 0, result 1: project tree on the left, editor in the center, panel at the bottom.
    #[gpui_kit::test]
    async fn stage0_window_shows_tree_left_editor_center_and_panel_bottom(cx: &mut TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("src/main.ts");
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, SOURCE).unwrap();

        let (handle, workspace) = open_workspace(cx, dir.path().to_path_buf());

        // The project tree is scanned in the background and reports into the log.
        cx.wait_for(handle, Duration::from_secs(5), |_, cx| {
            log_lines(&workspace, cx)
                .iter()
                .any(|line| line == "project tree: 2 entries")
        })
        .await;

        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            let project = window.find("project-panel");
            let log = window.find("log-panel");
            assert!(project.visible() && log.visible());
            assert!(window.try_find("editor-panel").is_none());

            let area = workspace.read(cx).dock_area.read(cx);
            assert!(area.is_dock_open(DockPlacement::Left));
            assert!(area.is_dock_open(DockPlacement::Bottom));
            assert!(!area.has_dock(DockPlacement::Right));

            workspace.update(cx, |workspace, cx| {
                workspace.open_file(file.clone(), window, cx);
            });
        })
        .unwrap();

        cx.wait_for(handle, Duration::from_secs(5), |window, _| {
            window.try_find("editor-panel").is_some()
        })
        .await;

        cx.update_window(handle, |_, window, cx| {
            let project = window.find("project-panel").bounds();
            let editor = window.find("editor-panel").bounds();
            let log = window.find("log-panel").bounds();
            assert!(
                project.right() <= editor.left(),
                "the project tree must sit left of the editor: {project:?} vs {editor:?}"
            );
            assert!(
                editor.bottom() <= log.top(),
                "the bottom panel must sit below the editor: {editor:?} vs {log:?}"
            );

            // ED-7: non-ASCII text survives the trip from disk into the editor.
            let panel = workspace.read(cx).editors[&file].clone();
            assert_eq!(panel.read(cx).text(cx), SOURCE);
            assert_eq!(panel.read(cx).language_name(cx).as_ref(), "typescript");
        })
        .unwrap();
    }

    #[gpui_kit::test]
    async fn stage0_opening_the_same_file_twice_reuses_its_tab(cx: &mut TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("a.ts");
        std::fs::write(&file, SOURCE).unwrap();
        let (handle, workspace) = open_workspace(cx, dir.path().to_path_buf());

        for _ in 0..2 {
            cx.update_window(handle, |_, window, cx| {
                workspace.update(cx, |workspace, cx| {
                    workspace.open_file(file.clone(), window, cx);
                });
            })
            .unwrap();
            cx.wait_for(handle, Duration::from_secs(5), |window, _| {
                window.try_find("editor-panel").is_some()
            })
            .await;
        }
        cx.run_until_parked();

        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            assert_eq!(window.find_all("editor-panel").len(), 1);
            let opened = log_lines(&workspace, cx)
                .iter()
                .filter(|line| line.starts_with("opened ") && line.contains("a.ts"))
                .count();
            assert_eq!(opened, 1, "the file must be read from disk only once");
        })
        .unwrap();
    }

    #[gpui_kit::test]
    async fn stage0_a_missing_file_is_reported_in_the_log_not_a_crash(cx: &mut TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let missing = dir.path().join("missing.ts");
        let (handle, workspace) = open_workspace(cx, dir.path().to_path_buf());

        cx.update_window(handle, |_, window, cx| {
            workspace.update(cx, |workspace, cx| {
                workspace.open_file(missing.clone(), window, cx);
            });
        })
        .unwrap();

        cx.wait_for(handle, Duration::from_secs(5), |_, cx| {
            log_lines(&workspace, cx)
                .iter()
                .any(|line| line.starts_with("cannot open ") && line.contains("missing.ts"))
        })
        .await;
    }
}
