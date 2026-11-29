//! The windows of the projects (UI-8, docs/decisions/0040, 0043): their titles, their order, which one is in
//! front, and the way from one to the next.
//!
//! On macOS the windows of the projects are the tabs of one window of the system: they have one tabbing
//! identifier, and a project that opens joins the group of tabs of the window in front — the one where the
//! command was run, the one in front when the system sends a directory. A tab the user moved to a window of
//! its own stays there. The tab bar is the system's (patch 0008 of `third_party/gpui-pre-macos`). Windows and
//! Linux have no tabs of windows: there every project is a window of its own, the calls below change nothing.

use std::path::{Path, PathBuf};

use gpui_kit::{AnyWindowHandle, App, WindowId};
use rust_i18n::t;
use webcyclone_ui::alive::Alive;

use crate::{Application, projects::projects_in_open_order};

/// The group of tabs of the windows of the projects.
pub(crate) const PROJECTS: &str = "dev.webcyclone.projects";

/// What the windows of the other groups are called while a new project joins one: the system merges all the
/// windows of a group, and the new one must join one group only.
const ASIDE: &str = "dev.webcyclone.projects-aside";

/// The group of the window without a project: never with the projects.
pub(crate) const WITHOUT_PROJECT: &str = "dev.webcyclone.without-project";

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

