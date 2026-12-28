//! The window New Project (U53, UI-04, docs/decisions/0191): a template, the name, the directory, which follows the name until
//! the person writes another one, and a git repository. The files are written aside. Then the project opens, trusted: the
//! person made it here. The line of the template, if there is one, runs in its window Run, where the person answers what the
//! program asks.
//!
//! The templates of the person (UI-05) are in the same list, below the ones of the program: the command
//! `app.save-as-template` makes one of the project of the window, and the button beside a chosen one puts it into the trash.

use std::{
    io,
    path::{Path, PathBuf},
};

use rune::{
    El, FileDialogOptions, FileDialogResult, ScrollSpec, TextEdit, TextStyle, Transition, Tx, col,
    el, row, text, text_input,
};
use rust_i18n::t;
use webcyclone_core::{
    api::{
        commands::Argument,
        texts::{Message, MessageArgument},
        themes::ColorRole,
    },
    project_templates::{self as templates, FOLDER, Own, Refused, TEMPLATES, Template},
};
use webcyclone_view_api::{Look, Says as _};

use super::{Mail, Program, clone, plugin, titles::name_of, trust, where_to};
use crate::{
    dialog::{button, check},
    editor::runs,
    scroll_bars,
    surface::{self, field_box},
    window::State as Window,
};

/// The card, its fields and its buttons.
pub const CARD_ID: &str = "new-project";
pub const NAME_ID: &str = "new-project-name";
pub const DIRECTORY_ID: &str = "new-project-directory";
pub const BROWSE_ID: &str = "new-project-browse";
pub const GIT_ID: &str = "new-project-git";
/// Puts the chosen template of the person into the trash.
pub const FORGET_ID: &str = "new-project-forget";
pub const CREATE_ID: &str = "new-project-create";
pub const CANCEL_ID: &str = "new-project-cancel";
/// Why there is no project.
pub const STATUS_ID: &str = "new-project-status";

/// A template of the program by its id.
pub fn template_key(id: &str) -> String {
    format!("new-project-template:{id}")
}

/// A template of the person by its name.
pub fn own_key(name: &str) -> String {
    format!("new-project-own:{name}")
}

const LIST: f32 = 200.;
const LIST_HEIGHT: f32 = 264.;
const FORM: f32 = 488.;

const BODY: TextStyle = TextStyle::new(13., 400.);
const SMALL: TextStyle = TextStyle::new(12., 400.);

/// Makes a repository in the directory of the project; the plugin of git does it.
const CREATE_REPOSITORY: &str = "git.create-repository";

/// What a new project does once it is open and trusted.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Begin {
    has_repository: bool,
    line: Option<String>,
}

#[derive(Default)]
pub(crate) struct State {
    /// In a box: the states of the windows are in one value, which the tests keep on the stack.
    open: Option<Box<Open>>,
    /// What the project of this window, which is new, does once it is trusted.
    begin: Option<Begin>,
}

struct Open {
    name: TextEdit,
    directory: TextEdit,
    /// Where the directory is made until the person says otherwise.
    parent: PathBuf,
    /// The person wrote the directory.
    is_written: bool,
    chosen: Chosen,
    /// The templates of the person, once they are read.
    own: Vec<Own>,
    has_repository: bool,
    is_working: bool,
    error: Option<String>,
}

/// A template of the list, by its place.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Chosen {
    Program(usize),
    Own(usize),
}

impl Open {
    fn template(&self) -> Option<&'static Template> {
        match self.chosen {
            Chosen::Program(at) => TEMPLATES.get(at),
            Chosen::Own(_) => None,
        }
    }

    fn own(&self) -> Option<&Own> {
        match self.chosen {
            Chosen::Own(at) => self.own.get(at),
            Chosen::Program(_) => None,
        }
    }
}

/// What a window hears of the work aside.
pub(crate) enum Heard {
    Templates(Vec<Own>),
    /// The files are there, or why they are not.
    Made(Result<(PathBuf, Begin), String>),
    /// The project is a template with this name, or why it is not.
    Saved(String, Result<(), Message>),
}

/// The directory of the templates of the person.
fn folder(program: &Program) -> Option<PathBuf> {
    let paths = program.0.setup.paths.as_ref()?;
    Some(paths.settings().with_file_name(FOLDER))
}

