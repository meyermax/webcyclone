//! The panel of the selected commit, or of several (G10, docs/decisions/0197): the files of all of them as one tree, and
//! the message of each under it (GIT-6, UI-26, docs/decisions/0151, 0167): its bar — Show Diff, Expand All, Collapse
//! All —, the changed files as a tree in the colors of their kinds, and under them the message, the author, the
//! committer when it is another one, what a merge is compared with, and the id with Copy; of the only commit also what
//! its signature is worth, and the branches and the tags that have it (G13).
//!
//! Keys in the files: Up and Down, Page Up and Page Down, Home and End; Right opens a folder; Left closes it, and goes
//! back to the commits from a file; Enter and a double click show the difference of a file, or open and close a folder.
//! The right button on a file opens its menu.

use std::rc::Rc;

use rune::{El, Key, KeyEvent, PointerHandler, ScrollSpec, Tx, TxHandler, col, el, row, text};
use webcyclone_plugin_api::{
    icons::{ActionIcon, Icon},
    texts::Message,
    themes::ColorRole,
};
use webcyclone_view_api::{Glyph, Look, MenuLine};

use super::{
    super::{
        jira::card,
        parts::{Given, SMALL_TEXT, Tool, bar_height, of_change, small},
        rows::{Arrow, Form, List, Row},
    },
    BAR, FILE_ROW, Log, PANEL_EDGE, Spot, button, count_of_files, glyph, icon, links,
    model::{Model, Panel, Shown},
    write_date,
};
use crate::{
    history::{file, part, show::ALL_FILES},
    hosting::{COPY_COMMIT, OPEN_COMMIT},
    log::{
        ChangeKind, Details, ObjectId, Zone,
        about::{Containing, Signature, Verdict},
        commands::{
            COLLAPSE_ALL, COPY_PATH, COPY_REVISION, EXPAND_ALL, FILE_SELECTED, FILES_KEY,
            JUMP_TO_SOURCE, SHOW_DIFF, TO_PARENTS,
        },
        issues::Issues,
    },
};

/// The key of the panel of the selected commit.
pub const PANEL: &str = "git-log-panel";
/// The key of the tree of its files: it takes the focus.
pub const FILES: &str = "git-log-files";
/// The key of the words that not all of the selected commits are shown.
pub const MORE_SELECTED: &str = "git-log-more-selected";
/// The key of the button Copy beside the id.
pub const COPY_ID: &str = "git-log-copy-id";
/// The keys of the words about the signature of the commit, and about the branches and the tags that have it (G13).
pub const SIGNATURE: &str = "git-log-signature";
pub const BRANCHES_WITH: &str = "git-log-branches-with";
pub const TAGS_WITH: &str = "git-log-tags-with";
/// The id of the link that shows every name in them.
pub const SHOW_ALL: &str = "git-log-show-all";

/// The key of the card of an issue that the message names (G55).
pub fn issue_key(key: &str) -> String {
    format!("git-log-issue:{key}")
}

/// The key of a row of the files, by its place among the rows in sight.
pub fn file_key(row: usize) -> String {
    format!("git-log-file-{row}")
}

/// The key of a button of the bar of the panel, by its command.
pub fn panel_button_key(command: &str) -> String {
    format!("git-log-panel:{command}")
}

/// The rows of the files, as in the reference.
const FILE: Form = Form {
    height: FILE_ROW,
    margin: 0.,
    radius: 0.,
    padding: 4.,
    indent: 14.,
    arrow: 14.,
    picture: 14.,
    gap: 4.,
};

/// The key of the message of a selected commit, by its place among them from the newest one.
pub fn message_key(index: usize) -> String {
    match index {
        0 => "git-log-message".to_owned(),
        _ => format!("git-log-message-{index}"),
    }
}

/// How many names of branches and of tags are there at once, and how many of them at most.
const FEW_NAMES: usize = 5;
const MOST_NAMES: usize = 500;
/// How much of the height of the panel the message and what is under it get at most.
const WORDS: f32 = 0.45;

