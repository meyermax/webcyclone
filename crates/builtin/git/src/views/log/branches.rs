//! The branches at the left of the log of the window Git (UI-24, docs/decisions/0149): a column of buttons, a field that
//! searches, and the tree of [`crate::branch_tree`] — HEAD, Local, Remote with a node for each remote, Tags — drawn as
//! the trees of the core are (`webcyclone_view_api::elements`): the same rows, the plate of the selected row, the icons
//! and the arrows of the core.
//!
//! The selected row and the filter of the log by a branch are one state: choosing a branch or HEAD — a click, the
//! arrows, Enter — shows its commits in the log, a group or a folder shows them all; the filter chosen in the list of
//! the log selects its row here. Enter and a double click on a branch filter the log by it, as the reference does
//! (`Git.Log.Branches.Change.Branch.Filter`), on a folder they open or close it. The right button opens the menu of the
//! tool windows of the core with the actions of the branch, each a command of the registry that gets the branch as
//! its `element` — the key context of the tree has it, as a tree of the core does.
//!
//! The tree is read in the background when the window opens and whenever the log reads the references again (a commit,
//! a fetch, a checkout); only the rows in sight are made. The column hides the tree and shows it again; the tree is as
//! wide as the person made it by dragging its edge; both are kept for the next start in the store of the plugin.

use std::{ops::Range, rc::Rc, sync::Arc};

use gpui_kit::{
    App, AppContext as _, ClickEvent, Context, CursorStyle, Entity, FocusHandle, Focusable,
    HighlightStyle, InteractiveElement as _, IntoElement, KeyContext, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, ParentElement as _, Pixels, Point, Role, ScrollStrategy,
    SharedString, StatefulInteractiveElement as _, Styled as _, StyledText, Subscription, Task,
    TestSupportExt as _, UniformListScrollHandle, Window, anchored,
    base::actions::{
        Confirm, SelectDown, SelectFirst, SelectLast, SelectLeft, SelectPageDown, SelectPageUp,
        SelectRight, SelectUp,
    },
    component::{
        ActiveTheme as _, Disableable as _, IconName, Sizable as _,
        button::{Button, ButtonVariants as _},
        h_flex,
        input::{Input, InputEvent, InputState, MoveDown, MoveUp},
        menu::PopupMenu,
        scroll::ScrollableElement as _,
        v_flex,
    },
    deferred, div,
    prelude::FluentBuilder as _,
    px, uniform_list,
};
use webcyclone_plugin_api::{
    icons::{ActionIcon, Icon},
    texts::Message,
};
use webcyclone_view_api::{
    ViewHost,
    elements::{
        self, CHEVRON_PLACE, CHEVRON_SIZE, ICON_GAP, ICON_SIZE, INDENT, MenuLine, PADDING,
        PLATE_MARGIN, PLATE_RADIUS, ROW_HEIGHT, WITHOUT_FOCUS,
    },
    guarded_listener, guarded_subscribe,
};

use crate::{
    branch_actions as actions,
    branch_tree::{Group, HEAD, Listing, RefKind, Row, RowKind, Tree},
    log::{LogSource, TreeRequest},
};

/// The key of the key context of the tree: the conditions of its commands name it.
pub const KEY: &str = "git-branches";

/// The width of the tree when nobody changed it, and the narrowest and the widest it gets.
pub const WIDTH: Pixels = px(240.);
pub const MIN_WIDTH: Pixels = px(120.);
pub const MAX_WIDTH: Pixels = px(800.);
/// The column of buttons at the left.
const STRIP: Pixels = px(32.);
/// The edge that is dragged.
const EDGE: Pixels = px(5.);
/// How many rows Page Up and Page Down go before the list is laid out.
const PAGE: usize = 20;

/// The keys of the store of the plugin (`storage`, the project): the width of the tree in points, and `hidden` when
/// the tree is hidden.
pub const WIDTH_KEY: &str = "log.branches.width";
pub const HIDDEN_KEY: &str = "log.branches.hidden";

/// Element ids for the tests and the pictures.
pub const PANEL_ID: &str = "git-branches";
pub const TREE_ID: &str = "git-branches-tree";
pub const SEARCH_ID: &str = "git-branches-search";
pub const EDGE_ID: &str = "git-branches-edge";
pub const TOGGLE_ID: &str = "git-branches-toggle";

/// The id of the button of a command in the column.
pub fn button_id(command: &str) -> SharedString {
    SharedString::from(format!("git-branches-button:{command}"))
}

/// The id of a row: the id of its node.
pub fn row_id(id: &str) -> SharedString {
    SharedString::from(format!("git-branches-row:{id}"))
}

/// The open menu of the right button.
struct OpenMenu {
    menu: Entity<PopupMenu>,
    position: Point<Pixels>,
    lines: Vec<MenuLine>,
    _dismissed: Subscription,
}

/// The edge is being dragged: where it started and how wide the tree was then.
#[derive(Clone, Copy)]
struct Resizing {
    from: Pixels,
    width: Pixels,
}

