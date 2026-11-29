# macOS: let an application show the tab bar of the system

Draft of a proposal to <https://github.com/zed-industries/zed> (GPUI), not sent. Version: `gpui-pre-macos` 0.3.14 as
gpui-kit 0.11.0 takes it. Our change: `third_party/patches/0008-system-tab-bar-of-macos.patch` (the line "Changed by The
WebCyclone Authors" at the top of the file is ours and is not a part of the proposal). Our change is unconditional, as the
only application we build wants it; the proposal makes it a choice of the application.

## Problem

Windows with the same `tabbing_identifier` become tabs of one window of macOS, and the system draws its tab bar for them.
The platform of macOS hides that bar unconditionally: `add_titlebar_accessory_view_controller` sets the accessory view of
the tab bar hidden and its height to 0, because Zed draws a strip of its own from `SystemWindowTabController`. It also
overrides `selectNextTab:` and `selectPreviousTab:` without calling `super`: Show Next Tab and Show Previous Tab of the
Window menu go to that controller, which knows only the groups it saw at the opening of a window or through Merge All
Windows of the menu. A group merged with `Window::merge_all_windows` after the windows opened is not in it, so the items
do nothing; a group that GPUI added at the opening of a window (the preference "Prefer tabs: Always", or a full-screen
window) is switched by the controller.

An application that wants the tabs of the system — not a strip of its own — gets tabs that cannot be seen: the window
shows one of them, the others are reachable only by code.

## Proposed change

A choice of the application, for example `WindowOptions::system_tab_bar: bool` (or a setting of the application, since
`setAllowsAutomaticWindowTabbing:` is a class setting too), false by default, so Zed keeps what it has:

- true: `addTitlebarAccessoryViewController:` is not touched, the tab bar of the system is laid out as by AppKit;
  `selectNextTab:` and `selectPreviousTab:` call `super` and are not passed to `SystemWindowTabController`.
- false: as now.

`moveTabToNewWindow:`, `mergeAllWindows:` and `toggleTabBar:` already call `super` and need no change.

Our test (`crates/app/tests/system_tabs.rs`) opens two windows of one group in a real application, merges them and
checks that the title area of the window — the height of its frame above its content — grows by the tab bar: 32 px
alone, 68 px with two tabs on macOS 26; 32 px with two tabs without the change.
