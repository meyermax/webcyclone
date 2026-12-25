//! Rollback Changes in the tab Commit (G38, GT-33, docs/decisions/0196): the files with a flag each, Delete Local Copies of
//! Added Files, Rollback and Cancel in the place of the commit. Enter shows the difference of a file and loses nothing;
//! Escape is Cancel.

use std::rc::Rc;

use rune::{El, Key, KeyEvent, Tx, TxHandler, col, el, row, text};
use webcyclone_plugin_api::{icons::Icon, texts::Message, themes::ColorRole};
use webcyclone_view_api::{
    Look,
    controls::{self, Face},
};

use super::{
    AROUND_ROWS, Core,
    changes::{kind_color, kind_key, name_and_directory},
    rows::{List, Row, escaped},
};
use crate::{
    commit::{
        Check,
        choosing::{CANCEL_ROLLBACK, Choosing, ROLL_BACK_CHOSEN},
    },
    diff::DiffKey,
    views::parts::{BOX, Given, checkbox, flag, small},
};

/// The key of the list: it takes the focus of the tab.
pub const ROLLBACK_LIST: &str = "commit-rollback";
/// The keys of the flag of all the files, and of the one that deletes.
pub const ALL: &str = "commit-rollback-all";
pub const DELETES: &str = "commit-rollback-deletes";

/// The key of a row and of its flag, by the path of the project.
pub fn rollback_key(path: &str) -> String {
    escaped("rollback-row", path)
}

pub fn rollback_check_key(path: &str) -> String {
    escaped("rollback-check", path)
}

impl Core {
    fn on_key_of_the_rollback(&self, event: &KeyEvent) -> bool {
        if event.mods.cmd || event.mods.ctrl || event.mods.alt || event.mods.shift {
            return false;
        }
        let Some(choosing) = self.commit.lock().rollback.clone() else {
            return false;
        };
        let (at, last) = (
            choosing.cursor(),
            choosing.changes().len().saturating_sub(1),
        );
        let page = self.changes.page().unsigned_abs();
        let to = match &event.key {
            Key::Up => at.saturating_sub(1),
            Key::Down => at + 1,
            Key::PageUp => at.saturating_sub(page),
            Key::PageDown => at + page,
            Key::Home => 0,
            Key::End => last,
            Key::Escape => {
                self.given.borrow().run(CANCEL_ROLLBACK);
                return true;
            }
            Key::Text(sign) if sign == " " => {
                self.commit
                    .change_the_rollback(|choosing| choosing.toggle(at));
                return true;
            }
            Key::Enter => {
                if let Some(change) = choosing.changes().get(at) {
                    self.source
                        .show_difference(&DiffKey::for_commit(change.in_project.clone()));
                }
                return true;
            }
            _ => return false,
        };
        self.commit
            .change_the_rollback(|choosing| choosing.go_to(to));
        self.changes.show(to.min(last));
        true
    }
}

