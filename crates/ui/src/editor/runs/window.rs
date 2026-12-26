//! Run/Debug Configurations (R3, RN-09–RN-12, docs/decisions/0201): the runs of the project at the left, the fields of the
//! chosen one at the right. What is typed is a draft: OK and Apply make it the list, Cancel forgets it.

use rune::{
    El, Key, KeyEvent, ScrollSpec, TextEdit, TextStyle, Transition, Tx, TxHandler, col, el, row,
    text, text_input,
};
use rust_i18n::t;
use webcyclone_core::{
    api::themes::ColorRole,
    run_configurations::{Configuration, Kind, List, Step},
    test_runs::words,
};
use webcyclone_view_api::{Look, Says as _, UI_TEXT_SIZE};

use super::{desk, start, widget::picture_of};
use crate::{
    dialog,
    editor::{self, packages, test_runs::runs::How},
    scroll_bars,
    surface::{self, CONTROL_RADIUS, ROW_RADIUS},
    window::State,
};

/// The keys of the window, for the tests and the scenarios.
pub const CARD: &str = "run-configurations";
const LAYER: &str = "run-configurations-layer";
/// What is said of the chosen run above its fields.
pub const NOTE: &str = "run-configurations-note";
pub const LIST: &str = "run-configurations-list";
pub const FORM: &str = "run-configurations-form";
pub const COPY: &str = "run-configurations-copy";
pub const REMOVE: &str = "run-configurations-remove";
pub const UP: &str = "run-configurations-up";
pub const DOWN: &str = "run-configurations-down";
pub const OK: &str = "run-configurations-ok";
pub const APPLY: &str = "run-configurations-apply";
pub const CANCEL: &str = "run-configurations-cancel";
pub const RUN: &str = "run-configurations-run";
pub const SHARED: &str = "run-configurations-shared";
pub const REPEATS: &str = "run-configurations-repeats";
pub const WRONG: &str = "run-configurations-wrong";
/// The check box of a run that starts with the project (RN-22).
pub const AT_START: &str = "run-configurations-at-start";
/// Goes to the templates (RN-13) and back.
pub const TEMPLATES: &str = "run-configurations-templates";

pub fn row_key(at: usize) -> String {
    format!("run-configurations-row-{at}")
}

/// The button that adds a run of a kind.
pub fn add_key(kind: &str) -> String {
    format!("run-configurations-add-{kind}")
}

pub fn field_key(name: &str) -> String {
    format!("run-configurations-field-{name}")
}

/// The check box of another run: one of a compound, or a step before the run.
pub fn other_key(name: &str) -> String {
    format!("run-configurations-other-{name}")
}

/// A script of the `package.json` that may stand in the field.
pub fn script_key(name: &str) -> String {
    format!("run-configurations-script-{name}")
}

const TEXT: TextStyle = TextStyle::new(UI_TEXT_SIZE, 420.);
const SIZE: (f32, f32) = (880., 600.);
const LEFT: f32 = 250.;
const LINE: f32 = 24.;
const KINDS: [&str; 5] = ["node", "npm", "tests", "command", "compound"];
/// Between the names of the suites and of the test.
const BETWEEN: &str = " › ";

/// The fields of the form, by the names that the files have for them.
const NAME: &str = "name";
const FILE: &str = "file";
const NODE_OPTIONS: &str = "node-options";
const ARGUMENTS: &str = "arguments";
const PACKAGE: &str = "package";
const SCRIPT: &str = "script";
const PATH: &str = "path";
const NAMES: &str = "names";
const COMMAND: &str = "command";
const DIRECTORY: &str = "directory";
const ENVIRONMENT: &str = "environment";
const FOLDER: &str = "folder";
/// The scripts that run before it.
const BEFORE: &str = "before";

struct Field {
    name: &'static str,
    edit: TextEdit,
}

/// The window while it is open.
pub struct Window {
    /// The list as the person has it here.
    pub draft: List,
    /// The templates are edited, not the runs.
    edits_templates: bool,
    chosen: Option<usize>,
    fields: Vec<Field>,
    /// The scripts of the `package.json` of the chosen run.
    scripts: Vec<String>,
    /// The focus was in a tool window, such as Services, when the person opened it.
    is_from_a_tool_window: bool,
}

