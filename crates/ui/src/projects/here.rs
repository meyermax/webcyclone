//! A window as one of the set of the program: what it is of, what the program told it, what it tells the program — that it
//! has the focus, where it is, how its project is now —, and the commands of the plugin `app` in it.

use std::{
    cell::RefCell,
    path::{Path, PathBuf},
};

use rune::{Cx, El, FileDialogOptions, KeyEvent, Tx, WakeKey};
use webcyclone_core::{
    ContextKeys, Registry, SettingsStore,
    api::{commands::Argument, values::Value},
};

use super::{
    Looks, Mail, Outside, Program, WindowKind, branch_tabs, clone, logs, menu, new, plugin,
    process::Process,
    session::{
        self, Tab,
        file::{ProjectState, TabPlace, TabPlaces},
    },
    single, trust,
    waiting::{self, Waiting},
    welcome, where_to,
};
use crate::{
    bell::{Inbox, forward},
    editor::{
        self,
        splits::layout::Kept,
        visits::{self, Visit},
    },
    leaving::{self, After},
    messages::{Message, MessageKind},
    palettes::{self, Bindings},
    project::Project,
    shell::{self, title_menu},
    switcher,
    theme::ThemeChanges,
    tool_windows,
    window::{Done, State},
};

/// The wake of the look at how the project is, and the one of the end of the start.
const LOOK: WakeKey = WakeKey::new(0x5333_0001);
const STARTED: WakeKey = WakeKey::new(0x5333_0002);

/// How long after a look the frames may be its own, in seconds of the window: they bring the news that the set is
/// written.
const OWN: f64 = 0.25;

/// The window in the set of the program.
pub struct Here {
    /// The set; `None` in a window outside of one, such as the ones of the tests of a station.
    pub(crate) program: Option<Program>,
    /// The key of the window.
    pub(crate) key: String,
    pub(crate) kind: WindowKind,
    /// The project waits for the person to look at it.
    pub(crate) waits: Option<Waiting>,
    /// The question whether the project is trusted, and what the person trusts.
    pub(crate) trust: trust::State,
    /// The window Clone Repository (G50).
    pub(crate) clone: clone::State,
    /// The window New Project, and what a new project begins with (UI-04).
    pub(crate) new: new::State,
    /// The question where a project opens (UI-06).
    pub(crate) where_to: where_to::State,
    /// What a window without a project put together works with.
    follow: Option<Following>,
    /// The tabs that are being opened again; the set keeps the project as it was left until they are.
    restoring: Option<Inbox<Restored>>,
    /// Tabs of the same project that waited in another window: they open once the ones of this one are open.
    more_tabs: Option<TabPlaces>,
    /// The tabs of each branch (G35).
    pub(super) branch_tabs: branch_tabs::BranchTabs,
    /// The files from outside the windows that open once the tabs are there: the last one is in front (U20).
    files: Vec<Outside>,
    /// The files that tasks of this window make, such as the one of the scopes: each opens in it once it is there. `None`: it
    /// could not be made, and the person was told.
    pub(crate) made: Vec<Inbox<Option<PathBuf>>>,
    /// Who waits until the project closes (U49).
    visits: Vec<Visit>,
    /// The tabs whose files could not be read again because their disk was away: kept for the next run.
    kept: Vec<TabPlace>,
    /// When the window looks how its project is, and when it looked last.
    pub(super) look_at: Option<f64>,
    looked: Option<f64>,
    /// The documents of the window are safe and the program may quit: until the person comes back to the window it is not
    /// asked about the last keys once more, nor about the changes the person lets go.
    pub(crate) let_go: bool,
    /// The title the system has.
    title: Option<String>,
    /// The row of the tabs of the system the window was drawn with.
    had_tabs: Option<f32>,
    /// The menu of the system while this window is in front.
    pub(super) menu: menu::follow::Follow,
}

impl Default for Here {
    fn default() -> Self {
        Self {
            program: None,
            key: String::new(),
            kind: WindowKind::Project,
            waits: None,
            trust: trust::State::default(),
            clone: clone::State::default(),
            new: new::State::default(),
            where_to: where_to::State::default(),
            follow: None,
            restoring: None,
            more_tabs: None,
            branch_tabs: branch_tabs::BranchTabs::default(),
            files: Vec::new(),
            made: Vec::new(),
            visits: Vec::new(),
            kept: Vec::new(),
            look_at: None,
            looked: None,
            let_go: false,
            title: None,
            had_tabs: None,
            menu: menu::follow::Follow::default(),
        }
    }
}

/// What a window without a project put together hears of the settings and the keys of the person.
struct Following {
    keymap: Inbox<()>,
    bindings: Bindings,
}

