//! The keys of the parts of the editors (docs/decisions/0175): a list for each, in the order of the blocks at the end of the
//! default keymaps, so that two themes do not write into one list. The keys that were there before the parts are in the
//! test of the default keymaps itself.

use super::Platform;

/// What a part adds to the default keymaps.
pub(super) struct Part {
    /// Its commands that the lists below name and the test of the default keymaps does not.
    pub(super) commands: &'static [&'static str],
    /// The keys and the command, as `cmd-d editor.duplicate-line`, in the order of the file.
    pub(super) macos: &'static [&'static str],
    pub(super) windows_linux: &'static [&'static str],
}

pub(super) const PARTS: &[Part] = &[
    COMPLETION,
    FIND,
    CARETS,
    TYPING,
    CODE_VIEW,
    KINDS,
    MENU,
    REFACTOR,
    SPLITS,
    TABS,
    PROBLEMS,
    SOURCE,
    RECENT,
    SCHEMES,
    SCRATCHES,
    LOCAL_HISTORY,
    TOOL_WINDOWS,
    ROWS,
    HTTP,
    MOUSE,
    WAY,
    MARKDOWN,
];

/// The keys of the system or of typing that a part takes as the source does, as `ACCEPTED_CLASHES` has the ones from
/// before the parts: the platform and the clash, in the order of the file.
type Clashes = &'static [(Platform, &'static str)];

/// The lists of all the parts, in their order. A part writes into its own one below.
pub(super) const CLASHES: &[Clashes] = &[
    COMPLETION_CLASHES,
    FIND_CLASHES,
    CARETS_CLASHES,
    TYPING_CLASHES,
    CODE_VIEW_CLASHES,
    KINDS_CLASHES,
    MENU_CLASHES,
    REFACTOR_CLASHES,
    SPLITS_CLASHES,
    TABS_CLASHES,
    PROBLEMS_CLASHES,
    SOURCE_CLASHES,
    RECENT_CLASHES,
    LOCAL_HISTORY_CLASHES,
];

/// The part `http` (R27, docs/decisions/0205).
const HTTP: Part = Part {
    commands: &["editor.http-send"],
    macos: &["ctrl-enter editor.http-send"],
    windows_linux: &["ctrl-alt-r editor.http-send"],
};

/// The part `markdown` (L27, docs/decisions/0208).
const MARKDOWN: Part = Part {
    commands: &[
        "editor.markdown-bold",
        "editor.markdown-italic",
        "editor.markdown-strikethrough",
        "editor.markdown-code",
        "editor.markdown-link",
        "editor.markdown-image",
    ],
    macos: &[
        "cmd-b editor.markdown-bold",
        "cmd-i editor.markdown-italic",
        "cmd-shift-s editor.markdown-strikethrough",
        "cmd-shift-c editor.markdown-code",
        "cmd-shift-u editor.markdown-link",
        "cmd-u editor.markdown-image",
    ],
    windows_linux: &[
        "ctrl-b editor.markdown-bold",
        "ctrl-i editor.markdown-italic",
        "ctrl-shift-s editor.markdown-strikethrough",
        "ctrl-shift-c editor.markdown-code",
        "ctrl-shift-u editor.markdown-link",
        "ctrl-u editor.markdown-image",
    ],
};

/// What the mouse does (U46, docs/decisions/0191).
const MOUSE: Part = Part {
    commands: &[],
    macos: &[
        "cmd-click editor.go-to-declaration",
        "alt-cmd-click editor.go-to-implementation",
        "button4 navigation.back",
        "button5 navigation.forward",
    ],
    windows_linux: &[
        "ctrl-click editor.go-to-declaration",
        "ctrl-alt-click editor.go-to-implementation",
        "button4 navigation.back",
        "button5 navigation.forward",
    ],
};

/// The navigation bar (U38, docs/decisions/0191).
const WAY: Part = Part {
    commands: &["ui.navigation-bar"],
    macos: &["cmd-up ui.navigation-bar"],
    windows_linux: &["alt-home ui.navigation-bar"],
};

