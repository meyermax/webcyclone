//! The branches at the left of the log (UI-24, docs/decisions/0149, 0167): a strip of buttons, a field that searches, and
//! the tree of [`crate::branch_tree`] — HEAD, Local, Remote with a node for each remote, Tags — in the rows of the trees
//! of the core.
//!
//! A press on a row, the arrows and Home and End select it, and the log shows its commits; Left and Right close and open
//! the nodes; Enter and a double click open a node or filter by a branch again; a press with Cmd selects one more branch or
//! leaves it out, one with Shift the ones between, and the log shows the commits of all of them (GT-17); without the last
//! one it shows every branch. The right button opens the menu of the actions of the branch, each a command of the registry that
//! gets the branch as its `element`.

use std::rc::Rc;

use rune::{
    El, Key, KeyEvent, KeyHandler, Mods, PointerHandler, ScrollSpec, TextEdit, TextStyle, Tx,
    TxHandler, col, el, row, text, text_input,
};
use webcyclone_plugin_api::{
    icons::{ActionIcon, Icon},
    texts::Message,
};
use webcyclone_view_api::{Glyph, Look, MenuLine, UI_TEXT_SIZE};

use super::{
    super::{
        parts::{Given, bar_height},
        rows::{Arrow, List, Row as Drawn},
    },
    BAR, BRANCHES_EDGE, Log, Spot, bar,
    branch_state::counts_text,
    button, glyph, icon, switch,
};
use crate::{
    actions::FETCH,
    branch_actions::{self as actions, COLLAPSE_ALL, COMPARE, DELETE, EXPAND_ALL, NEW, TOGGLE},
    branch_list::STAR,
    branch_tree::{Group, RefKind, Row, RowKind, shown_name},
    branches_together::{self, SHOW_MINE},
};

/// The key of the tree: it takes the focus.
pub const BRANCHES: &str = "git-log-branches";
/// The key of the field that searches in it.
pub const BRANCH_SEARCH: &str = "git-log-branches-search";
/// The key of the strip of buttons.
pub const STRIP: &str = "git-log-branches-strip";
/// What the conditions of the keys of the tree ask for (`crate::branch_actions::IN_THE_TREE`).
pub(super) const CONTEXT: &str = "git-branches";

const STRIP_WIDTH: f32 = 32.;
const FIELD_HEIGHT: f32 = 24.;

/// The key of a row of the tree of the branches by its id (`refs/heads/main`, `HEAD`), `/` written `%2F`.
pub fn branch_key(id: &str) -> String {
    format!(
        "git-log-branch-{}",
        id.replace('%', "%25").replace('/', "%2F")
    )
}

/// The key of the arrow of a node of the tree, open or closed.
pub fn arrow_key(id: &str, open: bool) -> String {
    let state = if open { "open" } else { "closed" };
    format!("{}-{state}", branch_key(id))
}

/// The key of a button of the strip, by its command.
pub fn strip_key(command: &str) -> String {
    format!("git-log-strip:{command}")
}

/// The strip: Hide or Show, then — while the tree is shown — New Branch, Update, Delete, Compare with Current, Fetch,
/// Expand All, Collapse All. In a low window it scrolls.
pub(super) fn strip(log: &Rc<Log>, given: &Given, look: &Look) -> El {
    let refs = log.refs.borrow();
    let can = refs.can();
    let toggle = match refs.hidden {
        true => ("branches-panel.show", Glyph::ShowPanel),
        false => ("branches-panel.hide", Glyph::HidePanel),
    };
    let mut strip = col()
        .key(STRIP)
        .role("toolbar")
        .label(given.text("branches-panel.toolbar"))
        .w(STRIP_WIDTH)
        .shrink_by(0.)
        .h_full()
        .min_h(0.)
        .py(4.)
        .gap(4.)
        .items_center()
        .border_sides([0., 1., 0., 0.], look.border())
        .scroll(ScrollSpec::default())
        .child(button(
            log,
            given,
            look,
            &strip_key(TOGGLE),
            (TOGGLE, toggle.0),
            (glyph(toggle.1), true),
            None,
        ));
    if refs.hidden {
        return strip;
    }
    let add = icon(ActionIcon::Add);
    let of_a_branch = [
        (NEW, "branches-panel.buttons.new", add, can.repository),
        (
            actions::UPDATE,
            "branches-panel.buttons.update",
            glyph(Glyph::Update),
            can.update,
        ),
        (
            DELETE,
            "branches-panel.buttons.delete",
            glyph(Glyph::Remove),
            can.delete,
        ),
        (
            COMPARE,
            "branches-panel.buttons.compare",
            glyph(Glyph::Compare),
            can.compare,
        ),
        (
            FETCH,
            "branches-panel.buttons.fetch",
            glyph(Glyph::Fetch),
            can.repository,
        ),
    ];
    let of_the_tree = [
        (
            EXPAND_ALL,
            "branches-panel.buttons.expand-all",
            icon(ActionIcon::ExpandAll),
            can.repository,
        ),
        (
            COLLAPSE_ALL,
            "branches-panel.buttons.collapse-all",
            icon(ActionIcon::CollapseAll),
            can.repository,
        ),
    ];
    let draw = |(command, title, picture, enabled)| {
        button(
            log,
            given,
            look,
            &strip_key(command),
            (command, title),
            (picture, enabled),
            Some(Spot::Branches),
        )
    };
    let shows_mine = refs.tree.refs().mine.is_some();
    let mine = switch(
        log,
        given,
        look,
        &strip_key(SHOW_MINE),
        (SHOW_MINE, "branches-panel.buttons.mine"),
        (icon(ActionIcon::Branch), can.repository),
        shows_mine,
    );
    strip = strip
        .children(of_a_branch.map(draw))
        .child(mine)
        .child(el().w(16.).h(1.).shrink_by(0.).fill(look.border()));
    strip.children(of_the_tree.map(draw))
}