fn read_the_templates(program: &Program, key: &str) {
    if let Some(folder) = folder(program) {
        program.aside_for(key, move || Heard::Templates(templates::own(&folder)));
    }
}

/// The command `app.new-project`: shows the window. The new directory is beside the project of last time, or where the person
/// has their projects.
pub(super) fn ask(s: &mut Window, tx: &mut Tx) {
    if s.projects.new.open.is_some() {
        return;
    }
    let Some(program) = s.projects.program.clone() else {
        return;
    };
    crate::palettes::close(s, tx);
    read_the_templates(&program, &s.projects.key);
    s.projects.new.open = Some(Box::new(Open {
        name: TextEdit::new(""),
        directory: TextEdit::new(""),
        parent: clone::where_projects_are(s),
        is_written: false,
        chosen: Chosen::Program(0),
        own: Vec::new(),
        has_repository: true,
        is_working: false,
        error: None,
    }));
}

/// Escape, a press outside and Cancel: nothing while the files are written.
fn close(s: &mut Window) {
    if !s.projects.new.open.as_ref().is_some_and(|it| it.is_working) {
        s.projects.new.open = None;
    }
}

fn name_changed(s: &mut Window, _tx: &mut Tx) {
    if let Some(open) = &mut s.projects.new.open {
        follow_the_name(open);
    }
}

fn follow_the_name(open: &mut Open) {
    open.error = None;
    if !open.is_written {
        // A name with `/` would be directories in each other.
        let name = open.name.text.trim().replace(['/', '\\', ':'], "-");
        let directory = (!name.is_empty()).then(|| open.parent.join(name).display().to_string());
        open.directory = TextEdit::new(directory.unwrap_or_default());
    }
}

fn directory_changed(s: &mut Window, _tx: &mut Tx) {
    if let Some(open) = &mut s.projects.new.open {
        open.error = None;
        // An empty field follows the name again.
        open.is_written = !open.directory.text.trim().is_empty();
    }
}

fn browse(_: &mut Window, tx: &mut Tx) {
    let options = FileDialogOptions {
        title: t!("new_project.browse_title").into_owned(),
        confirm_label: Some(t!("clone.browse_confirm").into_owned()),
        ..FileDialogOptions::default()
    };
    tx.open_folder(options, |s: &mut Window, chosen, _| {
        chosen_parent(s, chosen)
    });
}

/// The project goes into the directory that the person chose.
fn chosen_parent(s: &mut Window, chosen: FileDialogResult) {
    let Some(open) = &mut s.projects.new.open else {
        return;
    };
    match chosen {
        Ok(Some(parent)) => {
            open.parent = parent;
            open.is_written = false;
            follow_the_name(open);
        }
        Ok(None) => {}
        Err(error) => open.error = Some(error.to_string()),
    }
}

/// Why the files are not there.
fn why(error: &io::Error) -> String {
    match error.kind() {
        io::ErrorKind::DirectoryNotEmpty => t!("new_project.not_empty").into_owned(),
        _ => t!("new_project.not_made", reason = error.to_string()).into_owned(),
    }
}

fn create(s: &mut Window, _tx: &mut Tx) {
    let Some(program) = s.projects.program.clone() else {
        return;
    };
    let Some(open) = (s.projects.new.open.as_mut()).filter(|open| !open.is_working) else {
        return;
    };
    let name = open.name.text.trim().to_owned();
    if name.is_empty() {
        open.error = Some(t!("new_project.no_name").into_owned());
        return;
    }
    let home = std::env::home_dir();
    let Some(directory) = clone::directory_of(&open.directory.text, home.as_deref()) else {
        open.error = Some(t!("clone.no_directory").into_owned());
        return;
    };
    let (template, own) = (open.template(), open.own().cloned());
    let begin = Begin {
        has_repository: open.has_repository,
        line: template.and_then(|template| Some(template.line?.to_owned())),
    };
    open.is_working = true;
    open.error = None;
    program.aside_for(&s.projects.key, move || {
        let made = match (template, own) {
            (Some(template), _) => templates::make(&directory, template, &name),
            (None, Some(own)) => templates::make_of(&directory, &own, &name),
            (None, None) => Ok(()),
        };
        Heard::Made(match made {
            Ok(()) => Ok((directory, begin)),
            Err(error) => Err(why(&error)),
        })
    });
}