/// The files of the tabs of a project that opened again, as far as they could be read.
struct Restored {
    /// In the order the tabs were asked for.
    tabs: Vec<Tab>,
    /// The place of the current one among them.
    active: Option<usize>,
    /// The splits they were in.
    splits: Option<Kept<TabPlace>>,
    /// The person came to the branch these tabs are of: the current one of them goes to the front (G35).
    is_of_a_branch: bool,
}

impl Here {
    pub(super) fn new(program: Program, key: &str, kind: WindowKind) -> Self {
        Self {
            program: Some(program),
            key: key.to_owned(),
            kind,
            ..Self::default()
        }
    }

    /// The project of this window waits.
    pub(super) fn wait(&mut self, root: &Path) {
        self.waits = Some(Waiting::new(root));
    }

    /// Whether the window is the one without a project.
    pub fn is_welcome(&self) -> bool {
        self.kind == WindowKind::Welcome
    }

    /// The title of the project of the window among the others.
    pub(crate) fn title(&self) -> Option<String> {
        match self.kind {
            WindowKind::Project => self.program.as_ref()?.title_of(&self.key),
            WindowKind::Welcome => None,
        }
    }

    /// The registry and the settings of the person, for a window without a project put together.
    pub(crate) fn of_the_person(&self) -> Option<(&Registry, &SettingsStore)> {
        let process = self.process()?;
        Some((&process.registry, &process.settings))
    }

    /// The directory of the project of this window while it waits.
    pub(crate) fn waiting_root(&self) -> Option<&Path> {
        self.waits.as_ref().map(Waiting::root)
    }

    /// How high the row of the tabs of the system over the window is, when it has one.
    pub(crate) fn tab_bar(&self) -> Option<f32> {
        self.program.as_ref()?.tab_bar(&self.key)
    }

    /// What the window works with while it has no project put together.
    pub(super) fn process(&self) -> Option<&Process> {
        self.program.as_ref().map(Program::process)
    }

    /// The tabs are on their way for ever: a disk that does not answer.
    #[cfg(test)]
    pub(super) fn never_restored(&mut self) {
        let (_, nothing) = async_channel::bounded::<Restored>(1);
        let runtime = self.process().expect("the program").runtime.clone();
        let bell = crate::bell::Bell::default();
        self.restoring = Some(forward(&*runtime, &bell, nothing, |_| {
            Box::pin(std::future::pending())
        }));
    }

    /// Whether the tabs of the project are still being opened again.
    pub fn is_restoring(&self) -> bool {
        self.restoring.is_some()
    }
}

/// The window has no project put together, or none yet: its theme and its keys are the ones of the person.
pub(super) fn follow_the_person(s: &mut State) {
    let Some(program) = s.projects.program.clone() else {
        return;
    };
    let process = program.process();
    let runtime = &*process.runtime;
    s.theme = Some(ThemeChanges::follow(
        &process.registry,
        &process.settings,
        runtime,
        &s.bell,
    ));
    let changes = forward(runtime, &s.bell, process.keymap.subscribe(), |changes| {
        Box::pin(changes.next())
    });
    s.projects.follow = Some(Following {
        keymap: changes,
        bindings: Bindings::new(process.keymap.keymap()),
    });
}

/// The project of the window as it was left (REL-3): its places, its trees, the types of its files, its history, its tabs. Until the tabs are open again the
/// set keeps the state they come from: quitting, closing the project or a write meanwhile do not replace it with what is
/// open so far (docs/decisions/0044).
pub(super) fn put_back(s: &mut State, left: ProjectState) {
    let Some(project) = s.project.clone() else {
        return;
    };
    s.shell.places.arrange(&left.arrangement);
    let _ = s.shell.places.restore(&left.places, &left.windows);
    s.shell.sync_shown();
    if let Some(size) = left.documentation {
        editor::language::documentation::put_back(&mut s.editor, size);
    }
    for state in session::of_built_in(&project.registry, left.trees) {
        tool_windows::restore_tree(s, &state.window, &state.tree);
    }
    for state in left.content_tabs {
        tool_windows::restore_content_tab(s, &state.window, &state.tab);
    }
    let types = left.file_types.into_iter();
    let types = types.map(|state| (state.path, state.language));
    editor::kinds::types::put_back(&mut s.editor, types);
    editor::history::put_back(&s.editor, left.history);
    if left.tabs.tabs.is_empty() {
        return;
    }
    s.projects.restoring = Some(read_tabs(s, &project, left.tabs, false));
}