/// The trees and the lists of the tool windows (U6, U9, U35, docs/decisions/0189).
const ROWS: Part = Part {
    commands: &[
        "editor.new-in-project",
        "editor.open-file-path",
        "editor.speed-search",
    ],
    macos: &[
        "alt-cmd-f12 editor.open-file-path",
        "cmd-n editor.new-in-project",
        "cmd-f editor.speed-search",
    ],
    windows_linux: &[
        "ctrl-alt-f12 editor.open-file-path",
        "alt-insert editor.new-in-project",
        "ctrl-f editor.speed-search",
    ],
};

/// The schemes and the zoom of the window (U43, docs/decisions/0192).
const SCHEMES: Part = Part {
    commands: &[
        "ui.quick-switch-scheme",
        "ui.zoom-in",
        "ui.zoom-out",
        "ui.zoom-reset",
    ],
    macos: &[
        "ctrl-` ui.quick-switch-scheme",
        "ctrl-alt-= ui.zoom-in",
        "ctrl-alt-- ui.zoom-out",
        "ctrl-alt-0 ui.zoom-reset",
    ],
    windows_linux: &[
        "ctrl-` ui.quick-switch-scheme",
        "alt-shift-= ui.zoom-in",
        "alt-shift-- ui.zoom-out",
        "alt-shift-0 ui.zoom-reset",
    ],
};

/// The scratch files (U47, docs/decisions/0193).
const SCRATCHES: Part = Part {
    commands: &["scratches.new"],
    macos: &["cmd-shift-n scratches.new"],
    windows_linux: &["ctrl-alt-shift-insert scratches.new"],
};

/// The local history (U18, docs/decisions/0193).
const LOCAL_HISTORY: Part = Part {
    commands: &["local-history.show-project"],
    macos: &["alt-shift-c local-history.show-project"],
    windows_linux: &["alt-shift-c local-history.show-project"],
};

/// The local history.
const LOCAL_HISTORY_CLASHES: Clashes = &[
    // Show Project History (U18, docs/decisions/0193).
    (Platform::Macos, "alt-shift-c Typing"),
];

/// The tool windows (U3, docs/decisions/0188).
const TOOL_WINDOWS: Part = Part {
    commands: &["ui.maximize-tool-window", "ui.restore-layout"],
    macos: &[
        "cmd-shift-' ui.maximize-tool-window",
        "shift-f12 ui.restore-layout",
    ],
    windows_linux: &[
        "ctrl-shift-' ui.maximize-tool-window",
        "shift-f12 ui.restore-layout",
    ],
};

/// The part `completion`.
const COMPLETION_CLASHES: Clashes = &[
    // Cyclic Expand Word (ED-128, docs/decisions/0181).
    (Platform::Macos, "alt-/ Typing"),
    (Platform::Macos, "alt-shift-/ Typing"),
];

/// The part `find`.
const FIND_CLASHES: Clashes = &[
    // The switches of the search, while it has the focus (ED-69, docs/decisions/0179).
    (Platform::Macos, "alt-c Typing"),
    (Platform::Macos, "alt-w Typing"),
    (Platform::Macos, "alt-x Typing"),
];

/// The part `carets`.
const CARETS_CLASHES: Clashes = &[
    // Add Carets to Ends of Selected Lines (ED-62, docs/decisions/0179).
    (Platform::Macos, "alt-shift-g Typing"),
];

/// The part `typing`.
const TYPING_CLASHES: Clashes = &[
    // Start New Line (E27, docs/decisions/0178).
    (Platform::Macos, "shift-enter Typing"),
    (Platform::Windows, "shift-enter Typing"),
    (Platform::Linux, "shift-enter Typing"),
    // Surround With (E28, docs/decisions/0178).
    (Platform::Linux, "ctrl-alt-t System(Terminal)"),
];

/// The part `code_view`.
const CODE_VIEW_CLASHES: Clashes = &[
    // Quick Definition (N4, docs/decisions/0186).
    (Platform::Macos, "alt-space Typing"),
    // Next and Previous Highlighted Usage (E16, docs/decisions/0180).
    (Platform::Linux, "ctrl-alt-down System(SwitchDesktop)"),
    (Platform::Linux, "ctrl-alt-up System(SwitchDesktop)"),
];

/// The part `kinds`.
const KINDS_CLASHES: Clashes = &[
    // Open in External Editor (E49, docs/decisions/0177).
    (Platform::Linux, "ctrl-alt-f4 System(VirtualConsole)"),
];