/// The names of the fields of a run.
fn names_of(kind: &Kind) -> Vec<&'static str> {
    let own: &[&str] = match kind {
        Kind::Node { .. } => &[FILE, ARGUMENTS, NODE_OPTIONS],
        Kind::Npm { .. } => &[PACKAGE, SCRIPT, ARGUMENTS, NODE_OPTIONS],
        Kind::Tests(_) => &[PATH, NAMES],
        Kind::Command { .. } => &[COMMAND],
        Kind::Compound { .. } => return vec![NAME, FOLDER],
    };
    let common: &[&str] = match kind {
        // The framework says where its tests run.
        Kind::Tests(_) => &[ENVIRONMENT, BEFORE, FOLDER],
        _ => &[DIRECTORY, ENVIRONMENT, BEFORE, FOLDER],
    };
    let name: &[&str] = &[NAME];
    [name, own, common].concat()
}

fn title_of(field: &str) -> String {
    match field {
        NAME => t!("editor.runs.window.name"),
        FILE => t!("editor.runs.window.file"),
        NODE_OPTIONS => t!("editor.runs.window.node_options"),
        ARGUMENTS => t!("editor.runs.window.arguments"),
        PACKAGE => t!("editor.runs.window.package"),
        SCRIPT => t!("editor.runs.window.script"),
        PATH => t!("editor.runs.window.path"),
        NAMES => t!("editor.runs.window.names"),
        COMMAND => t!("editor.runs.window.command"),
        DIRECTORY => t!("editor.runs.window.directory"),
        ENVIRONMENT => t!("editor.runs.window.environment"),
        BEFORE => t!("editor.runs.window.before"),
        _ => t!("editor.runs.window.folder"),
    }
    .into_owned()
}

fn kind_title(kind: &str) -> String {
    match kind {
        "node" => t!("editor.runs.window.kinds.node"),
        "npm" => t!("editor.runs.window.kinds.npm"),
        "tests" => t!("editor.runs.window.kinds.tests"),
        "command" => t!("editor.runs.window.kinds.command"),
        _ => t!("editor.runs.window.kinds.compound"),
    }
    .into_owned()
}

/// Variables as a line: `PORT=3000 NAME="a b"`.
fn line_of(environment: &[(String, String)]) -> String {
    let words = environment.iter().map(|(name, value)| {
        let is_plain = |letter: char| !letter.is_whitespace() && !"\"'\\;".contains(letter);
        match value.chars().all(is_plain) && !value.is_empty() {
            true => format!("{name}={value}"),
            false => {
                let value = value.replace('\\', "\\\\").replace('"', "\\\"");
                format!("{name}=\"{value}\"")
            }
        }
    });
    words.collect::<Vec<_>>().join(" ")
}

/// The variables of a line. `;` between them is the way of the reference.
fn variables_of(line: &str) -> Vec<(String, String)> {
    let mut quote = None;
    let line: String = line
        .chars()
        .map(|letter| {
            match (quote, letter) {
                (None, '"' | '\'') => quote = Some(letter),
                (Some(own), letter) if own == letter => quote = None,
                (None, ';') => return ' ',
                _ => {}
            }
            letter
        })
        .collect();
    let words = words(&line).into_iter();
    let pairs = words.filter_map(|word| {
        let (name, value) = word.split_once('=')?;
        (!name.is_empty()).then(|| (name.to_owned(), value.to_owned()))
    });
    pairs.collect()
}

fn value_of(run: &Configuration, field: &str) -> String {
    match (field, &run.kind) {
        (NAME, _) => run.name.clone(),
        (DIRECTORY, _) => run.directory.clone(),
        (ENVIRONMENT, _) => line_of(&run.environment),
        (FOLDER, _) => run.folder.clone(),
        (BEFORE, _) => {
            let scripts = run.before.iter().filter_map(|step| match step {
                Step::Script { script, .. } => Some(script.as_str()),
                Step::Run(_) => None,
            });
            scripts.collect::<Vec<_>>().join(" ")
        }
        (FILE, Kind::Node { file, .. }) => file.clone(),
        (ARGUMENTS, Kind::Node { arguments, .. } | Kind::Npm { arguments, .. }) => {
            arguments.clone()
        }
        (NODE_OPTIONS, Kind::Node { options, .. } | Kind::Npm { options, .. }) => options.clone(),
        (PACKAGE, Kind::Npm { package, .. }) => package.clone(),
        (SCRIPT, Kind::Npm { script, .. }) => script.clone(),
        (PATH, Kind::Tests(tests)) => tests.path.clone(),
        (NAMES, Kind::Tests(tests)) => tests.names.join(BETWEEN),
        (COMMAND, Kind::Command { line }) => line.clone(),
        _ => String::new(),
    }
}

