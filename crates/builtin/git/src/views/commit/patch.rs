//! Apply Patch in the tab Commit (G42, GT-67, docs/decisions/0196): the files of a patch with a flag each, how many
//! directories of their names are not ours, whether the patch is taken back, Apply and Cancel in the place of the commit.
//! Enter shows what the patch would do with a file; Escape is Cancel. A file that is not where the patch wants it says so.

use std::rc::Rc;

use rune::{El, Key, KeyEvent, Tx, TxHandler, col, el, row, text};
use webcyclone_plugin_api::{icons::Icon, texts::Message, themes::ColorRole};
use webcyclone_view_api::{
    Glyph, Look,
    controls::{self, Face},
};

use super::{
    AROUND_ROWS, Core,
    changes::{kind_color, kind_key, name_and_directory},
    rows::{List, Row, escaped},
};
use crate::{
    commit::{Check, Kind},
    patch::{
        APPLY_CHOSEN, CANCEL, PREVIEW,
        applying::Applying,
        parse::{PatchKind, PatchedFile},
    },
    views::parts::{BOX, Given, Picture, Tool, checkbox, flag},
};

/// The key of the list: it takes the focus of the tab.
pub const PATCH_LIST: &str = "commit-patch";
/// The keys of the flag of all the files, of the one that takes the patch back, and of the number of the directories.
pub const PATCH_ALL: &str = "commit-patch-all";
pub const REVERSED: &str = "commit-patch-reversed";
pub const STRIP: &str = "commit-patch-strip";
pub const STRIP_MORE: &str = "commit-patch-strip-more";
pub const STRIP_LESS: &str = "commit-patch-strip-less";

/// The keys of a row and of its flag, by the place of the file in the patch: a patch may have a file twice.
pub fn patch_key(index: usize) -> String {
    escaped("patch-row", &index.to_string())
}

pub fn patch_check_key(index: usize) -> String {
    escaped("patch-check", &index.to_string())
}

/// The change of a file as the lists of the window have it, for its color and its words.
fn kind_of(applying: &Applying, index: usize) -> Kind {
    match applying.kind(index) {
        PatchKind::Added => Kind::Added,
        PatchKind::Modified => Kind::Modified,
        PatchKind::Deleted => Kind::Deleted,
        PatchKind::Renamed => {
            let file = applying.files().get(index);
            let from = file.and_then(|file: &PatchedFile| {
                let (before, _) = file.paths(applying.strip(), applying.is_reversed());
                before.map(str::to_owned)
            });
            Kind::Renamed {
                from: from.unwrap_or_default(),
            }
        }
    }
}

impl Core {
    fn on_key_of_the_patch(&self, event: &KeyEvent) -> bool {
        if event.mods.cmd || event.mods.ctrl || event.mods.alt || event.mods.shift {
            return false;
        }
        let Some(applying) = self.commit.lock().patch.clone() else {
            return false;
        };
        let (at, last) = (applying.cursor(), applying.files().len().saturating_sub(1));
        let page = self.changes.page().unsigned_abs();
        let to = match &event.key {
            Key::Up => at.saturating_sub(1),
            Key::Down => at + 1,
            Key::PageUp => at.saturating_sub(page),
            Key::PageDown => at + page,
            Key::Home => 0,
            Key::End => last,
            Key::Escape => {
                self.given.borrow().run(CANCEL);
                return true;
            }
            Key::Text(sign) if sign == " " => {
                self.commit.change_the_patch(|applying| applying.toggle(at));
                return true;
            }
            Key::Enter => {
                self.given.borrow().run(PREVIEW);
                return true;
            }
            _ => return false,
        };
        self.commit.change_the_patch(|applying| applying.go_to(to));
        self.changes.show(to.min(last));
        true
    }

    /// A handler that changes what is chosen.
    fn on_the_patch(self: &Rc<Self>, change: fn(&mut Applying)) -> TxHandler {
        let core = self.clone();
        TxHandler::any(move |_tx: &mut Tx| core.commit.change_the_patch(change))
    }
}

/// A flag with its words.
fn line(
    core: &Rc<Core>,
    given: &Given,
    look: &Look,
    (key, label, check): (&'static str, String, Check),
    change: fn(&mut Applying),
) -> El {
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
        .on_press(core.on_the_patch(change));
    row().w_full().px(8.).pt(6.).child(checkbox(shown, check))
}

/// How many directories the names of the patch have before ours, with a button for one less and one more.
fn strip_line(core: &Rc<Core>, given: &Given, applying: &Applying, look: &Look) -> El {
    let words = Message::new("patch.strip").with("count", applying.strip().to_string());
    let button = |key: &'static str, title: &str, glyph: Glyph, change: fn(&mut Applying)| {
        let title = given.text(title);
        let tool = Tool {
            key,
            command: "",
            title: &title,
            picture: Picture::Glyph(glyph),
            enabled: true,
            on: None,
        };
        tool.in_low_bar(given, look, core.on_the_patch(change))
    };
    row()
        .w_full()
        .px(8.)
        .pt(6.)
        .gap(6.)
        .center_y()
        .child(
            text(given.message(&words))
                .key(STRIP)
                .role("status")
                .color(look.panel_text()),
        )
        .child(button(
            STRIP_LESS,
            "patch.strip-less",
            Glyph::Minus,
            Applying::strip_less,
        ))
        .child(button(
            STRIP_MORE,
            "patch.strip-more",
            Glyph::Forward,
            Applying::strip_more,
        ))
}

