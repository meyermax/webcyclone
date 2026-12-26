//! The drawing of the window Push Commits (G24, docs/decisions/0199).
//!
//! Keys in the commits: Up and Down, Page Up and Page Down, Home and End; Right and Enter go to the files, Left to the
//! repositories when there are several: Space there says whether one goes. In the files the same keys move, Left goes back to the commits, Enter and a double click show the difference.

use std::rc::Rc;

use rune::{
    El, Key, KeyEvent, KeyHandler, TextEdit, TextStyle, Tx, TxHandler, col, el, row, text,
    text_input,
};
use webcyclone_plugin_api::{
    icons::{ActionIcon, Icon},
    texts::Message,
    themes::ColorRole,
};
use webcyclone_view_api::{
    Glyph, Look, MenuLine, UI_TEXT_SIZE,
    controls::{self, Face},
};

use super::{
    super::{
        parts::{BOX, Given, bar_height, checkbox, flag, of_change, small},
        rows::{Form, List, Row},
    },
    Core,
    model::{Model, Naming, short},
};
use crate::{
    commit::Check,
    log::ObjectId,
    push::{
        Goes, Plan,
        commands::{CANCEL, CHOOSE_TARGET, EDIT_TARGET, NAMING, PUSH_COMMITS},
        force::FORCE,
    },
};

/// The key of the whole window.
pub(super) const ROOT: &str = "git-push";
/// The line of the target, its parts and the mark of a branch that the remote does not have.
pub const TARGET: &str = "git-push-target";
pub const BRANCH: &str = "git-push-branch";
pub const REMOTE: &str = "git-push-remote";
/// The name of the branch of the remote: a button, or the field while it is changed.
pub const NAME: &str = "git-push-name";
pub const NEW: &str = "git-push-new";
pub const UPSTREAM: &str = "git-push-upstream";
/// The repositories, while there are several.
pub const REPOSITORIES: &str = "git-push-repositories";
/// The two lists: they take the focus.
pub const COMMITS: &str = "git-push-commits";
pub const FILES: &str = "git-push-files";
/// What is at the bottom.
pub const STATUS: &str = "git-push-status";
pub const PUSH_BUTTON: &str = "git-push-push";
/// The arrow beside it.
pub const MORE_BUTTON: &str = "git-push-more";
pub const CANCEL_BUTTON: &str = "git-push-cancel";

/// The key of a row of the commits; the first one is all of them.
pub fn commit_key(row: usize) -> String {
    format!("git-push-commit-{row}")
}

/// The key of the row of a repository: 0 is the one of the window; and of its flag.
pub fn repository_key(at: usize) -> String {
    format!("git-push-repository-{at}")
}

pub fn repository_flag_key(at: usize) -> String {
    format!("git-push-repository-flag-{at}")
}

pub fn file_key(row: usize) -> String {
    format!("git-push-file-{row}")
}

/// The height of the line of the target and of the one of the buttons.
const BAR: f32 = 40.;
const NAME_HEIGHT: f32 = 24.;
const NAME_WIDTH: f32 = 240.;
/// So many repositories are in sight at once, and the room around them.
const REPOSITORIES_IN_SIGHT: usize = 5;
const AROUND_REPOSITORIES: f32 = 4.;

/// The rows of both lists: nothing in them expands.
const LINE: Form = Form {
    height: 24.,
    margin: 6.,
    radius: 6.,
    padding: 8.,
    indent: 14.,
    arrow: 0.,
    picture: 16.,
    gap: 6.,
};

pub(super) fn view(core: &Rc<Core>, name: &TextEdit, look: &Look) -> El {
    let given = &core.given.borrow();
    let lists = row()
        .w_full()
        .grow(1.)
        .min_h(0.)
        .child(half(commits(core, given, look)))
        .child(half(files(core, given, look)).border_sides([0., 0., 0., 1.], look.border()));
    col()
        .key(ROOT)
        .role("region")
        .label(given.text("push.title"))
        .w_full()
        .h_full()
        .min_h(0.)
        .font(TextStyle::new(UI_TEXT_SIZE, 400.))
        .color(look.text())
        .child(target(core, given, name, look))
        .children(repositories(core, given, look))
        .child(lists)
        .child(bottom(core, given, look))
}

fn half(list: El) -> El {
    col()
        .w(0.)
        .grow(1.)
        .min_w(0.)
        .h_full()
        .min_h(0.)
        .child(list)
}

