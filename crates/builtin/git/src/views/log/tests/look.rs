//! What the log looks like (G45, docs/decisions/0197): its columns, what is highlighted in it, what is beside the commits,
//! and the keys that go along the graph. The difference beside them needs the plugin: `crates/app/tests/git_views`.

use super::*;
use crate::log::look::Part as Looks;

fn toggle(window: &mut Opened, part: Looks) {
    run(&mut window.rt, part.command());
    window.settle();
}

/// The next start: a window whose plugin kept what this one left.
fn next_of(window: &Opened) -> Opened {
    let source = Fake::new();
    let kept = window.source.kept.lock().unwrap().clone();
    *source.kept.lock().unwrap() = kept;
    let mut next = open_of(&source, (1400., 700.), false);
    source.give_all(0, 5);
    next.settle();
    next
}

/// G45, GT-80: each column is there or not, by its command, and the names of the branches stand after the subject or before
/// it; what the person chose is there at the next start.
#[test]
fn g45_gt80_the_columns() {
    let mut window = open_with(5, (1400., 700.), false);
    let columns = |window: &Opened| {
        let keys = [hash_key(0), author_key(0), date_key(0)];
        keys.map(|key| found(&window.rt, &key).is_some())
    };
    let left = |window: &Opened, key: String| window.rect(&key)[0];
    let names_are_left =
        |window: &Opened| left(window, labels_key(0)) < left(window, subject_key(0));
    assert_eq!(columns(&window), [false, true, true]);
    assert!(!names_are_left(&window));

    toggle(&mut window, Looks::Hash);
    assert_eq!(columns(&window), [true, true, true]);
    let hash = words_of(&window.rt, &element(&window.rt, &hash_key(0)));
    assert_eq!(hash, [id(0).to_hex_with_len(8).to_string()]);
    let places = [subject_key(0), hash_key(0), author_key(0), date_key(0)];
    let places = places.map(|key| left(&window, key));
    assert!(places.is_sorted(), "{places:?}");

    toggle(&mut window, Looks::ReferencesOnTheLeft);
    assert!(names_are_left(&window));
    toggle(&mut window, Looks::Author);
    toggle(&mut window, Looks::Date);
    assert_eq!(columns(&window), [true, false, false]);
    let next = next_of(&window);
    assert_eq!(columns(&next), [true, false, false]);
    assert!(names_are_left(&next));

    let changed = [
        Looks::Hash,
        Looks::ReferencesOnTheLeft,
        Looks::Author,
        Looks::Date,
    ];
    for part in changed {
        toggle(&mut window, part);
    }
    assert_eq!(columns(&window), [false, true, true]);
    assert_eq!(window.source.kept(LOOK_KEY), None, "as it was at first");
}

/// G45, GT-81: the subjects of the commits of the person are bold, and the commits that the current branch has stand on a
/// ground of their own. Another branch may be the current one by now, without a new commit: then the log is read again,
/// but only for the one who looks at the marks.
#[test]
fn g45_gt81_the_highlights() {
    let source = Fake::new();
    *source.me.lock().unwrap() = Some("Анна".into());
    let on = |head: u32| {
        let mut refs = (*refs(0)).clone();
        refs.names.push(("refs/heads/topic".into(), id(1)));
        refs.head = Some(id(head));
        Arc::new(refs)
    };
    let mut window = open(&source);
    source.start(on(0));
    let mut part = parts(0, 4, 4).remove(0);
    part.authors.push("Boris".into());
    part.commits[1].author = 1;
    part.commits[1].is_current = true;
    part.commits[2].is_current = true;
    source.give(Fed::Part(part));
    source.done();
    window.settle();
    let weights = |window: &Opened| {
        [0, 1, 2].map(|row| {
            let style = element(&window.rt, &subject_key(row)).text_style;
            style.map_or(0., |style| style.weight)
        })
    };
    let grounds = |window: &Opened| [1, 2, 3].map(|row| element(&window.rt, &commit_key(row)).fill);
    let ([plain, ..], [none, ..]) = (weights(&window), grounds(&window));
    assert_eq!(weights(&window), [plain; 3]);
    assert_eq!(grounds(&window), [none; 3]);

    toggle(&mut window, Looks::MyCommits);
    let [bold, ..] = weights(&window);
    assert!(bold > plain, "{bold} {plain}");
    assert_eq!(weights(&window), [bold, plain, bold]);
    assert_eq!(source.readings(), 1);
    toggle(&mut window, Looks::CurrentBranch);
    a_while(&mut window.rt);
    let [own, ..] = grounds(&window);
    assert_ne!(own, none);
    assert_eq!(grounds(&window), [own, own, none]);
    assert_eq!(source.readings(), 2, "the branch may have changed before");

    let finish = |window: &mut Opened, head: u32| {
        source.start(on(head));
        source.give_parts(parts(0, 4, 4));
        source.done();
        window.settle();
    };
    let switch = |window: &mut Opened, head: u32| {
        *source.refs.lock().unwrap() = on(head);
        source.state.repository_changed();
        window.settle();
        source.readings()
    };
    finish(&mut window, 0);
    assert_eq!(switch(&mut window, 0), 2, "nothing moved");
    assert_eq!(switch(&mut window, 1), 3);
    finish(&mut window, 1);
    a_while(&mut window.rt);
    assert_eq!(grounds(&window), [none; 3]);
    toggle(&mut window, Looks::CurrentBranch);
    assert_eq!(switch(&mut window, 0), 3, "nobody looks at the marks");
}