/// A flag with its words, for all the files or for the ones that git leaves.
fn line(
    core: &Rc<Core>,
    given: &Given,
    look: &Look,
    (key, label, check): (&'static str, String, Check),
    change: fn(&mut Choosing),
) -> El {
    let core = core.clone();
    let shown = row()
        .key(key)
        .label(label.clone())
        .gap(6.)
        .center_y()
        .focusable(true)
        .keyboard_focus_only()
        .preserve_focus_on_press(true)
        .child(flag(given, check, true, BOX, look).a11y_hidden())
        .child(text(label).color(look.panel_text()).a11y_hidden())
        .on_press(TxHandler::any(move |_tx: &mut Tx| {
            core.commit.change_the_rollback(change);
        }));
    row().w_full().px(8.).pt(6.).child(checkbox(shown, check))
}

/// The tab while the files are chosen, in the element of the window.
pub(super) fn view(core: &Rc<Core>, choosing: Choosing, whole: El, look: &Look) -> El {
    let given = core.given.borrow().clone();
    let (chosen, total) = (choosing.chosen().count(), choosing.changes().len());
    let count = Message::new("commit.choosing.count")
        .with("chosen", chosen.to_string())
        .with("total", total.to_string());
    let all = match chosen {
        0 => Check::Unchecked,
        chosen if chosen == total => Check::Checked,
        _ => Check::Partial,
    };
    let list = List {
        key: ROLLBACK_LIST,
        role: "list",
        label: given.text("commit.choosing.title"),
        contexts: Vec::new(),
        place: &core.changes,
        look,
    };
    let (rows, keys_core) = (Rc::new(choosing.clone()), core.clone());
    let keys = rows.clone();
    let (row_core, row_given, row_look) = (core.clone(), given.clone(), look.clone());
    let list = list.draw(
        total,
        move |index| rollback_key(&keys.changes()[index].in_project),
        move |index, focused| {
            file(&row_core, &rows, index, &row_given, &row_look)
                .draw(&row_given, &row_look, focused)
        },
        (core.commit.signal().seen(), look.id.clone(), look.dark),
        move |event, _tx| keys_core.on_key_of_the_rollback(event),
    );
    let button = |label: &str, command: &'static str, face: Face, enabled: bool| {
        let label = given.text(label);
        let press = core.clone();
        let button = match enabled {
            true => controls::button(
                command,
                label,
                face,
                look,
                TxHandler::any(move |_tx: &mut Tx| press.given.borrow().run(command)),
            ),
            false => controls::idle_button(command, label, face, look),
        };
        controls::small(button)
    };
    let mut whole = whole
        .child(
            col()
                .w_full()
                .px(8.)
                .py(8.)
                .gap(4.)
                .child(text(given.text("commit.choosing.title")).role("heading"))
                .child(
                    small(
                        given.text("commit.choosing.what-is-lost"),
                        look.color(ColorRole::Warning),
                    )
                    .wrap(),
                ),
        )
        .child(line(
            core,
            &given,
            look,
            (ALL, given.message(&count), all),
            Choosing::toggle_all,
        ))
        .child(given.scroll_bar(list, false, look).my(AROUND_ROWS));
    if choosing.has_added() {
        let deletes = match choosing.deletes_added() {
            true => Check::Checked,
            false => Check::Unchecked,
        };
        let label = given.text("commit.choosing.delete-added");
        whole = whole.child(line(
            core,
            &given,
            look,
            (DELETES, label, deletes),
            Choosing::toggle_deletes_added,
        ));
    }
    whole.child(
        row()
            .w_full()
            .padding(8.)
            .gap(8.)
            .child(button(
                "commit.rollback-button",
                ROLL_BACK_CHOSEN,
                Face::Main,
                chosen > 0,
            ))
            .child(button(
                "commit.choosing.cancel",
                CANCEL_ROLLBACK,
                Face::Plain,
                true,
            ))
            .child(el().grow(1.)),
    )
}

/// The row of a file: its flag, its name in the color of what happened to it, its directory.
fn file(core: &Rc<Core>, choosing: &Choosing, index: usize, given: &Given, look: &Look) -> Row {
    let change = &choosing.changes()[index];
    let check = match choosing.is_chosen(change) {
        true => Check::Checked,
        false => Check::Unchecked,
    };
    let (name, directory) = name_and_directory(&change.in_project);
    let kind = given.text(kind_key(&change.kind));
    let toggles = core.clone();
    let flag = flag(given, check, true, BOX, look);
    let flag = checkbox(flag, check)
        .key(rollback_check_key(&change.in_project))
        .label(name.clone())
        .keyboard_focus_only()
        .tab_index(-1)
        .on_press(TxHandler::any(move |_tx: &mut Tx| {
            toggles.commit.change_the_rollback(|choosing| {
                choosing.go_to(index);
                choosing.toggle(index);
            });
        }));
    Row {
        spoken: name.clone(),
        description: Some(match directory.is_empty() {
            true => kind,
            false => format!("{kind}, {directory}"),
        }),
        flag: Some(flag),
        icon: Some(Icon::File(change.in_project.clone())),
        label: name,
        color: kind_color(&change.kind, look),
        detail: (!directory.is_empty()).then(|| directory.to_owned()),
        selected: choosing.cursor() == index,
        ..Row::default()
    }
}