/// The field and the tree under it.
pub(super) fn view(log: &Rc<Log>, given: &Given, search: &TextEdit, look: &Look) -> El {
    let panel = col()
        .key("git-log-branches-panel")
        .role("region")
        .label(given.text("branches-panel.label"))
        .child(field(log, given, search, look))
        .child(tree(log, given, look));
    log.side(BRANCHES_EDGE, panel)
}

/// The field that searches in the names. Down goes to the first branch it found, Up to the row above the selected one.
fn field(log: &Rc<Log>, given: &Given, search: &TextEdit, look: &Look) -> El {
    let input = text_input(search, TextStyle::new(UI_TEXT_SIZE, 400.))
        .key(BRANCH_SEARCH)
        .label(given.text("branches-panel.search"))
        .placeholder(given.text("branches-panel.search"), look.muted())
        .single_line()
        .color(look.text());
    let input = match &given.host {
        Some(host) => host.field(BRANCH_SEARCH, input),
        None => input,
    };
    let keys = log.clone();
    let input =
        input.on_input_key_handler(KeyHandler::any(move |event: &KeyEvent, tx: &mut Tx| {
            match event.key {
                Key::Down => keys.refs.borrow_mut().choose_the_first(),
                Key::Up => keys.refs.borrow_mut().move_by(-1),
                _ => return false,
            }
            keys.go_to(Spot::Branches, tx);
            true
        }));
    let search_icon = Icon::Action(ActionIcon::Search);
    let search_icon = given.icon(&search_icon, look, Some(look.muted()));
    let border = match log.spot.get() {
        Spot::BranchSearch => look.accent(),
        _ => look.border(),
    };
    let mut place = row()
        .key("git-log-branches-search-place")
        .grow(1.)
        .min_w(0.)
        .h(FIELD_HEIGHT)
        .px(4.)
        .gap(4.)
        .center_y()
        .radius(6.)
        .fill(look.editor_card())
        .border(1., border)
        .child(row().shrink_by(0.).child(search_icon).a11y_hidden())
        .child(row().grow(1.).min_w(0.).child(input.grow(1.).min_w(0.)));
    if !search.text.is_empty() {
        let clear = log.clone();
        let press = TxHandler::any(move |tx: &mut Tx| {
            clear.refs.borrow_mut().set_query("");
            clear.go_to(Spot::BranchSearch, tx);
            // The field follows the search of the tree in the next frame.
            clear.alarm.ring();
        });
        let key = "git-log-branches-search-clear";
        place = place.child(bar::cross(given, look, key, "log.clear", press));
    }
    row()
        .w_full()
        .h(bar_height(look, BAR))
        .shrink_by(0.)
        .px(6.)
        .center_y()
        .border_sides([0., 0., 1., 0.], look.border())
        .child(log.watch(Spot::BranchSearch, place))
}

