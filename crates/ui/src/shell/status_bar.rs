//! The status bar (UI-7, UI-10, RU-8, docs/decisions/0030, 0115): what plugins show there (`status-bar.wit`), where the
//! caret is in the document of the editor and how the file is written, and the indicator of the operations of the
//! application with its list — the behaviour of `crates/ui/src/{status_bar,operations}.rs` of `main`.
//!
//! The items stand on their side by their order from the edge of the window; the ones of the editor have the orders
//! 2 (the lock of a file that may not be written), 5 (indentation), 10 (encoding), 20 (line breaks) and 30 (caret) on the right. The indicator of operations is the farthest from the
//! edge on the right, after every item: it comes and goes and moves none of them.
//!
//! What is busy moves on the clock of the renderer (`El::looping`): a busy item pulses its mark, an operation of an
//! unknown length moves a segment along its bar to and fro. The view is not built again for that, and a window with
//! nothing busy draws no frame (on GPUI the mark was a still icon: a turning one cost whole frames, docs/decisions/0060).

use std::{collections::BTreeSet, rc::Rc};

use rune::{
    Align, Color, Cx, El, LoopSpec, PointerPress, Side, TextStyle, Transition, Tx, col, el, row,
    text,
};
use rust_i18n::t;
use webcyclone_core::{
    CoreText, ShownOperation, ShownStatusItem, ShownText,
    api::{
        documents::Indentation,
        icons::{ActionIcon, Icon},
        status_bar::{Side as ItemSide, StatusItem, StatusLevel},
        themes::ColorRole,
    },
};
use webcyclone_view_api::PRIVATE;

use crate::{
    editor::{
        carets,
        code_view::encoding,
        data,
        kinds::{lists::CHOOSE_INDENTATION, lock::TOGGLE_READ_ONLY},
        plugin::GO_TO_LINE,
        status::{indents, line_breaks},
    },
    icons,
    plugin::SHOW_BACKGROUND_OPERATIONS,
    project::Project,
    theme::Look,
    whose,
    window::State,
};

use super::{
    power, status_order,
    status_widgets::{self, Hidden},
};

/// What the document of the editor with the focus, or that had it last, says about itself. The editor (R3) sets
/// [`StatusBar::document`]; without it the bar has no items of the editor.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DocumentStatus {
    /// Of the caret of the main selection, from 1, the column in UTF-16 units as the contract counts.
    pub line: u32,
    pub column: u32,
    /// How many characters all selections have together.
    pub selected: usize,
    /// How many carets there are.
    pub carets: usize,
    /// `UTF-8`, `UTF-8 with BOM`, `UTF-16 LE`, `UTF-16 BE`.
    pub encoding: String,
    /// `LF`, `CRLF`, `CR`.
    pub line_breaks: String,
    /// What a level of the text is (E52).
    pub indentation: Indentation,
    /// The disk does not let the file be written (E57).
    pub is_locked: bool,
    /// What says the indentation (U39).
    pub indents_from: indents::From,
}

/// `4 spaces`, `Tab`.
pub fn indentation_text(indentation: Indentation) -> String {
    match (indentation.tabs, indentation.size) {
        (true, _) => t!("status_bar.tab").into_owned(),
        (false, 1) => t!("status_bar.one_space").into_owned(),
        (false, size) => t!("status_bar.spaces", count = size).into_owned(),
    }
}

impl DocumentStatus {
    /// `12:5`, `12:5 (1 char)`, `12:5 (23 chars)`, `3 carets`, `3 carets (12 chars)`.
    pub fn caret_text(&self) -> String {
        let place = match self.carets {
            0 | 1 => format!("{}:{}", self.line, self.column),
            carets => t!("status_bar.carets", count = carets).into_owned(),
        };
        match self.selected {
            0 => place,
            1 => t!("status_bar.selected_one", place = place).into_owned(),
            count => t!("status_bar.selected", place = place, count = count).into_owned(),
        }
    }
}

/// The orders of the items of the editor, from the edge of the window.
pub const LOCK_ORDER: i32 = 2;
pub const INDENTATION_ORDER: i32 = 5;
pub const SCHEMA_ORDER: i32 = 7;
pub const ENCODING_ORDER: i32 = 10;
pub const LINE_BREAKS_ORDER: i32 = 20;
pub const CARET_ORDER: i32 = 30;
pub const COLUMNS_ORDER: i32 = 35;
pub const POWER_ORDER: i32 = 36;

