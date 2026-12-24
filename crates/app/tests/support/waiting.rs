//! The keys of the default keymap of macOS whose command this build on Rune has not yet, as `main` had them all: a list
//! for each part of the editors that brings them (docs/decisions/0175), a line for each key, the command and the keys. A
//! part that adds a command takes its lines from here. The pages for agents name some of these commands too.

/// Every line of every part.
pub fn lines() -> impl Iterator<Item = &'static str> {
    [FIND, CARETS, TYPING, CODE_VIEW]
        .into_iter()
        .flatten()
        .copied()
}

/// Every command.
pub fn commands() -> impl Iterator<Item = &'static str> {
    lines().filter_map(|line| line.split(' ').next())
}

/// The part `find`.
const FIND: &[&str] = &[];

/// The part `carets`.
const CARETS: &[&str] = &[];

/// The part `typing`.
const TYPING: &[&str] = &[
    "editor.move-statement-down cmd-shift-down",
    "editor.move-statement-up cmd-shift-up",
];

/// The part `code_view`.
const CODE_VIEW: &[&str] = &[
    "editor.fold cmd--",
    "editor.fold-all cmd-_",
    "editor.fold-recursively alt-cmd--",
    "editor.go-to-super-method cmd-u",
    "editor.unfold cmd-=",
    "editor.unfold-all cmd-+",
    "editor.unfold-recursively alt-cmd-=",
];