/// Reads the files of tabs in a task of the project (AR-4), once the files of the person are read: a plugin that hears of a
/// document asks the settings what it may do (docs/decisions/0120), and before that it gets the defaults.
fn read_tabs(
    s: &State,
    project: &Project,
    places: TabPlaces,
    is_of_a_branch: bool,
) -> Inbox<Restored> {
    let (sent, read) = async_channel::bounded(1);
    let (paths, configuration) = (project.paths.clone(), project.configuration_read.clone());
    project.runtime.spawn(Box::pin(async move {
        paths.find_real_root();
        let TabPlaces {
            tabs,
            active,
            splits,
        } = places;
        let active = active.and_then(|active| tabs.iter().position(|tab| tab.path == active));
        // Closed when they are read; nothing is ever sent. They say the encodings of the files too (U57).
        let _ = configuration.recv().await;
        let restored = Restored {
            tabs: session::read_tabs(&paths, tabs),
            active,
            splits,
            is_of_a_branch,
        };
        let _ = sent.send(restored).await;
    }));
    forward(&*project.runtime, &s.bell, read, |read| {
        Box::pin(async move { read.recv().await.ok() })
    })
}

/// The tabs that were read come into the editor, each with its caret and its scroll. One the person opened meanwhile stays
/// as it is.
fn restored(s: &mut State, restored: Restored) {
    let had = s.editor.front().map(|tab| tab.id);
    let of_the_person: Vec<u64> = s.editor.tabs.iter().map(|tab| tab.id).collect();
    let mut opened = Vec::new();
    let mut pinned = Vec::new();
    let front = restored.active.filter(|_| restored.is_of_a_branch);
    let front = front.and_then(|at| match restored.tabs.get(at)? {
        Tab::Read(_, place) | Tab::Kept(place) => Some(place.path.clone()),
        Tab::Gone(_) => None,
    });
    for (at, tab) in restored.tabs.into_iter().enumerate() {
        let (file, place) = match tab {
            Tab::Read(file, place) => (file, place),
            Tab::Kept(place) => {
                s.projects.kept.push(place);
                continue;
            }
            Tab::Gone(place) => {
                if restored.is_of_a_branch {
                    branch_tabs::close(s, &place.path);
                }
                continue;
            }
        };
        if s.editor.named(&place.path).is_some() {
            continue;
        }
        let id = editor::open(&mut s.editor, *file);
        look_at(&mut s.editor, id, &place);
        opened.push((at, id));
        if place.is_pinned {
            pinned.push(id);
        }
    }
    let pinned_in_the_splits = RefCell::new(Vec::new());
    let look = |editor: &mut editor::Editor, id: u64, place: &TabPlace| {
        if !of_the_person.contains(&id) {
            look_at(editor, id, place);
            if place.is_pinned {
                pinned_in_the_splits.borrow_mut().push(id);
            }
        }
    };
    let splits = restored.splits;
    let in_the_splits = splits.and_then(|splits| {
        editor::splits::kept::put_back(&mut s.editor, splits, &|place| &place.path, &look)
    });
    // With the splits a file is pinned where it was, which may be another tab of it.
    if in_the_splits.is_some() {
        pinned = pinned_in_the_splits.into_inner();
    }
    for id in pinned {
        s.editor.pin(id);
    }
    let places: Vec<usize> = opened.iter().map(|(at, _)| *at).collect();
    let current = session::current_of(&places, restored.active);
    let current = opened.iter().find(|(at, _)| Some(*at) == current);
    // A file the person opened meanwhile stays in front.
    let current = in_the_splits.or(current.map(|(_, id)| *id));
    let of_the_branch = front.and_then(|name| Some(s.editor.named(&name)?.id));
    // The file that was in front may have gone with its branch: the one beside it is in front already.
    let had = had.filter(|id| s.editor.tab(*id).is_some());
    let had = had.or_else(|| s.editor.front().map(|tab| tab.id));
    if let Some(front) = of_the_branch.or(had).or(current) {
        editor::bring_to_front(&mut s.editor, front);
    }
}

/// The caret and the scroll of a tab as they were.
fn look_at(editor: &mut editor::Editor, id: u64, place: &TabPlace) {
    editor::put_caret(editor, id, place.caret);
    // The text goes there when the tab is in front for the first time, as one that comes back does.
    if let Some(tab) = editor.tab(id) {
        tab.scroll.set(place.scroll.into());
    }
}

/// Opens the files that the tasks of this window have made ([`Here::made`]): the person asked for them here.
fn open_the_made(s: &mut State) -> bool {
    let mut found = Vec::new();
    s.projects.made.retain(|made| {
        let answers = made.drain();
        let is_waiting = answers.is_empty();
        found.extend(answers.into_iter().flatten());
        is_waiting
    });
    let Some(project) = &s.project else {
        return false;
    };
    for path in &found {
        single::stands_alone(&mut s.editor, project, path);
        let (path, how) = (path.to_string_lossy(), visits::How::Alone(None));
        if let Err(error) = visits::open(&s.editor, &project.runner, &path, how, None) {
            project.messages.command_failed(error);
        }
    }
    !found.is_empty()
}