/// `main → origin : main`, whether the branch is new there, and whether it becomes the upstream.
fn target(core: &Rc<Core>, given: &Given, name: &TextEdit, look: &Look) -> El {
    let model = core.model.borrow();
    let line = row()
        .key(TARGET)
        .w_full()
        .h(bar_height(look, BAR))
        .shrink_by(0.)
        .px(12.)
        .gap(6.)
        .center_y()
        .border_sides([0., 0., 1., 0.], look.border());
    let Some(plan) = model.shown_plan() else {
        return line;
    };
    let branch = Icon::Action(ActionIcon::Branch);
    let branch = given.icon(&branch, look, Some(look.muted()));
    let own = match plan.up_to() {
        Some(commit) => given.message(
            &Message::new("push.up-to")
                .with("branch", plan.branch.as_str())
                .with("commit", short_id(commit)),
        ),
        None => plan.branch.clone(),
    };
    let own = text(own).key(BRANCH).truncate();
    let mut line = line
        .child(branch.shrink_by(0.).a11y_hidden())
        .child(own.min_w(0.).shrink());
    let Some(goes) = &plan.goes else {
        return line;
    };
    let sign = |sign: &str| {
        let sign = text(sign.to_owned()).color(look.muted());
        sign.shrink_by(0.).a11y_hidden()
    };
    // The target of another repository is where Push goes by itself.
    if model.shown > 0 {
        let there = text(goes.target.shown.clone())
            .truncate()
            .min_w(0.)
            .shrink();
        return line.child(sign("→")).child(there);
    }
    let remote = goes.target.remote.clone();
    let remote = link(core, given, look, (REMOTE, remote), CHOOSE_TARGET);
    line = line.child(sign("→")).child(remote);
    if goes.target.as_configured {
        return line;
    }
    line = line.child(sign(":")).child(match &model.editing {
        Some(naming) => field(core, given, naming, name, look),
        None => link(core, given, look, (NAME, short(goes).into()), EDIT_TARGET),
    });
    if goes.is_new && model.editing.is_none() {
        let color = look.color(ColorRole::Success);
        let new = small(given.text("push.new"), color).key(NEW);
        let new = new.px(4.).radius(4.).fill(color.alpha(0.12));
        line = line.child(new.shrink_by(0.));
    }
    line = line.child(el().grow(1.));
    match model.makes_upstream() {
        Some(on) => line.child(upstream(core, given, on, look)),
        None => line,
    }
}

