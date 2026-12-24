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
const FIND: &[&str] = &[
    "editor.find cmd-f",
    "editor.find-next cmd-g",
    "editor.find-previous cmd-shift-g",
    "editor.replace cmd-r",
];

/// The part `carets`.
const CARETS: &[&str] = &[
    "editor.extend-selection alt-up",
    "editor.match-brace ctrl-m",
    "editor.select-all-occurrences ctrl-cmd-g",
    "editor.select-next-occurrence ctrl-g",
    "editor.shrink-selection alt-down",
    "editor.toggle-column-selection cmd-*",
    "editor.unselect-occurrence ctrl-shift-g",
];

/// The part `typing`.
const TYPING: &[&str] = &[
    "editor.comment-block alt-cmd-/",
    "editor.comment-block ctrl-?",
    "editor.comment-line cmd-/",
    "editor.delete-line cmd-backspace",
    "editor.duplicate-line cmd-d",
    "editor.join-lines ctrl-shift-j",
    "editor.move-line-down alt-shift-down",
    "editor.move-line-up alt-shift-up",
    "editor.move-statement-down cmd-shift-down",
    "editor.move-statement-up cmd-shift-up",
    "editor.split-line cmd-enter",
    "editor.start-new-line-before alt-cmd-enter",
    "editor.toggle-case cmd-shift-u",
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
