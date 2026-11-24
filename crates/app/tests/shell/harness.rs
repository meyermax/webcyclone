//! A main window with the plugins of the core and the sample.

use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

use gpui_kit::{
    AnyWindowHandle, App, AppContext as _, Entity, Focusable as _, Role, TestAppContext, Window,
    test::{ElementSnapshot, TestWindowExt as _},
};
use webcyclone_core::{
    Call, Calls, Registry, TrustLevel,
    api::{
        commands::Argument, errors::ApiError, manifest::Contribution, tool_windows::ToolWindows,
    },
};
use webcyclone_editor::{EditorTab, EditorTabs};
use webcyclone_ui::{
    GpuiRuntime, MainWindow, MainWindowServices, MemoryThemeSetting, follow_theme,
    open_main_window, tool_window_element_id,
};

use crate::sample::{self, Sample};

pub struct Shell {
    pub window: AnyWindowHandle,
    pub main_window: Entity<MainWindow>,
    pub tabs: Entity<EditorTabs>,
    pub registry: Registry,
    pub calls: Calls,
    pub service: Arc<dyn ToolWindows>,
    pub sample: Arc<Sample>,
    pub project: PathBuf,
}

/// Opens the window. `prepare` writes down the answers of the sample before it is asked.
pub fn open(
    contributions: Vec<Contribution>,
    prepare: impl FnOnce(&Sample),
    cx: &mut TestAppContext,
) -> Shell {
    open_window(PathBuf::from("/no-project"), contributions, prepare, cx)
}

/// Opens the window for an empty directory of this test.
pub fn open_project(
    test: &str,
    contributions: Vec<Contribution>,
    prepare: impl FnOnce(&Sample),
    cx: &mut TestAppContext,
) -> Shell {
    let directory = Path::new(env!("CARGO_TARGET_TMPDIR"));
    let project = directory.join("shell").join(test);
    if project.exists() {
        std::fs::remove_dir_all(&project).unwrap();
    }
    std::fs::create_dir_all(&project).unwrap();
    open_window(project, contributions, prepare, cx)
}

fn open_window(
    project: PathBuf,
    contributions: Vec<Contribution>,
    prepare: impl FnOnce(&Sample),
    cx: &mut TestAppContext,
) -> Shell {
    let sample = Arc::new(Sample::default());
    prepare(&sample);
    let registry = Registry::new();
    let runtime = Arc::new(GpuiRuntime::new(cx.executor()));
    let calls = Calls::new(registry.clone(), runtime);
    let (service, requests) = webcyclone_ui::tool_windows(registry.clone());
    let theme = Arc::new(MemoryThemeSetting::new(calls.clone()));
    let (ui, theme_changes) = webcyclone_ui::plugin(registry.clone(), theme.clone());
    let (editor, tab_requests) = webcyclone_editor::plugin(project.clone());
    for plugin in [ui, editor, sample::plugin(sample.clone(), contributions)] {
        registry.register(plugin, TrustLevel::BuiltIn).unwrap();
    }
    let services = MainWindowServices {
        registry: registry.clone(),
        calls: calls.clone(),
        tool_windows: requests,
    };
    let (window, main_window) = cx.update(|cx| {
        gpui_kit::init(cx);
        webcyclone_ui::init(cx);
        follow_theme(registry.clone(), theme, theme_changes, cx);
        open_main_window(project.clone(), services, cx).expect("the window opens")
    });
    let tabs = cx
        .update_window(window, |_, window, cx| {
            EditorTabs::serve(tab_requests, &main_window, window, cx)
        })
        .unwrap();
    let shell = Shell {
        window,
        main_window,
        tabs,
        registry,
        calls,
        service,
        sample,
        project,
    };
    shell.settle(cx);
    shell
}

impl Shell {
    /// Runs everything that can run and draws a frame.
    pub fn settle(&self, cx: &mut TestAppContext) {
        cx.run_until_parked();
        self.frame(cx);
        cx.run_until_parked();
        self.frame(cx);
    }

    pub fn frame(&self, cx: &mut TestAppContext) {
        self.update(cx, |window, cx| window.render_frame(cx));
    }

    pub fn update<R>(
        &self,
        cx: &mut TestAppContext,
        update: impl FnOnce(&mut Window, &mut App) -> R,
    ) -> R {
        cx.update_window(self.window, |_, window, cx| update(window, cx))
            .expect("the window is open")
    }

