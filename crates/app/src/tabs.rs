//! The windows of the projects (UI-8, docs/decisions/0040): their titles, their order, which one is in
//! front, and the way from one to the next.
//!
//! The windows of the projects are meant to be the tabs of one window of macOS. GPUI 0.3.14 hides the tab
//! bar of the system (`gpui-pre-macos`, `add_titlebar_accessory_view_controller`), so a tab behind another
//! could not be seen; until GPUI shows it, every project has a window of its own, as on Windows and Linux.
//! The order follows the groups of tabs of the system wherever there are some.

use std::path::{Path, PathBuf};

use gpui_kit::{AnyWindowHandle, App, WindowId};
use rust_i18n::t;

use crate::{Application, projects::roots_in_open_order};

/// The titles of the windows of the projects with these roots, in the same order: the name of the
/// directory; when another open project has a directory of the same name, as much of the path above as
/// tells them apart.
pub(crate) fn titles(roots: &[PathBuf]) -> Vec<String> {
    let name = |root: &Path| {
        let name = root.file_name().unwrap_or(root.as_os_str());
        name.to_string_lossy().into_owned()
    };
    roots
        .iter()
        .map(|root| {
            let own = name(root);
            let namesakes: Vec<&PathBuf> = roots
                .iter()
                .filter(|other| *other != root && name(other) == own)
                .collect();
            if namesakes.is_empty() {
                return own;
            }
            let above = |root: &Path, depth: usize| -> String {
                let parent = root.parent().unwrap_or(Path::new(""));
                let components: Vec<_> = parent.components().collect();
                let start = components.len().saturating_sub(depth);
                let tail: PathBuf = components[start..].iter().collect();
                tail.to_string_lossy().into_owned()
            };
            let deepest = root.components().count();
            let depth = (1..=deepest)
                .find(|depth| {
                    let mine = above(root, *depth);
                    namesakes.iter().all(|other| above(other, *depth) != mine)
                })
                .unwrap_or(deepest);
            let parent = above(root, depth);
            t!("projects.title", name = own, parent = parent).into_owned()
        })
        .collect()
}

/// Gives every window of a project its title, of a project that waits too (REL-3): after a project opens or
/// closes, a namesake may come or go.
pub(crate) fn retitle(cx: &mut App) {
    let open = roots_in_open_order(cx);
    let roots: Vec<PathBuf> = open.iter().map(|(_, root)| root.clone()).collect();
    for ((window, _), title) in open.iter().zip(titles(&roots)) {
        let _ = window.update(cx, |_, window, _| {
            if window.window_title() != title {
                window.set_window_title(&title);
            }
        });
    }
}

/// The windows in the order of the tabs of the system: a window in a group of tabs brings the group in its
/// order where the first window of the group is; a window of its own stays where it was opened.
pub(crate) fn in_tab_order(
    open: &[WindowId],
    group_of: impl Fn(WindowId) -> Option<Vec<WindowId>>,
) -> Vec<WindowId> {
    let mut ordered: Vec<WindowId> = Vec::with_capacity(open.len());
    for &window in open {
        if ordered.contains(&window) {
            continue;
        }
        match group_of(window) {
            Some(group) if group.contains(&window) => {
                let members = group.into_iter().filter(|member| open.contains(member));
                ordered.extend(
                    members
                        .filter(|member| !ordered.contains(member))
                        .collect::<Vec<_>>(),
                );
            }
            _ => ordered.push(window),
        }
    }
    ordered
}

/// The group of tabs of a window, if the system has one.
pub(crate) fn group_of(window: AnyWindowHandle, cx: &mut App) -> Option<Vec<WindowId>> {
    let tabs = window
        .update(cx, |_, window, _| window.tabbed_windows())
        .ok()??;
    Some(tabs.into_iter().map(|tab| tab.id).collect())
}

/// Brings the window of the project to the front, its tab too, and the application with it.
pub(crate) fn activate(app: &Application, cx: &mut App) {
    activate_window(app.window, cx);
}

/// The same by the window of a project, also of one that waits: in front, it is put together (REL-3).
pub(crate) fn activate_window(window: AnyWindowHandle, cx: &mut App) {
    let _ = window.update(cx, |_, window, _| window.activate_window());
    cx.activate(true);
}

/// The window of the project `by` places after the one of `window` in the order of the projects, round; the
/// projects that wait are among them (REL-3).
pub(crate) fn step(window: WindowId, by: isize, cx: &mut App) -> Option<AnyWindowHandle> {
    let open = crate::project_windows(cx);
    let here = open
        .iter()
        .position(|shown| shown.window.window_id() == window)?;
    let count = open.len() as isize;
    let next = (here as isize + by).rem_euclid(count) as usize;
    Some(open[next].window)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn titles_of(roots: &[&str]) -> Vec<String> {
        let roots: Vec<PathBuf> = roots.iter().map(PathBuf::from).collect();
        titles(&roots)
    }

    /// UI-8: the name of the directory, and of namesakes as much of the path above as tells them apart.
    #[test]
    fn ui8_a_window_is_called_by_its_directory_and_namesakes_by_their_parents() {
        assert_eq!(titles_of(&["/work/app", "/work/lib"]), ["app", "lib"]);
        assert_eq!(
            titles_of(&["/work/app", "/home/app", "/work/lib"]),
            ["app — work", "app — home", "lib"]
        );
        assert_eq!(
            titles_of(&["/a/x/app", "/b/x/app"]),
            ["app — a/x", "app — b/x"]
        );
        assert_eq!(titles_of(&["/app", "/x/app"]), ["app — /", "app — x"]);
        assert_eq!(titles_of(&["/"]), ["/"]);
    }

    /// UI-8: a group of tabs keeps its order where its first window is; a window of its own stays.
    #[test]
    fn ui8_the_projects_follow_the_order_of_the_tabs() {
        let ids: Vec<WindowId> = (1..=5).map(|n| WindowId::from(n as u64)).collect();
        let [a, b, c, d, e] = ids[..] else {
            unreachable!()
        };
        let none = |_| None;
        assert_eq!(in_tab_order(&[a, b, c], none), [a, b, c]);
        // a, c and e are tabs of one window in the order e, a, c; b and d have windows of their own.
        let group = |window| [a, c, e].contains(&window).then(|| vec![e, a, c]);
        assert_eq!(in_tab_order(&[a, b, c, d, e], group), [e, a, c, b, d]);
        // A tab of a window that is not a project is left out.
        let group = |window| (window == a).then(|| vec![b, a]);
        assert_eq!(in_tab_order(&[a, c], group), [a, c]);
    }
}