/// The template of the person that is chosen goes into the trash.
fn forget(s: &mut Window, _: &mut Tx) {
    let Some(program) = s.projects.program.clone() else {
        return;
    };
    let Some(open) = &mut s.projects.new.open else {
        return;
    };
    let (Some(own), Some(folder)) = (open.own().cloned(), folder(&program)) else {
        return;
    };
    open.chosen = Chosen::Program(0);
    open.own.retain(|other| *other != own);
    program.aside_for(&s.projects.key, move || {
        let gone = templates::forget(&folder, &own);
        if let Err(error) = gone {
            // It is in the list again: it is there.
            webcyclone_core::program_log::say(
                webcyclone_core::program_log::Level::Warning,
                &format!("The template {} stays: {error}", own.directory.display()),
            );
        }
        Heard::Templates(templates::own(&folder))
    });
}

pub(super) fn hear(s: &mut Window, heard: Heard) {
    match heard {
        Heard::Templates(own) => {
            if let Some(open) = &mut s.projects.new.open {
                let chosen = open.own().cloned();
                open.own = own;
                // The list may have come again: the chosen one is where it is now.
                if let Some(chosen) = chosen {
                    let at = open.own.iter().position(|own| *own == chosen);
                    open.chosen = at.map_or(Chosen::Program(0), Chosen::Own);
                }
            }
        }
        Heard::Made(Ok((directory, begin))) => {
            s.projects.new.open = None;
            if let Some(program) = &s.projects.program {
                program.begins(directory.clone(), begin);
            }
            where_to::open(s, directory);
        }
        Heard::Made(Err(why)) => {
            if let Some(open) = &mut s.projects.new.open {
                open.is_working = false;
                open.error = Some(why);
            }
        }
        Heard::Saved(name, Ok(())) => {
            if let Some(project) = &s.project {
                let name = MessageArgument {
                    name: "name".into(),
                    value: name,
                };
                let notifications = &project.host.notifications;
                if let Err(error) = notifications.show(plugin::SAVED.into(), vec![name]) {
                    crate::shell::said(s, error);
                }
            }
        }
        Heard::Saved(name, Err(why)) => ask_for_a_template(s, Some(name), Some(why)),
    }
}

/// Once a frame: a project that is new is trusted, and then does what it begins with. Whether anything changed.
pub(super) fn poll(s: &mut Window) -> bool {
    let (Some(project), Some(program)) = (s.project.clone(), &s.projects.program) else {
        return false;
    };
    if let Some(begin) = program.begin_of(&project.root) {
        trust::trust_now(&project, None);
        s.projects.new.begin = Some(begin);
    }
    if !project.trust.is_trusted() {
        return false;
    }
    let Some(begin) = s.projects.new.begin.take() else {
        return false;
    };
    if begin.has_repository {
        project.runner.run_with(CREATE_REPOSITORY, Vec::new());
    }
    if let Some(line) = begin.line {
        let line = vec![Argument::new(runs::plugin::LINE, line)];
        project.runner.run_with(runs::plugin::RUN_LINE, line);
    }
    true
}

/// The command `app.save-as-template`: asks how the template of the project of the window is called, again when it was refused.
pub(super) fn ask_for_a_template(s: &Window, typed: Option<String>, why: Option<Message>) {
    let Some(project) = &s.project else {
        return;
    };
    let name = typed.unwrap_or_else(|| name_of(&project.root));
    let dialogs = &project.host.dialogs;
    if let Err(error) = dialogs.ask_text(plugin::TEMPLATE_PROMPT.into(), name, why, Vec::new()) {
        crate::shell::said(s, error);
    }
}

/// The answer: the project of the window is a template with this name.
pub(super) fn save_as(s: &Window, name: &str) {
    let (Some(project), Some(program)) = (&s.project, &s.projects.program) else {
        return;
    };
    let Some(folder) = folder(program) else {
        return;
    };
    let (root, name) = (project.root.clone(), name.trim().to_owned());
    program.aside_for(&s.projects.key, move || {
        let from = name_of(&root);
        let description = t!("new_project.saved_from", project = from).into_owned();
        let saved = templates::save(&root, &from, &folder, &name, &description);
        let saved = saved.map_err(|refused| refusal(&refused));
        Heard::Saved(name, saved)
    });
}