/// The tab while the files are chosen, in the element of the window.
pub(super) fn view(core: &Rc<Core>, applying: Applying, whole: El, look: &Look) -> El {
    let given = core.given.borrow().clone();
    let (chosen, total) = (applying.chosen().count(), applying.files().len());
    let count = Message::new("commit.choosing.count")
        .with("chosen", chosen.to_string())
        .with("total", total.to_string());
    let all = match chosen {
        0 => Check::Unchecked,
        chosen if chosen == total => Check::Checked,
        _ => Check::Partial,
    };
    let list = List {
        key: PATCH_LIST,
        role: "list",
        label: given.text("patch.title"),
        contexts: Vec::new(),
        place: &core.changes,
        look,
    };
    let (rows, keys_core) = (Rc::new(applying.clone()), core.clone());
    let (row_core, row_given, row_look) = (core.clone(), given.clone(), look.clone());
    let list = list.draw(
        total,
        patch_key,
        move |index, focused| {
            file(&row_core, &rows, index, &row_given, &row_look)
                .draw(&row_given, &row_look, focused)
        },
        (core.commit.signal().seen(), look.id.clone(), look.dark),
        move |event, _tx| keys_core.on_key_of_the_patch(event),
    );
    let button = |label: &str, command: &'static str, face: Face, enabled: bool| {
        let label = given.text(label);
        let press = core.clone();
        let press = TxHandler::any(move |_tx: &mut Tx| press.given.borrow().run(command));
        let button = match enabled {
            true => controls::button(command, label, face, look, press),
            false => controls::idle_button(command, label, face, look),
        };
        controls::small(button)
    };
    let reversed = match applying.is_reversed() {
        true => Check::Checked,
        false => Check::Unchecked,
    };
    let heading = text(given.text("patch.title")).role("heading");
    whole
        .child(col().w_full().px(8.).py(8.).child(heading))
        .child(line(
            core,
            &given,
            look,
            (PATCH_ALL, given.message(&count), all),
            Applying::toggle_all,
        ))
        .child(given.scroll_bar(list, false, look).my(AROUND_ROWS))
        .child(strip_line(core, &given, &applying, look))
        .child(line(
            core,
            &given,
            look,
            (REVERSED, given.text("patch.reversed"), reversed),
            Applying::toggle_reversed,
        ))
        .child(
            row()
                .w_full()
                .padding(8.)
                .gap(8.)
                .child(button("patch.apply", APPLY_CHOSEN, Face::Main, chosen > 0))
                .child(button("commit.choosing.cancel", CANCEL, Face::Plain, true))
                .child(el().grow(1.)),
        )
}

/// The row of a file: its flag, its name in the color of what happens to it, its directory, and whether it is not there.
fn file(core: &Rc<Core>, applying: &Applying, index: usize, given: &Given, look: &Look) -> Row {
    let check = match applying.is_chosen(index) {
        true => Check::Checked,
        false => Check::Unchecked,
    };
    let path = applying.path(index).to_owned();
    let (name, directory) = name_and_directory(&path);
    let kind = kind_of(applying, index);
    let missing = (!applying.fits(index)).then(|| {
        given.text(match kind {
            Kind::Added => "patch.there-already",
            _ => "patch.not-there",
        })
    });
    let toggles = core.clone();
    let flag = flag(given, check, true, BOX, look);
    let flag = checkbox(flag, check)
        .key(patch_check_key(index))
        .label(name.clone())
        .keyboard_focus_only()
        .tab_index(-1)
        .on_press(TxHandler::any(move |_tx: &mut Tx| {
            toggles.commit.change_the_patch(|applying| {
                applying.go_to(index);
                applying.toggle(index);
            });
        }));
    let directory = (!directory.is_empty()).then(|| directory.to_owned());
    let words = [Some(given.text(kind_key(&kind))), missing.clone()];
    let spoken: Vec<String> = words
        .into_iter()
        .chain([directory.clone()])
        .flatten()
        .collect();
    let detail: Vec<String> = [missing.clone(), directory].into_iter().flatten().collect();
    Row {
        spoken: name.clone(),
        description: Some(spoken.join(", ")),
        flag: Some(flag),
        icon: Some(Icon::File(path.clone())),
        label: name,
        color: match missing {
            Some(_) => look.color(ColorRole::Error),
            None => kind_color(&kind, look),
        },
        detail: (!detail.is_empty()).then(|| detail.join(" · ")),
        selected: applying.cursor() == index,
        ..Row::default()
    }
}