/// The start of a frame: what the program told the window, what the background found for any window, and what the
/// program has to know of this one.
pub fn poll(s: &mut State, now: f64, tx: &mut Tx) -> bool {
    let has_opened = open_the_made(s);
    let Some(program) = s.projects.program.clone() else {
        return has_opened;
    };
    program.hear();
    let mut changed = program.do_jobs(s, tx) | has_opened;
    for mail in program.mail(&s.projects.key) {
        changed = true;
        read_mail(s, mail, &program, tx);
    }
    let tabs = s.projects.restoring.as_ref().map(Inbox::drain);
    for tabs in tabs.into_iter().flatten() {
        s.projects.restoring = None;
        restored(s, tabs);
        changed = true;
    }
    if s.projects.restoring.is_none()
        && let Some(project) = s.project.clone()
        && let Some(more) = s.projects.more_tabs.take()
    {
        s.projects.restoring = Some(read_tabs(s, &project, more, false));
    }
    if s.projects.restoring.is_none()
        && let Some(project) = s.project.clone()
        && let Some(tabs) = branch_tabs::poll(s)
    {
        s.projects.restoring = Some(read_tabs(s, &project, tabs, true));
        changed = true;
    }
    if s.projects.restoring.is_none()
        && let Some(project) = &s.project
    {
        for outside in std::mem::take(&mut s.projects.files) {
            if outside.against.is_none() && !outside.is_in_conflict {
                single::stands_alone(&mut s.editor, project, &outside.path);
            }
            let text = |path: &Option<std::path::PathBuf>| {
                path.as_ref()
                    .map(|path| path.to_string_lossy().into_owned())
            };
            let how = match (text(&outside.against), text(&outside.middle)) {
                (Some(left), Some(middle)) => visits::How::BesideTwo { left, middle },
                (Some(old), None) => visits::How::Against(old),
                (None, _) if outside.is_in_conflict => visits::How::InConflict,
                (None, _) => visits::How::Alone(outside.place),
            };
            let opened = visits::open(
                &s.editor,
                &project.runner,
                &outside.path.to_string_lossy(),
                how,
                outside.visit,
            );
            if let Err(error) = opened {
                project.messages.command_failed(error);
            }
        }
    }
    if s.project.is_none() {
        changed |= without_a_project(s, now, tx);
    }
    changed |= switcher::poll(s, now, tx);
    changed |= clone::poll(s);
    changed |= new::poll(s);
    changed |= follow_title(s, &program, tx);
    // Another window came to the tabs of the system or left them.
    let tab_bar = s.projects.tab_bar();
    changed |= std::mem::replace(&mut s.projects.had_tabs, tab_bar) != tab_bar;
    menu::follow::follow(s, &program, tx);
    if s.project.is_some() {
        look_now_and_then(s, &program, now, tx);
    }
    // The focus came while the start opened the windows of the other projects: it counts once they are there.
    if s.has_focus && s.projects.waits.as_ref().is_some_and(Waiting::is_waiting) {
        look_at_waiting(s, &program, tx);
    }
    changed
}

/// The cards and the keys of a window without a project put together.
fn without_a_project(s: &mut State, now: f64, tx: &mut Tx) -> bool {
    let Some(process) = s.projects.program.as_ref().map(|program| program.process()) else {
        return false;
    };
    if let Some(follow) = &mut s.projects.follow
        && !follow.keymap.drain().is_empty()
    {
        follow.bindings.replace(process.keymap.keymap());
    }
    if let Some(until) = s
        .projects
        .follow
        .as_ref()
        .and_then(|follow| follow.bindings.waits_until())
    {
        tx.wake_at(until);
    }
    let late = s
        .projects
        .follow
        .as_mut()
        .and_then(|follow| follow.bindings.time_passed(now));
    let mut changed = late.is_some();
    if let Some((command, context)) = late {
        run_bound(s, &command, &context, tx);
    }
    let moved = s.shell.cards.tick(None, now);
    s.shell.cards.wake(now, tx);
    if moved {
        tx.animated();
    }
    changed |= moved;
    changed
}

fn say(
    s: &mut State,
    kind: MessageKind,
    errors: Vec<webcyclone_core::api::errors::ApiError>,
    tx: &mut Tx,
) {
    shell::messages(s, vec![Message { kind, errors }], tx);
}

