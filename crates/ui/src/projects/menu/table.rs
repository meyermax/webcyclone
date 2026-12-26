//! What is in the menus, in their order (U13, U41, U42, docs/decisions/0191): the only list of them. An item is a
//! command by its id: its title is the one the command is registered with, its keys the ones of the keymap. A command
//! nobody registered has no item, so a plugin that is turned off takes its items along.

use std::{borrow::Cow, collections::HashMap};

use rust_i18n::t;

use super::{super::native, Act, Place};
use crate::editor::status::line_breaks::{self, title_of};

/// A title of the menu itself, in the language of the program.
pub type Title = fn() -> Cow<'static, str>;

/// A line of a menu.
#[derive(Clone, Copy)]
pub enum Entry {
    /// Between two groups; none stands at an end of a menu or beside another one, whatever is left out.
    Line,
    /// A command with the title it is registered with.
    Do(&'static str),
    /// A command whose own title says too little or too much here.
    Named(&'static str, Title),
    /// What the window does itself.
    OfWindow(Act),
    Under(Title, &'static [Entry]),
    /// An item for each tool window, by its name.
    ToolWindows,
    /// An item for each of the last projects.
    RecentProjects,
    /// An item for each quick list of the person.
    QuickLists,
}

use Entry::{Do, Line, Named, OfWindow, QuickLists, RecentProjects, ToolWindows, Under};

/// The menus in the order of the bar. Rune puts Undo, Redo, Cut, Copy, Paste and Select All into Edit, Minimize and Zoom
/// into Window, and the search over all the menus into Help.
pub const MENUS: &[(Place, &[Entry])] = &[
    (Place::Application, APPLICATION),
    (Place::File, FILE),
    (Place::Edit, EDIT),
    (Place::View, VIEW),
    (Place::Navigate, NAVIGATE),
    (Place::Code, CODE),
    (Place::Refactor, REFACTOR),
    (Place::Run, RUN),
    (Place::Tools, TOOLS),
    (Place::Git, GIT),
    (Place::Window, WINDOW),
    (Place::Help, HELP),
];

const APPLICATION: &[Entry] = &[
    Named("ui.open-settings", || t!("menu.settings")),
    Do("app.create-launcher"),
];

const FILE: &[Entry] = &[
    Do("editor.new-in-project"),
    Do("scratches.new"),
    Do("app.new-project"),
    Do("app.open"),
    Do("app.open-project"),
    Do("app.clone-repository"),
    Under(|| t!("commands.recent_projects"), RECENT),
    Do("app.rename-project"),
    Do("app.save-as-template"),
    Do("app.close-project"),
    Do("app.close-all-projects"),
    Do("app.close-other-projects"),
    Line,
    Do("editor.save-all"),
    Do("app.reload-all-from-disk"),
    Do("editor.reload-from-disk"),
    Line,
    Under(|| t!("menu.local_history"), LOCAL_HISTORY),
    Under(|| t!("menu.file_properties"), FILE_PROPERTIES),
    Under(|| t!("menu.manage_settings"), MANAGE_SETTINGS),
    Do("app.trust-project"),
    Line,
    Do("ui.toggle-power-save"),
];

const RECENT: &[Entry] = &[
    RecentProjects,
    Line,
    Named("app.recent-projects", || t!("menu.all_recent_projects")),
];

const LOCAL_HISTORY: &[Entry] = &[
    Do("local-history.show"),
    Do("local-history.show-selection"),
    Do("local-history.show-project"),
    Do("local-history.put-label"),
];

const FILE_PROPERTIES: &[Entry] = &[
    Do("editor.choose-encoding"),
    Do("editor.add-byte-order-mark"),
    Do("editor.remove-byte-order-mark"),
    Line,
    Under(|| t!("menu.line_separators"), LINE_SEPARATORS),
    Line,
    Do("editor.choose-indentation"),
    Do("editor.configure-indents"),
    Do("editor.open-editorconfig"),
    Do("editor.override-file-type"),
    Do("editor.associate-with-file-type"),
    Line,
    Do("editor.toggle-read-only"),
];

const LINE_SEPARATORS: &[Entry] = &[
    Named(line_breaks::CRLF, || title_of(line_breaks::CRLF).into()),
    Named(line_breaks::LF, || title_of(line_breaks::LF).into()),
    Named(line_breaks::CR, || title_of(line_breaks::CR).into()),
];

const MANAGE_SETTINGS: &[Entry] = &[
    Do("ui.import-settings"),
    Do("ui.import-vscode-settings"),
    Do("ui.export-settings"),
    Line,
    Do("ui.restore-default-settings"),
    Line,
    Do("ui.show-changed-settings"),
    Do("ui.open-settings-file"),
    Do("ui.open-keymap-file"),
];

const EDIT: &[Entry] = &[
    Do("editor.copy-path-or-reference"),
    Do("editor.paste-from-history"),
    Line,
    Under(|| t!("menu.find"), FIND),
    Under(|| t!("menu.find_usages"), FIND_USAGES),
    Line,
    Do("editor.toggle-column-selection"),
    Do("editor.extend-selection"),
    Do("editor.shrink-selection"),
    Under(|| t!("menu.carets"), CARETS),
    Line,
    Do("editor.duplicate-line"),
    Do("editor.delete-line"),
    Do("editor.join-lines"),
    Do("editor.split-line"),
    Do("editor.start-new-line"),
    Do("editor.toggle-case"),
    Do("editor.sort-lines"),
    Do("editor.reverse-lines"),
];

const FIND: &[Entry] = &[
    Do("editor.find"),
    Do("editor.replace"),
    Do("editor.find-next"),
    Do("editor.find-previous"),
    Do("editor.find-next-word-at-caret"),
    Do("editor.find-previous-word-at-caret"),
    Line,
    Do("ui.find-in-files"),
    Do("editor.replace-in-files"),
];

const FIND_USAGES: &[Entry] = &[
    Do("editor.find-usages"),
    Do("editor.find-usages-settings"),
    Do("editor.show-usages"),
    Do("editor.find-usages-in-file"),
    Do("editor.highlight-usages-in-file"),
    Do("editor.recent-find-usages"),
];

const CARETS: &[Entry] = &[
    Do("editor.select-next-occurrence"),
    Do("editor.unselect-occurrence"),
    Do("editor.select-all-occurrences"),
    Line,
    Do("editor.clone-caret-above"),
    Do("editor.clone-caret-below"),
    Do("editor.add-carets-to-line-ends"),
];

const VIEW: &[Entry] = &[
    Under(|| t!("menu.tool_windows"), &[ToolWindows]),
    Under(|| t!("menu.appearance"), APPEARANCE),
    Line,
    Do("editor.quick-definition"),
    Do("editor.quick-type-definition"),
    Do("editor.quick-documentation"),
    Do("editor.parameter-info"),
    Do("editor.show-error-description"),
    Line,
    Do("navigation.recent-files"),
    Do("navigation.recently-changed-files"),
    Do("navigation.recent-locations"),
    Line,
    Under(|| t!("menu.active_editor"), ACTIVE_EDITOR),
    Do("ui.quick-switch-scheme"),
];

const APPEARANCE: &[Entry] = &[
    Do("ui.toggle-presentation-mode"),
    Do("ui.toggle-distraction-free-mode"),
    Do("ui.toggle-zen-mode"),
    Do("ui.toggle-compact-mode"),
    OfWindow(Act::FullScreen),
    Line,
    Named("ui.toggle-status-bar", || t!("menu.status_bar")),
    Do("ui.status-bar-widgets"),
    Named("ui.toggle-toolbar", || t!("menu.toolbar")),
    Under(|| t!("menu.menus_and_toolbars"), MENUS_AND_TOOLBARS),
    Do("ui.set-background-picture"),
    Do("ui.remove-background-picture"),
    Under(|| t!("menu.navigation_bar"), NAVIGATION_BAR),
    Named("ui.toggle-presentation-assistant", || {
        t!("menu.presentation_assistant")
    }),
    Line,
    Do("ui.zoom-in"),
    Do("ui.zoom-out"),
    Do("ui.zoom-reset"),
];

const MENUS_AND_TOOLBARS: &[Entry] = &[
    Do("own-menus.add-to-toolbar"),
    Do("own-menus.add-to-menu"),
    Do("own-menus.hide-item"),
];

const QUICK_LISTS: &[Entry] = &[
    QuickLists,
    Line,
    Do("own-menus.new-list"),
    Do("own-menus.add-to-list"),
];

const NAVIGATION_BAR: &[Entry] = &[
    Named("ui.navigation-bar-on-top", || t!("navigation_bar.top")),
    Named("ui.navigation-bar-in-status-bar", || {
        t!("navigation_bar.in_status_bar")
    }),
    Named("ui.hide-navigation-bar", || t!("navigation_bar.hidden")),
];

const ACTIVE_EDITOR: &[Entry] = &[
    Named("editor.toggle-soft-wrap", || t!("menu.soft_wrap")),
    Named("editor.toggle-whitespaces", || t!("menu.whitespaces")),
    Named("editor.toggle-line-numbers", || t!("menu.line_numbers")),
    Named("editor.toggle-indent-guides", || t!("menu.indent_guides")),
    Named("editor.toggle-sticky-lines", || t!("menu.sticky_lines")),
    Named("editor.toggle-breadcrumbs", || t!("menu.breadcrumbs")),
    Named("editor.toggle-inlay-hints", || t!("menu.inlay_hints")),
    Named("editor.toggle-code-vision", || t!("menu.code_vision")),
    Line,
    Do("editor.increase-font-size"),
    Do("editor.decrease-font-size"),
    Do("editor.reset-font-size"),
    Line,
    Do("editor.highlighting-level"),
];

const NAVIGATE: &[Entry] = &[
    Do("ui.search-everywhere"),
    Do("ui.go-to-class"),
    Do("ui.go-to-file"),
    Do("ui.go-to-symbol"),
    Do("ui.go-to-text"),
    Do("editor.go-to-line"),
    Line,
    Do("ui.navigation-bar"),
    Do("navigation.back"),
    Do("navigation.forward"),
    Do("navigation.last-edit-location"),
    Do("navigation.next-edit-location"),
    Line,
    Under(|| t!("menu.bookmarks"), BOOKMARKS),
    Do("navigation.select-in"),
    Line,
    Do("editor.go-to-declaration"),
    Do("editor.go-to-implementation"),
    Do("editor.go-to-type-declaration"),
    Do("editor.go-to-super-method"),
    Do("editor.go-to-test"),
    Do("editor.go-to-related-symbol"),
    Line,
    Do("navigation.file-structure"),
    Do("editor.type-hierarchy"),
    Do("editor.call-hierarchy"),
    Line,
    Do("editor.next-error"),
    Do("editor.previous-error"),
    Do("editor.next-change"),
    Do("editor.previous-change"),
    Do("navigation.next-method"),
    Do("navigation.previous-method"),
    Do("editor.next-occurrence"),
    Do("editor.previous-occurrence"),
];

const BOOKMARKS: &[Entry] = &[
    Do("bookmarks.toggle"),
    Do("bookmarks.toggle-with-mnemonic"),
    Do("bookmarks.show"),
    Line,
    Do("bookmarks.next"),
    Do("bookmarks.previous"),
];

const CODE: &[Entry] = &[
    Do("editor.override-methods"),
    Do("editor.implement-members"),
    Do("editor.generate"),
    Line,
    Do("editor.surround-with"),
    Do("editor.unwrap"),
    Under(|| t!("menu.folding"), FOLDING),
    Line,
    Do("editor.insert-live-template"),
    Do("editor.surround-with-live-template"),
    Do("editor.save-as-live-template"),
    Line,
    Under(|| t!("menu.completion"), COMPLETION),
    Do("editor.show-intentions"),
    Line,
    Do("editor.comment-line"),
    Do("editor.comment-block"),
    Do("editor.fix-doc-comment"),
    Line,
    Do("editor.reformat"),
    Do("editor.reformat-file"),
    Do("editor.reformat-with-prettier"),
    Do("editor.auto-indent-lines"),
    Do("editor.optimize-imports"),
    Do("editor.convert-indents-to-spaces"),
    Do("editor.convert-indents-to-tabs"),
    Line,
    Do("editor.move-statement-up"),
    Do("editor.move-statement-down"),
    Do("editor.move-element-left"),
    Do("editor.move-element-right"),
    Do("editor.move-line-up"),
    Do("editor.move-line-down"),
    Line,
    Do("editor.inspect-code"),
    Do("editor.code-cleanup"),
    Do("editor.silent-code-cleanup"),
    Do("editor.configure-inlay-hints"),
];

const FOLDING: &[Entry] = &[
    Do("editor.unfold"),
    Do("editor.unfold-recursively"),
    Do("editor.unfold-all"),
    Line,
    Do("editor.fold"),
    Do("editor.fold-recursively"),
    Do("editor.fold-all"),
];

const COMPLETION: &[Entry] = &[
    Do("editor.complete"),
    Do("editor.type-matching-completion"),
    Line,
    Do("editor.expand-word"),
    Do("editor.expand-word-back"),
    Line,
    Do("editor.complete-statement"),
];

const REFACTOR: &[Entry] = &[
    Do("editor.refactor-this"),
    Line,
    Do("editor.rename"),
    Do("editor.rename-file"),
    Do("editor.change-signature"),
    Line,
    Under(|| t!("menu.extract"), EXTRACT),
    Do("editor.inline"),
    Line,
    Do("editor.move-symbol"),
    Do("editor.copy-to"),
    Do("editor.safe-delete"),
    Line,
    Do("editor.convert-parameters"),
    Do("editor.convert-export"),
    Do("editor.convert-import"),
];

const EXTRACT: &[Entry] = &[
    Do("editor.introduce-variable"),
    Do("editor.introduce-constant"),
    Do("editor.introduce-field"),
    Do("editor.introduce-parameter"),
    Do("editor.introduce-destructuring"),
    Line,
    Do("editor.extract-method"),
    Do("editor.extract-type-alias"),
    Do("editor.extract-interface"),
];

// What a person runs (docs/decisions/0201), then the debugger (docs/decisions/0203).
const RUN: &[Entry] = &[
    Do("runs.run"),
    Do("runs.debug"),
    Do("runs.stop"),
    Line,
    Do("runs.run-anything"),
    Do("runs.choose-and-run"),
    Do("runs.choose-and-debug"),
    Do("runs.show-running"),
    Do("runs.edit-configurations"),
    Do("runs.choose-runtime"),
    Line,
    Do("runs.run-at-caret"),
    Do("runs.debug-at-caret"),
    Do("runs.cover-at-caret"),
    Do("tests.run-all"),
    Line,
    Do("debugger.attach-to-process"),
    Do("debugger.resume"),
    Do("debugger.pause"),
    Under(|| t!("menu.debugging"), DEBUGGING),
    Line,
    Do("debugger.toggle-breakpoint"),
    Do("debugger.breakpoints"),
    Do("debugger.mute-breakpoints"),
];

const DEBUGGING: &[Entry] = &[
    Do("debugger.step-over"),
    Do("debugger.step-into"),
    Do("debugger.smart-step-into"),
    Do("debugger.step-out"),
    Do("debugger.run-to-cursor"),
    Line,
    Do("debugger.evaluate-expression"),
    Do("debugger.show-execution-point"),
];

const TOOLS: &[Entry] = &[
    Do("terminal.new-tab"),
    Do("terminal.new-predefined-session"),
    Do("terminal.start-ssh-session"),
    Line,
    Do("agent.start-claude-code"),
    Do("app.show-agent-changes"),
    Do("app.undo-agent-changes"),
    Do("app.redo-agent-changes"),
    Line,
    Do("plugins.toggle"),
    Do("app.plugin-permissions"),
    Do("lsp.restart"),
    Line,
    Do("editor.open-in-external-editor"),
    Under(|| t!("menu.quick_lists"), QUICK_LISTS),
];

const GIT: &[Entry] = &[
    // The field of the message, as Cmd+K; the window itself is among the tool windows.
    Named("git.show-commit-window", || t!("menu.commit")),
    Do("git.push"),
    Do("git.pull"),
    Do("git.fetch"),
    Line,
    // They ask for a branch and for the way; a merge and a rebase without options are in the list of the branches.
    Do("git.pull-with-options"),
    Do("git.merge-with-options"),
    Do("git.rebase-with-options"),
    Line,
    Do("git.continue"),
    Do("git.abort"),
    Do("git.skip-commit"),
    Line,
    Do("git.branches"),
    Do("git.new-branch"),
    Do("git.new-tag"),
    Do("git.clean-up-branches"),
    Do("git.worktrees"),
    Do("git.toggle-log"),
    Do("git.manage-remotes"),
    Do("git.create-repository"),
    Line,
    Under(|| t!("menu.uncommitted_changes"), UNCOMMITTED),
    Under(|| t!("menu.patch"), PATCH),
    Do("git.show-diff"),
    Do("git.show-file-diff"),
    Do("editor.annotate"),
    Do("editor.compare-beside"),
    Do("git.show-history-for-selection"),
    Do("git.resolve-conflicts"),
    Line,
    Do("editor.copy-hosting-link"),
    Do("git.show-console"),
    Do("git.cancel"),
];

const UNCOMMITTED: &[Entry] = &[
    Do("git.shelve"),
    Do("git.show-shelf"),
    Line,
    Do("git.stash"),
    Do("git.unstash"),
    Line,
    Do("git.rollback"),
];

const PATCH: &[Entry] = &[
    Do("git.create-patch"),
    Do("git.copy-as-patch"),
    Line,
    Do("git.apply-patch"),
    Do("git.apply-patch-from-clipboard"),
];

const WINDOW: &[Entry] = &[
    Line,
    Under(|| t!("menu.active_tool_window"), ACTIVE_TOOL_WINDOW),
    Under(|| t!("menu.editor_tabs"), EDITOR_TABS),
    Under(|| t!("menu.layouts"), LAYOUTS),
    Named("ui.show-background-operations", || t!("menu.processes")),
    Line,
    Do("app.next-project"),
    Do("app.previous-project"),
    Line,
    OfWindow(Act::TabBar),
    OfWindow(Act::MergeAll),
];

const LAYOUTS: &[Entry] = &[
    Do("ui.layouts"),
    Do("ui.restore-layout"),
    Line,
    Do("ui.save-layout"),
    Do("ui.save-layout-as"),
    Do("ui.rename-layout"),
    Do("ui.delete-layout"),
];

const ACTIVE_TOOL_WINDOW: &[Entry] = &[
    Do("ui.hide-active-tool-window"),
    Do("ui.hide-all-tool-windows"),
    Do("ui.jump-to-last-tool-window"),
    Do("ui.focus-editor"),
    Line,
    Do("ui.stretch-tool-window"),
    Do("ui.shrink-tool-window"),
    Do("ui.maximize-tool-window"),
    Line,
    Do("ui.next-tool-window-tab"),
    Do("ui.previous-tool-window-tab"),
];

const EDITOR_TABS: &[Entry] = &[
    Do("ui.next-tab"),
    Do("ui.previous-tab"),
    Do("editor.show-hidden-tabs"),
    Line,
    Do("editor.split-right"),
    Do("editor.split-down"),
    Do("editor.unsplit"),
    Do("editor.unsplit-all"),
    Line,
    Do("editor.pin-tab"),
    Do("editor.keep-tab-open"),
    Named("editor.toggle-tabs-preview", || t!("menu.preview_tab")),
    Line,
    Do("editor.close-tab"),
    Do("editor.close-other-tabs"),
    Do("editor.close-all-tabs"),
    Do("editor.close-unmodified-tabs"),
    Do("editor.close-tabs-to-the-left"),
    Do("editor.close-tabs-to-the-right"),
    Do("editor.close-all-but-pinned-tabs"),
    Line,
    Do("navigation.reopen-closed-tab"),
];

const HELP: &[Entry] = &[
    Do("ui.find-action"),
    Do("ui.keymap-sheet"),
    Line,
    Do("app.show-log"),
    Do("app.collect-logs"),
];

/// The names of the menus of the bar, without the one of the application: `File`.
pub(crate) fn names() -> impl Iterator<Item = &'static str> {
    let places = MENUS.iter().map(|(place, _)| *place);
    let places = places.filter(|place| *place != Place::Application);
    places.map(native::id_of)
}

/// Every command the menus have, once for each item.
pub fn commands() -> Vec<&'static str> {
    fn add(entries: &[Entry], all: &mut Vec<&'static str>) {
        for entry in entries {
            match entry {
                Do(id) | Named(id, _) => all.push(*id),
                Under(_, entries) => add(entries, all),
                Line | OfWindow(_) | ToolWindows | RecentProjects | QuickLists => {}
            }
        }
    }
    let mut all = Vec::new();
    for (_, entries) in MENUS {
        add(entries, &mut all);
    }
    all
}

/// Where every command of the menus is, as [`place_of`] says it, with its number in the order of the menus; the ones right in
/// the menu of the application are not here.
pub(crate) fn places() -> HashMap<&'static str, (usize, String)> {
    fn add(
        way: &str,
        entries: &[Entry],
        number: &mut usize,
        all: &mut HashMap<&'static str, (usize, String)>,
    ) {
        for entry in entries {
            match entry {
                Do(id) | Named(id, _) if !way.is_empty() => {
                    *number += 1;
                    all.entry(id).or_insert_with(|| (*number, way.to_owned()));
                }
                Under(title, entries) => {
                    let way = match way {
                        "" => title().into_owned(),
                        way => format!("{way} > {}", title()),
                    };
                    add(&way, entries, number, all);
                }
                _ => {}
            }
        }
    }
    let (mut all, mut number) = (HashMap::new(), 0);
    for (place, entries) in MENUS {
        let menu = match place {
            Place::Application => "",
            place => native::id_of(*place),
        };
        add(menu, entries, &mut number, &mut all);
    }
    all
}

/// Where a command is in the menus, as a person reads it: `Edit > Find`. `None`: in none of them, or right in the menu of
/// the application.
pub(crate) fn place_of(command: &str) -> Option<String> {
    MENUS.iter().find_map(|(place, entries)| {
        let within = way(entries, command)?;
        let menu = (*place != Place::Application).then(|| native::id_of(*place).to_owned());
        let titles: Vec<String> = menu.into_iter().chain(within).collect();
        (!titles.is_empty()).then(|| titles.join(" > "))
    })
}

/// The titles of the menus inside of `entries` that lead to a command.
fn way(entries: &[Entry], command: &str) -> Option<Vec<String>> {
    entries.iter().find_map(|entry| match entry {
        Do(id) | Named(id, _) => (*id == command).then(Vec::new),
        Under(title, entries) => {
            let mut inside = way(entries, command)?;
            inside.insert(0, title().into_owned());
            Some(inside)
        }
        Line | OfWindow(_) | ToolWindows | RecentProjects | QuickLists => None,
    })
}