/// The words of the plugin `app`: the question says them.
fn refusal(refused: &Refused) -> Message {
    match refused {
        Refused::TooBig => Message::new("project_template.too_big"),
        Refused::Taken => Message::new("project_template.taken"),
        Refused::Disk(error) => {
            Message::new("project_template.not_saved").with("reason", error.to_string())
        }
    }
}

pub(super) fn overlay(s: &Window) -> Option<El> {
    let open = s.projects.new.open.as_ref()?;
    let look = &s.look;
    let title = t!("new_project.title").into_owned();
    let card = surface::card(look.editor_card(), look);
    let card = surface::springs_in(card, Transition::scale(0.94))
        .key(CARD_ID)
        .role("dialog")
        .label(title.clone())
        .w(LIST + FORM + 48.)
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
        .child(about(open, look))
        .child(clone::labelled(
            t!("new_project.name").into_owned(),
            name(open, look),
            look,
        ))
        .child(clone::labelled(
            t!("clone.directory").into_owned(),
            directory(open, look),
            look,
        ))
        .child(repository(open, look))
        .children(status(open, look))
        // The buttons are at the bottom, whatever the template says of itself.
        .child(el().grow(1.))
        .child(buttons(open, look));
    let both = row().w_full().gap(16.);
    let both = both.child(list(open, look)).child(form);
    Some(surface::over("new-project-layer", look, card.child(both)))
}

/// The title of a template of the program, and what it makes.
fn words_of(template: &Template) -> (String, String) {
    let (title, detail) = match template.id {
        "node" => (
            t!("new_project.templates.node.title"),
            t!("new_project.templates.node.detail"),
        ),
        "typescript" => (
            t!("new_project.templates.typescript.title"),
            t!("new_project.templates.typescript.detail"),
        ),
        "vite" => (
            t!("new_project.templates.vite.title"),
            t!("new_project.templates.vite.detail"),
        ),
        "react" => (
            t!("new_project.templates.react.title"),
            t!("new_project.templates.react.detail"),
        ),
        "vue" => (
            t!("new_project.templates.vue.title"),
            t!("new_project.templates.vue.detail"),
        ),
        "next" => (
            t!("new_project.templates.next.title"),
            t!("new_project.templates.next.detail"),
        ),
        "nest" => (
            t!("new_project.templates.nest.title"),
            t!("new_project.templates.nest.detail"),
        ),
        "express" => (
            t!("new_project.templates.express.title"),
            t!("new_project.templates.express.detail"),
        ),
        _ => (
            t!("new_project.templates.empty.title"),
            t!("new_project.templates.empty.detail"),
        ),
    };
    (title.into_owned(), detail.into_owned())
}

fn list(open: &Open, look: &Look) -> El {
    let of_the_program = TEMPLATES.iter().enumerate().map(|(at, template)| {
        let key = template_key(template.id);
        template_row(open, key, words_of(template).0, Chosen::Program(at), look)
    });
    let own = open.own.iter().enumerate().map(|(at, own)| {
        let key = own_key(&own.name);
        template_row(open, key, own.name.clone(), Chosen::Own(at), look)
    });
    let head = text(t!("new_project.own").into_owned())
        .font(SMALL)
        .color(look.muted())
        .role("heading")
        .px(8.)
        .pt(8.);
    let head = (!open.own.is_empty()).then_some(head);
    let lines = col()
        .role("listbox")
        .label(t!("new_project.list").into_owned())
        .w_full()
        .h(LIST_HEIGHT)
        .scroll(ScrollSpec::default())
        .children(of_the_program)
        .children(head)
        .children(own);
    col()
        .w(LIST)
        .shrink_by(0.)
        .child(scroll_bars::down(lines, look))
}

fn template_row(open: &Open, key: String, title: String, at: Chosen, look: &Look) -> El {
    let is_chosen = open.chosen == at;
    let line = row()
        .key(key)
        .role("option")
        .label(title.clone())
        .says_selected(is_chosen)
        .w_full()
        .h(28.)
        .shrink_by(0.)
        .px(8.)
        .center_y()
        .radius(4.)
        .focusable(true)
        .disabled(open.is_working)
        .on_press(move |s: &mut Window, _: &mut Tx| {
            if let Some(open) = &mut s.projects.new.open {
                open.chosen = at;
                open.error = None;
            }
        });
    let line = match is_chosen {
        true => line.fill(look.selected_row()),
        false => line.hover(look.hover()),
    };
    let title = text(title).font(BODY).color(look.text());
    line.child(title.truncate().min_w(0.).shrink().a11y_hidden())
}