/// The keys of the items of the editor.
pub const CARET_KEY: &str = "status-caret";
pub const LINE_BREAKS_KEY: &str = "status-line-breaks";
pub const ENCODING_KEY: &str = "status-encoding";
pub const LOCK_KEY: &str = "status-lock";
/// Only while the tab selects rectangles (UI-85).
pub const COLUMNS_KEY: &str = "status-columns";
/// Only in Power Save Mode.
pub const POWER_KEY: &str = "status-power-save";
pub const INDENTATION_KEY: &str = "status-indentation";
/// The schema of a file of data (L22).
pub const SCHEMA_KEY: &str = "status-schema";

/// The key of the indicator of operations, of its bar, of the number of the others, of the moving segment.
pub const INDICATOR_KEY: &str = "status-operations";
pub const INDICATOR_BAR_KEY: &str = "status-operations-bar";
pub const MORE_KEY: &str = "status-operations-more";
pub const GOING_ON_KEY: &str = "operation-going-on";
/// The key of the list of operations.
pub const LIST_KEY: &str = "operations-list";

/// The key of the item of a plugin, of its busy mark, of its icon.
pub fn item_key(id: &str) -> String {
    format!("status-item-{id}")
}

pub fn busy_key(id: &str) -> String {
    format!("status-busy-{id}")
}

/// The keys of an operation in the list: its row, its bar, its detail, its button Stop.
pub fn operation_key(id: u64) -> String {
    format!("operation-{id}")
}

pub fn stop_key(id: u64) -> String {
    format!("operation-stop-{id}")
}

/// How long the segment of an operation of unknown length takes from one end of the bar to the other and back.
pub const GOING_ON_PERIOD: f64 = 2.4;
/// How the mark of a busy item pulses: its period, its lowest and highest opacity.
pub const BUSY_PERIOD: f64 = 1.2;
const INDICATOR_BAR_WIDTH: f32 = 96.;
const LIST_BAR_WIDTH: f32 = 320.;
const SEGMENT_SHARE: f32 = 0.3;
const BAR_HEIGHT: f32 = 4.;
const INDICATOR_TITLE_WIDTH: f32 = 260.;
const LIST_WIDTH: f32 = 380.;
const TEXT: f32 = 13.;

/// The state of the bar.
#[derive(Default)]
pub struct StatusBar {
    /// The items of plugins, on their sides by their orders.
    pub items: Vec<ShownStatusItem>,
    /// The operations the core says are shown, the one shown longest first.
    pub operations: Vec<ShownOperation>,
    /// The ones whose words an agent does not read.
    private_operations: BTreeSet<u64>,
    /// The list of operations is open above the indicator.
    pub list_open: bool,
    /// The document of the editor: R3 sets it.
    pub document: Option<DocumentStatus>,
    /// The item that a dragged one is over, by its name, and whether that comes from the left of it (U57).
    pub(super) target: Option<(String, bool)>,
}

impl StatusBar {
    /// Reads the items of plugins again; whether they changed.
    pub fn read_items(&mut self, project: &Project) -> bool {
        let items = project.services.status_items.items(&rust_i18n::locale());
        let changed = items != self.items;
        self.items = items;
        changed
    }

    /// Reads the operations of the project again; whether they changed.
    pub fn read_operations(&mut self, project: &Project) -> bool {
        let locale = rust_i18n::locale();
        let operations = project
            .operations
            .shown(&locale, project.operations.project());
        let changed = operations != self.operations;
        // `Name (id)` of a third-party plugin: what it calls its work an agent does not read when the plugin may show
        // there what no agent reads (docs/decisions/0165).
        let private = |from: &str| {
            let plugins = project.registry.plugins().into_iter();
            let mut plugins = plugins.filter(|it| from.ends_with(&format!("({})", it.id)));
            plugins.any(|it| project.registry.may_show_private(it.id.as_str()))
        };
        self.private_operations = operations
            .iter()
            .filter(|operation| operation.from.as_deref().is_some_and(private))
            .map(|operation| operation.id)
            .collect();
        self.operations = operations;
        changed
    }
}

/// Show Background Operations and a press on the indicator: opens the list, or closes it when it is open; without an
/// operation nothing opens.
pub fn toggle_list(s: &mut State) {
    let bar = &mut s.shell.status;
    bar.list_open = !bar.list_open && !bar.operations.is_empty();
}