/// Puts what stands in a field into the run.
fn put(run: &mut Configuration, field: &str, value: String) {
    let package = match &run.kind {
        Kind::Npm { package, .. } => package.clone(),
        _ => String::new(),
    };
    match (field, &mut run.kind) {
        (NAME, _) => run.name = value,
        (DIRECTORY, _) => run.directory = value,
        (ENVIRONMENT, _) => run.environment = variables_of(&value),
        (FOLDER, _) => run.folder = value.trim().to_owned(),
        (BEFORE, _) => {
            // The other runs stay before the scripts.
            run.before.retain(|step| matches!(step, Step::Run(_)));
            let scripts = words(&value).into_iter();
            run.before.extend(scripts.map(|script| Step::Script {
                package: package.clone(),
                script,
            }));
        }
        (FILE, Kind::Node { file, .. }) => *file = value,
        (ARGUMENTS, Kind::Node { arguments, .. } | Kind::Npm { arguments, .. }) => {
            *arguments = value;
        }
        (NODE_OPTIONS, Kind::Node { options, .. } | Kind::Npm { options, .. }) => *options = value,
        (PACKAGE, Kind::Npm { package, .. }) => *package = value,
        (SCRIPT, Kind::Npm { script, .. }) => *script = value,
        (PATH, Kind::Tests(tests)) => tests.path = value,
        (NAMES, Kind::Tests(tests)) => {
            let names = value.split(BETWEEN.trim()).map(str::trim);
            let names = names.filter(|name| !name.is_empty());
            tests.names = names.map(str::to_owned).collect();
        }
        (COMMAND, Kind::Command { line }) => *line = value,
        _ => {}
    }
}

impl Window {
    fn new(list: List) -> Self {
        let selected = list.selected.clone();
        let mut window = Self {
            draft: list,
            edits_templates: false,
            chosen: None,
            fields: Vec::new(),
            scripts: Vec::new(),
            is_from_a_tool_window: false,
        };
        let mut all = window.draft.all.iter();
        let at = all.position(|run| Some(&run.name) == selected.as_ref());
        let first = (!window.draft.all.is_empty()).then_some(0);
        window.choose(at.or(first));
        window
    }

    /// What the list at the left has: the runs, or the templates.
    fn all(&self) -> &[Configuration] {
        match self.edits_templates {
            true => &self.draft.templates,
            false => &self.draft.all,
        }
    }

    fn run(&self) -> Option<&Configuration> {
        self.all().get(self.chosen?)
    }

    fn run_mut(&mut self) -> Option<&mut Configuration> {
        let all = match self.edits_templates {
            true => &mut self.draft.templates,
            false => &mut self.draft.all,
        };
        all.get_mut(self.chosen?)
    }

    /// Goes to the templates, a run of each kind that has something to say in advance, or back to the runs.
    fn turn_the_templates(&mut self) {
        self.edits_templates = !self.edits_templates;
        if self.edits_templates {
            for kind in KINDS.into_iter().filter(|kind| *kind != "compound") {
                let is_there = self.draft.templates.iter().any(|it| it.kind.id() == kind);
                if let Some(empty) = Kind::empty(kind).filter(|_| !is_there) {
                    let template = Configuration::new(kind, empty);
                    self.draft.templates.push(template);
                }
            }
        }
        let first = (!self.all().is_empty()).then_some(0);
        self.choose(first);
    }

    /// The fields are the ones of another run.
    fn choose(&mut self, at: Option<usize>) {
        self.chosen = at.filter(|at| *at < self.all().len());
        let is_a_template = self.edits_templates;
        let fields = self.run().map(|run| {
            let names = names_of(&run.kind).into_iter();
            // What a run is about is its own.
            let own = [NAME, FOLDER, FILE, PACKAGE, SCRIPT, PATH, NAMES, COMMAND];
            let names = names.filter(|name| !is_a_template || !own.contains(name));
            let fields = names.map(|name| Field {
                name,
                edit: TextEdit::new(value_of(run, name)),
            });
            fields.collect()
        });
        self.fields = fields.unwrap_or_default();
    }

    /// What was typed goes into the run. A new name of it goes into the runs that name it.
    fn typed(&mut self) {
        let fields = std::mem::take(&mut self.fields);
        let names = self.run_mut().map(|run| {
            let before = run.name.clone();
            for field in &fields {
                put(run, field.name, field.edit.text.as_str().to_owned());
            }
            (before, run.name.clone())
        });
        self.fields = fields;
        let Some((before, after)) = names else {
            return;
        };
        let is_only_one = self
            .draft
            .all
            .iter()
            .filter(|run| run.name == before)
            .count()
            == 0;
        if before != after && is_only_one {
            self.draft.renamed(&before, &after);
        }
    }

