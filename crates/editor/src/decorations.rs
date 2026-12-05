//! What plugins mark in the text of a document beyond diagnostics (PL-8), without a change of the fork
//! (docs/decisions/0069, 0075): the store of the core keeps what each decoration source set
//! (`webcyclone_core::DecorationsStore`), the tab of the document shows it.
//!
//! - The underlines, the struck out, faded and colored text are one collection of text decorations of
//!   gpui-kit, the backgrounds one collection of filled ranges, the marks on the scroll bar one collection of
//!   its marks in the right lane, at most [`RULER_MARKS`]: near ones are joined (each mark is moved and drawn
//!   with every key and frame). The editor moves them with the edits until the next publication.
//! - The icons are a column of the strip before the line numbers (`crate::gutter`): one icon a line, a click
//!   runs its command. The column is there while a decoration source is registered, so the text does not
//!   move when the first icon comes; it comes and goes with the sources.
//!
//! Where decorations of several sources meet, the ones of the source registered later are drawn over the
//! earlier ones, and within one source a later one of its list over an earlier one: for the text that is the
//! order of the one collection, for the backgrounds its order of painting, an icon of a line is the first
//! one. The colors are roles of the current theme; a background is a fill of its color at [`FILL`].

use std::{
    cell::RefCell,
    collections::BTreeMap,
    ops::Range as Offsets,
    rc::Rc,
    time::{Duration, Instant},
};

use gpui_kit::{
    AnyElement, App, AppContext as _, Bounds, Context, Entity, HighlightStyle,
    InteractiveElement as _, IntoElement as _, MouseButton, ParentElement as _, Pixels,
    SharedString, StatefulInteractiveElement as _, StrikethroughStyle, Styled as _, Subscription,
    Task, UnderlineStyle, WeakEntity, Window,
    component::{
        ActiveTheme as _, Sizable as _, Theme,
        input::{
            EditorState, InputEditsEvent, OverviewRulerDecoration,
            OverviewRulerDecorationCollection, OverviewRulerLane, RangeDecoration,
            RangeDecorationCollection, RangeDecorationStyle, RopeExt as _, TextDecoration,
            TextDecorationCollection,
        },
        tooltip::Tooltip,
    },
    div, point, px, size,
};
use webcyclone_core::{
    Change, ExtensionPoint, Registry, SourceDecorations,
    api::{
        decorations::{DecorationKind, DecorationSource},
        icons::Icon,
        search::CommandTarget,
        texts::Message,
        themes::ColorRole,
    },
};
use webcyclone_ui::icons;

use crate::{changes::RULER_MARKS, document::Document, services::Services};

/// The element id of an icon is this and its line from one: `decoration-icon-12`.
pub const DECORATION_ICON_ID: &str = "decoration-icon";
/// The width of the column of the icons and the size of a picture in it.
pub const ICON_SLOT: Pixels = px(14.);
const PICTURE: Pixels = px(12.);
/// How much of the color of its role a background takes: the text stays readable in both themes.
pub const FILL: f32 = 0.3;

/// An icon on the margin: where it is (the byte of the start of its range, moved with the edits), what it
/// shows, says and runs.
#[derive(Clone, Debug, PartialEq)]
pub struct ShownIcon {
    pub offset: usize,
    pub icon: Icon,
    pub tooltip: Option<SharedString>,
    pub command: Option<CommandTarget>,
}

/// Where an icon of the last frame was drawn: its line of the editor and its square in the window.
#[derive(Clone, Debug, PartialEq)]
pub struct DrawnIcon {
    pub row: usize,
    pub bounds: Bounds<Pixels>,
}

/// What is shown of one kind, for the tests: the byte ranges and a word for the look.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShownKind {
    pub range: Offsets<usize>,
    pub look: String,
}