/// The part `menu`.
const MENU_CLASHES: Clashes = &[];

/// The part `splits`.
const SPLITS_CLASHES: Clashes = &[
    // Between the splits, in the text only: Tab with Alt types nothing there.
    (Platform::Macos, "alt-tab Typing"),
    (Platform::Macos, "alt-shift-tab Typing"),
];

/// The part `refactor`.
const REFACTOR_CLASHES: Clashes = &[
    // Extract Method (N47, docs/decisions/0187): the system minimizes windows with it where nothing else takes it.
    (Platform::Macos, "alt-cmd-m System(Minimize)"),
];

/// The part `tabs`.
const TABS_CLASHES: Clashes = &[];

/// The part `problems`.
const PROBLEMS_CLASHES: Clashes = &[
    // Apply the First Quick-Fix (N13, docs/decisions/0184).
    (Platform::Macos, "alt-shift-enter Typing"),
];

/// The part `source`.
const SOURCE_CLASHES: Clashes = &[];

/// Recent places and the search.
const RECENT_CLASHES: Clashes = &[
    // The switches of the text of Search Everywhere, while its field has the focus (NV-57, docs/decisions/0185).
    (Platform::Macos, "alt-c Typing"),
    (Platform::Macos, "alt-w Typing"),
    (Platform::Macos, "alt-x Typing"),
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
        "editor.find-close-tab",
        "editor.find-exclude",
        "editor.find-group-by-directory",
        "editor.find-group-by-directory-structure",
        "editor.find-group-by-file-structure",
        "editor.find-group-by-module",
        "editor.find-group-by-usage-type",
        "editor.find-in-selection",
        "editor.find-include",
        "editor.find-match-case",
        "editor.find-next-word-at-caret",
        "editor.find-open-at-right",
        "editor.find-open-source",
        "editor.find-previous-word-at-caret",
        "editor.find-regex",
        "editor.find-remove",
        "editor.find-rerun",
        "editor.find-show-imports",
        "editor.find-show-reads",
        "editor.find-show-writes",
        "editor.find-usages-in-file",
        "editor.find-usages-settings",
        "editor.find-whole-words",
        "editor.next-occurrence",
        "editor.previous-occurrence",
        "editor.replace-all",
        "editor.replace-in-files",
        "editor.replace-match",
    ],
    macos: &[
        "alt-c editor.find-match-case",
        "alt-w editor.find-whole-words",
        "alt-x editor.find-regex",
        "ctrl-alt-e editor.find-in-selection",
        "cmd-shift-r editor.replace-in-files",
        "alt-enter editor.replace-match",
        "alt-shift-enter editor.replace-all",
        "cmd-r editor.find-rerun",
        "ctrl-shift-f4 editor.find-close-tab",
        "backspace editor.find-exclude",
        "delete editor.find-exclude",
        "shift-backspace editor.find-include",
        "shift-delete editor.find-include",
        "alt-backspace editor.find-remove",
        "alt-delete editor.find-remove",
        "f4 editor.find-open-source",
        "cmd-down editor.find-open-source",
        "shift-enter editor.find-open-at-right",
        "ctrl-t editor.find-group-by-usage-type",
        "ctrl-m editor.find-group-by-module",
        "ctrl-p editor.find-group-by-directory",
        "ctrl-d editor.find-group-by-directory-structure",
        "ctrl-s editor.find-group-by-file-structure",
        "ctrl-r editor.find-show-reads",
        "ctrl-w editor.find-show-writes",
        "ctrl-i editor.find-show-imports",
        "cmd-f7 editor.find-usages-in-file",
        "alt-cmd-shift-f7 editor.find-usages-settings",
        "alt-cmd-down editor.next-occurrence",
        "alt-cmd-up editor.previous-occurrence",
    ],
    windows_linux: &[
        "alt-c editor.find-match-case",
        "alt-w editor.find-whole-words",
        "alt-x editor.find-regex",
        "ctrl-alt-e editor.find-in-selection",
        "ctrl-f3 editor.find-next-word-at-caret",
        "ctrl-shift-f3 editor.find-previous-word-at-caret",
        "ctrl-shift-r editor.replace-in-files",
        "alt-enter editor.replace-match",
        "alt-shift-enter editor.replace-all",
        "ctrl-f5 editor.find-rerun",
        "ctrl-shift-f4 editor.find-close-tab",
        "delete editor.find-exclude",
        "shift-delete editor.find-include",
        "alt-delete editor.find-remove",
        "f4 editor.find-open-source",
        "shift-enter editor.find-open-at-right",
        "ctrl-t editor.find-group-by-usage-type",
        "ctrl-m editor.find-group-by-module",
        "ctrl-p editor.find-group-by-directory",
        "ctrl-d editor.find-group-by-directory-structure",
        "ctrl-r editor.find-show-reads",
        "ctrl-w editor.find-show-writes",
        "ctrl-i editor.find-show-imports",
        "ctrl-f7 editor.find-usages-in-file",
        "ctrl-alt-shift-f7 editor.find-usages-settings",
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
    commands: &[
        "editor.call-hierarchy",
        "editor.decrease-font-size",
        "editor.go-to-related-symbol",
        "editor.go-to-source-definition",
        "editor.hierarchy-jump-to-source",
        "editor.highlight-usages-in-file",
        "editor.increase-font-size",
        "editor.method-hierarchy",
        "editor.next-highlighted-usage",
        "editor.previous-highlighted-usage",
        "editor.quick-definition",
        "editor.quick-definition-of-file",
        "editor.type-hierarchy",
    ],
    macos: &[
        "alt-space editor.quick-definition",
        "cmd-y editor.quick-definition",
        "alt-space editor.quick-definition-of-file",
        "cmd-y editor.quick-definition-of-file",
        "ctrl-alt-h editor.call-hierarchy",
        "ctrl-h editor.type-hierarchy",
        "cmd-shift-h editor.method-hierarchy",
        "f4 editor.hierarchy-jump-to-source",
        "ctrl-cmd-up editor.go-to-related-symbol",
        "f4 editor.go-to-source-definition",
        "cmd-shift-f7 editor.highlight-usages-in-file",
        "ctrl-alt-down editor.next-highlighted-usage",
        "ctrl-alt-up editor.previous-highlighted-usage",
        "ctrl-shift-, editor.decrease-font-size",
        "ctrl-shift-. editor.increase-font-size",
    ],
    windows_linux: &[
        "ctrl-shift-i editor.quick-definition",
        "ctrl-shift-i editor.quick-definition-of-file",
        "ctrl-alt-h editor.call-hierarchy",
        "ctrl-h editor.type-hierarchy",
        "ctrl-shift-h editor.method-hierarchy",
        "f4 editor.hierarchy-jump-to-source",
        "ctrl-alt-home editor.go-to-related-symbol",
        "f4 editor.go-to-source-definition",
        "ctrl-shift-f7 editor.highlight-usages-in-file",
        "ctrl-alt-down editor.next-highlighted-usage",
        "ctrl-alt-up editor.previous-highlighted-usage",
        "alt-shift-, editor.decrease-font-size",
        "alt-shift-. editor.increase-font-size",
    ],
};