/// G45, GT-86: without the details the commits have their room, and the keys stay in them; they come back. The difference
/// has a place of its own beside them.
#[test]
fn g45_gt86_the_places_beside_the_commits() {
    let mut window = open_with(5, (1400., 700.), false);
    let width = |window: &Opened| window.rect("git-log-commits")[2];
    let is_there = |window: &Opened, key: &str| found(&window.rt, key).is_some();
    let with = width(&window);
    let details = window.rect(PANEL)[2] + EDGE;
    window.press(&[Key::Enter]);
    assert_eq!(window.focused().as_deref(), Some(FILES));

    toggle(&mut window, Looks::Details);
    assert!(!is_there(&window, PANEL) && !is_there(&window, PANEL_EDGE));
    assert!((width(&window) - with - details).abs() < 0.5);
    window.click(&commit_key(1));
    window.press(&[Key::Enter]);
    assert_eq!(window.focused().as_deref(), Some(LIST), "no files");
    assert!(!is_there(&next_of(&window), PANEL), "kept");

    assert!(!is_there(&window, PREVIEW_EDGE));
    toggle(&mut window, Looks::DiffPreview);
    let wide = width(&window);
    window.drag(PREVIEW_EDGE, 40.);
    assert!((width(&window) - wide - 40.).abs() < 0.5);
    toggle(&mut window, Looks::DiffPreview);
    toggle(&mut window, Looks::Details);
    assert!(is_there(&window, PANEL) && !is_there(&window, PREVIEW_EDGE));
    assert!((width(&window) - with).abs() < 0.5);
}

/// G45, GT-116: the files of a commit without their folders are a list with their paths, also the ones of a merge against its
/// parents; the next commit has such a list too.
#[test]
fn g45_gt116_the_files_without_their_folders() {
    let mut window = open_with(5, (1200., 700.), false);
    assert_eq!(window.tree(FILES), ALL_FILES);
    let flat = [
        "v work 3 files",
        "  c.ts from old/c.ts",
        "  src/a.ts",
        "  src/views/b.ts",
    ];
    toggle(&mut window, Looks::Directories);
    assert_eq!(window.tree(FILES), flat);
    window.click(&file_key(2));
    run(&mut window.rt, SHOW_DIFF);
    assert_eq!(*window.source.opened.lock().unwrap(), ["000000 src/a.ts"]);
    window.click(&commit_key(1));
    assert_eq!(window.tree(FILES), flat);

    *window.source.parents.lock().unwrap() = 2;
    run(&mut window.rt, commands::TO_PARENTS);
    window.click(&commit_key(2));
    let rows = window.tree(FILES);
    assert_eq!(rows.len(), 8, "{rows:?}");
    assert_eq!(rows[5..], flat[1..]);
    toggle(&mut window, Looks::Directories);
    assert_eq!(window.tree(FILES)[1..6], ALL_FILES[1..]);
}

/// G45, GT-82: ← goes to the first parent of the commit, past the rows between them, and → to a child of it; nothing moves
/// where the graph ends.
#[test]
fn g45_gt82_the_keys_go_along_the_graph() {
    let source = Fake::new();
    let mut window = open(&source);
    source.start(refs(0));
    // A merge of 1 and 2, whose base is 3.
    let mut layout = Layout::default();
    let commits: [&[u32]; 4] = [&[1, 2], &[3], &[3], &[]];
    for (commit, parents) in (0..).zip(commits) {
        layout.push(commit, parents);
    }
    let mut part = flat(0, 4);
    part.graph = Some(layout.take());
    source.give(Fed::Part(part));
    source.done();
    window.settle();
    let mut went = |key: Key| {
        window.press(&[key]);
        assert_eq!(window.focused().as_deref(), Some(LIST));
        window.selected()
    };
    let to_parents = [Key::Left, Key::Left, Key::Left].map(&mut went);
    assert_eq!(to_parents, [Some(1), Some(3), Some(3)]);
    let to_children = [Key::Right, Key::Right, Key::Right].map(&mut went);
    assert_eq!(to_children, [Some(1), Some(0), Some(0)]);
    window.click(&commit_key(2));
    window.press(&[Key::Left]);
    assert_eq!(window.selected(), Some(3));
}

/// G45, GT-79: only the first parents, or no merges, is a filter of the reading, which is kept; a commit that is not under it
/// takes it away with the others.
#[test]
fn g45_gt79_the_first_parents_and_the_merges() {
    let mut window = open_with(5, (1400., 700.), false);
    let source = window.source.clone();
    toggle(&mut window, Looks::FirstParent);
    toggle(&mut window, Looks::NoMerges);
    assert_eq!(source.readings(), 3);
    let of = |reading: usize| {
        let filter = source.filter(reading);
        (filter.first_parent, filter.no_merges)
    };
    assert_eq!([of(1), of(2)], [(true, false), (true, true)]);
    let next = next_of(&window);
    let filter = next.source.filter(0);
    assert_eq!((filter.first_parent, filter.no_merges), (true, true));

    source.give_all(0, 2);
    window.settle();
    source.state.select(id(4).to_string());
    window.settle();
    assert_eq!(of(3), (false, false));
    assert!(!source.state.look().has(Looks::FirstParent));
    source.give_all(0, 5);
    window.settle();
    assert_eq!(window.selected_commit(), Some(id(4)));
}

/// G45: the button of the bar opens the list of what the log may have.
#[test]
fn g45_the_button_of_the_view_options() {
    let mut window = open_with(5, (1200., 700.), false);
    window.host.take_ran();
    window.click(OPTIONS_BUTTON);
    assert_eq!(window.host.take_ran(), [commands::VIEW_OPTIONS]);
}