/// The decorations of the document of a tab.
pub struct PluginDecorations {
    document: WeakEntity<Document>,
    editor: Entity<EditorState>,
    services: Rc<Services>,
    /// The column of the icons is kept: a decoration source is registered.
    on: bool,
    /// The publications shown, in the order of the sources, and the version of the text they were made
    /// for: one that is shown is not shown again, the editor moves it.
    shown: Vec<u64>,
    /// What is made off the main thread now: for which publications and version (AR-4).
    building: Option<(Vec<u64>, u32, Task<()>)>,
    /// How long the last decorations took on the main thread to be asked for, to be made in the background
    /// and to be given to the editor on the main thread: for the measures.
    timings: [Duration; 3],
    text: Option<TextDecorationCollection>,
    fills: Option<RangeDecorationCollection>,
    ruler: Option<OverviewRulerDecorationCollection>,
    /// In the order of the text; on a line the first one is drawn.
    icons: Vec<ShownIcon>,
    /// What the collections got last, for the tests: the looks in the order they were given.
    looks: Vec<String>,
    drawn: Rc<RefCell<Vec<DrawnIcon>>>,
    tooltip: Rc<RefCell<Option<SharedString>>>,
    _following: Vec<Task<()>>,
    _subscriptions: Vec<Subscription>,
}

impl PluginDecorations {
    pub(crate) fn new(document: &Entity<Document>, cx: &mut Context<Self>) -> Self {
        let (editor, services) = {
            let document = document.read(cx);
            (document.editor().clone(), document.services().clone())
        };
        let mut following = Vec::new();
        if let Some(store) = &services.decorations {
            let mut updates = store.subscribe();
            let path = document.read(cx).name().to_owned();
            following.push(cx.spawn(async move |this, cx| {
                while let Some(paths) = updates.next().await {
                    let ours = paths.iter().any(|changed| *changed == path);
                    if ours && this.update(cx, |this, cx| this.refresh(false, cx)).is_err() {
                        return;
                    }
                }
            }));
        }
        // A source that comes or goes: the column of the icons follows.
        let mut changes = services.calls.registry().subscribe();
        following.push(cx.spawn(async move |this, cx| {
            while let Some(change) = changes.next().await {
                let is_source = matches!(
                    change,
                    Change::Added { point, .. } | Change::Removed { point, .. }
                        if point == ExtensionPoint::DecorationSources
                );
                if is_source && this.update(cx, |this, cx| this.follow_sources(cx)).is_err() {
                    return;
                }
            }
        }));
        let subscriptions = vec![
            cx.subscribe(&editor, Self::on_edits),
            // The colors are the ones of the theme of now.
            cx.observe_global::<Theme>(|this, cx| this.refresh(true, cx)),
        ];
        let mut decorations = Self {
            document: document.downgrade(),
            editor,
            on: has_sources(services.calls.registry()),
            services,
            shown: Vec::new(),
            building: None,
            timings: Default::default(),
            text: None,
            fills: None,
            ruler: None,
            icons: Vec::new(),
            looks: Vec::new(),
            drawn: Rc::default(),
            tooltip: Rc::default(),
            _following: following,
            _subscriptions: subscriptions,
        };
        decorations.refresh(false, cx);
        decorations
    }

    /// How long the last decorations took on the main thread to be asked for, to be made in the background
    /// and to be given to the editor on the main thread.
    pub fn timings(&self) -> [Duration; 3] {
        self.timings
    }

    /// Whether the strip before the line numbers keeps the column of the icons.
    pub fn is_on(&self) -> bool {
        self.on
    }

    /// The icons shown, in the order of the text: the line of the contract and the tooltip.
    pub fn icons(&self, cx: &App) -> Vec<(u32, Option<String>)> {
        let Some(document) = self.document.upgrade() else {
            return Vec::new();
        };
        let document = document.read(cx);
        let icons = self.icons.iter();
        let icons = icons.map(|icon| {
            let line = document.position(icon.offset).line;
            (line, icon.tooltip.as_ref().map(ToString::to_string))
        });
        icons.collect()
    }

    /// What the last frame drew of the icons.
    pub fn drawn_icons(&self) -> Vec<DrawnIcon> {
        self.drawn.borrow().clone()
    }

    /// The text of the last tooltip of an icon that the pointer opened.
    pub fn last_tooltip(&self) -> Option<String> {
        self.tooltip.borrow().as_ref().map(ToString::to_string)
    }

    /// The text decorations, the fills and the marks of the scroll bar as the editor has them now (moved
    /// with the edits), each with the look it was given: for the tests.
    pub fn shown(&self, cx: &App) -> Vec<ShownKind> {
        let mut ranges = Vec::new();
        if let Some(text) = &self.text {
            ranges.extend(text.get_ranges(cx));
        }
        if let Some(fills) = &self.fills {
            ranges.extend(fills.get_ranges(cx));
        }
        if let Some(ruler) = &self.ruler {
            ranges.extend(ruler.get_ranges(cx));
        }
        let looks = self.looks.iter().cloned();
        let shown = ranges.into_iter().zip(looks);
        shown
            .map(|(range, look)| ShownKind { range, look })
            .collect()
    }