    fn add(&mut self, run: Configuration) {
        let name = self.draft.free_name(&run.name);
        self.draft.all.push(Configuration { name, ..run });
        self.choose(Some(self.draft.all.len() - 1));
    }

    /// The chosen run starts with the project, or does not any more.
    fn turn_the_start(&mut self) {
        let Some(name) = self.run().map(|run| run.name.clone()) else {
            return;
        };
        let at_start = &mut self.draft.at_start;
        match at_start.iter().position(|it| *it == name) {
            Some(at) => drop(at_start.remove(at)),
            None => at_start.push(name),
        }
    }

    /// The list as the project gets it: without the templates that say nothing; a run of WebStorm that was changed is one of
    /// the person.
    fn finished(&self, before: &List) -> List {
        let mut list = self.draft.clone();
        list.templates.retain(|template| {
            let empty = Kind::empty(template.kind.id());
            empty.is_none_or(|empty| *template != Configuration::new(template.kind.id(), empty))
        });
        for run in &mut list.all {
            let is_as_it_was = before.get(&run.name) == Some(&*run);
            run.is_of_webstorm &= is_as_it_was;
        }
        list
    }

    /// Turns another run on or off: one of a compound, else a step before the run.
    fn turn(&mut self, name: &str) {
        let Some(run) = self.run_mut() else {
            return;
        };
        if let Kind::Compound { runs } = &mut run.kind {
            match runs.iter().position(|it| it == name) {
                Some(at) => drop(runs.remove(at)),
                None => runs.push(name.to_owned()),
            }
            return;
        }
        let step = Step::Run(name.to_owned());
        match run.before.iter().position(|it| *it == step) {
            Some(at) => drop(run.before.remove(at)),
            None => {
                let scripts = run
                    .before
                    .iter()
                    .take_while(|it| matches!(it, Step::Run(_)));
                let place = scripts.count();
                run.before.insert(place, step);
            }
        }
    }

    /// Why the list cannot be taken: the first run with a mistake.
    fn wrong(&self) -> Option<String> {
        let all = &self.draft.all;
        all.iter().find_map(|run| {
            if run.name.trim().is_empty() {
                return Some(t!("editor.runs.window.no_name").into_owned());
            }
            let same = all.iter().filter(|other| other.name == run.name).count();
            (same > 1).then(|| t!("editor.runs.window.same_name", name = run.name).into_owned())
        })
    }
}

/// Opens the window. `new`: a run that is made in it.
pub fn open(s: &mut State, new: Option<Configuration>) {
    let Some(project) = &s.project else {
        return;
    };
    let mut window = Window::new(project.runs.runs.lock().list.clone());
    if let Some(new) = new {
        // The run itself, else one that does the same already, else a new one.
        let known = window.draft.all.iter().position(|run| *run == new);
        let at = known.or_else(|| {
            let name = window.draft.of_the_code(new);
            let mut all = window.draft.all.iter();
            all.position(|run| run.name == name)
        });
        window.choose(at);
    }
    let places = &s.shell.places;
    window.is_from_a_tool_window = places.last().is_some_and(|id| places.has_focus(id));
    s.editor.parts.runs.window = Some(Box::new(window));
    look_for_scripts(s);
    if let Some(tab) = s.editor.front_mut() {
        tab.edit.focused = false;
    }
}

pub fn close(s: &mut State) {
    let Some(window) = s.editor.parts.runs.window.take() else {
        return;
    };
    // To a tool window Rune gives the focus back itself (`El::modal`).
    if !window.is_from_a_tool_window {
        editor::take_focus(&mut s.editor);
    }
}

/// The draft is the list of the project. `false`: something in it is wrong.
fn apply(s: &mut State) -> bool {
    let (Some(window), Some(project)) = (&s.editor.parts.runs.window, &s.project) else {
        return false;
    };
    if window.wrong().is_some() {
        return false;
    }
    let runs = &project.runs.runs;
    runs.change(|list| *list = window.finished(list));
    true
}

fn accept(s: &mut State) {
    if apply(s) {
        close(s);
    }
}