/// What a text of an operation is in the language of the interface (QA-4).
pub fn operation_text(text: &ShownText) -> String {
    match text {
        ShownText::Text(text) | ShownText::Core(CoreText::Data(text)) => text.clone(),
        ShownText::Core(CoreText::LoadingPlugin { name }) => {
            t!("operations.loading_plugin", name = name).into_owned()
        }
        ShownText::Core(CoreText::PreparingPlugins) => {
            t!("operations.preparing_plugins").into_owned()
        }
        ShownText::Core(CoreText::CompilingPlugin { name }) => {
            t!("operations.compiling_plugin", name = name).into_owned()
        }
        ShownText::Core(CoreText::Downloading { download }) => {
            t!("operations.downloading", download = download).into_owned()
        }
        ShownText::Core(CoreText::Searching { text }) => {
            t!("operations.searching", text = text).into_owned()
        }
        ShownText::Core(CoreText::TestingPlugin { name }) => {
            t!("operations.testing_plugin", name = name).into_owned()
        }
        ShownText::Core(CoreText::WaitingToWrite { file }) => {
            t!("operations.waiting_to_write", file = file).into_owned()
        }
        ShownText::Core(CoreText::Tries { count }) => match count {
            1 => t!("operations.tried_once").into_owned(),
            count => t!("operations.tried", count = count).into_owned(),
        },
        ShownText::Core(CoreText::InstallingRust { version }) => {
            t!("operations.installing_rust", version = version).into_owned()
        }
        ShownText::Core(CoreText::BuildingPort { name }) => {
            t!("operations.building_port", name = name).into_owned()
        }
        ShownText::Core(CoreText::CheckingPort { name }) => {
            t!("operations.checking_port", name = name).into_owned()
        }
    }
}

/// One item to draw.
struct Item {
    key: String,
    side: ItemSide,
    order: i32,
    text: String,
    tooltip: Option<String>,
    level: StatusLevel,
    command: Option<String>,
    icon: Option<icons::Shown>,
    /// `status` is read aloud when it changes; the place of the caret, which every key changes, is not.
    role: &'static str,
}

impl Item {
    fn of_plugin(item: &ShownStatusItem, project: Option<&Project>) -> Self {
        let of = project.and_then(|project| {
            let entry = project.registry.find::<StatusItem>(&item.id)?;
            Some((&project.registry, entry.plugin.clone()))
        });
        // An item of a third-party plugin says whose it is where there is room for it (docs/decisions/0213).
        let whose = of
            .as_ref()
            .and_then(|(registry, plugin)| match &item.tooltip {
                Some(tooltip) => Some(whose::said_with(registry, plugin.as_str(), tooltip)),
                None => whose::full(registry, plugin.as_str()),
            });
        let icon = item.icon.as_ref().map(|icon| match &of {
            Some((registry, plugin)) => icons::of_plugin(registry, plugin.as_str(), icon),
            None => icon.clone().into(),
        });
        Self {
            key: item_key(&item.id),
            side: item.side,
            order: item.order,
            text: item.text.clone(),
            tooltip: whose.or_else(|| item.tooltip.clone()),
            level: item.level,
            command: item.command.clone(),
            icon,
            role: if item.command.is_some() {
                "button"
            } else {
                "status"
            },
        }
    }

    fn of_editor(key: &str, order: i32, text: String, tooltip: String) -> Self {
        Self {
            key: key.to_owned(),
            side: ItemSide::Right,
            order,
            text,
            tooltip: Some(tooltip),
            level: StatusLevel::Normal,
            command: None,
            icon: None,
            role: "group",
        }
    }

    /// The item, or its empty place when the person does not want to see it.
    fn view(self, hidden: &Hidden, look: &Look) -> El {
        if hidden.has(&self.key) {
            return status_widgets::place_of(self.key);
        }
        let color = match self.level {
            StatusLevel::Normal | StatusLevel::Busy => look.muted(),
            StatusLevel::Warning => look.color(ColorRole::Warning),
            StatusLevel::Error => look.color(ColorRole::Error),
        };
        let mut item = row()
            .key(self.key.clone())
            .h_full()
            .px(8.)
            .gap(4.)
            .center_y()
            .role(self.role)
            .label(self.text.clone());
        if self.level == StatusLevel::Busy {
            // The mark of what is busy pulses on the clock of the renderer: no view is built again for it.
            let id = self.key.trim_start_matches("status-item-");
            item = item.child(
                el().key(busy_key(id))
                    .size(7., 7.)
                    .radius(3.5)
                    .fill(look.accent())
                    .looping(LoopSpec::opacity(BUSY_PERIOD, 0., 0.25, 1.).essential(true))
                    .a11y_hidden(),
            );
        }
        if let Some(icon) = &self.icon {
            item = item.child(icon.element(look.dark, 13., Some(color)).a11y_hidden());
        }
        item = item.child(
            text(self.text)
                .font(TextStyle::new(TEXT, 400.))
                .color(color)
                .a11y_hidden(),
        );
        if let Some(tooltip) = self.tooltip {
            item = item.help(tooltip);
        }
        if let Some(command) = self.command {
            let is_branch = self.key == item_key(super::title_branch::ITEM);
            item = item.hover(look.hover()).keyboard_focus_only().on_press(
                move |s: &mut State, _tx: &mut Tx| {
                    s.shell.branch_is_below |= is_branch;
                    super::run_of_the_bar(s, &command);
                },
            );
        }
        item
    }
}