fn read_mail(s: &mut State, mail: Mail, program: &Program, tx: &mut Tx) {
    match mail {
        Mail::Build => build(s, program, tx),
        Mail::Unreachable(reason) => {
            if let Some(waits) = &mut s.projects.waits {
                waits.unreachable(reason);
            }
        }
        Mail::Refused(error) => say(s, MessageKind::CommandRefused, vec![error], tx),
        Mail::Failed(error) => say(s, MessageKind::CommandFailed, vec![error], tx),
        Mail::NotUsed(errors) => say(s, MessageKind::NotUsed, errors, tx),
        Mail::Tabs(tabs) => {
            // After the ones of this project itself, which may still be on their way.
            s.projects.more_tabs = Some(tabs);
        }
        Mail::Open(outside) => s.projects.files.push(outside),
        Mail::Visit(visit) => s.projects.visits.push(visit),
        Mail::Chosen(path) => where_to::open(s, path),
        Mail::New(heard) => new::hear(s, heard),
        Mail::Run(command) => run_bound(s, &command, &ContextKeys::default(), tx),
        Mail::Stay => {
            s.projects.let_go = false;
            editor::stay(&mut s.editor);
        }
    }
}

/// Puts the project of a window that waited together in it, as it was left: the person looks at it.
fn build(s: &mut State, program: &Program, tx: &mut Tx) {
    // An agent may have read it since (`put_together_behind`): it is there.
    if s.project.is_none()
        && let Err(reason) = open_left(s, program)
    {
        program.waits_again(&s.projects.key);
        if let Some(waits) = &mut s.projects.waits {
            waits.unreachable(reason);
        }
        return;
    }
    shell::focus_editors(s, tx);
}

/// Opens the project of the window as it was left; why it did not.
fn open_left(s: &mut State, program: &Program) -> Result<(), String> {
    let (root, left) = program
        .project(&s.projects.key)
        .ok_or_else(|| String::from("the window has no project"))?;
    s.open(program.startup(root));
    if let Some(error) = s.open_error.take() {
        return Err(error.message);
    }
    s.projects.waits = None;
    s.projects.follow = None;
    put_back(s, left);
    Ok(())
}

/// The window has its project put together: the set and the program behind the windows know it.
pub(crate) fn put_together(s: &State) {
    let Some(project) = &s.project else {
        return;
    };
    match (&s.projects.program, &s.program) {
        (Some(program), _) => program.put_together(&s.projects.key, project.clone()),
        // A window outside of a set is the only one.
        (None, Some(behind)) => behind.clone().projects_changed(vec![crate::program::Open {
            root: project.root.clone(),
            main: s.main_thread(),
            project: Some(project.clone()),
            is_front: true,
        }]),
        (None, None) => {}
    }
}

/// The project of a window that waits (REL-3), for who reads it without the person — an agent (AG-2, docs/decisions/0096):
/// put together as when the person looks at it, but its window stays where it is, nothing gets the focus and nothing is
/// asked. One whose directory is open in another window by another name is that one, and is not put together here: that
/// would bring the other window to the front (docs/decisions/0044). `None`: it could not be put together.
pub fn put_together_behind(s: &mut State) -> Option<Project> {
    if let Some(project) = &s.project {
        return Some(project.clone());
    }
    let program = s.projects.program.clone()?;
    s.projects.waits.as_ref()?;
    if let Some(other) = program.elsewhere(&s.projects.key) {
        return other;
    }
    open_left(s, &program).ok()?;
    s.project.clone()
}

/// The title of the window is the one of its project, with as much of its path as tells it from its namesakes.
fn follow_title(s: &mut State, program: &Program, tx: &mut Tx) -> bool {
    let title = match s.projects.kind {
        WindowKind::Project => program.title_of(&s.projects.key),
        WindowKind::Welcome => Some(crate::t_app_name()),
    };
    if title.is_none() || title == s.projects.title {
        return false;
    }
    // The one of the window that opened is there already.
    if let Some(title) = &title {
        tx.set_title(title.clone());
    }
    s.projects.title = title;
    true
}

/// The window looks how its project is a little after something happened in it, so that a window at rest does nothing:
/// the frames of the look itself ask for another one only when the project is not as the look found it.
fn look_now_and_then(s: &mut State, program: &Program, now: f64, tx: &mut Tx) {
    match s.projects.look_at {
        Some(at) if now >= at => {
            s.projects.look_at = None;
            s.projects.looked = Some(now);
            look(s, program, false, tx);
        }
        Some(_) => {}
        None => {
            let looked = s.projects.looked;
            if looked.is_some_and(|looked| now < looked + OWN)
                && !deposit(s, program)
                && !program.tries_again()
            {
                return;
            }
            let interval = program.0.interval.get();
            s.projects.look_at = Some(now + interval.as_secs_f64());
            tx.wake_after_key(LOOK, interval);
        }
    }
}