    fn follow_sources(&mut self, cx: &mut Context<Self>) {
        let on = has_sources(self.services.calls.registry());
        if on != self.on {
            self.on = on;
            cx.notify();
        }
    }

    /// Shows what the sources set for the text of now, when it is not what is shown; `again` shows it in any
    /// case (the theme changed; the measures of `examples/plugin_decorations`). The ranges become bytes off the
    /// main thread (AR-4); what was made for a version the user has typed past is made again for the text of
    /// now, and until then the editor moves what it shows.
    pub fn refresh(&mut self, again: bool, cx: &mut Context<Self>) {
        let Some(store) = self.services.decorations.clone() else {
            return;
        };
        let Some(document) = self.document.upgrade() else {
            return;
        };
        let asked = Instant::now();
        let (path, version, rope, has_carriage_returns) = {
            let document = document.read(cx);
            let text = document.text().clone();
            (
                document.name().to_owned(),
                document.version(),
                text,
                document.has_carriage_returns(),
            )
        };
        let sets = store.at(&path, version);
        // Of another text: they wait for the next publication.
        let sets: Vec<SourceDecorations> = sets
            .into_iter()
            .filter(|set| set.version.is_none_or(|of| of == version))
            .collect();
        let publications: Vec<u64> = sets.iter().map(|set| set.publication).collect();
        if publications == self.shown && !again {
            self.building = None;
            return;
        }
        let is_building = self
            .building
            .as_ref()
            .is_some_and(|(building, of, _)| *building == publications && *of == version);
        if is_building && !again {
            return;
        }
        // The colors of the roles of the theme of now; the rest is made in the background.
        let theme = cx.theme().clone();
        let roles = webcyclone_ui::ThemeRoles::global(cx).clone();
        let mut colors: Vec<(ColorRole, gpui_kit::Hsla)> = Vec::new();
        for set in &sets {
            for decoration in set.decorations.iter() {
                if let Some(role) = role_of(&decoration.kind)
                    && !colors.iter().any(|(known, _)| *known == role)
                {
                    colors.push((role, webcyclone_ui::role_color(role, &theme, &roles)));
                }
            }
        }
        let parts = Parts {
            sets,
            rope,
            has_carriage_returns,
            colors,
            faded: theme.muted_foreground,
            registry: self.services.calls.registry().clone(),
            locale: rust_i18n::locale().to_string(),
        };
        let made = cx.background_spawn(async move {
            let began = Instant::now();
            let made = parts.made();
            (made, began.elapsed())
        });
        let shown = publications.clone();
        let task = cx.spawn(async move |this, cx| {
            let (made, took) = made.await;
            let _ = this.update(cx, |this, cx| {
                let began = Instant::now();
                this.made(shown, version, made, cx);
                this.timings[1] = took;
                this.timings[2] = began.elapsed();
            });
        });
        self.building = Some((publications, version, task));
        self.timings[0] = asked.elapsed();
    }

    /// What the background made: shown if it is still for the text of now, else made again.
    fn made(&mut self, publications: Vec<u64>, version: u32, made: Made, cx: &mut Context<Self>) {
        self.building = None;
        let current = self
            .document
            .upgrade()
            .map(|document| document.read(cx).version());
        if current != Some(version) {
            self.refresh(true, cx);
            return;
        }
        self.shown = publications;
        let Made {
            text,
            fills,
            marks,
            icons,
            looks,
        } = made;
        let rope = self.editor.read(cx).text().clone();
        let marks = joined_marks(&rope, marks);
        let mark_looks = marks.iter().map(|(_, role, _)| format!("ruler {role:?}"));
        let ruler: Vec<_> = marks
            .iter()
            .map(|(range, _, color)| {
                OverviewRulerDecoration::new(range.clone())
                    .with_lane(OverviewRulerLane::Right)
                    .with_color(*color)
            })
            .collect();
        self.looks = looks.into_iter().chain(mark_looks).collect();
        self.icons = icons;
        set_collection(&self.editor, &mut self.text, text, cx);
        set_collection(&self.editor, &mut self.fills, fills, cx);
        set_collection(&self.editor, &mut self.ruler, ruler, cx);
        cx.notify();
    }

