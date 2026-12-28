//! The window Clone Repository (G50, UI-03, GT-170, docs/decisions/0199): the address of a repository and the directory it
//! goes into, which follows the name in the address until the person writes another one. The program behind the windows
//! runs git ([`Program::clone_repository`](crate::program::Program::clone_repository)): the window knows no git, and it is
//! there without a project too. The project opens once its files are there.
//!
//! While git works the window stays with what it does; Cancel stops it, and git takes away what it made. Escape and a press
//! outside do not: a download of minutes is not lost by them.
//!
//! Who logged in to a server has their repositories there beside the fields: a press on one writes its address.

use std::path::{Path, PathBuf};

use async_channel::{Receiver, Sender};
use rune::{
    El, FileDialogOptions, FileDialogResult, ScrollSpec, TextEdit, TextStyle, Transition, Tx, col,
    row, text, text_input,
};
use rust_i18n::t;
use webcyclone_core::api::themes::ColorRole;
use webcyclone_view_api::{Look, Says as _};

use crate::{
    dialog::{button, check},
    scroll_bars,
    surface::{self, field_box},
    window::State as Window,
};

/// The card, its fields and its buttons.
pub const CARD_ID: &str = "clone-repository";
pub const ADDRESS_ID: &str = "clone-address";
pub const DIRECTORY_ID: &str = "clone-directory";
pub const BROWSE_ID: &str = "clone-browse";
pub const SHORT_ID: &str = "clone-short";
pub const COMMITS_ID: &str = "clone-commits";
pub const CLONE_ID: &str = "clone-clone";
pub const CANCEL_ID: &str = "clone-cancel";
/// What git does, or why there is no repository.
pub const STATUS_ID: &str = "clone-status";
/// The repositories of the person: what they are looked for with, and whether the address is the one for ssh.
pub const FIND_ID: &str = "clone-find";
pub const SSH_ID: &str = "clone-ssh";

/// A repository of the list, by its name on the server.
pub fn own_key(name: &str) -> String {
    format!("clone-own:{name}")
}

/// More of the repositories that fit what is typed are not shown.
const MOST: usize = 200;
/// How wide the list is, and how high.
const LIST: f32 = 300.;
const LIST_HEIGHT: f32 = 320.;
/// How wide the fields are.
const FORM: f32 = 528.;

const BODY: TextStyle = TextStyle::new(13., 400.);
const SMALL: TextStyle = TextStyle::new(12., 400.);

/// What the person asked for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Wanted {
    pub address: String,
    /// The directory that is made, absolute.
    pub directory: PathBuf,
    /// Only the last commits.
    pub commits: Option<u32>,
}

/// What the program says of a clone.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Said {
    /// What git does now, in its words, with how far it is.
    Step(String),
    /// It is over: why there is no repository.
    Ended(Result<(), String>),
}

/// Where the program says it.
pub type Say = Box<dyn Fn(Said) + Send + Sync>;

/// A repository of the person on a server.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Own {
    /// `group/team/shop`.
    pub name: String,
    /// Its addresses, over HTTP and over ssh; one of them may be empty.
    pub address: String,
    pub ssh: String,
}

/// What the person has on a server, or why nobody knows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OfServer {
    /// `anna on gitlab.example.com`.
    pub account: String,
    pub repositories: Result<Vec<Own>, String>,
}

/// Where the program says what a server has; `None`: there are no more servers.
pub type SayOwn = Box<dyn Fn(Option<OfServer>) + Send + Sync>;