/// Tells the program how the project is now, and writes the set if it is another one.
fn look(s: &mut State, program: &Program, at_once: bool, tx: &mut Tx) {
    if s.project.is_none() {
        return;
    }
    deposit(s, program);
    let later = program.save(at_once);
    if let Some(later) = later {
        s.projects.look_at = Some(tx.clock() + later.as_secs_f64());
        tx.wake_after_key(LOOK, later);
    }
}

/// How the project of the window is, for the set; as it was left while its tabs are being opened again. Whether it is
/// another way than the set had it.
fn deposit(s: &State, program: &Program) -> bool {
    match &s.project {
        Some(project) if s.projects.restoring.is_none() => {
            let state = session::capture(s, project, &s.projects.kept);
            program.deposit(&s.projects.key, state)
        }
        _ => false,
    }
}

/// The window got the focus or lost it.
pub fn focused(s: &mut State, tx: &mut Tx) {
    let Some(program) = s.projects.program.clone() else {
        return;
    };
    if !s.has_focus {
        // Behind other applications: what is known is written now (docs/decisions/0047).
        look(s, &program, true, tx);
        return;
    }
    s.projects.let_go = false;
    match s.projects.waits {
        Some(_) => look_at_waiting(s, &program, tx),
        None => drop(program.focused(&s.projects.key)),
    }
}

/// The person looks at a project that waits: its directory is looked for, and the project is put together.
fn look_at_waiting(s: &mut State, program: &Program, tx: &mut Tx) {
    let looks = program.focused(&s.projects.key);
    let Some(waits) = &mut s.projects.waits else {
        return;
    };
    match looks {
        Looks::Now => waits.opens(),
        // Only opened with the others of the start: the focus counts when the start is over.
        Looks::Later(after) => tx.wake_after_key(STARTED, after),
    }
}

/// The button Try Again of a project whose directory could not be reached.
pub(super) fn try_again(s: &mut State, tx: &mut Tx) {
    if let (Some(program), Some(waits)) = (s.projects.program.clone(), &mut s.projects.waits) {
        waits.again();
        look_at_waiting(s, &program, tx);
    }
}

/// The window is in another place: the set keeps it for the next run. Whether the view changes: when it left the tabs of
/// the others or came to them.
pub fn placed(s: &mut State, _placement: rune::WindowPlacement, _tx: &mut Tx) -> bool {
    let Some(program) = s.projects.program.clone() else {
        return false;
    };
    let before = s.projects.tab_bar();
    program.look_where();
    // `poll` runs after this: the set is written a little later.
    s.bell.ring();
    before != s.projects.tab_bar()
}

/// What the window without a project put together shows between its title bar and its status bar.
pub fn without_project(s: &State) -> Option<El> {
    if let Some(waits) = &s.projects.waits {
        return Some(waiting::view(s, waits));
    }
    s.projects.is_welcome().then(|| welcome::view(s))
}

/// The layers of the program over the window: the question of the trust, the list of the projects.
pub fn overlay(s: &State, cx: &mut Cx<State>) -> Vec<El> {
    let layers = [
        trust::overlay(s),
        clone::overlay(s),
        new::overlay(s),
        where_to::overlay(s),
        switcher::overlay(s, cx),
    ];
    layers.into_iter().flatten().collect()
}

/// A key in a window without a project put together: the keymap of the person.
pub fn on_key(s: &mut State, event: &KeyEvent, tx: &mut Tx) -> bool {
    if s.project.is_some() {
        return false;
    }
    let context = palettes::context_keys(tx);
    let now = tx.clock();
    let Some(follow) = &mut s.projects.follow else {
        return false;
    };
    let interval =
        webcyclone_core::double_tap_interval(&webcyclone_core::DOUBLE_TAP_INTERVAL_DEFAULT.into());
    let matched = follow
        .bindings
        .press(event, tx, &context, now, interval.as_secs_f64());
    if let Some(until) = follow.bindings.waits_until() {
        tx.wake_at(until);
    }
    for (command, context) in matched.run {
        run_bound(s, &command, &context, tx);
    }
    matched.taken
}

/// Runs a command of the program for the person in this window, with or without a project.
pub fn run_bound(s: &mut State, command: &str, context: &ContextKeys, tx: &mut Tx) {
    if s.project.is_some() {
        return palettes::run_bound(s, command, context, tx);
    }
    let Some(program) = s.projects.program.clone() else {
        return;
    };
    let process = program.process();
    process.runner.run_here(command, context, |args| {
        crate::window::run_command(s, command, args, tx)
    });
    // What the runner refused is said here, where the person is.
    let mut said = process.messages.clone();
    let messages: Vec<Message> = std::iter::from_fn(|| said.try_next()).collect();
    if !messages.is_empty() {
        shell::messages(s, messages, tx);
    }
}