    /// An icon moves with its text until the next publication; the one whose text was replaced goes.
    fn on_edits(
        &mut self,
        _: Entity<EditorState>,
        event: &InputEditsEvent,
        cx: &mut Context<Self>,
    ) {
        if self.icons.is_empty() {
            return;
        }
        for (edit, _) in event.edits() {
            self.icons.retain_mut(|icon| {
                if icon.offset >= edit.old_end_byte {
                    icon.offset = icon.offset - edit.old_end_byte + edit.new_end_byte;
                    true
                } else {
                    icon.offset <= edit.start_byte
                }
            });
        }
        cx.notify();
    }

    /// A click on an icon runs its command; its error is told as the one of any command.
    fn clicked(&mut self, command: CommandTarget, cx: &mut Context<Self>) {
        let CommandTarget { command, arguments } = command;
        let messages = self.services.messages.clone();
        // A person clicked it (docs/decisions/0084).
        let ran = self
            .services
            .calls
            .run_command_by_person(&command, arguments);
        match ran {
            Ok(call) => cx
                .spawn(async move |_, _| {
                    if let Err(error) = call.await {
                        messages.command_failed(error);
                    }
                })
                .detach(),
            Err(error) => messages.command_failed(error),
        }
    }
}

/// What the background needs to make the decorations of a text.
struct Parts {
    sets: Vec<SourceDecorations>,
    rope: gpui_kit::component::input::Rope,
    has_carriage_returns: bool,
    colors: Vec<(ColorRole, gpui_kit::Hsla)>,
    faded: gpui_kit::Hsla,
    registry: Registry,
    locale: String,
}

/// What the collections and the column get, the looks in the order of the text decorations and the fills.
struct Made {
    text: Vec<TextDecoration>,
    fills: Vec<RangeDecoration>,
    marks: Vec<(Offsets<usize>, ColorRole, gpui_kit::Hsla)>,
    icons: Vec<ShownIcon>,
    looks: Vec<String>,
}

/// The role of the color of a kind, if it has one.
fn role_of(kind: &DecorationKind) -> Option<ColorRole> {
    match kind {
        DecorationKind::Underline(underline) => Some(underline.color),
        DecorationKind::TextColor(role)
        | DecorationKind::Background(role)
        | DecorationKind::Ruler(role) => Some(*role),
        DecorationKind::Strikethrough | DecorationKind::Faded | DecorationKind::GutterIcon(_) => {
            None
        }
    }
}

impl Parts {
    fn color(&self, role: ColorRole) -> gpui_kit::Hsla {
        let found = self.colors.iter().find(|(known, _)| *known == role);
        found.map_or(self.faded, |(_, color)| *color)
    }