pub(super) fn view(log: &Rc<Log>, given: &Given, look: &Look) -> El {
    let model = log.model.borrow();
    let words = |key: &str| given.text(key);
    let body = match &model.panel {
        Panel::Empty => said(words("log.no-selection"), "status", look),
        Panel::Loading(_) => said(words("log.loading-commit"), "status", look),
        Panel::Failed(reason) => {
            let failed = Message::new("log.commit-failed").with("reason", reason.as_str());
            said(given.message(&failed), "alert", look)
        }
        Panel::Loaded(shown) => col()
            .w_full()
            .grow(1.)
            .min_h(0.)
            .child(files(log, given, look))
            .child(words_of(log, given, shown, look)),
    };
    let (has_file, has_rows) = (model.selected_file().is_some(), model.shown().is_some());
    let bar = [
        (
            SHOW_DIFF,
            "log.panel.show-diff",
            glyph(Glyph::Compare),
            has_file,
        ),
        (
            EXPAND_ALL,
            "log.panel.expand-all",
            icon(ActionIcon::ExpandAll),
            has_rows,
        ),
        (
            COLLAPSE_ALL,
            "log.panel.collapse-all",
            icon(ActionIcon::CollapseAll),
            has_rows,
        ),
    ]
    .map(|(command, title, picture, enabled)| {
        button(
            log,
            given,
            look,
            &panel_button_key(command),
            (command, title),
            (picture, enabled),
            Some(Spot::Files),
        )
    });
    let bar = row()
        .key("git-log-panel-bar")
        .role("toolbar")
        .label(given.text("log.panel-bar"))
        .w_full()
        .h(bar_height(look, BAR))
        .shrink_by(0.)
        .px(4.)
        .gap(2.)
        .center_y()
        .border_sides([0., 0., 1., 0.], look.border())
        .children(bar)
        .children(model.is_a_merge().then(|| to_parents(log, given, look)));
    let panel = col()
        .key(PANEL)
        .role("region")
        .label(given.text("log.panel-label"))
        .child(bar)
        .child(body);
    log.side(PANEL_EDGE, panel)
}

/// The switch of the files of a merge (G43).
fn to_parents(log: &Rc<Log>, given: &Given, look: &Look) -> El {
    let title = given.text("commands.log-changes-to-parents");
    let tool = Tool {
        key: &panel_button_key(TO_PARENTS),
        command: TO_PARENTS,
        title: &title,
        picture: icon(ActionIcon::Branch),
        enabled: true,
        on: Some(log.model.borrow().to_parents),
    };
    let press = log.command(TO_PARENTS, Some(Spot::Files));
    let button = tool.in_low_bar(given, look, press);
    button.shrink_by(0.).preserve_focus_on_press(true)
}

/// Words in the place of the files.
fn said(words: String, role: &'static str, look: &Look) -> El {
    let words = text(words).role(role).color(look.muted());
    words.wrap().padding(16.)
}

fn files(log: &Rc<Log>, given: &Given, look: &Look) -> El {
    let model = log.model.borrow();
    let mut contexts = vec![FILES_KEY];
    if model.selected_file().is_some() {
        contexts.push(FILE_SELECTED);
    }
    let list = List {
        key: FILES,
        role: "tree",
        label: given.text("log.files-label"),
        contexts,
        place: &model.files,
        look,
    };
    let count = model.shown().map_or(0, |shown| shown.visible.len());
    let (rows, keys) = (log.clone(), log.clone());
    let (row_given, row_look) = (given.clone(), look.clone());
    let list = list.draw(
        count,
        file_key,
        move |index, focused| file(&rows, index, focused, &row_given, &row_look),
        (model.files_version, look.id.clone(), look.dark),
        move |event, tx| on_key(&keys, event, tx),
    );
    let list = given.scroll_bar(list, false, look);
    let place = col().w_full().grow(1.).min_h(0.).child(list);
    log.watch(Spot::Files, place)
}