/// Runs an item of the menu of the system: the focus is where it was, and the command is about what is there.
pub(super) fn run_from_the_menu(s: &mut State, command: &str, tx: &mut Tx) {
    let context = palettes::place_keys(s, tx);
    run_bound(s, command, &context, tx);
}

/// Asks what the project of the window is called (UI-10).
fn ask_for_a_name(s: &State) {
    let Some(project) = &s.project else {
        return;
    };
    let now = switcher::name(s).unwrap_or_default();
    let dialogs = &project.host.dialogs;
    if let Err(error) = dialogs.ask_text(plugin::NAME_PROMPT.into(), now, None, Vec::new()) {
        shell::said(s, error);
    }
}

/// The commands of the plugin `app`.
pub fn run(s: &mut State, command: &str, args: Vec<Argument>, tx: &mut Tx) -> Done {
    match command {
        plugin::QUIT => tx.request_quit(),
        plugin::OPEN => single::ask(s.projects.program.clone(), tx),
        plugin::OPEN_PROJECT => {
            let key = s.project.is_some().then(|| s.projects.key.clone());
            ask_for_directory(s.projects.program.clone(), key, tx);
        }
        plugin::OPEN_DIRECTORY => {
            let path = args.iter().find(|argument| argument.name == plugin::PATH);
            if let Some(Value::Text(path)) = path.map(|path| &path.value) {
                where_to::open(s, path.into());
            }
        }
        plugin::RENAME => ask_for_a_name(s),
        plugin::RENAME_TO => {
            let name = args.iter().find(|argument| argument.name == plugin::TEXT);
            if let Some(Value::Text(name)) = name.map(|name| &name.value) {
                title_menu::rename(s, name);
            }
        }
        plugin::RECENT_PROJECTS => switcher::open(s, tx),
        plugin::CLONE => clone::ask(s, tx),
        plugin::NEW_PROJECT => new::ask(s, tx),
        plugin::SAVE_TEMPLATE => new::ask_for_a_template(s, None, None),
        plugin::SAVE_TEMPLATE_AS => {
            let name = args.iter().find(|argument| argument.name == plugin::TEXT);
            if let Some(Value::Text(name)) = name.map(|name| &name.value) {
                new::save_as(s, name);
            }
        }
        plugin::TRUST_PROJECT => trust::ask(s, tx),
        plugin::CLOSE_PROJECT => close_project(s, tx),
        plugin::RELOAD_ALL => {
            if let Some(project) = &s.project {
                project.watcher.lost();
            }
        }
        plugin::SHOW_LOG => {
            if let Some(program) = &s.projects.program {
                logs::show(program);
            }
        }
        plugin::COLLECT_LOGS => {
            if let Some(program) = &s.projects.program {
                match &s.project {
                    Some(project) => logs::collect(program, &project.registry),
                    None => logs::collect(program, &program.process().registry),
                }
            }
        }
        plugin::CLOSE_ALL | plugin::CLOSE_OTHERS => {
            if let Some(program) = &s.projects.program {
                let but = (command == plugin::CLOSE_OTHERS).then_some(s.projects.key.as_str());
                program.close_all(but);
            }
        }
        plugin::NEXT_PROJECT | plugin::PREVIOUS_PROJECT => {
            if let Some(program) = &s.projects.program {
                let by = if command == plugin::NEXT_PROJECT {
                    1
                } else {
                    -1
                };
                program.step(&s.projects.key, by);
            }
        }
        _ => return Done::NotMine(args),
    }
    Done::Did(Ok(()))
}

/// Rune has the dialogs of the system only with its feature `native-file-dialog`, and says so when a dialog is asked for,
/// not when it is built; without a screen the tests answer the dialog themselves and do not notice. This does not
/// compile without the feature.
const _: fn() -> rune::FileDialogs = rune::FileDialogs::native;

/// Asks the system for a directory and opens it as a project; one dialog at a time (UI-8). For a window of any state: the
/// one that keeps the program without windows too.
///
/// `key`: of the window with a project that it is asked in, which knows where the other one opens.
pub(super) fn ask_for_directory(program: Option<Program>, key: Option<String>, tx: &mut Tx) {
    let Some(program) = program else {
        return;
    };
    if program.begins_choosing() {
        let options = FileDialogOptions {
            directory: where_to::directory_of_projects(&program.process().settings),
            ..FileDialogOptions::default()
        };
        tx.open_folder_erased(options, move |_, result, _tx| match &key {
            Some(key) => program.chosen_in(key, result),
            None => program.chosen(result),
        });
    }
}

/// Closes the project of the window once its documents are safe (ED-5); the window without a project closes too.
pub(crate) fn close_project(s: &mut State, tx: &mut Tx) {
    if s.projects.is_welcome() {
        return;
    }
    if leaving::may_leave(s, After::Close, false) {
        leave(s, tx);
    }
}