    pub fn press(&self, keys: &[&str], cx: &mut TestAppContext) {
        for key in keys {
            self.update(cx, |window, cx| window.press(key, cx));
            self.settle(cx);
        }
    }

    /// The panel of a tool window, if it is drawn.
    pub fn panel(&self, id: &str, cx: &mut TestAppContext) -> Option<ElementSnapshot> {
        self.update(cx, |window, _| {
            let panel = window.try_find(tool_window_element_id(id))?;
            panel.visible().then_some(panel)
        })
    }

    pub fn is_focused(&self, id: &str, cx: &mut TestAppContext) -> bool {
        self.update(cx, |window, cx| {
            let panel = self.main_window.read(cx).tool_window(id, cx);
            let panel = panel.expect("the tool window is contributed");
            panel.read(cx).focus_handle(cx).is_focused(window)
        })
    }

    pub fn focus(&self, id: &str, cx: &mut TestAppContext) {
        self.update(cx, |window, cx| {
            let panel = self.main_window.read(cx).tool_window(id, cx);
            let focus = panel
                .expect("the tool window is contributed")
                .read(cx)
                .focus_handle(cx);
            window.focus(&focus, cx);
        });
        self.settle(cx);
    }

    /// The elements inside a panel that are content.
    pub fn content(&self, id: &str, cx: &mut TestAppContext) -> Vec<ElementSnapshot> {
        let content = |element: &ElementSnapshot| {
            let roles = [
                Role::TreeItem,
                Role::ListItem,
                Role::Paragraph,
                Role::Status,
                Role::Alert,
            ];
            element.role().is_some_and(|role| roles.contains(&role))
        };
        self.update(cx, |window, _| {
            let elements = window.within(tool_window_element_id(id)).elements();
            elements.into_iter().filter(content).collect()
        })
    }

    /// The content as text: two spaces for a step to the right, `-` is an expanded element, `+` one
    /// that can be, `*` the selected one.
    pub fn rows(&self, id: &str, cx: &mut TestAppContext) -> Vec<String> {
        let rows = self.content(id, cx);
        let row = |row: &ElementSnapshot| {
            let state = match row.expanded() {
                Some(true) => "-",
                Some(false) => "+",
                None => "",
            };
            let selected = if row.selected() == Some(true) {
                "*"
            } else {
                ""
            };
            format!("{state}{}{selected}", row.label().unwrap_or_default())
        };
        rows.iter().map(row).collect()
    }

    /// The element id of a row by its label, to click on it.
    pub fn row(&self, id: &str, label: &str, cx: &mut TestAppContext) -> ElementSnapshot {
        let rows = self.content(id, cx);
        let mut rows = rows.into_iter();
        rows.find(|row| row.label() == Some(label)).expect(label)
    }

    /// Starts a command and returns how it ends.
    pub fn run(
        &self,
        command: &str,
        name: &str,
        value: &str,
        cx: &mut TestAppContext,
    ) -> Result<(), ApiError> {
        let call = self
            .calls
            .run_command(command, vec![Argument::new(name, value)])?;
        let result = result(call, cx);
        self.settle(cx);
        result
    }

    pub fn tab(&self, path: &str, cx: &mut TestAppContext) -> Option<Entity<EditorTab>> {
        cx.update(|cx| self.tabs.read(cx).tab(path).cloned())
    }

    pub fn toggle(&self, id: &str, cx: &mut TestAppContext) {
        self.service.toggle(id.into()).unwrap();
        self.settle(cx);
    }

    pub fn refresh(&self, id: &str, cx: &mut TestAppContext) {
        self.service.refresh(id.into(), None).unwrap();
        self.settle(cx);
    }
}

/// Runs the tasks and takes the result of a call that must have ended.
pub fn result<T: Send + 'static>(call: Call<T>, cx: &mut TestAppContext) -> Result<T, ApiError> {
    let result = Arc::new(Mutex::new(None));
    let task = {
        let result = result.clone();
        cx.executor().spawn(async move {
            *result.lock().unwrap() = Some(call.await);
        })
    };
    cx.run_until_parked();
    drop(task);
    let result = result.lock().unwrap().take();
    result.expect("the call ended")
}