/// What the chosen template makes, and the line that will run.
fn about(open: &Open, look: &Look) -> El {
    let (detail, line) = match (open.template(), open.own()) {
        (Some(template), _) => (words_of(template).1, template.line),
        (None, Some(own)) => (own.description.clone(), None),
        (None, None) => (String::new(), None),
    };
    let detail = text(detail).font(BODY).color(look.muted()).wrap_anywhere();
    let line = line.map(|line| {
        let runs = t!("new_project.runs", line = line).into_owned();
        text(runs).font(SMALL).color(look.text()).wrap_anywhere()
    });
    let forget = open.own().map(|_| {
        let label = t!("new_project.forget").into_owned();
        let forget = button(look, FORGET_ID, label, false, forget);
        row().child(forget.disabled(open.is_working))
    });
    col().gap(8.).child(detail).children(line).children(forget)
}

/// A field, which takes no keys while the files are written.
fn field(
    open: &Open,
    key: &'static str,
    label: String,
    edit: fn(&mut Open) -> &mut TextEdit,
    look: &Look,
) -> El {
    let shown = match key {
        NAME_ID => &open.name,
        _ => &open.directory,
    };
    text_input(shown, BODY)
        .key(key)
        .label(label)
        .single_line()
        .grow(1.)
        .disabled(open.is_working)
        .caret_color(look.color(ColorRole::Caret))
        .color(look.text())
        .on_edit_opt(move |s: &mut Window| s.projects.new.open.as_deref_mut().map(edit))
        .on_submit(create)
}

fn name(open: &Open, look: &Look) -> El {
    let label = t!("new_project.name").into_owned();
    let input = field(open, NAME_ID, label, |open| &mut open.name, look)
        .autofocus()
        .on_input_change(name_changed);
    field_box(false, look).child(input)
}

fn directory(open: &Open, look: &Look) -> El {
    let label = t!("clone.directory").into_owned();
    let input = field(open, DIRECTORY_ID, label, |open| &mut open.directory, look)
        .on_input_change(directory_changed);
    let label = t!("clone.browse").into_owned();
    let browse = button(look, BROWSE_ID, label, false, browse);
    row()
        .gap(8.)
        .center_y()
        .child(field_box(false, look).grow(1.).child(input))
        .child(browse.disabled(open.is_working))
}

fn repository(open: &Open, look: &Look) -> El {
    let turn = |s: &mut Window, _: &mut Tx| {
        if let Some(open) = &mut s.projects.new.open {
            open.has_repository = !open.has_repository;
        }
    };
    let label = t!("new_project.git").into_owned();
    row().child(check(look, GIT_ID, label, open.has_repository, turn).disabled(open.is_working))
}

fn status(open: &Open, look: &Look) -> Option<El> {
    let error = open.error.as_deref()?;
    let line = text(error).font(BODY).color(look.color(ColorRole::Error));
    Some(line.wrap_anywhere().key(STATUS_ID).role("alert"))
}

fn buttons(open: &Open, look: &Look) -> El {
    let cancel = |s: &mut Window, _: &mut Tx| close(s);
    let label = t!("clone.cancel").into_owned();
    let cancel = button(look, CANCEL_ID, label, false, cancel);
    let label = t!("new_project.create").into_owned();
    let create = button(look, CREATE_ID, label, true, create);
    row()
        .justify_end()
        .gap(8.)
        .child(cancel.disabled(open.is_working))
        .child(create.disabled(open.is_working))
}

impl Program {
    /// Does something for a window aside and tells it what came of it.
    fn aside_for(&self, key: &str, work: impl FnOnce() -> Heard + Send + 'static) {
        let key = key.to_owned();
        self.find_out(move || super::News::For(key, Box::new(Mail::New(work()))));
    }

    /// The project of the directory does this once it is open.
    fn begins(&self, root: PathBuf, begin: Begin) {
        self.0.begins.borrow_mut().insert(root, begin);
    }

    fn begin_of(&self, root: &Path) -> Option<Begin> {
        self.0.begins.borrow_mut().remove(root)
    }
}