fn tree(log: &Rc<Log>, given: &Given, look: &Look) -> El {
    let refs = log.refs.borrow();
    let list = List {
        key: BRANCHES,
        role: "tree",
        label: given.text("branches-panel.tree"),
        contexts: vec![CONTEXT],
        place: &refs.place,
        look,
    };
    let keys = log.clone();
    let on_key = move |event: &KeyEvent, tx: &mut Tx| on_key(&keys, event, tx);
    let count = refs.tree.rows().len();
    let words = match &refs.problem {
        Some(reason) => {
            let failed = Message::new("branches-panel.failed").with("reason", reason.as_str());
            Some(given.message(&failed))
        }
        None if count == 0 && refs.read_once && !refs.tree.query().is_empty() => {
            Some(given.text("branches-panel.nothing-found"))
        }
        None => None,
    };
    let list = match words {
        Some(words) => {
            let words = text(words)
                .key(format!("{BRANCHES}-empty"))
                .role("status")
                .color(look.muted());
            list.around(words.wrap().padding(8.), on_key)
        }
        None => {
            // A row is known by its id: what is open and closed above it does not make it another one.
            let ids: Vec<String> = refs
                .tree
                .rows()
                .iter()
                .map(|row| branch_key(&row.id))
                .collect();
            let (rows, row_given, row_look) = (log.clone(), given.clone(), look.clone());
            list.draw(
                count,
                move |index| ids.get(index).cloned().unwrap_or_default(),
                move |index, focused| branch(&rows, index, focused, &row_given, &row_look),
                (refs.version, look.id.clone(), look.dark),
                on_key,
            )
        }
    };
    let list = given.scroll_bar(list, false, look);
    let place = col().w_full().grow(1.).min_h(0.).child(list);
    log.watch(Spot::Branches, place)
}

fn on_key(log: &Rc<Log>, event: &KeyEvent, _tx: &mut Tx) -> bool {
    if event.mods.cmd || event.mods.ctrl || event.mods.alt {
        return false;
    }
    let mut refs = log.refs.borrow_mut();
    if event.mods.shift {
        match &event.key {
            Key::Up => refs.extend_by(-1),
            Key::Down => refs.extend_by(1),
            _ => return false,
        }
        return true;
    }
    let page = refs.place.page();
    match &event.key {
        Key::Up => refs.move_by(-1),
        Key::Down => refs.move_by(1),
        Key::PageUp => refs.move_by(-page),
        Key::PageDown => refs.move_by(page),
        Key::Home => refs.choose(0),
        Key::End => refs.choose(usize::MAX),
        Key::Left => refs.left(),
        Key::Right => refs.right(),
        Key::Enter => refs.activate(),
        _ => return false,
    }
    true
}

/// The name a row shows: the words of the view for HEAD and the groups.
fn label(given: &Given, row: &Row) -> String {
    match &row.kind {
        RowKind::Head => given.text("branches-panel.head"),
        RowKind::Group(Group::Local) => given.text("branches.local"),
        RowKind::Group(Group::Remote) => given.text("branches.remote"),
        RowKind::Group(Group::Tags) => given.text("branches-panel.tags"),
        RowKind::Remote | RowKind::Folder | RowKind::Ref(_) => row.label.clone(),
    }
}

/// What a reader of the screen hears of a row: its whole name, whether it is the current branch and how far it is from
/// its upstream.
fn spoken(given: &Given, row: &Row) -> String {
    let RowKind::Ref(kind) = &row.kind else {
        return label(given, row);
    };
    let name = shown_name(&row.id);
    let words = match kind {
        RefKind::Local {
            current,
            upstream: Some(upstream),
            counts: Some((behind, ahead)),
        } => Message::new(match current {
            true => "branches-panel.row-current-counts",
            false => "branches-panel.row-counts",
        })
        .with("upstream", upstream.as_str())
        .with("behind", behind.to_string())
        .with("ahead", ahead.to_string()),
        RefKind::Local { current: true, .. } => Message::new("branches-panel.row-current"),
        _ => Message::new("branches-panel.row"),
    };
    given.message(&words.with("name", name))
}

