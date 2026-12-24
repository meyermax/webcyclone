//! The keys of the parts of the editors (docs/decisions/0175): a list for each, in the order of the blocks at the end of the
//! default keymaps, so that two themes do not write into one list. The keys that were there before the parts are in the
//! test of the default keymaps itself.

/// What a part adds to the default keymaps.
pub(super) struct Part {
    /// Its commands that the lists below name and the test of the default keymaps does not.
    pub(super) commands: &'static [&'static str],
    /// The keys and the command, as `cmd-d editor.duplicate-line`, in the order of the file.
    pub(super) macos: &'static [&'static str],
    pub(super) windows_linux: &'static [&'static str],
}

pub(super) const PARTS: [Part; 9] = [
    COMPLETION, FIND, CARETS, TYPING, CODE_VIEW, KINDS, MENU, SPLITS, TABS,
];

/// The part `completion`.
const COMPLETION: Part = Part {
    commands: &[
        "editor.expand-word",
        "editor.expand-word-back",
        "editor.insert-live-template",
        "editor.surround-with-live-template",
    ],
    macos: &[
        "alt-/ editor.expand-word",
        "alt-shift-/ editor.expand-word-back",
        "cmd-j editor.insert-live-template",
        "alt-cmd-j editor.surround-with-live-template",
    ],
    windows_linux: &[
        "alt-/ editor.expand-word",
        "alt-shift-/ editor.expand-word-back",
        "ctrl-j editor.insert-live-template",
        "ctrl-alt-j editor.surround-with-live-template",
    ],
};

/// The part `find`.
const FIND: Part = Part {
    commands: &[
        "editor.find-in-selection",
        "editor.find-match-case",
        "editor.find-next-word-at-caret",
        "editor.find-previous-word-at-caret",
        "editor.find-regex",
        "editor.find-whole-words",
    ],
    macos: &[
        "alt-c editor.find-match-case",
        "alt-w editor.find-whole-words",
        "alt-x editor.find-regex",
        "ctrl-alt-e editor.find-in-selection",
    ],
    windows_linux: &[
        "alt-c editor.find-match-case",
        "alt-w editor.find-whole-words",
        "alt-x editor.find-regex",
        "ctrl-alt-e editor.find-in-selection",
        "ctrl-f3 editor.find-next-word-at-caret",
        "ctrl-shift-f3 editor.find-previous-word-at-caret",
    ],
};

/// The part `carets`.
const CARETS: Part = Part {
    commands: &[
        "editor.add-carets-to-line-ends",
        "editor.block-end",
        "editor.block-start",
        "editor.select-to-block-end",
        "editor.select-to-block-start",
    ],
    macos: &[
        "alt-shift-g editor.add-carets-to-line-ends",
        "alt-cmd-[ editor.block-start",
        "alt-cmd-] editor.block-end",
        "alt-cmd-{ editor.select-to-block-start",
        "alt-cmd-} editor.select-to-block-end",
    ],
    windows_linux: &[
        "alt-shift-g editor.add-carets-to-line-ends",
        "ctrl-[ editor.block-start",
        "ctrl-] editor.block-end",
        "ctrl-{ editor.select-to-block-start",
        "ctrl-} editor.select-to-block-end",
    ],
};

/// The part `typing`.
const TYPING: Part = Part {
    commands: &[
        "editor.start-new-line",
        "editor.complete-statement",
        "editor.paste-from-history",
        "editor.move-element-left",
        "editor.move-element-right",
        "editor.surround-with",
        "editor.unwrap",
    ],
    macos: &[
        "shift-enter editor.start-new-line",
        "cmd-shift-enter editor.complete-statement",
        "cmd-shift-v editor.paste-from-history",
        "alt-cmd-shift-left editor.move-element-left",
        "alt-cmd-shift-right editor.move-element-right",
        "alt-cmd-t editor.surround-with",
        "cmd-shift-delete editor.unwrap",
    ],
    windows_linux: &[
        "shift-enter editor.start-new-line",
        "ctrl-shift-enter editor.complete-statement",
        "ctrl-shift-v editor.paste-from-history",
        "ctrl-alt-shift-left editor.move-element-left",
        "ctrl-alt-shift-right editor.move-element-right",
        "ctrl-alt-t editor.surround-with",
        "ctrl-shift-delete editor.unwrap",
    ],
};

/// The part `code_view`.
const CODE_VIEW: Part = Part {
    commands: &[],
    macos: &[],
    windows_linux: &[],
};

/// The part `kinds`.
const KINDS: Part = Part {
    commands: &[],
    macos: &[],
    windows_linux: &[],
};

/// The part `menu`.
const MENU: Part = Part {
    commands: &[],
    macos: &[],
    windows_linux: &[],
};

/// The part `splits`.
const SPLITS: Part = Part {
    // They are the window's, and the test of the default keymaps has them there.
    commands: &[],
    macos: &["alt-tab ui.next-split", "alt-shift-tab ui.previous-split"],
    windows_linux: &[],
};

/// The part `tabs`.
const TABS: Part = Part {
    commands: &[],
    macos: &[],
    windows_linux: &[],
};