/// OK, and the chosen run starts.
fn accept_and_run(s: &mut State) {
    let window = s.editor.parts.runs.window.as_ref();
    let name = window
        .filter(|window| !window.edits_templates)
        .and_then(|window| window.run())
        .map(|run| run.name.clone());
    if let Some(name) = name
        && apply(s)
    {
        close(s);
        if let Some(desk) = desk(s) {
            let chosen = Some(name.clone());
            desk.parts.runs.change(|list| list.selected = chosen);
        }
        start(s, &name, How::Run);
    }
}

/// The scripts of the `package.json` of the chosen run: a small file, read when the run or its directory is another one.
fn look_for_scripts(s: &mut State) {
    let root = s.project.as_ref().map(|project| project.root.clone());
    let Some(window) = &mut s.editor.parts.runs.window else {
        return;
    };
    let package = window.run().and_then(|run| match &run.kind {
        Kind::Npm { package, .. } => Some(package.clone()),
        _ => None,
    });
    let text = package.zip(root).and_then(|(package, root)| {
        packages::installed::read(&root.join(package).join("package.json"))
    });
    let scripts = text
        .map(|text| super::code::scripts(&text))
        .unwrap_or_default();
    window.scripts = scripts.into_iter().map(|script| script.name).collect();
}

/// Changes the window, if it is open.
fn change(s: &mut State, change: impl FnOnce(&mut Window)) {
    if let Some(window) = &mut s.editor.parts.runs.window {
        change(window);
    }
    look_for_scripts(s);
}

fn key(s: &mut State, event: &KeyEvent) -> bool {
    let mods = event.mods;
    let is_plain = !(mods.cmd || mods.ctrl || mods.alt || mods.shift);
    match event.key {
        Key::Escape if is_plain => close(s),
        Key::Enter if is_plain || mods.cmd => accept(s),
        _ => return false,
    }
    true
}

/// The keys of the list: the arrows go over the runs.
fn key_of_the_list(s: &mut State, event: &KeyEvent, tx: &mut Tx) -> bool {
    let window = s.editor.parts.runs.window.as_ref();
    let Some((at, count)) = window.map(|it| (it.chosen.unwrap_or(0), it.all().len())) else {
        return false;
    };
    let next = match event.key {
        Key::Down => (at + 1).min(count.saturating_sub(1)),
        Key::Up => at.saturating_sub(1),
        _ => return key(s, event),
    };
    change(s, |window| window.choose(Some(next)));
    tx.scroll_into_view(row_key(next));
    true
}

/// The window over the one of the project, when it is open.
pub fn view(s: &State) -> Option<El> {
    let window = s.editor.parts.runs.window.as_ref()?;
    let look = &s.look;
    let title = t!("editor.runs.window.title").into_owned();
    let close_it = |s: &mut State, _tx: &mut Tx| close(s);
    let cross = surface::cross(
        &dialog::cross_key(CARD),
        t!("dialog.close").into_owned(),
        look,
        TxHandler::new(close_it),
    );
    let button = |key: &str, title: std::borrow::Cow<'_, str>, is_main, press: fn(&mut State)| {
        dialog::button(look, key, title.into_owned(), is_main, move |s, _| press(s))
    };
    let wrong = window.wrong();
    let words = wrong.map(|wrong| {
        text(wrong)
            .key(WRONG)
            .role("alert")
            .font(TEXT)
            .color(look.color(ColorRole::Error))
            .truncate()
            .shrink()
    });
    let buttons = row()
        .w_full()
        .gap(8.)
        .center_y()
        .children(words)
        .child(el().grow(1.))
        .child(button(
            RUN,
            t!("editor.runs.commands.run"),
            false,
            accept_and_run,
        ))
        .child(button(
            CANCEL,
            t!("editor.runs.window.cancel"),
            false,
            close,
        ))
        .child(button(APPLY, t!("editor.runs.window.apply"), false, |s| {
            apply(s);
        }))
        .child(button(OK, t!("editor.runs.window.ok"), true, accept));
    let body = row()
        .w_full()
        .grow(1.)
        .min_h(0.)
        .gap(12.)
        .child(list(window, look))
        .child(form(s, window, look));
    let card = surface::springs_in(
        surface::card(look.editor_card(), look),
        Transition::scale(0.96),
    )
    .key(CARD)
    .role("dialog")
    .label(title.clone())
    .size(SIZE.0, SIZE.1)
    .max_w_frac(0.96)
    .max_h_frac(0.96)
    .padding(16.)
    .gap(12.)
    .modal_tx(true, close_it)
    .child(
        text(title)
            .role("heading")
            .font(TextStyle::new(16., 600.))
            .color(look.text()),
    )
    .child(body)
    .child(buttons)
    .child(cross);
    Some(surface::over(LAYER, look, card))
}