/// The bar: the items of plugins and of the editor on their sides by their orders, and the indicator of operations.
pub fn view(s: &State, cx: &Cx<State>) -> El {
    let look = &s.look;
    let bar = &s.shell.status;
    let hidden = Hidden::of(s);
    let project = s.project.as_ref();
    let of_plugins = bar.items.iter();
    let mut items: Vec<Item> = of_plugins
        .map(|item| Item::of_plugin(item, project))
        .collect();
    if project.is_some_and(|project| power::is_saved(&project.settings)) {
        items.push(Item {
            command: Some(power::TOGGLE.to_owned()),
            role: "button",
            ..Item::of_editor(
                POWER_KEY,
                POWER_ORDER,
                t!("status_bar.power").into_owned(),
                t!("status_bar.power_tooltip").into_owned(),
            )
        });
    }
    if let Some(document) = &bar.document {
        items.extend([
            Item {
                command: Some(GO_TO_LINE.to_owned()),
                role: "button",
                ..Item::of_editor(
                    CARET_KEY,
                    CARET_ORDER,
                    document.caret_text(),
                    t!("status_bar.caret_tooltip").into_owned(),
                )
            },
            Item {
                command: Some(line_breaks::CHOOSE.to_owned()),
                role: "button",
                ..Item::of_editor(
                    LINE_BREAKS_KEY,
                    LINE_BREAKS_ORDER,
                    document.line_breaks.clone(),
                    t!("status_bar.line_breaks_tooltip").into_owned(),
                )
            },
            Item {
                command: Some(encoding::CHOOSE.to_owned()),
                role: "button",
                ..Item::of_editor(
                    ENCODING_KEY,
                    ENCODING_ORDER,
                    document.encoding.clone(),
                    t!("status_bar.encoding_tooltip").into_owned(),
                )
            },
            Item {
                command: Some(CHOOSE_INDENTATION.to_owned()),
                role: "button",
                ..Item::of_editor(
                    INDENTATION_KEY,
                    INDENTATION_ORDER,
                    indentation_text(document.indentation),
                    t!(
                        "status_bar.indentation_tooltip",
                        from = document.indents_from.name()
                    )
                    .into_owned(),
                )
            },
        ]);
        if carets::is_in_columns(&s.editor) {
            items.push(Item {
                command: Some(carets::COLUMN_MODE.to_owned()),
                role: "button",
                ..Item::of_editor(
                    COLUMNS_KEY,
                    COLUMNS_ORDER,
                    t!("status_bar.columns").into_owned(),
                    t!("status_bar.columns_tooltip").into_owned(),
                )
            });
        }
        if let Some((schema, tooltip)) = data::view::status(s) {
            items.push(Item {
                command: Some(data::view::CHOOSE.to_owned()),
                role: "button",
                ..Item::of_editor(SCHEMA_KEY, SCHEMA_ORDER, schema, tooltip)
            });
        }
        if document.is_locked {
            items.push(Item {
                command: Some(TOGGLE_READ_ONLY.to_owned()),
                role: "button",
                icon: Some(Icon::Action(ActionIcon::Locked).into()),
                ..Item::of_editor(
                    LOCK_KEY,
                    LOCK_ORDER,
                    t!("status_bar.locked").into_owned(),
                    t!("status_bar.locked_tooltip").into_owned(),
                )
            });
        }
    }
    // A list stands at the button that opened it: the words about the button would lie over its rows.
    if s.editor.parts.menu.open.is_some() {
        items.iter_mut().for_each(|item| item.tooltip = None);
    }
    // From the edge: the left side from the left, the right one from the right.
    items.sort_by_key(|item| (item.side, item.order));
    let (left, right): (Vec<Item>, Vec<Item>) = items
        .into_iter()
        .partition(|item| item.side == ItemSide::Left);
    // As they stand from the left, in the order of the person (UI-90).
    let right: Vec<Item> = right.into_iter().rev().collect();
    let [left, right] = [left, right].map(|side| {
        let side = status_order::put(s, side, |item| status_widgets::name_of(&item.key));
        let names = side
            .iter()
            .map(|item| status_widgets::name_of(&item.key).to_owned());
        let names: Rc<Vec<String>> = Rc::new(names.collect());
        let items = side.into_iter().map(|item| {
            let name = status_widgets::name_of(&item.key).to_owned();
            status_order::draggable(s, &name, &names, item.view(&hidden, look))
        });
        items.collect::<Vec<El>>()
    });
    let left_items = row().key("status-left").h_full().center_y().children(left);
    let mut right_items = row().key("status-right").h_full().center_y();
    if let Some(indicator) = indicator(s) {
        // The list of operations opens over its place.
        let indicator = match hidden.is_bar {
            true => status_widgets::place_of(INDICATOR_KEY.to_owned()),
            false => indicator,
        };
        right_items = right_items.child(indicator);
    }
    right_items = right_items.children(right);
    let height = match hidden.is_bar {
        true => 0.,
        false => look.measures().status_bar,
    };
    row()
        .key(status_widgets::BAR)
        .role("group")
        .label(t!("status_bar.title").into_owned())
        .on_secondary_press(|s: &mut State, at: PointerPress, tx: &mut Tx| {
            status_widgets::open(s, Some((at.x, at.y)), tx);
        })
        .h(height)
        .w_full()
        .preserve_focus_on_press(true)
        .px(4.)
        .fill(look.color(ColorRole::StatusBarBackground))
        .center_y()
        .children(crate::navigation_bar::view(s))
        .child(left_items)
        .child(super::last_message::view(s, cx, &hidden))
        .child(right_items)
}