    fn made(self) -> Made {
        let positions = self.sets.iter().flat_map(|set| {
            let decorations = set.decorations.iter();
            decorations.flat_map(|decoration| [decoration.range.start, decoration.range.end])
        });
        let offsets = crate::rope::offsets(&self.rope, positions, self.has_carriage_returns);
        let mut offsets = offsets.into_iter();
        let mut made = Made {
            text: Vec::new(),
            fills: Vec::new(),
            marks: Vec::new(),
            icons: Vec::new(),
            looks: Vec::new(),
        };
        let mut fill_looks = Vec::new();
        // The tooltips of the icons of a source are mostly one text; a text is the one of its plugin.
        let mut last_tooltip: Option<(&str, &Message, SharedString)> = None;
        for set in &self.sets {
            for decoration in set.decorations.iter() {
                let (Some(start), Some(end)) = (offsets.next(), offsets.next()) else {
                    break;
                };
                let range = start..end.max(start);
                let mut style = HighlightStyle::default();
                let look = match &decoration.kind {
                    DecorationKind::Underline(underline) => {
                        style.underline = Some(UnderlineStyle {
                            thickness: px(1.),
                            color: Some(self.color(underline.color)),
                            wavy: underline.wavy,
                        });
                        let line = if underline.wavy { "wavy" } else { "straight" };
                        format!("underline {line} {:?}", underline.color)
                    }
                    DecorationKind::Strikethrough => {
                        style.strikethrough = Some(StrikethroughStyle {
                            thickness: px(1.),
                            color: None,
                        });
                        "strikethrough".to_owned()
                    }
                    // As code that is not used (`DiagnosticTag::Unnecessary`).
                    DecorationKind::Faded => {
                        style.color = Some(self.faded);
                        "faded".to_owned()
                    }
                    DecorationKind::TextColor(role) => {
                        style.color = Some(self.color(*role));
                        format!("text {role:?}")
                    }
                    DecorationKind::Background(role) => {
                        let fill = RangeDecoration::new(range)
                            .with_style(RangeDecorationStyle::Fill)
                            .with_color(self.color(*role).opacity(FILL));
                        made.fills.push(fill);
                        fill_looks.push(format!("background {role:?}"));
                        continue;
                    }
                    DecorationKind::GutterIcon(icon) => {
                        let plugin = set.plugin.as_str();
                        let tooltip = icon.tooltip.as_ref().map(|tooltip| match &last_tooltip {
                            Some((of, last, text)) if *of == plugin && *last == tooltip => {
                                text.clone()
                            }
                            _ => {
                                let registry = &self.registry;
                                let text = registry.message(plugin, tooltip, &self.locale);
                                let text = SharedString::from(text);
                                last_tooltip = Some((plugin, tooltip, text.clone()));
                                text
                            }
                        });
                        made.icons.push(ShownIcon {
                            offset: start,
                            icon: icon.icon.clone(),
                            tooltip,
                            command: icon.command.clone(),
                        });
                        continue;
                    }
                    DecorationKind::Ruler(role) => {
                        made.marks.push((range, *role, self.color(*role)));
                        continue;
                    }
                };
                if !range.is_empty() {
                    made.text.push(TextDecoration::new(range, style));
                    made.looks.push(look);
                }
            }
        }
        made.looks.extend(fill_looks);
        // Stable: on a line the icon of the earlier source and the earlier one of its list comes first.
        made.icons.sort_by_key(|icon| icon.offset);
        made
    }
}

fn has_sources(registry: &Registry) -> bool {
    !registry.all::<DecorationSource>().is_empty()
}

/// A collection of the editor with these, made the first time there are some.
trait Collection: Sized {
    type Item;

    fn make(
        editor: &mut EditorState,
        items: Vec<Self::Item>,
        cx: &mut Context<EditorState>,
    ) -> Self;
    fn put(&self, items: Vec<Self::Item>, cx: &mut App);
}

impl Collection for TextDecorationCollection {
    type Item = TextDecoration;

    fn make(
        editor: &mut EditorState,
        items: Vec<TextDecoration>,
        cx: &mut Context<EditorState>,
    ) -> Self {
        editor.create_decorations_collection(items, cx)
    }

    fn put(&self, items: Vec<TextDecoration>, cx: &mut App) {
        self.set(items, cx);
    }
}

impl Collection for RangeDecorationCollection {
    type Item = RangeDecoration;

    fn make(
        editor: &mut EditorState,
        items: Vec<RangeDecoration>,
        cx: &mut Context<EditorState>,
    ) -> Self {
        editor.create_range_decorations_collection(items, cx)
    }

    fn put(&self, items: Vec<RangeDecoration>, cx: &mut App) {
        self.set(items, cx);
    }
}

impl Collection for OverviewRulerDecorationCollection {
    type Item = OverviewRulerDecoration;

    fn make(
        editor: &mut EditorState,
        items: Vec<OverviewRulerDecoration>,
        cx: &mut Context<EditorState>,
    ) -> Self {
        editor.create_overview_ruler_decorations_collection(items, cx)
    }

    fn put(&self, items: Vec<OverviewRulerDecoration>, cx: &mut App) {
        self.set(items, cx);
    }
}

fn set_collection<C: Collection>(
    editor: &Entity<EditorState>,
    collection: &mut Option<C>,
    items: Vec<C::Item>,
    cx: &mut App,
) {
    match collection {
        Some(collection) => collection.put(items, cx),
        None if !items.is_empty() => {
            *collection = Some(editor.update(cx, |editor, cx| C::make(editor, items, cx)));
        }
        None => {}
    }
}