/// A clone that goes on: it stops when nobody holds this.
pub struct Running(#[allow(dead_code)] Sender<()>);

impl Running {
    /// The clone, and what ends when it is to stop.
    pub fn new() -> (Self, Receiver<()>) {
        let (held, dropped) = async_channel::bounded(1);
        (Self(held), dropped)
    }
}

#[derive(Default)]
pub(crate) struct State {
    /// In a box: the states of the windows are in one value, which the tests keep on the stack.
    open: Option<Box<Open>>,
}

struct Open {
    address: TextEdit,
    directory: TextEdit,
    commits: TextEdit,
    /// Where the directory is made until the person says otherwise.
    parent: PathBuf,
    /// The person wrote the directory.
    is_written: bool,
    is_short: bool,
    /// The clone that goes on, what it said and where the files go.
    running: Option<(Running, Receiver<Said>, PathBuf)>,
    step: String,
    error: Option<String>,
    own: OwnList,
}

/// The repositories of the person beside the fields.
struct OwnList {
    /// The servers are asked, as long as this is there.
    asking: Option<(Running, Receiver<Option<OfServer>>)>,
    servers: Vec<OfServer>,
    query: TextEdit,
    is_ssh: bool,
}

impl OwnList {
    /// The address that the person wants of a repository; the other one when the server gives only that.
    fn address_of<'a>(&self, own: &'a Own) -> &'a str {
        let (wanted, other) = match self.is_ssh {
            true => (&own.ssh, &own.address),
            false => (&own.address, &own.ssh),
        };
        if wanted.is_empty() { other } else { wanted }
    }

    /// The repositories whose name has every word that is typed, by their servers, and how many more there are.
    fn found(&self) -> (Vec<(&OfServer, Vec<&Own>)>, usize) {
        let query = self.query.text.to_lowercase();
        let words: Vec<&str> = query.split_whitespace().collect();
        let (mut left, mut more) = (MOST, 0);
        let mut servers = Vec::new();
        for server in &self.servers {
            let own = server.repositories.iter().flatten().filter(|own| {
                let name = own.name.to_lowercase();
                words.iter().all(|word| name.contains(word))
            });
            let mut own: Vec<&Own> = own.collect();
            more += own.len().saturating_sub(left);
            own.truncate(left);
            left -= own.len();
            servers.push((server, own));
        }
        (servers, more)
    }
}

/// The name of the directory of a repository, as `git clone` takes it from the address.
fn name_of(address: &str) -> Option<&str> {
    let address = address.trim().trim_end_matches('/');
    let last = address.rsplit(['/', ':']).next()?;
    let name = last.strip_suffix(".git").unwrap_or(last);
    (!matches!(name, "" | "." | "..")).then_some(name)
}

/// The directory that the person wrote, from the home when it begins with `~/`.
pub(super) fn directory_of(written: &str, home: Option<&Path>) -> Option<PathBuf> {
    let written = written.trim();
    let path = match (written.strip_prefix("~/"), home) {
        (Some(rest), Some(home)) => home.join(rest),
        _ => PathBuf::from(written),
    };
    path.is_absolute().then_some(path)
}

/// What the fields ask for, or the text of what is wrong.
fn wanted(open: &Open, home: Option<&Path>) -> Result<Wanted, String> {
    let address = open.address.text.trim();
    if address.is_empty() || address.starts_with('-') {
        return Err(t!("clone.no_address").into_owned());
    }
    let directory = directory_of(&open.directory.text, home);
    let directory = directory.ok_or_else(|| t!("clone.no_directory").into_owned())?;
    let commits = match open.is_short {
        true => {
            let commits = open.commits.text.trim().parse().ok();
            let commits = commits.filter(|commits| *commits > 0);
            Some(commits.ok_or_else(|| t!("clone.no_commits").into_owned())?)
        }
        false => None,
    };
    Ok(Wanted {
        address: address.to_owned(),
        directory,
        commits,
    })
}

/// Where a new project goes until the person says otherwise: the directory of their projects (UI-06), else beside the project of
/// last time.
pub(super) fn where_projects_are(s: &Window) -> PathBuf {
    let recent = (s.projects.program.as_ref()).map(|program| program.recent().0);
    let last = recent.and_then(|recent| recent.into_iter().next());
    let beside = last.and_then(|last| Some(last.parent()?.to_owned()));
    let settings = super::where_to::settings_of(s);
    let own = settings.and_then(super::where_to::directory_of_projects);
    own.or(beside)
        .or_else(std::env::home_dir)
        .unwrap_or_default()
}

/// The command `app.clone-repository`: shows the window. The new directory is beside the project of last time.
pub(super) fn ask(s: &mut Window, tx: &mut Tx) {
    if s.projects.clone.open.is_some() {
        return;
    }
    crate::palettes::close(s, tx);
    let (sender, heard) = async_channel::unbounded();
    let bell = s.bell.clone();
    let say: SayOwn = Box::new(move |what| {
        if sender.try_send(what).is_ok() {
            bell.ring();
        }
    });
    let program = s.program.clone();
    let asking = program.and_then(|program| program.own_repositories(say));
    s.projects.clone.open = Some(Box::new(Open {
        address: TextEdit::new(""),
        directory: TextEdit::new(""),
        commits: TextEdit::new("1"),
        parent: where_projects_are(s),
        is_written: false,
        is_short: false,
        running: None,
        step: String::new(),
        error: None,
        own: OwnList {
            asking: asking.map(|asking| (asking, heard)),
            servers: Vec::new(),
            query: TextEdit::new(""),
            is_ssh: false,
        },
    }));
}