/// The part `kinds`.
const KINDS: Part = Part {
    commands: &[
        "editor.picture-zoom-in",
        "editor.picture-zoom-out",
        "editor.picture-actual-size",
        "editor.open-in-external-editor",
        "editor.auto-indent-lines",
        "editor.highlighting-level",
    ],
    macos: &[
        "cmd-= editor.picture-zoom-in",
        "cmd-+ editor.picture-zoom-in",
        "cmd-- editor.picture-zoom-out",
        "cmd-/ editor.picture-actual-size",
        "alt-cmd-f4 editor.open-in-external-editor",
        "ctrl-alt-i editor.auto-indent-lines",
        "alt-cmd-shift-h editor.highlighting-level",
    ],
    windows_linux: &[
        "ctrl-= editor.picture-zoom-in",
        "ctrl-+ editor.picture-zoom-in",
        "ctrl-- editor.picture-zoom-out",
        "ctrl-/ editor.picture-actual-size",
        "ctrl-alt-f4 editor.open-in-external-editor",
        "ctrl-alt-i editor.auto-indent-lines",
        "ctrl-alt-shift-h editor.highlighting-level",
    ],
};

/// The part `menu`.
const MENU: Part = Part {
    commands: &["editor.copy-path", "editor.copy-reference"],
    macos: &[
        "cmd-shift-c editor.copy-path",
        "alt-cmd-shift-c editor.copy-reference",
    ],
    windows_linux: &[
        "ctrl-shift-c editor.copy-path",
        "ctrl-alt-shift-c editor.copy-reference",
    ],
};