fn on_key(log: &Rc<Log>, event: &KeyEvent, tx: &mut Tx) -> bool {
    if event.mods.cmd || event.mods.ctrl || event.mods.alt || event.mods.shift {
        return false;
    }
    let mut model = log.model.borrow_mut();
    let page = model.files.page();
    match &event.key {
        Key::Up => model.move_file(-1),
        Key::Down => model.move_file(1),
        Key::PageUp => model.move_file(-page),
        Key::PageDown => model.move_file(page),
        Key::Home => model.select_file(0),
        Key::End => model.select_file(usize::MAX),
        Key::Right => {
            model.expand_selected();
        }
        Key::Left => {
            if !model.collapse_selected() {
                drop(model);
                log.go_to(Spot::Commits, tx);
            }
        }
        Key::Enter => model.open_file(),
        _ => return false,
    }
    true
}

/// A row of the files: the root with the name of the folder of the working tree, a folder, or a file.
fn file(log: &Rc<Log>, index: usize, focused: bool, given: &Given, look: &Look) -> El {
    let model = log.model.borrow();
    let Some((shown, line)) = model
        .shown()
        .and_then(|shown| Some((shown, shown.row(index)?)))
    else {
        return row();
    };
    let selected = model.file == index;
    let mut drawn = Row {
        form: &FILE,
        depth: line.depth,
        label: line.name.clone(),
        color: look.text(),
        selected,
        ..Row::default()
    };
    if let Some((path, count)) = &line.folder {
        if path.is_empty() {
            drawn.label = log.source.root_name(model.root()).unwrap_or_default();
        } else if line.depth == 0 {
            // The files of a merge against one of its parents (G43).
            let parent = ObjectId::from_hex(line.name.as_bytes()).ok();
            let subject = parent.and_then(|parent| model.subject_of(&parent));
            let label = Message::new("log.changes-to")
                .with("commit", crate::history::shown(&line.name))
                .with("subject", subject.unwrap_or_default());
            drawn.label = given.message(&label).trim_end().to_owned();
        }
        let count = count_of_files(given, *count);
        let spoken = Message::new("log.change.folder")
            .with("name", drawn.label.as_str())
            .with("count", count.as_str());
        drawn.spoken = given.message(&spoken);
        drawn.counts = Some(count);
        drawn.icon = Some(Icon::Directory);
        let expanded = !model.collapsed.contains(path);
        let toggle = log.clone();
        drawn.arrow = Some(Arrow {
            key: format!("{}-arrow", file_key(index)),
            expanded,
            press: TxHandler::any(move |tx: &mut Tx| {
                toggle.model.borrow_mut().toggle_folder(index);
                toggle.go_to(Spot::Files, tx);
            }),
        });
    }
    if let Some(changed) = line.file.and_then(|file| shown.files.get(file)) {
        let changed = &changed.file;
        let (role, spoken) = of_change(changed.kind);
        drawn.color = look.color(role);
        drawn.spoken = given.message(&Message::new(spoken).with("name", line.name.as_str()));
        drawn.icon = Some(Icon::File(changed.path.clone()));
        drawn.detail = changed
            .old_path
            .as_ref()
            .map(|old| given.message(&Message::new("log.renamed-from").with("path", old.as_str())));
        drawn.description = drawn.detail.clone();
    }
    let (press, menu_log) = (log.clone(), log.clone());
    drawn
        .draw(given, look, focused)
        .on_press(TxHandler::any(move |tx: &mut Tx| {
            press.go_to(Spot::Files, tx);
            let mut model = press.model.borrow_mut();
            model.select_file(index);
            if tx.press_clicks() == 2 {
                model.open_file();
            }
        }))
        .on_secondary_press_local_handler(PointerHandler::any(move |press, tx: &mut Tx| {
            menu_log.model.borrow_mut().select_file(index);
            let at = press.window();
            menu_log.open_menu(Spot::Files, (at.x, at.y), menu(&menu_log), tx);
        }))
}