/// What the servers said since the last frame. Whether the window changed.
fn hear_of_the_servers(own: &mut OwnList) -> bool {
    let Some((_, heard)) = &own.asking else {
        return false;
    };
    let (mut changed, mut is_over) = (false, false);
    while let Ok(server) = heard.try_recv() {
        changed = true;
        match server {
            Some(server) => own.servers.push(server),
            None => is_over = true,
        }
    }
    if is_over {
        own.asking = None;
    }
    changed
}

/// Puts the address of a repository of the list into its field.
fn take(s: &mut Window, own: &Own) {
    let Some(open) = &mut s.projects.clone.open else {
        return;
    };
    if open.running.is_none() {
        open.address = TextEdit::new(open.own.address_of(own));
        follow_the_address(open);
    }
}

/// The other kind of addresses; the one in the field goes with it when it is of the list.
fn turn_ssh(s: &mut Window) {
    let Some(open) = &mut s.projects.clone.open else {
        return;
    };
    let all = open.own.servers.iter();
    let mut all = all.flat_map(|server| server.repositories.iter().flatten());
    let written = open.address.text.trim();
    let taken = all.find(|own| written == open.own.address_of(own)).cloned();
    open.own.is_ssh = !open.own.is_ssh;
    if let Some(own) = taken {
        take(s, &own);
    }
}

/// Escape and a press outside: nothing while git works.
fn close(s: &mut Window) {
    let is_running = |open: &Open| open.running.is_some();
    if !s.projects.clone.open.as_deref().is_some_and(is_running) {
        s.projects.clone.open = None;
    }
}

fn address_changed(s: &mut Window, _tx: &mut Tx) {
    if let Some(open) = &mut s.projects.clone.open {
        follow_the_address(open);
    }
}

fn follow_the_address(open: &mut Open) {
    open.error = None;
    if !open.is_written {
        let name = name_of(&open.address.text);
        let directory = name.map(|name| open.parent.join(name).display().to_string());
        open.directory = TextEdit::new(directory.unwrap_or_default());
    }
}

fn directory_changed(s: &mut Window, _tx: &mut Tx) {
    if let Some(open) = &mut s.projects.clone.open {
        open.error = None;
        // An empty field follows the address again.
        open.is_written = !open.directory.text.trim().is_empty();
    }
}

fn browse(_: &mut Window, tx: &mut Tx) {
    let options = FileDialogOptions {
        title: t!("clone.browse_title").into_owned(),
        confirm_label: Some(t!("clone.browse_confirm").into_owned()),
        ..FileDialogOptions::default()
    };
    tx.open_folder(options, |s: &mut Window, chosen, tx| {
        chosen_parent(s, chosen, tx)
    });
}

/// The repository goes into the directory that the person chose.
fn chosen_parent(s: &mut Window, chosen: FileDialogResult, tx: &mut Tx) {
    let Some(open) = &mut s.projects.clone.open else {
        return;
    };
    match chosen {
        Ok(Some(parent)) => {
            open.parent = parent;
            open.is_written = false;
            address_changed(s, tx);
        }
        Ok(None) => {}
        Err(error) => open.error = Some(error.to_string()),
    }
}

fn begin(s: &mut Window, _tx: &mut Tx) {
    let Some(open) = &mut s.projects.clone.open else {
        return;
    };
    if open.running.is_some() {
        return;
    }
    let wanted = match wanted(open, std::env::home_dir().as_deref()) {
        Ok(wanted) => wanted,
        Err(why) => {
            open.error = Some(why);
            return;
        }
    };
    let (sender, said) = async_channel::unbounded();
    let bell = s.bell.clone();
    let say: Say = Box::new(move |what| {
        if sender.try_send(what).is_ok() {
            bell.ring();
        }
    });
    let directory = wanted.directory.clone();
    let program = s.program.clone();
    match program.and_then(|program| program.clone_repository(wanted, say)) {
        Some(running) => {
            open.running = Some((running, said, directory));
            open.step = t!("clone.starting").into_owned();
            open.error = None;
        }
        None => open.error = Some(t!("clone.no_git").into_owned()),
    }
}

/// What the clone said since the last frame. Whether the window changed.
pub(super) fn poll(s: &mut Window) -> bool {
    let Some(open) = &mut s.projects.clone.open else {
        return false;
    };
    let mut changed = hear_of_the_servers(&mut open.own);
    let Some((_, said, directory)) = &open.running else {
        return changed;
    };
    while let Ok(said) = said.try_recv() {
        changed = true;
        match said {
            Said::Step(step) => open.step = step,
            Said::Ended(Ok(())) => {
                let directory = directory.clone();
                s.projects.clone.open = None;
                if let Some(program) = &s.projects.program {
                    program.open_directory(directory);
                }
                return true;
            }
            Said::Ended(Err(why)) => {
                open.running = None;
                open.error = Some(why);
                return true;
            }
        }
    }
    changed
}