/// Gives every window of a project its title: after a project opens or closes, a namesake may come or go.
pub(crate) fn retitle(cx: &mut App) {
    let open = projects_in_open_order(cx);
    let roots: Vec<PathBuf> = open.iter().map(|app| app.paths.root().to_owned()).collect();
    for (app, title) in open.iter().zip(titles(&roots)) {
        let _ = app.window.update(cx, |_, window, _| {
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

/// The open projects in the order of the tabs. `known`: the group of a window that cannot be asked now, the
/// one whose update is running.
pub(crate) fn ordered(
    known: Option<(WindowId, Option<Vec<WindowId>>)>,
    cx: &mut App,
) -> Vec<Application> {
    let open = projects_in_open_order(cx);
    let windows: Vec<WindowId> = open.iter().map(|app| app.window.window_id()).collect();
    let groups: Vec<_> = open
        .iter()
        .map(|app| {
            let id = app.window.window_id();
            match &known {
                Some((window, group)) if *window == id => (id, group.clone()),
                _ => (id, group_of(app.window, cx)),
            }
        })
        .collect();
    let group_of = |window| {
        let found = groups.iter().find(|(id, _)| *id == window);
        found.and_then(|(_, group)| group.clone())
    };
    let ordered = in_tab_order(&windows, group_of);
    let by_window = |window: &WindowId| open.iter().find(|app| app.window.window_id() == *window);
    ordered.iter().filter_map(by_window).cloned().collect()
}

/// Where a new project goes and which windows step aside meanwhile: the window of a project nearest to the
/// front, other than the new one, and its group; the windows of the projects in no group with it.
pub(crate) fn join_plan(
    new: WindowId,
    projects: &[WindowId],
    front_to_back: &[WindowId],
    group_of: impl Fn(WindowId) -> Option<Vec<WindowId>>,
) -> Option<(WindowId, Vec<WindowId>)> {
    let others: Vec<WindowId> = projects.iter().copied().filter(|id| *id != new).collect();
    let in_front = front_to_back.iter().find(|id| others.contains(id));
    let target = *in_front.or(others.last())?;
    let group = group_of(target).unwrap_or_else(|| vec![target]);
    if group.contains(&new) {
        return None; // the system put it there when it opened
    }
    let aside = others.into_iter().filter(|id| !group.contains(id));
    Some((target, aside.collect()))
}

/// The window of a project that just opened joins the group of tabs of the window in front, and its tab is
/// the one shown (macOS; elsewhere nothing happens).
pub(crate) fn join_front_group(new: AnyWindowHandle, cx: &mut App) {
    let projects: Vec<AnyWindowHandle> = projects_in_open_order(cx)
        .iter()
        .map(|app| app.window)
        .collect();
    let ids: Vec<WindowId> = projects.iter().map(AnyWindowHandle::window_id).collect();
    let stack = cx.window_stack().unwrap_or_default();
    let stack: Vec<WindowId> = stack.iter().map(AnyWindowHandle::window_id).collect();
    let groups: Vec<_> = projects
        .iter()
        .map(|window| (window.window_id(), group_of(*window, cx)))
        .collect();
    let group = |window: WindowId| {
        let found = groups.iter().find(|(id, _)| *id == window);
        found.and_then(|(_, group)| group.clone())
    };
    let Some((target, aside)) = join_plan(new.window_id(), &ids, &stack, group) else {
        return;
    };
    let handle = |id: WindowId| {
        projects
            .iter()
            .copied()
            .find(|window| window.window_id() == id)
    };
    let aside: Vec<AnyWindowHandle> = aside.into_iter().filter_map(handle).collect();
    let set = |window: AnyWindowHandle, group: &'static str, cx: &mut App| {
        let _ = window.update(cx, |_, window, _| {
            window.set_tabbing_identifier(Some(group.to_owned()));
        });
    };
    for window in &aside {
        set(*window, ASIDE, cx);
    }
    if let Some(target) = handle(target) {
        let _ = target.update(cx, |_, window, _| window.merge_all_windows());
    }
    // The system merges on the main queue, after this: then the other groups are projects again, and the new
    // tab is the one in front.
    let alive = Alive::of(cx);
    cx.spawn(async move |cx| {
        if !alive.is_alive() {
            return;
        }
        cx.update(|cx| {
            for window in aside {
                set(window, PROJECTS, cx);
            }
            let _ = new.update(cx, |_, window, _| window.activate_window());
        });
    })
    .detach();
}

/// Brings the window of the project to the front, its tab too, and the application with it.
pub(crate) fn activate(app: &Application, cx: &mut App) {
    let _ = app
        .window
        .update(cx, |_, window, _| window.activate_window());
    cx.activate(true);
}

/// The project `by` places after the one of `window` in the order of the projects, round: through the tabs of
/// a window, then into the next window. `group`: the tabs of `window`, which is being updated.
pub(crate) fn step(
    window: WindowId,
    group: Option<Vec<WindowId>>,
    by: isize,
    cx: &mut App,
) -> Option<Application> {
    let open = ordered(Some((window, group)), cx);
    let here = open
        .iter()
        .position(|app| app.window.window_id() == window)?;
    let count = open.len() as isize;
    let next = (here as isize + by).rem_euclid(count) as usize;
    Some(open[next].clone())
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
    /// UI-8: a new project joins the window of a project nearest to the front; the windows of the other
    /// groups step aside; nothing to do when the system put it in that group already.
    #[test]
    fn ui8_a_new_project_joins_the_group_of_the_window_in_front() {
        let ids: Vec<WindowId> = (1..=5).map(|n| WindowId::from(n as u64)).collect();
        let [a, b, c, d, new] = ids[..] else {
            unreachable!()
        };
        // a and b are tabs of one window, c has a window of its own (moved out), d is not a project.
        let group = |window| match window {
            w if w == a || w == b => Some(vec![a, b]),
            _ => None,
        };
        let projects = [a, b, c, new];
        // The command came from c, which is in front.
        assert_eq!(
            join_plan(new, &projects, &[new, c, d, b, a], group),
            Some((c, vec![a, b]))
        );
        // From b: a is in its group, c steps aside.
        assert_eq!(
            join_plan(new, &projects, &[d, b, c, a], group),
            Some((b, vec![c]))
        );
        // The system does not say the order: the one opened last.
        assert_eq!(join_plan(new, &projects, &[], group), Some((c, vec![a, b])));
        // Alone.
        assert_eq!(join_plan(new, &[new], &[new], group), None);
        // Put into the group of b when it opened.
        let with_new =
            |window| (window == a || window == b || window == new).then(|| vec![a, b, new]);
        assert_eq!(join_plan(new, &projects, &[b], with_new), None);
    }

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