/// The part `refactor`.
const REFACTOR: Part = Part {
    commands: &[
        "editor.move-symbol",
        "editor.refactor-this",
        "editor.introduce-variable",
        "editor.introduce-constant",
        "editor.introduce-field",
        "editor.introduce-parameter",
        "editor.extract-method",
        "editor.copy-to",
        "editor.safe-delete",
        "editor.inline",
        "editor.change-signature",
    ],
    macos: &[
        "f6 editor.move-symbol",
        "ctrl-t editor.refactor-this",
        "alt-cmd-v editor.introduce-variable",
        "alt-cmd-c editor.introduce-constant",
        "alt-cmd-f editor.introduce-field",
        "alt-cmd-p editor.introduce-parameter",
        "alt-cmd-m editor.extract-method",
        "f5 editor.copy-to",
        "cmd-delete editor.safe-delete",
        "alt-cmd-n editor.inline",
        "cmd-f6 editor.change-signature",
    ],
    windows_linux: &[
        "f6 editor.move-symbol",
        "ctrl-alt-shift-t editor.refactor-this",
        "ctrl-alt-v editor.introduce-variable",
        "ctrl-alt-c editor.introduce-constant",
        "ctrl-alt-f editor.introduce-field",
        "ctrl-alt-p editor.introduce-parameter",
        "ctrl-alt-m editor.extract-method",
        "f5 editor.copy-to",
        "alt-delete editor.safe-delete",
        "ctrl-alt-n editor.inline",
        "ctrl-f6 editor.change-signature",
    ],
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

/// The part `problems`.
const PROBLEMS: Part = Part {
    commands: &["editor.apply-first-fix"],
    macos: &[
        "alt-enter editor.show-problem-fixes",
        "cmd-c editor.copy-problems",
        "alt-shift-enter editor.apply-first-fix",
    ],
    windows_linux: &[
        "alt-enter editor.show-problem-fixes",
        "ctrl-c editor.copy-problems",
        "alt-shift-enter editor.apply-first-fix",
    ],
};

/// The part `source`.
const SOURCE: Part = Part {
    commands: &[
        "editor.generate",
        "editor.go-to-test",
        "editor.implement-members",
        "editor.override-methods",
        "editor.reformat-file",
        "editor.reformat-with-prettier",
    ],
    macos: &[
        "alt-cmd-shift-l editor.reformat-file",
        "alt-cmd-shift-p editor.reformat-with-prettier",
        "cmd-shift-t editor.go-to-test",
        "cmd-n editor.generate",
        "ctrl-i editor.implement-members",
        "ctrl-o editor.override-methods",
    ],
    windows_linux: &[
        "ctrl-alt-shift-l editor.reformat-file",
        "ctrl-alt-shift-p editor.reformat-with-prettier",
        "ctrl-shift-t editor.go-to-test",
        "alt-insert editor.generate",
        "ctrl-i editor.implement-members",
        "ctrl-o editor.override-methods",
    ],
};

/// Recent places and the search (docs/decisions/0185): no part of the editors, but a list of its own all the same.
const RECENT: Part = Part {
    commands: &[
        "ui.go-to-class",
        "ui.go-to-text",
        "ui.search-match-case",
        "ui.search-words",
        "ui.search-regex",
        "navigation.recent-locations",
        "navigation.select-in",
        "navigation.next-method",
        "navigation.previous-method",
        "navigation.last-edit-location",
        "navigation.next-edit-location",
        "bookmarks.toggle",
        "bookmarks.toggle-with-mnemonic",
        "bookmarks.show",
        "bookmarks.toggle-window",
        "bookmarks.toggle-0",
        "bookmarks.go-to-0",
        "bookmarks.toggle-1",
        "bookmarks.go-to-1",
        "bookmarks.toggle-2",
        "bookmarks.go-to-2",
        "bookmarks.toggle-3",
        "bookmarks.go-to-3",
        "bookmarks.toggle-4",
        "bookmarks.go-to-4",
        "bookmarks.toggle-5",
        "bookmarks.go-to-5",
        "bookmarks.toggle-6",
        "bookmarks.go-to-6",
        "bookmarks.toggle-7",
        "bookmarks.go-to-7",
        "bookmarks.toggle-8",
        "bookmarks.go-to-8",
        "bookmarks.toggle-9",
        "bookmarks.go-to-9",
    ],
    macos: &[
        "cmd-o ui.go-to-class",
        "alt-cmd-shift-e ui.go-to-text",
        "alt-c ui.search-match-case",
        "alt-w ui.search-words",
        "alt-x ui.search-regex",
        "cmd-shift-e navigation.recent-locations",
        "alt-f1 navigation.select-in",
        "ctrl-shift-down navigation.next-method",
        "ctrl-shift-up navigation.previous-method",
        "cmd-shift-backspace navigation.last-edit-location",
        "f3 bookmarks.toggle",
        "alt-f3 bookmarks.toggle-with-mnemonic",
        "cmd-f3 bookmarks.show",
        "cmd-2 bookmarks.toggle-window",
        "ctrl-shift-0 bookmarks.toggle-0",
        "ctrl-0 bookmarks.go-to-0",
        "ctrl-shift-1 bookmarks.toggle-1",
        "ctrl-1 bookmarks.go-to-1",
        "ctrl-shift-2 bookmarks.toggle-2",
        "ctrl-2 bookmarks.go-to-2",
        "ctrl-shift-3 bookmarks.toggle-3",
        "ctrl-3 bookmarks.go-to-3",
        "ctrl-shift-4 bookmarks.toggle-4",
        "ctrl-4 bookmarks.go-to-4",
        "ctrl-shift-5 bookmarks.toggle-5",
        "ctrl-5 bookmarks.go-to-5",
        "ctrl-shift-6 bookmarks.toggle-6",
        "ctrl-6 bookmarks.go-to-6",
        "ctrl-shift-7 bookmarks.toggle-7",
        "ctrl-7 bookmarks.go-to-7",
        "ctrl-shift-8 bookmarks.toggle-8",
        "ctrl-8 bookmarks.go-to-8",
        "ctrl-shift-9 bookmarks.toggle-9",
        "ctrl-9 bookmarks.go-to-9",
    ],
    windows_linux: &[
        "ctrl-n ui.go-to-class",
        "ctrl-alt-shift-e ui.go-to-text",
        "alt-c ui.search-match-case",
        "alt-w ui.search-words",
        "alt-x ui.search-regex",
        "ctrl-shift-e navigation.recent-locations",
        "alt-f1 navigation.select-in",
        "alt-down navigation.next-method",
        "alt-up navigation.previous-method",
        "ctrl-shift-backspace navigation.last-edit-location",
        "f11 bookmarks.toggle",
        "ctrl-f11 bookmarks.toggle-with-mnemonic",
        "shift-f11 bookmarks.show",
        "alt-2 bookmarks.toggle-window",
        "ctrl-shift-0 bookmarks.toggle-0",
        "ctrl-0 bookmarks.go-to-0",
        "ctrl-shift-1 bookmarks.toggle-1",
        "ctrl-1 bookmarks.go-to-1",
        "ctrl-shift-2 bookmarks.toggle-2",
        "ctrl-2 bookmarks.go-to-2",
        "ctrl-shift-3 bookmarks.toggle-3",
        "ctrl-3 bookmarks.go-to-3",
        "ctrl-shift-4 bookmarks.toggle-4",
        "ctrl-4 bookmarks.go-to-4",
        "ctrl-shift-5 bookmarks.toggle-5",
        "ctrl-5 bookmarks.go-to-5",
        "ctrl-shift-6 bookmarks.toggle-6",
        "ctrl-6 bookmarks.go-to-6",
        "ctrl-shift-7 bookmarks.toggle-7",
        "ctrl-7 bookmarks.go-to-7",
        "ctrl-shift-8 bookmarks.toggle-8",
        "ctrl-8 bookmarks.go-to-8",
        "ctrl-shift-9 bookmarks.toggle-9",
        "ctrl-9 bookmarks.go-to-9",
    ],
};