/// A small button of the list.
fn small(key: String, words: String, look: &Look, press: impl Fn(&mut State) + 'static) -> El {
    row()
        .key(key)
        .role("button")
        .label(words.clone())
        .h(LINE)
        .px(8.)
        .center()
        .radius(CONTROL_RADIUS)
        .border(1., look.field_border())
        .hover(look.button_hover())
        .focusable(true)
        .press_on_return()
        .child(text(words).font(TEXT).color(look.text()).a11y_hidden())
        .on_press(move |s: &mut State, _tx: &mut Tx| press(s))
}

fn list(window: &Window, look: &Look) -> El {
    let mut rows = col()
        .key(LIST)
        .role("listbox")
        .label(t!("editor.runs.window.title").into_owned())
        .w_full()
        .grow(1.)
        .min_h(0.)
        .focusable(true)
        .no_focus_ring()
        .on_key(key_of_the_list)
        .scroll(ScrollSpec::default());
    rows = rows.autofocus();
    let is_a_template = window.edits_templates;
    for (at, run) in window.all().iter().enumerate() {
        let name = match is_a_template {
            true => kind_title(run.kind.id()),
            false => run.name.clone(),
        };
        let is_on = window.chosen == Some(at);
        let color = if run.is_temporary {
            look.muted()
        } else {
            look.text()
        };
        let detail = (!run.folder.is_empty()).then(|| {
            text(run.folder.clone())
                .font(TEXT)
                .color(look.muted())
                .truncate()
                .a11y_hidden()
        });
        rows = rows.child(
            row()
                .key(row_key(at))
                .role("option")
                .label(format!("{name}, {}", kind_title(run.kind.id())))
                .says_selected(is_on)
                .h(LINE)
                .px(8.)
                .gap(6.)
                .center_y()
                .radius(ROW_RADIUS)
                .fill(surface::row_ground(is_on, look))
                .on_press(move |s: &mut State, tx: &mut Tx| {
                    tx.focus(LIST, false);
                    change(s, |window| window.choose(Some(at)));
                })
                .child(
                    picture_of(&run.kind)
                        .element(look.dark, 16., None)
                        .a11y_hidden(),
                )
                .child(
                    text(name)
                        .font(TEXT)
                        .color(color)
                        .truncate()
                        .shrink()
                        .a11y_hidden(),
                )
                .children(detail),
        );
    }
    let kinds = KINDS.map(|kind| {
        small(
            add_key(kind),
            format!("+ {}", kind_title(kind)),
            look,
            move |s| {
                change(s, |window| {
                    if let Some(empty) = Kind::empty(kind) {
                        let name = t!("editor.runs.window.unnamed").into_owned();
                        let new = Configuration::new(name, empty);
                        window.add(window.draft.from_the_template(new));
                    }
                });
            },
        )
    });
    let copy = small(
        COPY.into(),
        t!("editor.runs.window.copy").into(),
        look,
        |s| {
            change(s, |window| {
                if let Some(run) = window.run().cloned() {
                    window.add(Configuration {
                        is_temporary: false,
                        is_of_webstorm: false,
                        ..run
                    });
                }
            });
        },
    );
    let remove = small(
        REMOVE.into(),
        t!("editor.runs.window.remove").into(),
        look,
        |s| {
            change(s, |window| {
                if let Some(at) = window.chosen {
                    let name = window.draft.all[at].name.clone();
                    window.draft.all.remove(at);
                    // Another one with the name, which is a mistake, is not taken away with it.
                    if window.draft.get(&name).is_none() {
                        window.draft.remove(&name);
                    }
                    window.choose(Some(at.min(window.draft.all.len().saturating_sub(1))));
                }
            });
        },
    );
    let moves = [(UP, "↑", -1_isize), (DOWN, "↓", 1)].map(|(key, sign, by)| {
        small(key.into(), sign.into(), look, move |s| {
            change(s, |window| {
                let Some(at) = window.chosen else {
                    return;
                };
                if let Some(to) = at
                    .checked_add_signed(by)
                    .filter(|to| *to < window.draft.all.len())
                {
                    window.draft.all.swap(at, to);
                    window.choose(Some(to));
                }
            });
        })
    });
    let words = match is_a_template {
        true => t!("editor.runs.window.back"),
        false => t!("editor.runs.window.templates"),
    };
    let templates = small(TEMPLATES.into(), words.into_owned(), look, |s| {
        change(s, Window::turn_the_templates);
    });
    let left = col()
        .w(LEFT)
        .h_full()
        .gap(8.)
        .shrink_by(0.)
        .child(scroll_bars::down(rows, look));
    if is_a_template {
        return left.child(row().w_full().child(templates));
    }
    // The files of WebStorm are not ours to remove.
    let is_removed = window.run().is_none_or(|run| !run.is_of_webstorm);
    left.child(row().w_full().flex_wrap().gap(4.).children(kinds))
        .child(
            row()
                .w_full()
                .gap(4.)
                .child(copy)
                .children(is_removed.then_some(remove))
                .children(moves),
        )
        .child(row().w_full().child(templates))
}