/// The bar of an operation: filled to its fraction, or a segment that goes to and fro along it.
fn bar(key: String, fraction: Option<f32>, width: f32, look: &Look) -> El {
    let label = match fraction {
        Some(fraction) => {
            let percent = (fraction * 100.).round() as u32;
            t!("operations.done", percent = percent).into_owned()
        }
        None => t!("operations.going_on").into_owned(),
    };
    let track = el()
        .key(key)
        .role("progressbar")
        .label(label)
        .w(width)
        .h(BAR_HEIGHT)
        .radius(BAR_HEIGHT / 2.)
        .fill(look.border())
        .clip_rounded(BAR_HEIGHT / 2.);
    match fraction {
        Some(fraction) => track.child(
            el().w(width * fraction.clamp(0., 1.))
                .h(BAR_HEIGHT)
                .radius(BAR_HEIGHT / 2.)
                .fill(look.accent()),
        ),
        None => {
            let length = width * SEGMENT_SHARE;
            track.child(
                el().key(GOING_ON_KEY)
                    .w(length)
                    .h(BAR_HEIGHT)
                    .radius(BAR_HEIGHT / 2.)
                    .fill(look.accent())
                    .looping(
                        LoopSpec::slide(GOING_ON_PERIOD, [0., 0.], [width - length, 0.])
                            .essential(true),
                    ),
            )
        }
    }
}

/// The indicator: nothing without operations. A press opens the list.
fn indicator(s: &State) -> Option<El> {
    let look = &s.look;
    let operations = &s.shell.status.operations;
    let first = operations.first()?;
    let title = operation_text(&first.title);
    let others = operations.len() - 1;
    let tooltip = match operations.len() {
        1 => title.clone(),
        count => t!("operations.count", count = count).into_owned(),
    };
    let mut indicator = row()
        .key(INDICATOR_KEY)
        .role("button")
        .label(title.clone())
        .h_full()
        .px(8.)
        .gap(8.)
        .center_y()
        .hover(look.hover())
        .help(tooltip)
        .keyboard_focus_only()
        .on_press(|s: &mut State, _tx: &mut Tx| super::run_command(s, SHOW_BACKGROUND_OPERATIONS))
        .child(
            text(title)
                .font(TextStyle::new(TEXT, 400.))
                .color(look.muted())
                .max_w(INDICATOR_TITLE_WIDTH)
                .truncate()
                .a11y_hidden(),
        );
    if others > 0 {
        let more = t!("operations.more", count = others).into_owned();
        indicator = indicator.child(
            text(more.clone())
                .key(MORE_KEY)
                .role("status")
                .label(more)
                .font(TextStyle::new(TEXT, 400.))
                .color(look.muted()),
        );
    }
    if s.shell.status.private_operations.contains(&first.id) {
        indicator = indicator.test_id(PRIVATE);
    }
    Some(indicator.child(bar(
        INDICATOR_BAR_KEY.into(),
        first.fraction,
        INDICATOR_BAR_WIDTH,
        look,
    )))
}