/// The menu of the selected file, or of the files in the selected folder.
fn menu(log: &Log) -> Vec<MenuLine> {
    let given = log.given.borrow();
    let model = log.model.borrow();
    let item = |command: &str, title: &str, available: bool| MenuLine::Item {
        command: command.to_owned(),
        title: given.text(title),
        available,
    };
    // What is done with the changes of the files is about one commit, and a folder has it too (G43).
    let is_one = model.count_selected() == 1;
    let of_the_files = [
        item(part::REVERT_FILES, "log.menu.revert-files", is_one),
        item(part::TAKE_FILES, "log.menu.cherry-pick-files", is_one),
    ];
    let Some(file) = model.selected_file() else {
        return of_the_files.into();
    };
    let is_there = file.kind != ChangeKind::Deleted;
    let of_the_file = |command, title| item(command, title, file::can_run(command, file));
    let mut lines = vec![
        item(SHOW_DIFF, "log.menu.show-diff", true),
        of_the_file(file::COMPARE_WITH_LOCAL, "log.menu.compare-with-local"),
        of_the_file(file::COMPARE_BEFORE, "log.menu.compare-before-with-local"),
        item(JUMP_TO_SOURCE, "log.menu.jump-to-source", is_there),
        of_the_file(file::OPEN_REVISION, "log.menu.open-revision"),
        MenuLine::Separator,
    ];
    lines.extend(of_the_files);
    lines.extend([
        of_the_file(file::GET, "log.menu.get"),
        MenuLine::Separator,
        of_the_file(file::HISTORY, "log.menu.history"),
        item(COPY_PATH, "log.menu.copy-path", true),
    ]);
    lines
}

/// The key of the words that say what the files of a merge are.
fn files_of_a_merge(model: &Model, shown: &Shown) -> &'static str {
    match (model.is_a_merge(), model.to_parents) {
        // The history of a file has it against the first parent.
        (false, _) => "log.merge",
        (true, true) => "log.merge-to-parents",
        (true, false) if shown.files.is_empty() => "log.merge-without-changes",
        (true, false) => "log.merge-own",
    }
}

/// The menu of the selected commits of the history of a file (G15): what is done with the file in them.
pub(super) fn menu_of_the_history(log: &Log) -> Vec<MenuLine> {
    let given = log.given.borrow();
    let model = log.model.borrow();
    let file = model.selected_file();
    let several = model.count_selected() > 1;
    let item = |command: &str, title: &str, available: bool| MenuLine::Item {
        command: command.to_owned(),
        title: given.text(title),
        available,
    };
    let of_the_file = |command, title| {
        // What the commit did to the file may not be read yet: the press that opened the menu has just selected it.
        let can = file.is_none_or(|file| file::can_run(command, file));
        item(command, title, can)
    };
    let numbers = match several {
        true => "history.menu.copy-revisions",
        false => "commands.log-copy-revision",
    };
    vec![
        item(SHOW_DIFF, "log.menu.show-diff", true),
        of_the_file(file::COMPARE_WITH_LOCAL, "log.menu.compare-with-local"),
        of_the_file(file::COMPARE_BEFORE, "log.menu.compare-before-with-local"),
        of_the_file(file::OPEN_REVISION, "log.menu.open-revision"),
        MenuLine::Separator,
        of_the_file(file::GET, "log.menu.get"),
        MenuLine::Separator,
        item(ALL_FILES, "commands.history-all-files", !several),
        item(COPY_REVISION, numbers, true),
        MenuLine::Separator,
        // The page of the commit on the server (G31).
        item(COPY_COMMIT, "commands.log-copy-link", !several),
        item(OPEN_COMMIT, "commands.log-view-in-browser", !several),
    ]
}