fn form(s: &State, window: &Window, look: &Look) -> El {
    let area = col()
        .key(FORM)
        .grow(1.)
        .h_full()
        .min_w(0.)
        .gap(8.)
        .scroll(ScrollSpec::default());
    let Some(run) = window.run() else {
        let nothing = t!("editor.runs.window.nothing").into_owned();
        return area.child(text(nothing).font(TEXT).color(look.muted()));
    };
    let note = |words: std::borrow::Cow<'_, str>| {
        text(words.into_owned())
            .key(NOTE)
            .font(TEXT)
            .color(look.muted())
    };
    let is_a_template = window.edits_templates;
    let mut area = area;
    if is_a_template {
        area = area.child(note(t!("editor.runs.window.about_templates")));
    } else if run.is_of_webstorm {
        area = area.child(note(t!("editor.runs.window.of_webstorm")));
    }
    for (at, field) in window.fields.iter().enumerate() {
        area = area.child(field_view(s, at, field, look));
        if field.name == SCRIPT && !window.scripts.is_empty() {
            area = area.child(scripts(window, field, look));
        }
    }
    let shared = dialog::check(
        look,
        SHARED,
        t!("editor.runs.window.shared").into_owned(),
        run.is_shared,
        |s, _| turn_the_chosen(s, |run| run.is_shared = !run.is_shared),
    );
    if !is_a_template {
        let is_at_start = window.draft.at_start.contains(&run.name);
        let words = t!("editor.runs.window.at_start").into_owned();
        area =
            area.child(shared)
                .child(dialog::check(look, AT_START, words, is_at_start, |s, _| {
                    change(s, Window::turn_the_start)
                }));
    }
    if !matches!(run.kind, Kind::Compound { .. } | Kind::Tests(_)) {
        area = area.child(dialog::check(
            look,
            REPEATS,
            t!("editor.runs.window.repeats").into_owned(),
            run.may_repeat,
            |s, _| turn_the_chosen(s, |run| run.may_repeat = !run.may_repeat),
        ));
    }
    let area = area.child(others(window, run, look));
    scroll_bars::down(area, look)
}

/// Changes the chosen run by a check box. What a person keeps for everybody is no temporary one.
fn turn_the_chosen(s: &mut State, turn: impl FnOnce(&mut Configuration)) {
    change(s, |window| {
        if let Some(run) = window.run_mut() {
            turn(run);
            run.is_temporary &= !run.is_shared;
        }
    });
}

/// The names of the fields: the longest one, the directory of `package.json`, is whole in it.
const NAMES_WIDTH: f32 = 180.;

fn field_view(s: &State, at: usize, field: &Field, look: &Look) -> El {
    let title = title_of(field.name);
    let is_code = !matches!(field.name, NAME | FOLDER | NAMES);
    let style = if is_code { s.code_font.style() } else { TEXT };
    let input = text_input(&field.edit, style)
        .key(field_key(field.name))
        .label(title.clone())
        .single_line()
        .grow(1.)
        .caret_color(look.color(ColorRole::Caret))
        .color(look.text())
        .on_edit_opt(move |s: &mut State| {
            let window = s.editor.parts.runs.window.as_mut()?;
            Some(&mut window.fields.get_mut(at)?.edit)
        })
        .on_input_change(|s: &mut State, _tx: &mut Tx| change(s, Window::typed))
        .on_input_key(|s: &mut State, event: &KeyEvent, _tx: &mut Tx| key(s, event));
    let name = text(title)
        .font(TEXT)
        .color(look.muted())
        .w(NAMES_WIDTH)
        .shrink_by(0.)
        .truncate()
        .a11y_hidden();
    row()
        .w_full()
        .gap(8.)
        .center_y()
        .child(name)
        .child(surface::field_box(false, look).grow(1.).child(input))
}