/// A part of the target that is changed by a click.
fn link(
    core: &Rc<Core>,
    given: &Given,
    look: &Look,
    (key, label): (&'static str, String),
    command: &'static str,
) -> El {
    let title = given.text(match command {
        EDIT_TARGET => "commands.push-edit-target",
        _ => "commands.push-choose-target",
    });
    let shown = text(label.clone()).color(look.accent()).truncate();
    row()
        .key(key)
        .role("button")
        .label(label)
        .description(title.clone())
        .help(given.tooltip(&title, command))
        .h(NAME_HEIGHT)
        .px(4.)
        .radius(4.)
        .center_y()
        .min_w(0.)
        .shrink()
        .focusable(true)
        .keyboard_focus_only()
        .press_on_return()
        .hover(look.hover())
        .child(shown.min_w(0.).shrink().a11y_hidden())
        .on_press(core.command(command))
}

/// The name of the branch of the remote while the person changes it: Enter takes it, Escape leaves the one that was.
fn field(core: &Rc<Core>, given: &Given, naming: &Naming, name: &TextEdit, look: &Look) -> El {
    let input = text_input(name, TextStyle::new(UI_TEXT_SIZE, 400.))
        .key(NAME)
        .label(given.text("push.name"))
        .single_line()
        .color(look.text());
    let input = match &given.host {
        Some(host) => host.field(NAME, input),
        None => input,
    };
    let keys = core.clone();
    let on_key = move |event: &KeyEvent, _tx: &mut Tx| {
        match event.key {
            Key::Enter => keys.finish_the_name(),
            Key::Escape => keys.leave_the_name(),
            _ => return false,
        }
        true
    };
    let input = input.on_input_key_handler(KeyHandler::any(on_key));
    let border = match naming.is_wrong {
        true => look.color(ColorRole::Error),
        false => look.accent(),
    };
    row()
        .key("git-push-name-place")
        // Escape and the keys of Push are of the name here.
        .key_context(NAMING)
        .w(NAME_WIDTH)
        .min_w(0.)
        .shrink()
        .h(NAME_HEIGHT)
        .px(6.)
        .center_y()
        .radius(controls::RADIUS)
        .fill(look.field())
        .border(1., border)
        .child(input.grow(1.).min_w(0.))
}

fn upstream(core: &Rc<Core>, given: &Given, on: bool, look: &Look) -> El {
    let check = match on {
        true => Check::Checked,
        false => Check::Unchecked,
    };
    let label = given.text("push.set-upstream");
    let toggle = core.clone();
    checkbox(row().key(UPSTREAM), check)
        .label(label.clone())
        .help(given.text("push.set-upstream-help"))
        .shrink_by(0.)
        .gap(6.)
        .center_y()
        .focusable(true)
        .keyboard_focus_only()
        .child(flag(given, check, true, BOX, look).a11y_hidden())
        .child(text(label).nowrap().a11y_hidden())
        .on_press(TxHandler::any(move |_tx: &mut Tx| {
            toggle.model.borrow_mut().toggle_upstream();
        }))
}

/// The repositories with something to push, while there are several: a press shows the commits of one, and its flag says
/// whether they go.
fn repositories(core: &Rc<Core>, given: &Given, look: &Look) -> Option<El> {
    let model = core.model.borrow();
    if model.beside.is_empty() {
        return None;
    }
    let first = model.first();
    let count = model.beside.len() + 1 - first;
    let list = List {
        key: REPOSITORIES,
        role: "tree",
        label: given.text("repositories.to-push"),
        contexts: Vec::new(),
        place: &core.repositories,
        look,
    };
    let (rows, row_given, row_look) = (core.clone(), given.clone(), look.clone());
    let keys = core.clone();
    let list = list.draw(
        count,
        move |index| repository_key(index + first),
        move |index, focused| repository(&rows, index + first, focused, &row_given, &row_look),
        (model.version, look.id.clone(), look.dark),
        move |event, tx| key_in_the_repositories(&keys, event, tx),
    );
    let height = count.min(REPOSITORIES_IN_SIGHT) as f32 * LINE.height;
    let place = col()
        .key("git-push-repositories-place")
        .w_full()
        .h(height + 2. * AROUND_REPOSITORIES)
        .shrink_by(0.)
        .py(AROUND_REPOSITORIES)
        .border_sides([0., 0., 1., 0.], look.border());
    Some(place.child(given.scroll_bar(list, false, look)))
}

fn repository(core: &Rc<Core>, at: usize, focused: bool, given: &Given, look: &Look) -> El {
    let model = core.model.borrow();
    let Some(plan) = model.of(at) else {
        return row();
    };
    let way = match &plan.goes {
        Some(goes) => format!("{} → {}", plan.branch, goes.target.shown),
        None => plan.branch.clone(),
    };
    let check = match model.sends(at) {
        true => Check::Checked,
        false => Check::Unchecked,
    };
    let can = plan.can_push();
    let mark = checkbox(flag(given, check, can, BOX, look), check)
        .key(repository_flag_key(at))
        .label(given.text("repositories.goes"));
    let toggle = core.clone();
    // The press leaves the focus in the list: Space goes on to act on the selected row.
    let mark = match can {
        true => mark
            .keyboard_focus_only()
            .tab_index(-1)
            .on_press(TxHandler::any(move |_tx: &mut Tx| {
                toggle.model.borrow_mut().toggle(at);
            })),
        false => mark.disabled(true),
    };
    let drawn = Row {
        form: &LINE,
        flag: Some(mark),
        label: plan.name(),
        spoken: plan.name(),
        description: Some(format!("{way}. {}", given.message(&count_message(plan)))),
        color: look.text(),
        counts: Some(count_of(plan)),
        detail: Some(way),
        selected: model.shown == at,
        ..Row::default()
    };
    let press = core.clone();
    drawn
        .draw(given, look, focused)
        .on_press(TxHandler::any(move |tx: &mut Tx| {
            press.show_repository(at);
            tx.focus(REPOSITORIES, false);
        }))
}

fn key_in_the_repositories(core: &Core, event: &KeyEvent, tx: &mut Tx) -> bool {
    if event.mods.cmd || event.mods.ctrl || event.mods.alt || event.mods.shift {
        return false;
    }
    let shown = core.model.borrow().shown;
    match &event.key {
        Key::Up => core.show_repository(shown.saturating_sub(1)),
        Key::Down => core.show_repository(shown + 1),
        Key::Home => core.show_repository(0),
        Key::End => core.show_repository(usize::MAX),
        Key::Right | Key::Enter => tx.focus(COMMITS, false),
        Key::Text(text) if text == " " => {
            let mut model = core.model.borrow_mut();
            if model.of(shown).is_some_and(Plan::can_push) {
                model.toggle(shown);
            }
        }
        _ => return false,
    }
    true
}

/// All the commits and each of them, or the words in their place.
fn commits(core: &Rc<Core>, given: &Given, look: &Look) -> El {
    let model = core.model.borrow();
    let list = List {
        key: COMMITS,
        role: "tree",
        label: given.text("push.commits"),
        contexts: Vec::new(),
        place: &core.commits,
        look,
    };
    let keys = core.clone();
    let on_key = move |event: &KeyEvent, tx: &mut Tx| key_in_the_commits(&keys, event, tx);
    let count = model.rows();
    let list = match count {
        0 => {
            let (role, words, _) = status(&model, given);
            let words = text(words).key(format!("{COMMITS}-empty")).role(role);
            list.around(words.color(look.muted()).wrap().padding(16.), on_key)
        }
        _ => {
            let (rows, row_given, row_look) = (core.clone(), given.clone(), look.clone());
            list.draw(
                count,
                commit_key,
                move |index, focused| commit(&rows, index, focused, &row_given, &row_look),
                (model.version, look.id.clone(), look.dark),
                on_key,
            )
        }
    };
    given.scroll_bar(list, false, look)
}

fn commit(core: &Rc<Core>, index: usize, focused: bool, given: &Given, look: &Look) -> El {
    let model = core.model.borrow();
    let Some(plan) = model.shown_plan() else {
        return row();
    };
    let mut drawn = Row {
        form: &LINE,
        color: look.text(),
        selected: model.row == index,
        ..Row::default()
    };
    match index.checked_sub(1) {
        None => {
            drawn.label = given.text("push.all-commits");
            drawn.counts = Some(count_of(plan));
            drawn.spoken = given.message(&count_message(plan));
        }
        Some(at) => {
            let Some(commit) = plan.commits.get(at) else {
                return row();
            };
            let id = commit.id.to_hex_with_len(8).to_string();
            let spoken = Message::new("push.commit")
                .with("subject", commit.subject.as_str())
                .with("author", commit.author.as_str());
            drawn.depth = 1;
            drawn.label = commit.subject.clone();
            drawn.spoken = given.message(&spoken);
            drawn.description = Some(id.clone());
            drawn.time = Some(format!("{}  {id}", commit.author));
        }
    }
    let press = core.clone();
    drawn
        .draw(given, look, focused)
        .on_press(TxHandler::any(move |tx: &mut Tx| {
            press.select(index);
            tx.focus(COMMITS, false);
        }))
}

fn key_in_the_commits(core: &Core, event: &KeyEvent, tx: &mut Tx) -> bool {
    if event.mods.cmd || event.mods.ctrl || event.mods.alt || event.mods.shift {
        return false;
    }
    let page = core.commits.page();
    let row = core.model.borrow().row;
    match &event.key {
        Key::Up => core.select(row.saturating_sub(1)),
        Key::Down => core.select(row + 1),
        Key::PageUp => core.select(row.saturating_add_signed(-page)),
        Key::PageDown => core.select(row.saturating_add_signed(page)),
        Key::Home => core.select(0),
        Key::End => core.select(usize::MAX),
        Key::Right | Key::Enter => tx.focus(FILES, false),
        Key::Left if !core.model.borrow().beside.is_empty() => tx.focus(REPOSITORIES, false),
        _ => return false,
    }
    true
}

/// The files of the selected row, or the words in their place.
fn files(core: &Rc<Core>, given: &Given, look: &Look) -> El {
    let model = core.model.borrow();
    let list = List {
        key: FILES,
        role: "tree",
        label: given.text("push.files"),
        contexts: Vec::new(),
        place: &core.files,
        look,
    };
    let keys = core.clone();
    let on_key = move |event: &KeyEvent, tx: &mut Tx| key_in_the_files(&keys, event, tx);
    let words = match &model.files.read {
        _ if model.rows() == 0 => Some(("status", String::new())),
        None => Some(("status", given.text("push.reading-files"))),
        Some(Err(reason)) => {
            let failed = Message::new("push.files-failed").with("reason", reason.as_str());
            Some(("alert", given.message(&failed)))
        }
        Some(Ok(files)) if files.is_empty() => Some(("status", given.text("push.no-files"))),
        Some(Ok(_)) => None,
    };
    let list = match words {
        Some((role, words)) => {
            let words = text(words).key(format!("{FILES}-empty")).role(role);
            list.around(words.color(look.muted()).wrap().padding(16.), on_key)
        }
        None => {
            let (rows, row_given, row_look) = (core.clone(), given.clone(), look.clone());
            list.draw(
                model.shown_files().len(),
                file_key,
                move |index, focused| file(&rows, index, focused, &row_given, &row_look),
                (model.version, look.id.clone(), look.dark),
                on_key,
            )
        }
    };
    given.scroll_bar(list, false, look)
}

fn file(core: &Rc<Core>, index: usize, focused: bool, given: &Given, look: &Look) -> El {
    let model = core.model.borrow();
    let Some(changed) = model.shown_files().get(index) else {
        return row();
    };
    let (directory, name) = match changed.path.rsplit_once('/') {
        Some((directory, name)) => (Some(directory.to_owned()), name),
        None => (None, changed.path.as_str()),
    };
    let (role, spoken) = of_change(changed.kind);
    let renamed = changed.old_path.as_ref().map(|old| {
        let from = Message::new("log.renamed-from").with("path", old.as_str());
        given.message(&from)
    });
    let drawn = Row {
        form: &LINE,
        label: name.to_owned(),
        spoken: given.message(&Message::new(spoken).with("name", name)),
        description: Some(changed.path.clone()),
        icon: Some(Icon::File(changed.path.clone())),
        color: look.color(role),
        detail: renamed.or(directory),
        selected: model.files.selected == index,
        ..Row::default()
    };
    let press = core.clone();
    drawn
        .draw(given, look, focused)
        .on_press(TxHandler::any(move |tx: &mut Tx| {
            press.model.borrow_mut().select_file(index);
            tx.focus(FILES, false);
            if tx.press_clicks() == 2 {
                press.show_diff();
            }
        }))
}

fn key_in_the_files(core: &Core, event: &KeyEvent, tx: &mut Tx) -> bool {
    if event.mods.cmd || event.mods.ctrl || event.mods.alt || event.mods.shift {
        return false;
    }
    let page = core.files.page();
    let mut model = core.model.borrow_mut();
    match &event.key {
        Key::Up => model.move_file(-1),
        Key::Down => model.move_file(1),
        Key::PageUp => model.move_file(-page),
        Key::PageDown => model.move_file(page),
        Key::Home => model.select_file(0),
        Key::End => model.select_file(usize::MAX),
        Key::Left => tx.focus(COMMITS, false),
        Key::Enter => {
            drop(model);
            core.show_diff();
            return true;
        }
        _ => return false,
    }
    core.files.show(model.files.selected);
    true
}

/// What goes or why it does not, Cancel and Push.
fn bottom(core: &Rc<Core>, given: &Given, look: &Look) -> El {
    let model = core.model.borrow();
    let (role, mut words, is_wrong) = status(&model, given);
    // Of several repositories: what goes from all of them.
    if !model.beside.is_empty() && !is_wrong {
        words = given.message(&match model.total() {
            (_, 0, _) => Message::new("push.none-chosen"),
            (commits, repositories, more) => {
                let more = if more { "+" } else { "" };
                Message::new("push.count-of-several")
                    .with("count", format!("{commits}{more}"))
                    .with("repositories", repositories.to_string())
            }
        });
    }
    let color = match is_wrong {
        true => look.color(ColorRole::Error),
        false => look.muted(),
    };
    let status = text(words.clone()).key(STATUS).role(role).help(words);
    let status = status.color(color).truncate().min_w(0.).shrink();
    let push = given.text("commands.push-commits");
    let tooltip = given.tooltip(&push, PUSH_COMMITS);
    let push = match !model.orders().is_empty() || model.editing.is_some() {
        true => {
            let pressed = core.command(PUSH_COMMITS);
            controls::button(PUSH_BUTTON, push, Face::Main, look, pressed)
        }
        false => controls::idle_button(PUSH_BUTTON, push, Face::Main, look),
    };
    let cancel = given.text("commands.push-cancel");
    let cancel_tooltip = given.tooltip(&cancel, CANCEL);
    let cancel = controls::button(
        CANCEL_BUTTON,
        cancel,
        Face::Plain,
        look,
        core.command(CANCEL),
    );
    row()
        .key("git-push-bottom")
        .w_full()
        .h(bar_height(look, BAR))
        .shrink_by(0.)
        .px(12.)
        .gap(8.)
        .center_y()
        .border_sides([1., 0., 0., 0.], look.border())
        .child(status)
        .child(el().grow(1.))
        .child(
            controls::small(cancel)
                .keyboard_focus_only()
                .help(cancel_tooltip)
                .shrink_by(0.),
        )
        .child(
            row()
                .shrink_by(0.)
                .gap(1.)
                .child(controls::small(push).keyboard_focus_only().help(tooltip))
                .child(more(core, given, look)),
        )
}

/// The arrow beside Push: the menu with Force Push.
fn more(core: &Rc<Core>, given: &Given, look: &Look) -> El {
    let title = given.text("push.more");
    let open = core.clone();
    let press = TxHandler::any(move |tx: &mut Tx| {
        if !tx.focus_within(ROOT) {
            tx.focus(COMMITS, false);
        }
        let given = open.given.borrow();
        let line = MenuLine::Item {
            command: FORCE.to_owned(),
            title: given.text("commands.push-force"),
            available: open.model.borrow().may_force(),
        };
        match (tx.press_point(), &given.host) {
            // The left edge of the button, and the height of the press.
            (Some(at), Some(host)) => host.open_menu((at.window_x - at.x, at.window_y), vec![line]),
            // The keyboard has no place for a menu, and the menu has one line.
            _ => given.run(FORCE),
        }
    });
    row()
        .key(MORE_BUTTON)
        .role("button")
        .label(title.clone())
        .help(title)
        .size(20., 24.)
        .center()
        .radius(controls::RADIUS)
        .fill(look.accent())
        .hover_fill(look.accent().alpha(0.9))
        .focusable(true)
        .keyboard_focus_only()
        .press_on_return()
        .child(
            given
                .glyph(Glyph::Expanded, look, Some(look.on_accent()))
                .a11y_hidden(),
        )
        .on_press(press)
}

/// The words at the bottom: their role, and whether something is wrong.
fn status(model: &Model, given: &Given) -> (&'static str, String, bool) {
    if model.editing.as_ref().is_some_and(|naming| naming.is_wrong) {
        return ("alert", given.text("push.wrong-name"), true);
    }
    let plan = match (model.shown_plan(), &model.plan) {
        (Some(plan), _) => plan,
        (None, Some(Err(reason))) => {
            let failed = Message::new("push.failed").with("reason", reason.as_str());
            return ("alert", given.message(&failed), true);
        }
        (None, _) => return ("status", given.text("push.reading"), false),
    };
    let Some(goes) = &plan.goes else {
        return ("alert", given.text("push.no-remote"), true);
    };
    if goes.behind > 0 {
        return ("alert", given.message(&behind(plan, goes)), true);
    }
    let message = match goes {
        goes if goes.target.as_configured && plan.stays.is_some() => {
            Message::new("push.up-to-configured").with("remote", goes.target.remote.as_str())
        }
        goes if goes.target.as_configured => {
            Message::new("push.as-configured").with("remote", goes.target.remote.as_str())
        }
        _ if !plan.commits.is_empty() => count_message(plan),
        goes if goes.is_new => {
            Message::new("push.only-the-branch").with("target", goes.target.shown.as_str())
        }
        goes => {
            let target = goes.target.shown.as_str();
            match plan.up_to() {
                Some(commit) => Message::new("push.nothing-up-to").with("commit", short_id(commit)),
                None => Message::new("push.nothing").with("branch", plan.branch.as_str()),
            }
            .with("target", target)
        }
    };
    ("status", given.message(&message), false)
}

/// The server has commits that the branch does not: it refuses the push.
fn behind(plan: &Plan, goes: &Goes) -> Message {
    Message::new("push.behind")
        .with("target", goes.target.shown.as_str())
        .with("branch", plan.branch.as_str())
        .with("count", goes.behind.to_string())
}

fn count_message(plan: &Plan) -> Message {
    match plan.stays {
        Some(stays) if stays > 0 => Message::new("push.count-up-to")
            .with("count", count_of(plan))
            .with("stays", stays.to_string()),
        _ => Message::new("push.count").with("count", count_of(plan)),
    }
}

fn short_id(commit: ObjectId) -> String {
    commit.to_hex_with_len(8).to_string()
}

/// `3`, or `1000+` when there are more than the window lists.
fn count_of(plan: &Plan) -> String {
    let more = if plan.more { "+" } else { "" };
    format!("{}{more}", plan.commits.len())
}
