//! The Switcher (UI-3): the open files, the current one first and the one before it highlighted. The keys that opened it
//! go to the next file, with Shift to the one before; letting Ctrl go opens the highlighted one.

use rune::{Mods, Tx};

use crate::{
    editor::history,
    palettes::{self, Kind},
    window::State,
};

/// What a palette is when it is the Switcher.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Switcher {
    /// Ctrl is held down: letting it go opens the highlighted file.
    held: bool,
}

/// Opens the Switcher; the one that is open highlights the next file. With Shift held (Ctrl+Shift+Tab) it goes the other
/// way: it opens with the last file highlighted and goes up.
pub fn open(s: &mut State, tx: &mut Tx) {
    let mods = tx.mods();
    let by = if mods.shift { -1 } else { 1 };
    if !palettes::is_open(s, Kind::Switcher) {
        let files = history::open_files(&mut s.editor);
        palettes::open_files(s, Kind::Switcher, files, tx);
        if let Some(palette) = &mut s.palettes.open {
            palette.switcher = Switcher { held: mods.ctrl };
        }
    }
    // From the current file, which is the first one, to the one before it or around the end to the last one.
    if let Some(palette) = &mut s.palettes.open {
        palettes::move_selection(palette, by, tx);
    }
}

/// The modifier keys changed (`App::on_modifiers`): Ctrl let go in the Switcher that it holds opens the highlighted file.
pub fn modifiers(s: &mut State, mods: Mods, tx: &mut Tx) {
    let Some(palette) = s.palettes.open.as_mut() else {
        return;
    };
    if palette.kind != Kind::Switcher {
        return;
    }
    if mods.ctrl {
        palette.switcher.held = true;
        return;
    }
    if !std::mem::take(&mut palette.switcher.held) {
        return;
    }
    match palette.selected {
        Some(index) => palettes::choose(s, index, tx),
        None => palettes::close(s, tx),
    }
}