fn branch(log: &Rc<Log>, index: usize, focused: bool, given: &Given, look: &Look) -> El {
    let refs = log.refs.borrow();
    let Some(shown) = refs.tree.rows().get(index) else {
        return row();
    };
    let tag = Some(Icon::Action(ActionIcon::Tag));
    let (icon, tint) = match &shown.kind {
        RowKind::Head | RowKind::Ref(RefKind::Local { current: true, .. }) => {
            (tag, Some(look.accent()))
        }
        RowKind::Group(_) => (None, None),
        RowKind::Remote | RowKind::Folder => (Some(Icon::Directory), None),
        RowKind::Ref(RefKind::Tag) => (tag, None),
        RowKind::Ref(_) => (Some(Icon::Action(ActionIcon::Branch)), None),
    };
    let counts = match &shown.kind {
        RowKind::Ref(RefKind::Local {
            counts: Some((behind, ahead)),
            ..
        }) => counts_text(*behind, *ahead),
        _ => None,
    };
    let id = shown.id.clone();
    let star = refs.tree.refs().favorites.contains(&id).then_some(STAR);
    let counts = match (star, counts) {
        (Some(star), Some(counts)) => Some(format!("{star} {counts}")),
        (star, counts) => counts.or(star.map(str::to_owned)),
    };
    let arrow = shown.expanded.map(|expanded| {
        let (toggle, id) = (log.clone(), id.clone());
        Arrow {
            key: arrow_key(&id, expanded),
            expanded,
            press: TxHandler::any(move |_tx: &mut Tx| {
                toggle.refs.borrow_mut().set_open(&id, !expanded);
            }),
        }
    });
    let drawn = Drawn {
        spoken: match star {
            Some(_) => {
                let row = spoken(given, shown);
                given.message(&Message::new("branches-panel.row-favorite").with("row", row))
            }
            None => spoken(given, shown),
        },
        depth: shown.depth,
        arrow,
        icon,
        tint,
        label: label(given, shown),
        found: shown.matches.clone(),
        color: look.text(),
        strong: matches!(shown.kind, RowKind::Group(_) | RowKind::Head),
        counts,
        selected: refs.is_selected(&id),
        ..Drawn::default()
    };
    let (press, also, up_to, menu_log) = (log.clone(), log.clone(), log.clone(), log.clone());
    let with_cmd = Mods {
        cmd: true,
        ..Mods::default()
    };
    let with_shift = Mods {
        shift: true,
        ..Mods::default()
    };
    drawn
        .draw(given, look, focused)
        .on_press(TxHandler::any(move |tx: &mut Tx| {
            press.go_to(Spot::Branches, tx);
            let mut refs = press.refs.borrow_mut();
            refs.choose(index);
            if tx.press_clicks() == 2 {
                refs.activate();
            }
        }))
        .on_press_with(
            with_cmd,
            TxHandler::any(move |tx: &mut Tx| {
                also.go_to(Spot::Branches, tx);
                also.refs.borrow_mut().choose_also(index);
            }),
        )
        .on_press_with(
            with_shift,
            TxHandler::any(move |tx: &mut Tx| {
                up_to.go_to(Spot::Branches, tx);
                up_to.refs.borrow_mut().choose_up_to(index);
            }),
        )
        .on_secondary_press_local_handler(PointerHandler::any(move |press, tx: &mut Tx| {
            // On one of several selected branches the menu is about all of them.
            let mut refs = menu_log.refs.borrow_mut();
            let row = refs.tree.rows().get(index);
            let is_one = row.is_some_and(|row| refs.is_selected(&row.id));
            if !is_one || refs.elements().is_empty() {
                refs.choose(index);
            }
            drop(refs);
            let at = press.window();
            menu_log.open_menu(Spot::Branches, (at.x, at.y), menu(&menu_log), tx);
        }))
}

/// The menu of the selected branch or tag, of HEAD, of a remote or of the group Remote; another group and a folder have
/// none.
fn menu(log: &Log) -> Vec<MenuLine> {
    let given = log.given.borrow();
    let refs = log.refs.borrow();
    let several = refs.several().map(branches_together::menu);
    let lines = match (refs.menu_of_selected(), refs.remote_of_selected()) {
        _ if several.is_some() => several.unwrap_or_default(),
        (Some((of, name, current)), _) => actions::menu(of, &name, &current),
        (None, Some(is_a_remote)) => crate::remotes::menu(is_a_remote),
        (None, None) => return Vec::new(),
    };
    let (is_favorite, is_several) = (refs.is_favorite(), refs.several().is_some());
    let lines = lines.into_iter().map(|line| match line {
        actions::Line::Separator => MenuLine::Separator,
        actions::Line::Item {
            command,
            message,
            available,
        } => MenuLine::Item {
            title: match command == actions::FAVORITE && is_favorite && !is_several {
                true => given.text(actions::NO_FAVORITE_KEY),
                false => given.message(&message),
            },
            command: command.to_owned(),
            available,
        },
    });
    lines.collect()
}
