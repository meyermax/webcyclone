//! A host of the native view of the terminal for the tests (stage R, docs/decisions/0160): what the window does with a
//! native view through the seam of the station R2 — it makes the view with the factory of its plugin, connects the wake
//! of the views to its waker, builds the view in its place with the colors of the theme, asks it whether it changed
//! when it polls, gives it the commands that the plugin asks the window to do (`main_thread`) and the input method
//! (`App::on_ime`) — and answers what the core asks of the clipboard (R1) and of the editors (R3). Everything else is the
//! core of a temporary project: the plugin of the terminal registered with its shells played or real.

use std::{
    cell::RefCell,
    collections::VecDeque,
    rc::Rc,
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

use rune::{
    App, AppSpec, Color, Cx, EditLens, El, Env, Ime, KeyEvent, Runtime, Tx, TxHandler, col, el,
};
use webcyclone_builtin_terminal::WINDOW;
use webcyclone_core::{
    ClipboardRequest, PickRequest, PickRequests,
    api::{commands::Argument, icons::Icon},
};
use webcyclone_ui::{
    Project,
    editor::{code, requests::Request},
    scroll_bars,
    testing::TestProject,
    tool_windows::Move,
};
use webcyclone_view_api::{
    CodeColors, Glyph, Look, MainThreadRequest, MenuLine, NativeView, ViewHost,
};

/// The size of the window of the tests, in points: about 115 columns and 18 lines of the terminal.
pub const SIZE: (f32, f32) = (900., 400.);

/// How long [`wait`] waits for the core and the threads of the view.
const WAIT: Duration = Duration::from_secs(20);

/// What the threads of the host bring to the main thread.
#[derive(Default)]
struct Mail {
    commands: VecDeque<MainThreadRequest>,
    clipboard: VecDeque<ClipboardRequest>,
    moves: Vec<Move>,
}

pub struct Host {
    pub project: Project,
    pub view: Box<dyn NativeView>,
    pub look: Look,
    /// The clipboard of the system, as the core reads and writes it.
    pub clipboard: Option<String>,
    /// The shows and toggles of tool windows that plugins asked for.
    pub moves: Vec<Move>,
    /// The keys no element took: they reached the window, as the keymap would get them.
    pub keys_to_the_window: Vec<KeyEvent>,
    /// How many commands the view was asked to do: each comes on a task of its own, and two of them in any order.
    pub commands: usize,
    /// How many times the view woke the window, and how many times the window was rung at all.
    pub wakes: Arc<AtomicUsize>,
    /// What the plugin of the editor asked the window to bring to the front (R3): the document and the place.
    opened: Arc<Mutex<Vec<String>>>,
    mail: Arc<Mutex<Mail>>,
    waker: Arc<Mutex<Option<rune::Waker>>>,
    menu: Rc<RefCell<Vec<MenuLine>>>,
    questions: PickRequests,
    asked: Option<Asked>,
}

/// A field for a text that a plugin asked for: its command, what is in it, and what goes to the command with the text.
pub type Asked = (String, String, Vec<Argument>);

/// The window as the terminal sees it: of all that the window does for views it takes the bars, a field and the menus,
/// whose last one is kept.
struct Window(Rc<RefCell<Vec<MenuLine>>>);

impl ViewHost for Window {
    fn icon(&self, _icon: &Icon, _size: f32, _dark: bool, _tint: Option<Color>) -> El {
        el()
    }

    fn glyph(&self, _glyph: Glyph, _size: f32, _dark: bool, _tint: Option<Color>) -> El {
        el()
    }

    fn run(&self, _command: &str) {}

    fn shortcut(&self, _command: &str) -> Option<String> {
        None
    }

    fn code_colors(&self) -> CodeColors {
        code::code_colors()
    }

    fn field(&self, key: &str, input: El) -> El {
        let (lens, changed) = (key.to_owned(), key.to_owned());
        let lens = rune::edit_access_opt(move |host: &mut Host| host.view.field(&lens));
        let typed = move |host: &mut Host, _tx: &mut Tx| host.view.typed(&changed);
        input
            .on_edit_handler(EditLens::new_opt(lens))
            .on_input_change_handler(TxHandler::new(typed))
    }

    fn scroll_bar(&self, viewport: El, sideways: bool, look: &Look) -> El {
        assert!(!sideways, "the lines of the terminal wrap");
        scroll_bars::down(viewport, look)
    }

    fn open_menu(&self, _at: (f32, f32), lines: Vec<MenuLine>) {
        *self.0.borrow_mut() = lines;
    }
}

fn block_on<T>(future: impl std::future::Future<Output = T>) -> T {
    use std::{
        pin::pin,
        task::{Context, Poll, Wake},
        thread::Thread,
    };
    struct Unpark(Thread);
    impl Wake for Unpark {
        fn wake(self: Arc<Self>) {
            self.0.unpark();
        }
    }
    let waker = Arc::new(Unpark(thread::current())).into();
    let mut context = Context::from_waker(&waker);
    let mut future = pin!(future);
    loop {
        match future.as_mut().poll(&mut context) {
            Poll::Ready(value) => return value,
            Poll::Pending => thread::park(),
        }
    }
}

impl Host {
    /// Opens the project and makes the view of the terminal, as the window does when the tool window is shown the first
    /// time. `trusted`: the person trusted the project.
    pub fn open(project: &TestProject, trusted: bool, dark: bool) -> Self {
        let (opened, requests) =
            webcyclone_ui::project::open(project.startup(), None).expect("the project opens");
        // Until then every setting is the default one.
        let _ = opened.configuration_read.recv_blocking();
        opened.trust.set(trusted);
        let mail = Arc::new(Mutex::new(Mail::default()));
        let waker: Arc<Mutex<Option<rune::Waker>>> = Arc::default();
        let wakes = Arc::new(AtomicUsize::new(0));
        let ring: rune::Waker = {
            let (waker, wakes) = (waker.clone(), wakes.clone());
            Arc::new(move || {
                wakes.fetch_add(1, Ordering::SeqCst);
                if let Some(waker) = waker.lock().unwrap().clone() {
                    waker();
                }
            })
        };
        let rung: rune::Waker = {
            let waker = waker.clone();
            Arc::new(move || {
                if let Some(waker) = waker.lock().unwrap().clone() {
                    waker();
                }
            })
        };
        let webcyclone_ui::Requests {
            clipboard,
            native_views,
            mut tool_windows,
            pick_lists: questions,
            ..
        } = requests;
        let views = native_views
            .into_iter()
            .find(|views| views.factory(WINDOW).is_some())
            .expect("the views of the terminal");
        let (factories, commands) = views.into_parts();
        if let Some(commands) = commands {
            let (mail, rung) = (mail.clone(), rung.clone());
            thread::spawn(move || {
                while let Some(request) = block_on(commands.next()) {
                    mail.lock().unwrap().commands.push_back(request);
                    rung();
                }
            });
        }
        {
            let (mail, rung) = (mail.clone(), rung.clone());
            thread::spawn(move || {
                while let Some(request) = block_on(clipboard.next()) {
                    mail.lock().unwrap().clipboard.push_back(request);
                    rung();
                }
            });
        }
        {
            let (mail, rung) = (mail.clone(), rung.clone());
            thread::spawn(move || {
                while let Some(pending) = block_on(tool_windows.next()) {
                    mail.lock().unwrap().moves.extend(pending.moves);
                    rung();
                }
            });
        }
        let opened_files: Arc<Mutex<Vec<String>>> = Arc::default();
        {
            let files = opened_files.clone();
            let mut requests = opened.editor.clone();
            thread::spawn(move || {
                while let Some(asked) = block_on(requests.next()) {
                    if let Request::Select {
                        name,
                        place,
                        answer,
                        ..
                    } = asked.request
                    {
                        let place = place.map_or_else(String::new, |place| {
                            format!(" {}:{}", place.start.line, place.start.character)
                        });
                        files.lock().unwrap().push(format!("{name}{place}"));
                        let _ = answer.try_send(Ok(true));
                    }
                }
            });
        }
        let factory = factories.get(WINDOW).expect("the factory of the window");
        let view = factory("");
        // The window gives the view its waker once the view is made (the seam of R2).
        view.connect(ring);
        let menu = Rc::default();
        view.host(Rc::new(Window(Rc::clone(&menu))));
        let look = look_of(&opened, dark);
        Self {
            project: opened,
            view,
            look,
            clipboard: None,
            moves: Vec::new(),
            keys_to_the_window: Vec::new(),
            commands: 0,
            wakes,
            opened: opened_files,
            mail,
            waker,
            menu,
            questions,
            asked: None,
        }
    }

    /// The app of Rune of the host: the view of the terminal in the whole window, in the theme of a scene (`light`,
    /// `dark`) for `--scene`.
    pub fn app(self) -> App<Host> {
        let spec = AppSpec {
            setup: Some(|host: &mut Host, waker| {
                *host.waker.lock().unwrap() = Some(waker);
            }),
            poll: Some(poll),
            on_key: Some(on_key),
            fonts: webcyclone_ui::fonts::FONTS,
            families: webcyclone_ui::fonts::FAMILIES,
            scenes: SCENES,
            ..AppSpec::without_init("Terminal", SIZE, view)
        };
        spec.with_state(self).on_ime(on_ime)
    }

    /// The runtime of the host: no window, no screen, the virtual clock of Rune.
    pub fn runtime(self) -> Runtime<Host> {
        let mut rt = self.app().headless_runtime(SIZE, Env::new(false, 2.));
        rt.frame(0.);
        rt
    }

    /// The menu that the view opened since the last time.
    pub fn menu(&self) -> Vec<MenuLine> {
        self.menu.take()
    }

    /// The last field for a text that a plugin asked for, until a test takes it.
    pub fn asked(&mut self) -> &mut Option<Asked> {
        for question in self.questions.take() {
            if let PickRequest::Ask {
                prompt,
                initial,
                arguments,
                ..
            } = question
            {
                self.asked = Some((prompt.command, initial, arguments));
            }
        }
        &mut self.asked
    }

    /// The project closes, as the window has it closed: the views first, then the data of the plugins and the programs.
    pub fn close(&self) {
        self.view.closes();
        block_on(self.project.close());
    }

    /// What the editor was asked to open, in the order it was asked.
    pub fn opened(&self) -> Vec<String> {
        self.opened.lock().unwrap().clone()
    }

    /// Runs a command of the core as a key or Find Action would: the plugin of the terminal asks the window to do
    /// the commands of its view.
    pub fn execute(&self, command: &str, args: Vec<Argument>) {
        self.project
            .runner
            .execute_by_person(command.into(), args)
            .unwrap_or_else(|error| panic!("{command}: {error:?}"));
    }
}

/// A scene for `--scene`: its name and what it does to the host.
type Scene = (&'static str, fn(&mut Host));

/// The themes of the scenes of the host.
const SCENES: &[Scene] = &[
    ("light", |host| host.look = look_of(&host.project, false)),
    ("dark", |host| host.look = look_of(&host.project, true)),
];

/// The theme of the window: the built-in theme of the appearance when the project has it, the standard look otherwise.
fn look_of(project: &Project, dark: bool) -> Look {
    let id = if dark { "themes.dark" } else { "themes.light" };
    match project
        .registry
        .find::<webcyclone_core::api::themes::Theme>(id)
    {
        Some(entry) => Look::of(&entry.value),
        None => Look::standard(dark),
    }
}

fn view(host: &Host, _cx: &mut Cx<Host>) -> El {
    col()
        .key("host")
        .w_full()
        .h_full()
        .child(host.view.view(&host.look))
}

fn poll(host: &mut Host, now: f64, tx: &mut Tx) -> bool {
    let mut changed = false;
    let mail = std::mem::take(&mut *host.mail.lock().unwrap());
    for request in mail.commands {
        let (command, args, answer) = request.into_parts();
        answer.send(host.view.run(&command, args));
        host.commands += 1;
        changed = true;
    }
    for request in mail.clipboard {
        match request {
            ClipboardRequest::Read(answer) => {
                let _ = answer.try_send(host.clipboard.clone());
            }
            ClipboardRequest::Write(text, done) => {
                host.clipboard = Some(text);
                let _ = done.try_send(());
            }
        }
    }
    host.moves.extend(mail.moves);
    changed |= host.view.poll(now);
    host.view.settle(tx);
    changed
}

fn on_key(host: &mut Host, event: &KeyEvent, _tx: &mut Tx) -> bool {
    host.keys_to_the_window.push(event.clone());
    true
}

fn on_ime(host: &mut Host, ime: &Ime, _tx: &mut Tx) -> bool {
    host.view.ime(ime)
}

/// Frames until `condition` holds: the core and the threads of the view work in real time. Fails with `what` after
/// [`WAIT`].
pub fn wait(rt: &mut Runtime<Host>, what: &str, condition: impl Fn(&mut Runtime<Host>) -> bool) {
    let deadline = Instant::now() + WAIT;
    loop {
        rt.frame(1. / 60.);
        if condition(rt) {
            return;
        }
        assert!(Instant::now() < deadline, "waited {WAIT:?} in vain: {what}");
        thread::sleep(Duration::from_millis(5));
    }
}