/// The scripts that may stand in the field above; what is typed there leaves the ones with it.
fn scripts(window: &Window, field: &Field, look: &Look) -> El {
    const MOST: usize = 12;
    let typed = field.edit.text.as_str();
    let is_whole = window.scripts.iter().any(|script| script == typed);
    let fit = window
        .scripts
        .iter()
        .filter(|script| is_whole || script.contains(typed));
    let fit = fit.take(MOST).map(|script| {
        let chosen = script.clone();
        small(script_key(script), script.clone(), look, move |s| {
            let script = chosen.clone();
            change(s, |window| {
                let field = window.fields.iter_mut().find(|field| field.name == SCRIPT);
                if let Some(field) = field {
                    field.edit = TextEdit::new(script.clone());
                }
                window.typed();
                // A run without a name of its own is called as its script.
                window.take_the_name(&script);
            });
        })
    });
    row()
        .w_full()
        .pl(NAMES_WIDTH + 8.)
        .gap(4.)
        .flex_wrap()
        .children(fit.collect::<Vec<_>>())
}

impl Window {
    fn take_the_name(&mut self, name: &str) {
        let unnamed = t!("editor.runs.window.unnamed");
        let Some(at) = self.chosen else {
            return;
        };
        if self.draft.all[at].name.starts_with(&*unnamed) {
            let name = self.draft.free_name(name);
            if let Some(field) = self.fields.iter_mut().find(|field| field.name == NAME) {
                field.edit = TextEdit::new(name);
            }
            self.typed();
        }
    }
}

/// The other runs with check boxes: the ones of a compound, or the ones that run before this one.
fn others(window: &Window, run: &Configuration, look: &Look) -> El {
    let title = match run.kind {
        Kind::Compound { .. } => t!("editor.runs.window.runs"),
        _ => t!("editor.runs.window.runs_before"),
    };
    let is_on = |name: &str| match &run.kind {
        Kind::Compound { runs } => runs.iter().any(|it| it == name),
        _ => run
            .before
            .iter()
            .any(|it| matches!(it, Step::Run(own) if own == name)),
    };
    let others = window.draft.all.iter().filter(|other| {
        // A template is no run: its name is the one of its kind.
        window.edits_templates
            || other.name != run.name
                && (is_on(&other.name) || !window.draft.is_a_circle(&run.name, &other.name))
    });
    let checks: Vec<El> = others
        .map(|other| {
            let name = other.name.clone();
            let is_on = is_on(&name);
            dialog::check(
                look,
                &other_key(&name),
                other.name.clone(),
                is_on,
                move |s, _| {
                    let name = name.clone();
                    change(s, |window| window.turn(&name));
                },
            )
        })
        .collect();
    let title = (!checks.is_empty()).then(|| {
        text(title.into_owned())
            .font(TEXT)
            .color(look.muted())
            .pt(4.)
    });
    col().gap(6.).children(title).children(checks)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RN-12: the variables as a line and back, also with the signs of the reference between them.
    #[test]
    fn r3_rn12_the_line_of_the_variables() {
        let of = |pairs: &[(&str, &str)]| -> Vec<(String, String)> {
            let pairs = pairs.iter();
            pairs
                .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
                .collect()
        };
        let all = of(&[("PORT", "3000"), ("NAME", "a \"b\" \\ c"), ("EMPTY", "")]);
        let line = line_of(&all);
        assert_eq!(line, r#"PORT=3000 NAME="a \"b\" \\ c" EMPTY="""#);
        assert_eq!(variables_of(&line), all);
        assert_eq!(
            variables_of("A=1;B='x;y' ; =2 word"),
            of(&[("A", "1"), ("B", "x;y")])
        );
    }

    /// RN-10, RN-11: every field of every kind is put where it was read.
    #[test]
    fn r3_rn10_the_fields_of_the_kinds() {
        for kind in KINDS {
            let mut run = Configuration::new("a", Kind::empty(kind).unwrap());
            let names = names_of(&run.kind);
            let value = |name: &str| match name {
                ENVIRONMENT => "A=1".to_owned(),
                NAMES => "Shop › adds".to_owned(),
                name => format!("x-{name}"),
            };
            for name in &names {
                put(&mut run, name, value(name));
            }
            for name in &names {
                assert_eq!(value_of(&run, name), value(name), "{kind}: {name}");
            }
        }
    }
}