/// The window closes: nothing of it is lost any more.
pub(crate) fn leave(s: &mut State, tx: &mut Tx) {
    before_closing(s);
    tx.close_window();
}

/// The last project leaves the window without one.
pub fn before_closing(s: &State) {
    if let Some(program) = &s.projects.program {
        program.closing(&s.projects.key);
    }
}

/// The window closed: its project ends, and the set keeps how it was left (REL-3).
pub fn closed(s: &mut State) {
    s.projects.visits.clear();
    if let Some(program) = s.projects.program.clone() {
        deposit(s, &program);
        program.closed(&s.projects.key);
    }
    // When the program quits, its end waits for the project (`crate::leaving::end`).
    if !rune::quitting()
        && let Some(project) = s.project.take()
    {
        crate::tool_windows::closes(&s.tool_windows);
        if s.projects.program.is_none()
            && let Some(behind) = &s.program
        {
            behind.clone().projects_changed(Vec::new());
        }
        project.end();
    }
}

/// The program quits: how the project is goes into the set.
pub(crate) fn end(s: &mut State) {
    let Some(program) = s.projects.program.clone() else {
        return;
    };
    deposit(s, &program);
    program.quits();
    if rune::quit_reason() == Some(rune::QuitReason::SessionEnd) {
        // Nothing waits at the end of the session: written here, with what the windows before this one told.
        program.write_now();
    }
}

/// The last write of the set, for a thread that the end of the program waits for: once, for the first window that asks.
pub(crate) fn last_write(s: &State) -> Option<impl FnOnce() + Send + 'static + use<>> {
    s.projects.program.as_ref()?.last_write()
}

/// The window has a question for the person.
pub(crate) fn come_to_the_front(s: &State) {
    if let Some(program) = &s.projects.program {
        program.go_to(&s.projects.key);
    }
}

/// The documents of the window are safe: it lets the program go, and every window is asked again.
pub(crate) fn quits_again(s: &mut State, tx: &mut Tx) {
    s.projects.let_go = true;
    #[cfg(any(test, feature = "testing"))]
    if let Some(program) = &s.projects.program {
        program.0.quits_asked.set(program.0.quits_asked.get() + 1);
    }
    tx.request_quit();
}

/// The person said that the program quits: no other window asks it again (UI-128).
pub(crate) fn confirms(s: &State) {
    if let Some(program) = &s.projects.program {
        program.0.is_quit_confirmed.set(true);
    }
}

pub(crate) fn is_confirmed(s: &State) -> bool {
    let program = s.projects.program.as_ref();
    program.is_some_and(|program| program.0.is_quit_confirmed.get())
}

/// Somebody answered Cancel: the program does not quit, and every window goes on.
pub(crate) fn stays(s: &State) {
    if let Some(program) = &s.projects.program {
        program.stays();
    }
}

/// Opens what a terminal gave the program of this window, with the places of the carets (U20); without any path the
/// window nearest to the front comes to the front.
pub fn open_from_outside(s: &State, all: Vec<Outside>) {
    match &s.projects.program {
        Some(program) if all.is_empty() => program.reopen(),
        Some(program) => program.open_from_outside(all),
        None => {}
    }
}

/// The system opens files with the program.
pub fn opened_by_the_system(s: &mut State, paths: &[std::path::PathBuf]) {
    if let Some(program) = &s.projects.program {
        super::native::open_all(program, paths);
    }
}

/// Files and directories of another program were dropped on the window (U21): a directory opens as a project, a file in
/// this window when no open project has it.
pub fn dropped(s: &State, paths: &[std::path::PathBuf]) {
    let Some(program) = &s.projects.program else {
        return;
    };
    let own = s.project.as_ref().map(|project| project.root.clone());
    let paths = paths.iter().map(|path| Outside {
        near: own.clone(),
        ..Outside::single(path.clone())
    });
    program.open_from_outside(paths.collect());
}

/// The same on an editor, which takes the files itself: the directories open as projects.
pub fn dropped_on_an_editor(s: &State, paths: &[std::path::PathBuf]) {
    if let Some(program) = &s.projects.program {
        program.open_directories_among(paths);
    }
}

/// The scene of the window without a project, over the project of `--scene`.
pub(super) fn scene_welcome(s: &mut State) {
    s.project = None;
    s.projects.kind = WindowKind::Welcome;
    switcher::scene_of_the_window(s);
}

/// The scene of a project whose directory cannot be reached.
pub(super) fn scene_waiting(s: &mut State) {
    s.project = None;
    let mut waits = Waiting::new(Path::new("/Volumes/work/sample"));
    waits.unreachable("No such file or directory (os error 2)".into());
    s.projects.waits = Some(waits);
}