/// The marks of the scroll bar by color, near ones of a color joined: at most about [`RULER_MARKS`], whole
/// lines, as they are a pixel of the bar anyway.
fn joined_marks(
    rope: &gpui_kit::component::input::Rope,
    marks: Vec<(Offsets<usize>, ColorRole, gpui_kit::Hsla)>,
) -> Vec<(Offsets<usize>, ColorRole, gpui_kit::Hsla)> {
    let lines = rope.lines_len().max(1);
    let near = (lines / RULER_MARKS).max(1);
    let mut by_color: BTreeMap<String, (ColorRole, gpui_kit::Hsla, Vec<Offsets<usize>>)> =
        BTreeMap::new();
    for (range, role, color) in marks {
        let first = rope.offset_to_point(range.start).row;
        let last = rope.offset_to_point(range.end).row;
        let entry = by_color.entry(format!("{role:?}"));
        let entry = entry.or_insert((role, color, Vec::new()));
        entry.2.push(first..last + 1);
    }
    let mut joined = Vec::new();
    for (_, (role, color, mut runs)) in by_color {
        runs.sort_by_key(|run| run.start);
        let mut merged: Vec<Offsets<usize>> = Vec::new();
        for run in runs {
            match merged.last_mut() {
                Some(last) if run.start <= last.end + near => last.end = last.end.max(run.end),
                _ => merged.push(run),
            }
        }
        for lines in merged {
            let start = rope.line_start_offset(lines.start);
            let end = rope.line_end_offset(lines.end.saturating_sub(1).max(lines.start));
            joined.push((start..end, role, color));
        }
    }
    joined
}

/// The icons of the lines on the screen, in their column starting at `left`: a part of the layer over the
/// strip of the margin (`crate::gutter`). Only the icons of the lines on the screen are looked at.
pub(crate) fn prepaint(
    this: &Entity<PluginDecorations>,
    left: Pixels,
    window: &mut Window,
    cx: &mut App,
) -> Vec<AnyElement> {
    let decorations = this.read(cx);
    let drawn = decorations.drawn.clone();
    drawn.borrow_mut().clear();
    if !decorations.on || decorations.icons.is_empty() {
        return Vec::new();
    }
    let editor = decorations.editor.read(cx);
    let (Some((first, last)), Some(line_height)) =
        (crate::gutter::lines_on_screen(editor), editor.line_height())
    else {
        return Vec::new();
    };
    let text = editor.text();
    let start = text.line_start_offset(first);
    let end = text.line_end_offset(last);
    let icons = &decorations.icons;
    let from = icons.partition_point(|icon| icon.offset < start);
    let to = icons.partition_point(|icon| icon.offset <= end);
    let mut taken: Vec<usize> = Vec::new();
    let mut placed = Vec::new();
    for icon in &icons[from..to.max(from)] {
        let row = text.offset_to_point(icon.offset).row;
        if taken.contains(&row) {
            continue;
        }
        let line_start = text.line_start_offset(row);
        // A line inside a fold is not laid out: nothing to draw.
        let Some(line) = editor.range_to_bounds(&(line_start..line_start)) else {
            continue;
        };
        taken.push(row);
        // In the middle of the line, as the marks of inheritance.
        let top = line.origin.y + (line_height - ICON_SLOT) / 2.;
        placed.push((
            icon.clone(),
            row,
            Bounds::new(point(left, top), size(ICON_SLOT, ICON_SLOT)),
        ));
    }
    let seen = decorations.tooltip.clone();
    let mut elements = Vec::with_capacity(placed.len());
    for (icon, row, place) in placed {
        let picture = icons::picture(&icon.icon);
        let id = SharedString::from(format!("{DECORATION_ICON_ID}-{}", row + 1));
        let clicked = this.downgrade();
        let mut element = div()
            .id(id)
            .size(ICON_SLOT)
            .flex()
            .items_center()
            .justify_center()
            .block_mouse_except_scroll();
        if let Some(text) = icon.tooltip.clone() {
            let seen = seen.clone();
            element = element.tooltip(move |window, cx| {
                seen.replace(Some(text.clone()));
                Tooltip::new(text.clone()).build(window, cx)
            });
        }
        if let Some(command) = icon.command.clone() {
            element = element
                .cursor_pointer()
                .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                    cx.stop_propagation();
                    let command = command.clone();
                    let _ = clicked.update(cx, |decorations, cx| decorations.clicked(command, cx));
                });
        }
        let mut element = element
            .child(picture.element(cx).size(PICTURE).small())
            .into_any_element();
        element.prepaint_as_root(place.origin, place.size.into(), window, cx);
        elements.push(element);
        drawn.borrow_mut().push(DrawnIcon { row, bounds: place });
    }
    elements
}