pub struct BranchesPanel {
    source: Arc<dyn LogSource>,
    host: Rc<dyn ViewHost>,
    tree: Tree,
    /// The selected row, by the id of its node.
    selected: Option<String>,
    /// The filter of the log by a branch the tree followed last: it follows it again only when it changes.
    followed: Option<Option<String>>,
    focus: FocusHandle,
    /// The focus of the log.
    log: FocusHandle,
    search: Entity<InputState>,
    scroll: UniformListScrollHandle,
    width: Pixels,
    hidden: bool,
    resizing: Option<Resizing>,
    /// The references are read; `again` when news came meanwhile.
    reading: Option<Task<()>>,
    again: bool,
    /// What reading went wrong with; none without a repository too.
    problem: Option<String>,
    /// The references were read at least once.
    read_once: bool,
    menu: Option<OpenMenu>,
    _news: Task<()>,
    _typing: Subscription,
}

impl BranchesPanel {
    /// `log` is where the focus goes when the tree that has it is hidden.
    pub fn new(
        source: Arc<dyn LogSource>,
        host: Rc<dyn ViewHost>,
        log: FocusHandle,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let placeholder = host.text("branches-panel.search");
        let search = cx.new(|cx| InputState::new(window, cx).placeholder(placeholder));
        let typing = guarded_subscribe(
            cx,
            &search,
            "views/branches.rs the search",
            |this, field, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    let query = field.read(cx).value().to_string();
                    this.tree.set_query(&query);
                    cx.notify();
                }
            },
        );
        let state = source.state().clone();
        let seen = state.seen();
        let news = cx.spawn_in(window, async move |this, cx| {
            let mut seen = seen;
            loop {
                let generation = state.after(seen).await;
                let news = state.news(seen);
                seen = generation.max(news.generation);
                let done = this.update_in(cx, |this, window, cx| {
                    if let Some(request) = news.tree {
                        // The tree that had the focus is hidden: the log has it.
                        if request == TreeRequest::Toggle
                            && !this.hidden
                            && this.focus.contains_focused(window, cx)
                        {
                            window.focus(&this.log, cx);
                        }
                        this.take_request(request, cx);
                    }
                    if news.repository || news.reload {
                        this.read(cx);
                    }
                    this.follow_the_filter(cx);
                });
                if done.is_err() {
                    return;
                }
            }
        });
        let width = source
            .remembered(WIDTH_KEY)
            .and_then(|width| width.parse::<f32>().ok())
            .map_or(WIDTH, |width| px(width).clamp(MIN_WIDTH, MAX_WIDTH));
        let hidden = source
            .remembered(HIDDEN_KEY)
            .is_some_and(|hidden| hidden == "true");
        let mut panel = Self {
            source,
            host,
            tree: Tree::new(),
            selected: None,
            followed: None,
            focus: cx.focus_handle().tab_stop(true),
            log,
            search,
            scroll: UniformListScrollHandle::new(),
            width,
            hidden,
            resizing: None,
            reading: None,
            again: false,
            problem: None,
            read_once: false,
            menu: None,
            _news: news,
            _typing: typing,
        };
        panel.read(cx);
        panel
    }

    // What the tests and the pictures look at.

    /// The rows in sight as text: the depth, an arrow for a node, the label as shown, a star for the current branch,
    /// the numbers behind and ahead, the places of the search in brackets, `>` before the selected row.
    pub fn rows_text(&self) -> Vec<String> {
        self.tree
            .rows()
            .iter()
            .map(|row| {
                let arrow = match row.expanded {
                    Some(true) => "v ",
                    Some(false) => "> ",
                    None => "",
                };
                let mut label = self.label(row).to_string();
                if !matches!(row.kind, RowKind::Head | RowKind::Group(_)) {
                    for range in row.matches.iter().rev() {
                        label.insert(range.end, ']');
                        label.insert(range.start, '[');
                    }
                }
                let mark = match &row.kind {
                    RowKind::Ref(RefKind::Local {
                        current, counts, ..
                    }) => {
                        let star = if *current { " *" } else { "" };
                        let counts = counts.map_or(String::new(), |(behind, ahead)| {
                            counts_text(behind, ahead)
                                .map_or(String::new(), |text| format!(" {text}"))
                        });
                        format!("{star}{counts}")
                    }
                    _ => String::new(),
                };
                let selected = if self.selected.as_deref() == Some(row.id.as_str()) {
                    "> "
                } else {
                    ""
                };
                format!("{selected}{}{arrow}{label}{mark}", "  ".repeat(row.depth))
            })
            .collect()
    }

    pub fn selected(&self) -> Option<&str> {
        self.selected.as_deref()
    }

    pub fn is_hidden(&self) -> bool {
        self.hidden
    }

    pub fn width(&self) -> Pixels {
        self.width
    }

    pub fn is_reading(&self) -> bool {
        self.reading.is_some()
    }

    /// The references were read and the tree has them.
    pub fn is_ready(&self) -> bool {
        self.read_once && self.reading.is_none()
    }

    pub fn refs(&self) -> &Listing {
        self.tree.refs()
    }

    /// The lines of the menu of the right button while it is open.
    pub fn menu_lines(&self) -> Option<&[MenuLine]> {
        self.menu.as_ref().map(|open| open.lines.as_slice())
    }

    pub fn tree_focus(&self) -> &FocusHandle {
        &self.focus
    }

    pub fn search_field(&self) -> &Entity<InputState> {
        &self.search
    }

    // Reading.

    fn read(&mut self, cx: &mut Context<Self>) {
        if self.reading.is_some() {
            self.again = true;
            return;
        }
        let reading = self.source.branches();
        self.reading = Some(cx.spawn(async move |this, cx| {
            let read = reading.await;
            let _ = this.update(cx, |this, cx| {
                this.reading = None;
                this.read_once = true;
                match read {
                    Some(Ok(refs)) => {
                        this.problem = None;
                        this.tree.set_refs(refs);
                    }
                    Some(Err(reason)) => this.problem = Some(reason),
                    None => {
                        this.problem = None;
                        this.tree.set_refs(Listing::default());
                    }
                }
                this.follow_the_filter(cx);
                if std::mem::take(&mut this.again) {
                    this.read(cx);
                }
                cx.notify();
            });
        }));
    }

    fn take_request(&mut self, request: TreeRequest, cx: &mut Context<Self>) {
        match request {
            TreeRequest::ExpandAll => self.tree.open_all(),
            TreeRequest::CollapseAll => {
                self.tree.close_all();
                // A selected row that is not in sight any more: its group is, as a tree of the reference moves the
                // selection, and so the log shows every branch.
                if let Some(selected) = self.selected.clone()
                    && self.tree.position(&selected).is_none()
                {
                    let group = self.tree.rows().iter().find_map(|row| {
                        let group = row.kind == RowKind::Group(group_of(&selected)?);
                        group.then(|| row.id.clone())
                    });
                    self.selected = group;
                    self.set_filter(None);
                }
            }
            TreeRequest::Toggle => self.set_hidden(!self.hidden),
        }
        cx.notify();
    }

    fn set_hidden(&mut self, hidden: bool) {
        self.hidden = hidden;
        let value = hidden.then(|| "true".to_owned());
        self.source.remember(HIDDEN_KEY, value);
    }

    /// The filter of the log chose a branch elsewhere, such as in its list: its row is selected and in sight. A filter
    /// of all branches leaves a selected group or folder, and takes the selection from a branch.
    fn follow_the_filter(&mut self, cx: &mut Context<Self>) {
        let filter = self.source.state().filter();
        // Once for each filter: a folder the person closed over the selected branch stays closed.
        if self.read_once && self.followed.as_ref() == Some(&filter.branch) {
            return;
        }
        if self.read_once {
            self.followed = Some(filter.branch.clone());
        }
        let wanted = filter.branch.as_deref().map(|branch| {
            let one = branch.split_once("...").map_or(branch, |(one, _)| one);
            one.to_owned()
        });
        match wanted {
            Some(branch) => {
                if self.selected.as_deref() != Some(branch.as_str()) {
                    self.tree.reveal(&branch);
                    self.selected = Some(branch.clone());
                    if let Some(row) = self.tree.position(&branch) {
                        self.scroll.scroll_to_item(row, ScrollStrategy::Nearest);
                    }
                    cx.notify();
                }
            }
            None => {
                let selected_ref = self
                    .selected
                    .as_deref()
                    .is_some_and(|selected| selected == HEAD || group_of(selected).is_some());
                if selected_ref {
                    self.selected = None;
                    cx.notify();
                }
            }
        }
    }

    // Choosing.

    /// A person chose a row: a branch or HEAD filters the log by it, a group or a folder shows every branch.
    fn choose(&mut self, row: usize, strategy: ScrollStrategy, cx: &mut Context<Self>) {
        let Some(chosen) = self.tree.rows().get(row).cloned() else {
            return;
        };
        self.scroll.scroll_to_item(row, strategy);
        self.selected = Some(chosen.id.clone());
        let branch = chosen.is_ref().then(|| chosen.id.clone());
        self.set_filter(branch);
        cx.notify();
    }

    /// The filter of the log by the selected branch; the tree does not follow it back.
    fn set_filter(&mut self, branch: Option<String>) {
        self.followed = Some(branch.clone());
        self.source.state().set_branch(branch);
    }

    fn selected_row(&self) -> Option<usize> {
        self.selected
            .as_deref()
            .and_then(|selected| self.tree.position(selected))
    }

    pub fn move_by(&mut self, delta: isize, cx: &mut Context<Self>) {
        let count = self.tree.rows().len();
        if count == 0 {
            return;
        }
        let row = match self.selected_row() {
            Some(row) => row.saturating_add_signed(delta).min(count - 1),
            None => 0,
        };
        self.choose(row, ScrollStrategy::Nearest, cx);
    }

    /// Left: closes an open node, else goes to the node above.
    fn left(&mut self, cx: &mut Context<Self>) {
        let Some(row) = self
            .selected_row()
            .and_then(|row| self.tree.rows().get(row).cloned())
        else {
            return;
        };
        if row.expanded == Some(true) {
            self.tree.set_open(&row.id, false);
            cx.notify();
        } else if let Some(parent) = row.parent.and_then(|parent| self.tree.position(&parent)) {
            self.choose(parent, ScrollStrategy::Nearest, cx);
        }
    }

    /// Right: opens a closed node, else goes to the first row below it.
    fn right(&mut self, cx: &mut Context<Self>) {
        let Some(at) = self.selected_row() else {
            return;
        };
        let row = self.tree.rows()[at].clone();
        match row.expanded {
            Some(false) => {
                self.tree.set_open(&row.id, true);
                cx.notify();
            }
            Some(true) => self.move_by(1, cx),
            None => {}
        }
    }

    /// Enter and a double click: a branch filters the log by it (it is the selected one already: the filter is set
    /// again, as the reference does), a node opens or closes.
    fn activate(&mut self, cx: &mut Context<Self>) {
        let Some(at) = self.selected_row() else {
            return;
        };
        let row = self.tree.rows()[at].clone();
        match row.expanded {
            Some(open) => {
                self.tree.set_open(&row.id, !open);
                cx.notify();
            }
            None => self.choose(at, ScrollStrategy::Nearest, cx),
        }
    }

    fn toggle(&mut self, id: &str, cx: &mut Context<Self>) {
        if let Some(row) = self.tree.rows().iter().find(|row| row.id == id)
            && let Some(open) = row.expanded
        {
            let id = row.id.clone();
            self.tree.set_open(&id, !open);
            cx.notify();
        }
    }

    fn page(&self) -> usize {
        let rows = self.scroll.0.borrow().base_handle.bounds().size.height / ROW_HEIGHT;
        match rows.floor() as usize {
            0 => PAGE,
            rows => rows.saturating_sub(1).max(1),
        }
    }

    /// Runs a command of the column or of the menu with the focus in the tree, so that it gets the selected branch.
    fn run(&self, command: &str, window: &mut Window, cx: &mut App) {
        window.focus(&self.focus, cx);
        self.host.run(command, window, cx);
    }

    // The menu.

    /// The right button on a row: it is selected, the focus comes into the tree, and the menu of its actions opens at
    /// the pointer.
    fn open_menu(
        &mut self,
        row: usize,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.focus(&self.focus, cx);
        self.choose(row, ScrollStrategy::Nearest, cx);
        let lines = self.menu_of_selected();
        let Some(menu) = elements::open_menu(lines.clone(), &self.focus, window, cx) else {
            return;
        };
        let dismissed = guarded_subscribe(
            cx,
            &menu,
            "views/branches.rs the menu",
            |this, _, _: &gpui_kit::DismissEvent, cx| {
                this.menu = None;
                cx.notify();
            },
        );
        self.menu = Some(OpenMenu {
            menu,
            position,
            lines,
            _dismissed: dismissed,
        });
        cx.notify();
    }

    /// The lines of the menu of the selected row (decision 44 of docs/plans/stage-6b.md).
    pub fn menu_of_selected(&self) -> Vec<MenuLine> {
        let Some(row) = self.selected_row().map(|row| &self.tree.rows()[row]) else {
            return Vec::new();
        };
        let current = self.tree.refs().current.branch().map(str::to_owned);
        let kind = match &row.kind {
            RowKind::Head => match &current {
                Some(_) => actions::MenuOf::Current,
                None => actions::MenuOf::Detached,
            },
            RowKind::Ref(RefKind::Local { current: true, .. }) => actions::MenuOf::Current,
            RowKind::Ref(RefKind::Local { .. }) => actions::MenuOf::Local,
            RowKind::Ref(RefKind::Remote) => actions::MenuOf::Remote,
            RowKind::Ref(RefKind::Tag) => actions::MenuOf::Tag,
            _ => return Vec::new(),
        };
        let name = match &row.kind {
            RowKind::Head => current.clone().unwrap_or_else(|| HEAD.to_owned()),
            _ => crate::branch_tree::shown_name(&row.id).to_owned(),
        };
        let current = current.unwrap_or_else(|| HEAD.to_owned());
        actions::menu(kind, &name, &current)
            .into_iter()
            .map(|line| match line {
                actions::Line::Separator => MenuLine::Separator,
                actions::Line::Item {
                    command,
                    message,
                    available,
                } => MenuLine::Item {
                    command: command.into(),
                    title: self.host.message(&message),
                    available,
                },
            })
            .collect()
    }

    // Resizing.

    fn start_resizing(&mut self, event: &MouseDownEvent, cx: &mut Context<Self>) {
        self.resizing = Some(Resizing {
            from: event.position.x,
            width: self.width,
        });
        cx.notify();
    }

    fn resize(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        let Some(resizing) = self.resizing else {
            return;
        };
        if !event.dragging() {
            return self.stop_resizing(cx);
        }
        let width =
            (resizing.width + (event.position.x - resizing.from)).clamp(MIN_WIDTH, MAX_WIDTH);
        if width != self.width {
            self.width = width;
            cx.notify();
        }
    }

    fn stop_resizing(&mut self, cx: &mut Context<Self>) {
        if self.resizing.take().is_some() {
            let width = f32::from(self.width).round();
            self.source.remember(WIDTH_KEY, Some(width.to_string()));
            cx.notify();
        }
    }

    /// Sets the width as dragging the edge would: for the tests and the pictures.
    pub fn set_width(&mut self, width: Pixels, cx: &mut Context<Self>) {
        self.resizing = Some(Resizing {
            from: px(0.),
            width,
        });
        self.width = width.clamp(MIN_WIDTH, MAX_WIDTH);
        self.stop_resizing(cx);
    }

    // Drawing.

    fn label(&self, row: &Row) -> SharedString {
        match &row.kind {
            RowKind::Head => self.host.text("branches-panel.head"),
            RowKind::Group(Group::Local) => self.host.text("branches.local"),
            RowKind::Group(Group::Remote) => self.host.text("branches.remote"),
            RowKind::Group(Group::Tags) => self.host.text("branches-panel.tags"),
            _ => SharedString::from(row.label.clone()),
        }
    }

    /// What a reader of the screen hears of a row: its name, and whether it is the current branch and how far it is
    /// from its upstream.
    fn spoken(&self, row: &Row) -> SharedString {
        let label = self.label(row).to_string();
        let message = match &row.kind {
            RowKind::Ref(RefKind::Local {
                current,
                upstream,
                counts,
            }) => {
                let key = match current {
                    true => "branches-panel.row-current",
                    false => "branches-panel.row",
                };
                let mut message = Message::new(key).with("name", label);
                if let (Some(upstream), Some((behind, ahead))) = (upstream, counts) {
                    message = Message::new(match current {
                        true => "branches-panel.row-current-counts",
                        false => "branches-panel.row-counts",
                    })
                    .with("name", crate::branch_tree::shown_name(&row.id))
                    .with("upstream", upstream.as_str())
                    .with("behind", behind.to_string())
                    .with("ahead", ahead.to_string());
                }
                message
            }
            RowKind::Ref(_) => Message::new("branches-panel.row")
                .with("name", crate::branch_tree::shown_name(&row.id)),
            _ => return SharedString::from(label),
        };
        self.host.message(&message)
    }

    fn render_row(
        &mut self,
        at: usize,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<gpui_kit::AnyElement> {
        let row = self.tree.rows().get(at)?.clone();
        let theme = cx.theme();
        let selected = self.selected.as_deref() == Some(row.id.as_str());
        let has_focus = self.focus.contains_focused(window, cx);
        let background = selected.then(|| match has_focus {
            true => theme.list_active,
            false => theme.list_active.opacity(WITHOUT_FOCUS),
        });
        let hovered = theme.list_hover;
        let muted = theme.muted_foreground;
        let chevron = row.expanded.map(|open| {
            let id = row.id.clone();
            div()
                .id("chevron")
                .child(elements::chevron(open, CHEVRON_SIZE, cx))
                .on_click(guarded_listener(
                    cx,
                    "views/branches.rs the arrow",
                    move |this, _: &ClickEvent, _, cx| {
                        cx.stop_propagation();
                        this.toggle(&id, cx);
                    },
                ))
        });
        let icon = match &row.kind {
            RowKind::Head => Some((Icon::Action(ActionIcon::Tag), Some(theme.primary))),
            RowKind::Group(_) => None,
            RowKind::Remote | RowKind::Folder => Some((Icon::Directory, None)),
            RowKind::Ref(RefKind::Local { current: true, .. }) => {
                Some((Icon::Action(ActionIcon::Tag), Some(theme.primary)))
            }
            RowKind::Ref(RefKind::Tag) => Some((Icon::Action(ActionIcon::Tag), None)),
            RowKind::Ref(_) => Some((Icon::Action(ActionIcon::Branch), None)),
        };
        let icon = icon.map(|(icon, color)| {
            div()
                .flex_none()
                .mr(ICON_GAP)
                .child(elements::icon(&icon, ICON_SIZE, color, cx))
        });
        let label = self.label(&row);
        let highlight = HighlightStyle {
            background_color: Some(theme.warning.opacity(0.35)),
            ..HighlightStyle::default()
        };
        let highlights: Vec<(Range<usize>, HighlightStyle)> = row
            .matches
            .iter()
            .map(|range| (range.clone(), highlight))
            .collect();
        let text = StyledText::new(label).with_highlights(highlights);
        let is_group = matches!(row.kind, RowKind::Group(_) | RowKind::Head);
        let counts = match &row.kind {
            RowKind::Ref(RefKind::Local {
                counts: Some((behind, ahead)),
                ..
            }) => counts_text(*behind, *ahead),
            _ => None,
        };
        let counts = counts.map(|counts| {
            div()
                .id("counts")
                .flex_none()
                .ml_2()
                .text_color(muted)
                .child(SharedString::from(counts))
        });
        let spoken = self.spoken(&row);
        let id = row.id.clone();
        let plate = h_flex()
            .size_full()
            .min_w_0()
            .items_center()
            .rounded(PLATE_RADIUS)
            .pl(PADDING + INDENT * row.depth as f32)
            .pr(PADDING)
            .when_some(background, |plate, background| plate.bg(background))
            .when(!selected, |plate| {
                plate.group_hover("git-branch-row", move |plate| plate.bg(hovered))
            })
            .child(
                div()
                    .w(CHEVRON_PLACE)
                    .flex_none()
                    .flex()
                    .items_center()
                    .children(chevron),
            )
            .children(icon)
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .when(is_group, |label| {
                        label.font_weight(gpui_kit::FontWeight::SEMIBOLD)
                    })
                    .child(text),
            )
            .children(counts);
        Some(
            div()
                .id(row_id(&row.id))
                .test_support()
                .group("git-branch-row")
                .h(ROW_HEIGHT)
                .w_full()
                .flex()
                .px(PLATE_MARGIN)
                .role(Role::TreeItem)
                .aria_label(spoken)
                .aria_selected(selected)
                .aria_level(row.depth + 1)
                .when_some(row.expanded, |row, open| row.aria_expanded(open))
                .child(plate)
                .on_click(guarded_listener(
                    cx,
                    "views/branches.rs a row",
                    move |this, event: &ClickEvent, window, cx| {
                        window.focus(&this.focus, cx);
                        let Some(at) = this.tree.position(&id) else {
                            return;
                        };
                        // Cmd+click on the selected row: nothing is selected, the log shows every branch.
                        if event.modifiers().platform
                            && this.selected.as_deref() == Some(id.as_str())
                        {
                            this.selected = None;
                            this.set_filter(None);
                            cx.notify();
                            return;
                        }
                        this.choose(at, ScrollStrategy::Nearest, cx);
                        if event.click_count() == 2 {
                            this.activate(cx);
                        }
                    },
                ))
                // On the release, as the menus of the core: the main window takes the right button down from the
                // fields of gpui-kit (UI-23).
                .on_mouse_up(
                    MouseButton::Right,
                    guarded_listener(
                        cx,
                        "views/branches.rs the right button",
                        move |this, event: &MouseUpEvent, window, cx| {
                            cx.stop_propagation();
                            this.open_menu(at, event.position, window, cx);
                        },
                    ),
                )
                .into_any_element(),
        )
    }

    /// The column of buttons: Hide or Show, then — while the tree is shown — New Branch, Update, Delete, Compare with
    /// Current, Fetch, Expand All, Collapse All (decision 43 of docs/plans/stage-6b.md).
    fn render_strip(&self, window: &Window, cx: &mut Context<Self>) -> gpui_kit::AnyElement {
        let theme = cx.theme().clone();
        let selected = self.selected_row().map(|row| self.tree.rows()[row].clone());
        let current = self.tree.refs().current.branch().map(str::to_owned);
        let is_ref = selected.as_ref().is_some_and(Row::is_ref);
        let is_local = matches!(
            selected.as_ref().map(|row| &row.kind),
            Some(RowKind::Ref(RefKind::Local { .. }))
        );
        let is_current =
            matches!(
                selected.as_ref().map(|row| &row.kind),
                Some(RowKind::Ref(RefKind::Local { current: true, .. }))
            ) || (matches!(selected.as_ref().map(|row| &row.kind), Some(RowKind::Head))
                && current.is_some());
        let has_repository = self.problem.is_none() && !self.tree.refs().local.is_empty()
            || self.tree.refs().current != crate::branch_tree::Current::Unknown;
        let button = |command: &'static str,
                      title: &str,
                      icon: ButtonIcon,
                      enabled: bool,
                      window: &Window,
                      cx: &mut Context<Self>| {
            let title = self.host.text(title);
            let tooltip = match elements::shortcut(command, window, cx) {
                Some(keys) => SharedString::from(format!("{title}  {keys}")),
                None => title.clone(),
            };
            let button = Button::new(button_id(command))
                .ghost()
                .small()
                .tooltip(tooltip)
                .disabled(!enabled);
            let button = match icon {
                ButtonIcon::Contract(icon) => {
                    button.child(elements::icon(&icon, ICON_SIZE, None, cx))
                }
                ButtonIcon::Kit(name) => button.icon(name),
            };
            div()
                .id(SharedString::from(format!("{command}-place")))
                .test_support()
                .aria_label(title)
                .child(button.on_click(guarded_listener(
                    cx,
                    "views/branches.rs a button",
                    move |this, _: &ClickEvent, window, cx| this.run(command, window, cx),
                )))
        };
        let toggle_icon = match self.hidden {
            true => IconName::PanelLeftOpen,
            false => IconName::PanelLeftClose,
        };
        let toggle_title = match self.hidden {
            true => self.host.text("branches-panel.show"),
            false => self.host.text("branches-panel.hide"),
        };
        let toggle_tooltip = match elements::shortcut(actions::TOGGLE, window, cx) {
            Some(keys) => SharedString::from(format!("{toggle_title}  {keys}")),
            None => toggle_title.clone(),
        };
        let toggle = div()
            .id("git-branches-toggle-place")
            .test_support()
            .aria_label(toggle_title)
            .child(
                Button::new(TOGGLE_ID)
                    .ghost()
                    .small()
                    .icon(toggle_icon)
                    .tooltip(toggle_tooltip)
                    .on_click(guarded_listener(
                        cx,
                        "views/branches.rs hide or show",
                        |this, _: &ClickEvent, window, cx| {
                            this.host.run(actions::TOGGLE, window, cx)
                        },
                    )),
            );
        v_flex()
            .id("git-branches-strip")
            .w(STRIP)
            .flex_none()
            .h_full()
            .items_center()
            .py_1()
            .gap_1()
            .border_r_1()
            .border_color(theme.border)
            .role(Role::Toolbar)
            .aria_label(self.host.text("branches-panel.toolbar"))
            .child(toggle)
            .when(!self.hidden, |strip| {
                strip
                    .child(button(
                        actions::NEW,
                        "branches-panel.buttons.new",
                        ButtonIcon::Contract(Icon::Action(ActionIcon::Add)),
                        has_repository,
                        window,
                        cx,
                    ))
                    .child(button(
                        actions::UPDATE,
                        "branches-panel.buttons.update",
                        ButtonIcon::Kit(IconName::ArrowDown),
                        is_local,
                        window,
                        cx,
                    ))
                    .child(button(
                        actions::DELETE,
                        "branches-panel.buttons.delete",
                        ButtonIcon::Kit(IconName::Minus),
                        is_local && !is_current,
                        window,
                        cx,
                    ))
                    .child(button(
                        actions::COMPARE,
                        "branches-panel.buttons.compare",
                        ButtonIcon::Kit(IconName::Replace),
                        is_ref && !is_current && current.is_some(),
                        window,
                        cx,
                    ))
                    .child(button(
                        crate::actions::FETCH,
                        "branches-panel.buttons.fetch",
                        ButtonIcon::Kit(IconName::Inbox),
                        has_repository,
                        window,
                        cx,
                    ))
                    .child(div().w(px(16.)).h(px(1.)).my_1().bg(theme.border))
                    .child(button(
                        actions::EXPAND_ALL,
                        "branches-panel.buttons.expand-all",
                        ButtonIcon::Contract(Icon::Action(ActionIcon::ExpandAll)),
                        has_repository,
                        window,
                        cx,
                    ))
                    .child(button(
                        actions::COLLAPSE_ALL,
                        "branches-panel.buttons.collapse-all",
                        ButtonIcon::Contract(Icon::Action(ActionIcon::CollapseAll)),
                        has_repository,
                        window,
                        cx,
                    ))
            })
            .into_any_element()
    }

    fn render_tree(&mut self, window: &Window, cx: &mut Context<Self>) -> gpui_kit::AnyElement {
        let theme = cx.theme().clone();
        let count = self.tree.rows().len();
        let mut context = KeyContext::parse(KEY).unwrap_or_default();
        if let Some(row) = self.selected_row().map(|row| &self.tree.rows()[row])
            && row.is_ref()
        {
            context.set(elements::ELEMENT, row.id.clone());
        }
        let rows = cx.processor(|this, rows: Range<usize>, window, cx| {
            rows.filter_map(|row| this.render_row(row, window, cx))
                .collect::<Vec<_>>()
        });
        let empty =
            match (&self.problem, count) {
                (Some(reason), _) => Some(self.host.message(
                    &Message::new("branches-panel.failed").with("reason", reason.as_str()),
                )),
                (None, 0) if self.read_once && !self.tree.query().is_empty() => {
                    Some(self.host.text("branches-panel.nothing-found"))
                }
                _ => None,
            };
        let _ = window;
        div()
            .id(TREE_ID)
            .test_support()
            .key_context(context)
            .track_focus(&self.focus)
            .flex_1()
            .min_h_0()
            .w_full()
            .role(Role::Tree)
            .aria_label(self.host.text("branches-panel.tree"))
            .on_action(guarded_listener(
                cx,
                "views/branches.rs up",
                |this, _: &SelectUp, _, cx| {
                    this.move_by(-1, cx);
                },
            ))
            .on_action(guarded_listener(
                cx,
                "views/branches.rs down",
                |this, _: &SelectDown, _, cx| {
                    this.move_by(1, cx);
                },
            ))
            .on_action(guarded_listener(
                cx,
                "views/branches.rs page up",
                |this, _: &SelectPageUp, _, cx| {
                    let page = this.page() as isize;
                    this.move_by(-page, cx);
                },
            ))
            .on_action(guarded_listener(
                cx,
                "views/branches.rs page down",
                |this, _: &SelectPageDown, _, cx| {
                    let page = this.page() as isize;
                    this.move_by(page, cx);
                },
            ))
            .on_action(guarded_listener(
                cx,
                "views/branches.rs home",
                |this, _: &SelectFirst, _, cx| {
                    this.choose(0, ScrollStrategy::Top, cx);
                },
            ))
            .on_action(guarded_listener(
                cx,
                "views/branches.rs end",
                |this, _: &SelectLast, _, cx| {
                    let last = this.tree.rows().len().saturating_sub(1);
                    this.choose(last, ScrollStrategy::Bottom, cx);
                },
            ))
            .on_action(guarded_listener(
                cx,
                "views/branches.rs left",
                |this, _: &SelectLeft, _, cx| {
                    this.left(cx);
                },
            ))
            .on_action(guarded_listener(
                cx,
                "views/branches.rs right",
                |this, _: &SelectRight, _, cx| {
                    this.right(cx);
                },
            ))
            .on_action(guarded_listener(
                cx,
                "views/branches.rs enter",
                |this, _: &Confirm, _, cx| {
                    this.activate(cx);
                },
            ))
            .text_color(theme.foreground)
            .map(|tree| match empty {
                Some(text) => tree.child(
                    div()
                        .id("git-branches-status")
                        .test_support()
                        .p_2()
                        .text_color(theme.muted_foreground)
                        .role(Role::Status)
                        .aria_label(text.clone())
                        .child(text),
                ),
                None => tree
                    .child(
                        uniform_list("git-branch-rows", count, rows)
                            .track_scroll(&self.scroll)
                            .size_full(),
                    )
                    .vertical_scrollbar(&self.scroll),
            })
            .into_any_element()
    }
}