/// The list of every operation above the indicator, while it is open: its title, whose it is, what it does now, its
/// bar, and the button that stops it when the core can.
pub fn overlay(s: &State, _cx: &mut Cx<State>) -> Option<El> {
    let status = &s.shell.status;
    if !status.list_open || status.operations.is_empty() {
        return None;
    }
    let look = &s.look;
    let line = |text_: String, color: Color| {
        text(text_)
            .font(TextStyle::new(12., 420.))
            .color(color)
            .truncate()
    };
    let mut list = col()
        .key(LIST_KEY)
        .role("list")
        .label(t!("operations.title").into_owned())
        .w(LIST_WIDTH)
        .padding(10.)
        .gap(12.)
        .radius(8.)
        .fill(look.popup())
        .border(1., look.border())
        .shadow(
            8.,
            24.,
            Color::BLACK.alpha(if look.dark { 0.45 } else { 0.16 }),
        )
        .anchored(INDICATOR_KEY, Side::Top, Align::End, 6.)
        .on_escape(|s: &mut State, _tx: &mut Tx| s.shell.status.list_open = false);
    list = crate::surface::springs_in(list, Transition::offset(0., 8.));
    for operation in &status.operations {
        let title = operation_text(&operation.title);
        let detail = operation
            .detail
            .as_ref()
            .map(operation_text)
            .or_else(|| operation.ended.then(|| t!("operations.ended").into_owned()));
        let mut lines = col()
            .grow(1.)
            .min_w(0.)
            .gap(4.)
            .child(line(title.clone(), look.text()));
        if let Some(from) = &operation.from {
            lines = lines.child(line(from.clone(), look.muted()));
        }
        if let Some(detail) = detail {
            lines = lines.child(line(detail, look.muted()));
        }
        lines = lines.child(bar(
            format!("operation-bar-{}", operation.id),
            operation.fraction,
            LIST_BAR_WIDTH,
            look,
        ));
        let mut row_ = row()
            .key(operation_key(operation.id))
            .role("status")
            .label(title.clone())
            .w_full()
            .gap(8.)
            .center_y()
            .child(lines);
        if operation.can_stop {
            let id = operation.id;
            row_ = row_.child(
                el().key(stop_key(id))
                    .size(22., 22.)
                    .radius(5.)
                    .center()
                    .hover(look.button_hover())
                    .role("button")
                    .label(t!("operations.stop_named", title = title).into_owned())
                    .help(t!("operations.stop").into_owned())
                    .on_press(move |s: &mut State, _tx: &mut Tx| stop(s, id))
                    .child(icons::close().element(look.dark, 14., None).a11y_hidden()),
            );
        }
        if status.private_operations.contains(&operation.id) {
            row_ = row_.test_id(PRIVATE);
        }
        list = list.child(row_);
    }
    Some(list)
}

/// A person stopped an operation: the core stops its work, and its row goes at once.
fn stop(s: &mut State, id: u64) {
    if let Some(project) = &s.project {
        project.operations.stop(id);
    }
    s.shell
        .status
        .operations
        .retain(|operation| operation.id != id);
    if s.shell.status.operations.is_empty() {
        s.shell.status.list_open = false;
    }
}

/// The scene `r1-busy`: a plugin item that is busy and an operation of unknown length, both moving on the clock of the
/// renderer.
pub fn scene_busy(s: &mut State) {
    s.shell.status.items.push(ShownStatusItem {
        id: "scene.server".into(),
        side: ItemSide::Right,
        order: 40,
        text: "TypeScript: indexing".into(),
        tooltip: None,
        level: StatusLevel::Busy,
        command: None,
        icon: None,
    });
    s.shell.status.operations.push(ShownOperation {
        id: 1,
        title: ShownText::Text("Indexing the project".into()),
        detail: None,
        fraction: None,
        can_stop: true,
        from: None,
        ended: false,
    });
}
