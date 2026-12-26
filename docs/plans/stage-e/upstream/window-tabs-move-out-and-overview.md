# WindowHandle: no way to move a tab to a window of its own, nor to show all tabs

Draft of an issue for <https://github.com/anomalyco/rune>, not sent. Revision: `3ed4d2b45efce6b40c8e495059f2f972b6cf31e1`,
crate `rune-host` (`window/handle/tabbing.rs`, `platform/macos/tabbing.rs`). There is no patch: our copy of Rune has
`rune-kit-core` only.

## Problem

AppKit adds its items of the tabs to the menu Window that is there when the program has started. Rune makes the menu
later, so a program with `MacWindowOptions::tabbing_identifier` has to give these items itself. `WindowHandle` has
`merge_all_windows` and `toggle_tab_bar`, but nothing for the two others: Move Tab to New Window and Show All Tabs.

A program also cannot tell whether the row of the tabs is there: it cannot write Show Tab Bar or Hide Tab Bar as the
system does, nor make an item gray that would do nothing.

## Proposed change

Beside the two that are there, with the same rules (a live window with a title that is no panel and may have tabs, on
the thread of the interface; `false` otherwise and on other systems):

- `WindowHandle::move_tab_to_new_window() -> bool`: `-[NSWindow moveTabToNewWindow:]`;
- `WindowHandle::toggle_tab_overview() -> bool`: `-[NSWindow toggleTabOverview:]`;
- `WindowHandle::tab_group() -> Option<TabGroup>` with the number of the windows in the group and whether its row is
  in sight: `NSWindow.tabGroup`, `NSWindowTabGroup.windows` and `isTabBarVisible`.

Our items: `crates/ui/src/projects/menu/table.rs` (`WINDOW`), `crates/ui/src/projects/native.rs` (`Act`).