/// The message of a commit and who made it.
fn about(
    log: &Rc<Log>,
    (index, details): (usize, &Details),
    merge: &str,
    zone: Option<&Zone>,
    issues: &Issues,
    given: &Given,
    look: &Look,
) -> Vec<El> {
    let author = Message::new("log.author")
        .with("author", details.author.as_str())
        .with("email", details.email.as_str())
        .with("date", write_date(details.time, zone, given, None));
    let mut lines = vec![given.message(&author)];
    if let Some(committer) = &details.committer {
        let committer = Message::new("log.committer").with("committer", committer.as_str());
        lines.push(given.message(&committer));
    }
    if details.parents.len() > 1 {
        let parents = details.parents.len().to_string();
        lines.push(given.message(&Message::new(merge).with("count", parents)));
    }
    let message = text(details.message.clone())
        .key(message_key(index))
        .color(look.text())
        .w_full()
        .wrap()
        .selectable(true);
    let message = links::linked(message, links::of_message(details, issues), log, look);
    let lines = lines.into_iter().map(|line| {
        let line = text(line).color(look.muted()).w_full();
        line.wrap().selectable(true)
    });
    std::iter::once(message).chain(lines).collect()
}

/// The id of a commit; a narrow panel cuts it.
fn id_of(details: &Details, look: &Look) -> El {
    text(details.id.to_string())
        .font(rune::TextStyle::new(SMALL_TEXT, 400.).mono())
        .color(look.muted())
        .truncate()
        .min_w(0.)
        .shrink()
}

/// What the signature of a commit is worth, and who signed.
fn signature_of(signature: &Signature, given: &Given, look: &Look) -> El {
    let (words, color) = match signature.verdict {
        Verdict::Good => ("log.signature.good", look.muted()),
        Verdict::UnknownKey => ("log.signature.unknown-key", look.muted()),
        Verdict::Expired => ("log.signature.expired", look.color(ColorRole::Warning)),
        Verdict::Revoked => ("log.signature.revoked", look.color(ColorRole::Error)),
        Verdict::Bad => ("log.signature.bad", look.color(ColorRole::Error)),
        Verdict::Unchecked => ("log.signature.unchecked", look.muted()),
        Verdict::Untrusted => ("log.signature.untrusted", look.muted()),
    };
    let mut words = given.text(words);
    if !signature.signer.is_empty() {
        let signed = Message::new("log.signature.signed")
            .with("signer", signature.signer.as_str())
            .with("words", words.as_str());
        words = given.message(&signed);
    }
    let words = text(words).key(SIGNATURE).color(color).w_full();
    words.wrap().selectable(true)
}