/// `↓3 ↑2`: the commits behind and ahead of the upstream that are not zero; none when both are.
fn counts_text(behind: u32, ahead: u32) -> Option<String> {
    match (behind, ahead) {
        (0, 0) => None,
        (behind, 0) => Some(format!("↓{behind}")),
        (0, ahead) => Some(format!("↑{ahead}")),
        (behind, ahead) => Some(format!("↓{behind} ↑{ahead}")),
    }
}

/// The group of a reference by its full name.
fn group_of(full: &str) -> Option<Group> {
    if full.starts_with(crate::branches::LOCAL) {
        Some(Group::Local)
    } else if full.starts_with(crate::branches::REMOTE) {
        Some(Group::Remote)
    } else if full.starts_with(crate::branch_tree::TAG) {
        Some(Group::Tags)
    } else {
        None
    }
}

enum ButtonIcon {
    Contract(Icon),
    Kit(IconName),
}

impl Focusable for BranchesPanel {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl gpui_kit::Render for BranchesPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let strip = self.render_strip(window, cx);
        // As high as the bar of the filters of the log at its right, with the same line under it (UI-26).
        let search = div()
            .id(SEARCH_ID)
            .test_support()
            .flex_none()
            .h(super::BAR_HEIGHT)
            .flex()
            .items_center()
            .px_1()
            .border_b_1()
            .border_color(theme.border)
            .capture_action(guarded_listener(
                cx,
                "views/branches.rs down from the search",
                |this, _: &MoveDown, window, cx| {
                    window.focus(&this.focus, cx);
                    let first = this.tree.rows().iter().position(Row::is_ref).unwrap_or(0);
                    this.choose(first, ScrollStrategy::Top, cx);
                },
            ))
            .capture_action(guarded_listener(
                cx,
                "views/branches.rs up from the search",
                |this, _: &MoveUp, window, cx| {
                    window.focus(&this.focus, cx);
                    this.move_by(-1, cx);
                },
            ))
            .child(
                Input::new(&self.search)
                    .small()
                    .cleanable(true)
                    .aria_label(self.host.text("branches-panel.search"))
                    .prefix(elements::icon(
                        &Icon::Action(ActionIcon::Search),
                        px(14.),
                        None,
                        cx,
                    )),
            );
        let tree = self.render_tree(window, cx);
        let menu = self.menu.as_ref().map(|open| {
            deferred(
                anchored()
                    .position(open.position)
                    .snap_to_window_with_margin(px(8.))
                    .child(open.menu.clone()),
            )
            .with_priority(1)
        });
        // While the edge is dragged, a cover over the whole window takes the moves of the pointer.
        let cover = self.resizing.map(|_| {
            let size = window.viewport_size();
            deferred(
                anchored().position(Point::default()).child(
                    div()
                        .id("git-branches-resizing")
                        .w(size.width)
                        .h(size.height)
                        .cursor(CursorStyle::ResizeLeftRight)
                        .on_mouse_move(guarded_listener(
                            cx,
                            "views/branches.rs resizing",
                            |this, event: &MouseMoveEvent, _, cx| this.resize(event, cx),
                        ))
                        .on_mouse_up(
                            MouseButton::Left,
                            guarded_listener(
                                cx,
                                "views/branches.rs resized",
                                |this, _: &MouseUpEvent, _, cx| this.stop_resizing(cx),
                            ),
                        ),
                ),
            )
            .with_priority(2)
        });
        let edge = div()
            .id(EDGE_ID)
            .test_support()
            .w(EDGE)
            .h_full()
            .flex_none()
            .cursor(CursorStyle::ResizeLeftRight)
            .border_r_1()
            .border_color(theme.border)
            .on_mouse_down(
                MouseButton::Left,
                guarded_listener(
                    cx,
                    "views/branches.rs the edge",
                    |this, event: &MouseDownEvent, _, cx| {
                        cx.stop_propagation();
                        this.start_resizing(event, cx);
                    },
                ),
            );
        h_flex()
            .id(PANEL_ID)
            .test_support()
            .h_full()
            .flex_none()
            .text_size(webcyclone_view_api::theme::UI_TEXT_SIZE)
            .role(Role::Group)
            .aria_label(self.host.text("branches-panel.label"))
            .child(strip)
            .when(!self.hidden, |panel| {
                panel
                    .child(
                        v_flex()
                            .w(self.width)
                            .h_full()
                            .flex_none()
                            .min_w_0()
                            .child(search)
                            .child(tree),
                    )
                    .child(edge)
            })
            .when(self.hidden, |panel| {
                panel.border_r_1().border_color(theme.border)
            })
            .children(menu)
            .children(cover)
    }
}