pub(super) fn overlay(s: &Window) -> Option<El> {
    let open = s.projects.clone.open.as_ref()?;
    let look = &s.look;
    let title = t!("clone.title").into_owned();
    let card = surface::card(look.editor_card(), look);
    let card = surface::springs_in(card, Transition::scale(0.94))
        .key(CARD_ID)
        .role("dialog")
        .label(title.clone())
        .w(match open.own.servers.is_empty() {
            true => FORM + 32.,
            false => FORM + LIST + 48.,
        })
        .padding(16.)
        .gap(16.)
        .modal(true, close)
        .child(
            text(title)
                .role("heading")
                .font(TextStyle::new(16., 600.))
                .color(look.text()),
        );
    let form = col()
        .grow(1.)
        .min_w(0.)
        .gap(16.)
        .child(labelled(
            t!("clone.address").into_owned(),
            address(open, look),
            look,
        ))
        .child(labelled(
            t!("clone.directory").into_owned(),
            directory(open, look),
            look,
        ))
        .child(short(open, look))
        .children(status(open, look))
        .child(buttons(open, look));
    let both = row().w_full().gap(16.);
    let both = both.children(own_view(open, look)).child(form);
    Some(surface::over("clone-layer", look, card.child(both)))
}

/// The repositories of the person; nothing without a server that said something.
fn own_view(open: &Open, look: &Look) -> Option<El> {
    if open.own.servers.is_empty() {
        return None;
    }
    let is_running = open.running.is_some();
    let label = t!("clone.find").into_owned();
    let query = text_input(&open.own.query, BODY)
        .key(FIND_ID)
        .label(label.clone())
        .placeholder(label, look.muted())
        .single_line()
        .grow(1.)
        .disabled(is_running)
        .caret_color(look.color(ColorRole::Caret))
        .color(look.text())
        .on_edit_opt(|s: &mut Window| Some(&mut s.projects.clone.open.as_mut()?.own.query));
    let (servers, more) = open.own.found();
    let mut lines = Vec::new();
    for (server, own) in servers {
        let head = text(server.account.as_str())
            .font(SMALL)
            .color(look.muted());
        lines.push(head.role("heading").truncate().px(8.).pt(4.));
        if let Err(why) = &server.repositories {
            let why = text(why.as_str()).font(SMALL).wrap_anywhere().px(8.);
            lines.push(why.role("alert").color(look.color(ColorRole::Error)));
        }
        lines.extend(own.into_iter().map(|own| own_row(open, own, look)));
    }
    if more > 0 {
        let more = t!("clone.more", count = more).into_owned();
        let more = text(more).font(SMALL).color(look.muted());
        lines.push(more.role("status").px(8.));
    }
    let lines = col()
        .role("list")
        .label(t!("clone.own").into_owned())
        .w_full()
        .h(LIST_HEIGHT)
        .scroll(ScrollSpec::default())
        .children(lines);
    let ssh = t!("clone.over_ssh").into_owned();
    let ssh = check(look, SSH_ID, ssh, open.own.is_ssh, |s: &mut Window, _| {
        turn_ssh(s);
    });
    let view = col()
        .w(LIST)
        .shrink_by(0.)
        .gap(8.)
        .child(field_box(false, look).child(query))
        .child(scroll_bars::down(lines, look))
        .child(ssh.disabled(is_running));
    Some(view)
}

fn own_row(open: &Open, own: &Own, look: &Look) -> El {
    let is_taken = open.address.text.trim() == open.own.address_of(own);
    let taken = own.clone();
    let line = row()
        .key(own_key(&own.name))
        .role("button")
        .label(own.name.clone())
        .help(open.own.address_of(own).to_owned())
        .says_selected(is_taken)
        .w_full()
        .h(28.)
        .px(8.)
        .center_y()
        .radius(4.)
        .focusable(true)
        .disabled(open.running.is_some())
        .on_press(move |s: &mut Window, _: &mut Tx| take(s, &taken));
    let line = match is_taken {
        true => line.fill(look.selected_row()),
        false => line.hover(look.hover()),
    };
    let name = text(own.name.clone()).font(BODY).color(look.text());
    line.child(name.truncate().min_w(0.).shrink().a11y_hidden())
}

pub(super) fn labelled(label: String, field: El, look: &Look) -> El {
    let label = text(label).font(SMALL).color(look.muted()).a11y_hidden();
    col().gap(4.).child(label).child(field)
}