/// The words with the names of the branches or of the tags that have the commit: a few of them and a link to the rest.
fn names_with(
    log: &Rc<Log>,
    (key, words): (&'static str, &str),
    names: &[String],
    given: &Given,
    look: &Look,
) -> El {
    let has_all = log.model.borrow().about.has_all_names || names.len() <= FEW_NAMES;
    let shown = match has_all {
        true => names.len().min(MOST_NAMES),
        false => FEW_NAMES,
    };
    let mut listed = names[..shown].join(", ");
    if shown < names.len() {
        listed.push('…');
    }
    let words = Message::new(words)
        .with("count", names.len().to_string())
        .with("names", listed);
    let mut words = given.message(&words);
    let mut link = None;
    if !has_all {
        words.push(' ');
        let start = words.len();
        words.push_str(&given.text("log.show-all"));
        link = Some(start..words.len());
    }
    let line = text(words).key(key).color(look.muted()).w_full();
    let line = line.wrap().selectable(true);
    let link = link.map(|range| (range, SHOW_ALL.to_owned()));
    links::linked(line, link.into_iter().collect(), log, look)
}

/// What was looked up of the only commit so far.
fn looked_up(log: &Rc<Log>, given: &Given, look: &Look) -> Vec<El> {
    let model = log.model.borrow();
    let signature = model.about.signature();
    let mut lines: Vec<El> = signature
        .map(|signature| signature_of(signature, given, look))
        .into_iter()
        .collect();
    lines.extend(model.about.cards().iter().map(|issue| {
        let (log, address) = (log.clone(), issue.address.clone());
        let press = TxHandler::any(move |_: &mut Tx| log.follow(&address));
        card(issue, issue_key(&issue.key), given, look, press)
    }));
    if let Some(Containing { branches, tags }) = model.about.containing() {
        let words = match branches.len() {
            0 => "log.in-no-branch",
            1 => "log.in-branch",
            _ => "log.in-branches",
        };
        lines.push(names_with(
            log,
            (BRANCHES_WITH, words),
            branches,
            given,
            look,
        ));
        let words = match tags.len() {
            1 => "log.in-tag",
            _ => "log.in-tags",
        };
        if !tags.is_empty() {
            lines.push(names_with(log, (TAGS_WITH, words), tags, given, look));
        }
    }
    lines
}

/// The same under the commits of the history of a file (G15); `None` until they are read.
pub(super) fn words(log: &Rc<Log>, given: &Given, look: &Look) -> Option<El> {
    let model = log.model.borrow();
    let shown = model.shown()?;
    Some(words_of(log, given, shown, look))
}

/// What is under the files: the message of the commit, or of each of the selected ones.
fn words_of(log: &Rc<Log>, given: &Given, shown: &Shown, look: &Look) -> El {
    let model = log.model.borrow();
    let words = col()
        .key("git-log-words")
        .w_full()
        .max_h_frac(WORDS)
        .shrink_by(0.)
        .padding(8.)
        .gap(4.)
        .border_sides([1., 0., 0., 0.], look.border())
        .scroll(ScrollSpec::default());
    let (zone, issues) = (model.zone.as_ref(), log.source.issues());
    let words = match shown.commits.as_slice() {
        [details] => words
            .children(about(
                log,
                (0, details),
                files_of_a_merge(&model, shown),
                zone,
                &issues,
                given,
                look,
            ))
            .child(id_with_copy(log, given, details, look))
            .children(looked_up(log, given, look)),
        several => {
            let commits = several.iter().enumerate().flat_map(|(index, details)| {
                let line =
                    (index > 0).then(|| el().w_full().h(1.).shrink_by(0.).fill(look.border()));
                let merge = "log.merge";
                let words = about(log, (index, details), merge, zone, &issues, given, look);
                line.into_iter().chain(words).chain([id_of(details, look)])
            });
            let count = model.count_selected();
            let more = (count > several.len()).then(|| {
                let more = Message::new("log.more-selected")
                    .with("shown", several.len().to_string())
                    .with("count", count.to_string());
                let more = text(given.message(&more)).key(MORE_SELECTED);
                more.role("status").color(look.muted()).w_full().wrap()
            });
            words.children(more).children(commits)
        }
    };
    given.scroll_bar(words, false, look)
}

/// The id of the only commit with Copy beside it, which has the whole of it.
fn id_with_copy(log: &Rc<Log>, given: &Given, details: &Details, look: &Look) -> El {
    let copy_title = given.text("commands.log-copy-revision");
    let copy = row()
        .key(COPY_ID)
        .role("button")
        .label(copy_title.clone())
        .help(given.tooltip(&copy_title, COPY_REVISION))
        .h(20.)
        .px(6.)
        .shrink_by(0.)
        .center()
        .radius(4.)
        .focusable(true)
        .keyboard_focus_only()
        .preserve_focus_on_press(true)
        .hover(look.hover())
        .child(small(given.text("log.copy-id"), look.text()).nowrap())
        .on_press(log.command(COPY_REVISION, None));
    row()
        .w_full()
        .min_w(0.)
        .shrink_by(0.)
        .gap(4.)
        .center_y()
        .child(id_of(details, look))
        .child(copy)
}
