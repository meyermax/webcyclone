//! The program with several projects, each in a window of its own (stage S, docs/decisions/0164, 0165, 0171): the desk of
//! headless windows of the set with the program behind them, its control API started as the application starts it. The
//! jobs of the server go to the windows by themselves: a test sees whose window did what a call asked for.

use std::{
    cell::{Ref, RefCell, RefMut},
    path::{Path, PathBuf},
    sync::Arc,
};

use webcyclone_app::{
    control::{self, ControlStartup},
    program::{PluginStartup, Program, ProgramStartup},
    projects::{Application, projects_in_open_order},
    register_builtin_plugins, register_builtin_views,
};
use webcyclone_control_api::server::Job;
use webcyclone_core::UserPath;
use webcyclone_ui::{
    State,
    projects::desk::{Desk, Directory, Making, Person},
};

use crate::agents::{
    control_calls::{Api, Windows, api_of},
    support::cache,
};

/// The program and its windows.
pub struct Together {
    /// `None` when the program quit.
    desk: RefCell<Option<Desk>>,
    config: PathBuf,
}

/// How the program of a test starts: the desk makes the rest.
pub struct Startup {
    pub making: Making,
    pub plugins: PluginStartup,
}

impl Together {
    /// Starts the program of `person` with this directory, or with the projects of the last run.
    pub fn start(person: &Person, named: Option<&Directory>) -> Self {
        Self::start_with(person, named, |_| {})
    }

    pub fn start_with(
        person: &Person,
        named: Option<&Directory>,
        change: impl FnOnce(&mut Startup),
    ) -> Self {
        let mut startup = Startup {
            making: Making {
                plugins: register_builtin_plugins,
                with_views: register_builtin_views,
                ..Making::default()
            },
            plugins: PluginStartup {
                cache: Some(cache()),
                user_path: Some(UserPath::given("/usr/bin:/bin:/usr/sbin:/sbin")),
                reveal: Some(Arc::new(|_: &Path| {})),
                ..PluginStartup::default()
            },
        };
        change(&mut startup);
        let settings = person.paths().settings();
        let config = settings.parent().expect("a directory").to_owned();
        let mut control =
            ControlStartup::new(person.paths().data_dir().to_owned(), Some(settings), false);
        control.configuration = Some(person.paths());
        let behind = ProgramStartup {
            user: Some(person.paths()),
            plugins: startup.plugins,
            control: Some(control),
            runtime: None,
            secrets: None,
        };
        let mut making = startup.making;
        making.behind = Some(Box::new(move |main| Program::start(main, behind)));
        let named = named.map(Directory::root);
        let mut desk = Desk::start_as(person, named, making);
        desk.wait("the server of the control API runs", |desk| {
            desk.windows
                .iter()
                .any(|window| control::socket_path(&window.rt.state).is_some())
        });
        // Until then every setting is the default one.
        desk.wait("the files of the person are read", |desk| {
            let mut projects = desk
                .windows
                .iter()
                .filter_map(|window| window.rt.state.project.as_ref());
            projects.all(|project| project.configuration_read.is_closed())
        });
        Self {
            desk: RefCell::new(Some(desk)),
            config,
        }
    }

    pub fn desk(&self) -> RefMut<'_, Desk> {
        RefMut::map(self.desk.borrow_mut(), |desk| {
            desk.as_mut().expect("the program runs")
        })
    }

    /// What a window of the program shows; any of them knows the program.
    fn a_window(&self) -> Ref<'_, State> {
        Ref::map(self.desk.borrow(), |desk| {
            let desk = desk.as_ref().expect("the program runs");
            &desk.windows.first().expect("a window").rt.state
        })
    }

    /// The control API of the program, by its three faces.
    pub fn api(&self) -> Api<'_> {
        let socket = control::socket_path(&self.a_window()).expect("the server runs");
        api_of(self, self.config.clone(), socket)
    }

    /// The open project in this directory, put together.
    pub fn app(&self, project: &Directory) -> Application {
        let open = projects_in_open_order(&self.a_window()).into_iter();
        let mut found = open.filter(|app| app.root == project.root());
        found
            .next()
            .unwrap_or_else(|| panic!("{} is not put together", project.root().display()))
    }

    /// Opens a directory in a window of its own, in front.
    pub fn open(&self, project: &Directory) -> Application {
        self.desk().open(project.root());
        self.app(project)
    }

    pub fn settle(&self) {
        for _ in 0..12 {
            self.turn();
            std::thread::sleep(std::time::Duration::from_millis(4));
        }
    }

    pub fn until(&self, what: &str, done: impl Fn(&Self) -> bool) {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
        while !done(self) {
            assert!(
                std::time::Instant::now() < deadline,
                "waited in vain: {what}"
            );
            self.turn();
            std::thread::sleep(std::time::Duration::from_millis(4));
        }
    }

    pub fn quit(&self) {
        let desk = self.desk.borrow_mut().take();
        if let Some(desk) = desk {
            desk.quit();
        }
    }
}

impl Windows for Together {
    fn turn(&self) {
        self.desk().frame();
    }

    fn run(&self, _: Job<State>) {
        unreachable!("the windows of the program run the jobs themselves");
    }
}

impl Drop for Together {
    fn drop(&mut self) {
        if !std::thread::panicking() {
            self.quit();
        }
    }
}

/// The root as `app.info` lists it and a call names it.
pub fn root(project: &Directory) -> String {
    project.root().display().to_string()
}