/// A field, which takes no keys while git works. `edit` is where its text is.
fn field(
    open: &Open,
    key: &'static str,
    label: String,
    edit: fn(&mut Open) -> &mut TextEdit,
    look: &Look,
) -> El {
    let shown = match key {
        ADDRESS_ID => &open.address,
        DIRECTORY_ID => &open.directory,
        _ => &open.commits,
    };
    text_input(shown, BODY)
        .key(key)
        .label(label)
        .single_line()
        .grow(1.)
        .disabled(open.running.is_some())
        .caret_color(look.color(ColorRole::Caret))
        .color(look.text())
        .on_edit_opt(move |s: &mut Window| s.projects.clone.open.as_deref_mut().map(edit))
        .on_submit(begin)
}

fn address(open: &Open, look: &Look) -> El {
    let label = t!("clone.address").into_owned();
    let input = field(open, ADDRESS_ID, label, |open| &mut open.address, look)
        .placeholder(t!("clone.address_hint").into_owned(), look.muted())
        .autofocus()
        .on_input_change(address_changed);
    field_box(false, look).child(input)
}

fn directory(open: &Open, look: &Look) -> El {
    let label = t!("clone.directory").into_owned();
    let input = field(open, DIRECTORY_ID, label, |open| &mut open.directory, look)
        .on_input_change(directory_changed);
    let browse = button(
        look,
        BROWSE_ID,
        t!("clone.browse").into_owned(),
        false,
        browse,
    );
    row()
        .gap(8.)
        .center_y()
        .child(field_box(false, look).grow(1.).child(input))
        .child(browse.disabled(open.running.is_some()))
}

/// Only the last commits, and how many.
fn short(open: &Open, look: &Look) -> El {
    let is_running = open.running.is_some();
    let turn = |s: &mut Window, _: &mut Tx| {
        if let Some(open) = &mut s.projects.clone.open {
            open.is_short = !open.is_short;
            open.error = None;
        }
    };
    let label = t!("clone.is_short").into_owned();
    let line = row()
        .h(32.)
        .gap(12.)
        .center_y()
        .child(check(look, SHORT_ID, label, open.is_short, turn).disabled(is_running));
    if !open.is_short {
        return line;
    }
    let label = t!("clone.commits").into_owned();
    let input = field(open, COMMITS_ID, label, |open| &mut open.commits, look);
    line.child(field_box(false, look).w(80.).child(input))
}

fn status(open: &Open, look: &Look) -> Option<El> {
    let (role, words, color) = match (&open.error, &open.running) {
        (Some(error), _) => ("alert", error.as_str(), look.color(ColorRole::Error)),
        (None, Some(_)) => ("status", open.step.as_str(), look.muted()),
        (None, None) => return None,
    };
    let line = text(words).font(BODY).color(color).wrap_anywhere();
    Some(line.key(STATUS_ID).role(role))
}

fn buttons(open: &Open, look: &Look) -> El {
    // The one way to stop a clone that goes on.
    let cancel = |s: &mut Window, _: &mut Tx| s.projects.clone.open = None;
    let clone = button(look, CLONE_ID, t!("clone.clone").into_owned(), true, begin);
    row()
        .justify_end()
        .gap(8.)
        .child(button(
            look,
            CANCEL_ID,
            t!("clone.cancel").into_owned(),
            false,
            cancel,
        ))
        .child(clone.disabled(open.running.is_some()))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// GT-170: the directory has the name of the repository, whatever the kind of the address.
    #[test]
    fn g50_gt170_the_name_of_the_directory() {
        for (address, name) in [
            ("https://git.host/group/project.git", Some("project")),
            ("https://git.host/group/project/", Some("project")),
            ("git@git.host:project.git", Some("project")),
            (" git@git.host:group/pro.ject ", Some("pro.ject")),
            ("/work/bare.git", Some("bare")),
            ("", None),
            ("https://", None),
            ("../..", None),
        ] {
            assert_eq!(name_of(address), name, "{address:?}");
        }
    }

    /// GT-170: the directory is an absolute one; `~` is the home.
    #[test]
    fn g50_gt170_the_directory_is_absolute() {
        let home = Some(Path::new("/Users/me"));
        assert_eq!(directory_of(" /work/a ", home), Some("/work/a".into()));
        assert_eq!(directory_of("~/a b", home), Some("/Users/me/a b".into()));
        assert_eq!(directory_of("~/a", None), None);
        assert_eq!(directory_of("work/a", home), None);
        assert_eq!(directory_of("", home), None);
    }
}
