//! The marks of inheritance before the line numbers (NAV-8): a declaration that is implemented or
//! overridden below, one that implements or overrides a declaration above. Why this way:
//! `docs/decisions/0039-inheritance-marks.md`.
//!
//! The editor of gpui-kit keeps a strip before the line numbers while it has a collection of gutter
//! decorations: an empty one keeps the place of the marks, so the text does not move when they come. The
//! marks are drawn over the strip by an element of the tab that comes after the editor: it is laid out in
//! the frame after the editor, with the lines, the scroll and the folds of that frame, and it does work
//! for the marks of the lines on the screen only.
//!
//! A mark is a command, as everything that has a name (docs/decisions/0016): a click puts the caret at the
//! start of the name and runs Go to Implementation for what is below, Go to Super Method for what is
//! above, as their keys do. The marks are asked of the providers for the lines on the screen and
//! [`MARGIN`] around them, after the text has not changed for [`PAUSE`]; a new version or another file that
//! changed asks again, the question before it is dropped. Until the answer, a mark moves with its line.

use std::{cell::RefCell, rc::Rc, time::Duration};

use gpui_kit::{
    AnyElement, App, Bounds, ContentMask, Context, Element, ElementId, Entity, Focusable as _,
    GlobalElementId, InspectorElementId, InteractiveElement as _, IntoElement as _, LayoutId,
    MouseButton, ParentElement as _, Pixels, SharedString, StatefulInteractiveElement as _, Style,
    Styled as _, Subscription, Task, WeakEntity, Window,
    component::{
        Sizable as _,
        input::{EditorState, GutterDecorationCollection, InputEditsEvent, RopeExt as _},
        tooltip::Tooltip,
    },
    div, point, px, relative, size,
};
use rust_i18n::t;
use webcyclone_core::{
    Calls,
    api::{
        commands::Command,
        languages::{Feature, LineMarkKind, SymbolKind},
        manifest::Contribution,
        menus::{Menu, MenuItem},
        settings::{Setting, Settings as _},
        text::{Position, Range},
        values::{Value, ValueKind},
    },
};
use webcyclone_ui::{commands, icons, key_contexts};

use super::assist::{self, Assist};
use crate::{
    document::{Document, DocumentUpdate},
    services::Services,
};

/// Goes from a member to the one it implements or overrides; more of them are a list.
pub const GO_TO_SUPER_METHOD: &str = "editor.go-to-super-method";
/// The setting: whether the marks are shown.
pub const INHERITANCE_MARKS: &str = "editor.inheritance-marks";
/// The element id of a mark is this, its line from one and its column of the strip: `line-mark-12-1`.
pub const LINE_MARK_ID: &str = "line-mark";

/// How long the text stays the same before the marks of a new version are asked.
pub const PAUSE: Duration = Duration::from_millis(600);
/// How many lines above and below the screen are asked too: a short scroll needs no question.
pub const MARGIN: u32 = 40;
/// The width of a column of the strip and the size of a picture in it.
pub const SLOT: Pixels = px(14.);
const PICTURE: Pixels = px(12.);
/// Above in the first column, below in the second, next to the numbers.
const SLOTS: usize = 2;

/// The command and the setting in the manifest of the editor.
pub(crate) fn contributions() -> Vec<Contribution> {
    vec![
        Command {
            id: GO_TO_SUPER_METHOD.into(),
            title_key: "commands.go_to_super_method".into(),
            condition: Some(key_contexts::EDITOR.into()),
            parameters: Vec::new(),
        }
        .into(),
        Setting {
            key: INHERITANCE_MARKS.into(),
            kind: ValueKind::Boolean,
            default: Value::Boolean(true),
            description_key: "settings.inheritance_marks".into(),
            choices: Vec::new(),
        }
        .into(),
        // After Go to Type Declaration (70, 30), as the reference has it.
        MenuItem {
            command: GO_TO_SUPER_METHOD.into(),
            menu: Menu::Editor,
            group: 70,
            order: 40,
        }
        .into(),
    ]
}

pub(crate) fn is_command(id: &str) -> bool {
    id == GO_TO_SUPER_METHOD
}

/// The command is the core's own, as the other tools: it runs in the keystroke and only sends a question, in
/// the window of its project.
pub(crate) fn add_commands(
    services: Rc<Services>,
    tabs: WeakEntity<crate::tabs::EditorTabs>,
    cx: &mut App,
) {
    // In the window of the project, with its documents (UI-8).
    let here = services.window;
    let command = move |_, window: &mut Window, cx: &mut App| {
        if crate::actions::key_is_for_a_field(&tabs, window, cx) {
            commands::pass_key(cx);
            return Ok(());
        }
        let assist = services
            .active()
            .and_then(|document| assist::of(&document, cx));
        if let Some(assist) = assist {
            assist.update(cx, |assist, cx| assist.go_to_super_method(window, cx));
        }
        Ok(())
    };
    commands::add_window_command(here, GO_TO_SUPER_METHOD, command, cx);
}

/// A mark that is shown: the byte of the start of the name, which moves with the edits.
#[derive(Clone, Debug, PartialEq)]
pub struct Shown {
    pub offset: usize,
    pub kind: LineMarkKind,
    pub tooltip: SharedString,
}

/// What a mark of the last frame was drawn as: its line of the editor and its place in the window, the
/// square its picture is in the middle of.
#[derive(Clone, Debug, PartialEq)]
pub struct Drawn {
    pub row: usize,
    pub kind: LineMarkKind,
    pub bounds: Bounds<Pixels>,
}

/// What an answer is for: the version of the document, the changes of the project, the lines.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Covered {
    version: u32,
    generation: u64,
    first: u32,
    last: u32,
}

impl Covered {
    fn is_for(&self, other: &Self) -> bool {
        self.version == other.version && self.generation == other.generation
    }

    fn contains(&self, first: u32, last: u32) -> bool {
        self.first <= first && last <= self.last
    }
}

/// The marks of the document of a tab.
pub struct LineMarks {
    document: WeakEntity<Document>,
    editor: Entity<EditorState>,
    calls: Calls,
    language: &'static str,
    /// The empty collection that keeps the strip while the marks are on.
    strip: Option<GutterDecorationCollection>,
    /// In the order of the text.
    shown: Vec<Shown>,
    covered: Option<Covered>,
    /// The question on its way and what it is about; dropping it cancels it.
    asking: Option<(Covered, Task<()>)>,
    /// What the element drew last: for the tests and the readers of the screen.
    drawn: Rc<RefCell<Vec<Drawn>>>,
    /// The text of the last tooltip that was shown.
    tooltip: Rc<RefCell<Option<SharedString>>>,
    /// The lines of the editor that the last frame showed: when a frame shows others (a scroll), the marks
    /// are looked at again after it, with its layout.
    seen: Rc<std::cell::Cell<Option<(usize, usize)>>>,
    _following: Task<()>,
    _subscriptions: Vec<Subscription>,
}

impl LineMarks {
    pub(crate) fn new(document: &Entity<Document>, cx: &mut Context<Self>) -> Self {
        let (editor, calls, language) = {
            let document = document.read(cx);
            (
                document.editor().clone(),
                document.services().calls.clone(),
                document.language(),
            )
        };
        let subscriptions = vec![
            cx.subscribe(&editor, Self::on_edits),
            cx.observe(&editor, |this, _, cx| this.refresh(cx)),
            cx.subscribe(document, |this, _, _: &DocumentUpdate, cx| this.refresh(cx)),
        ];
        // The setting is turned on and off while the tab is open.
        let mut changes = document.read(cx).services().settings.subscribe();
        let following = cx.spawn(async move |this, cx| {
            while let Some(change) = changes.next().await {
                let ours = change.key == INHERITANCE_MARKS;
                if ours && this.update(cx, |this, cx| this.refresh(cx)).is_err() {
                    return;
                }
            }
        });
        let mut marks = Self {
            document: document.downgrade(),
            editor,
            calls,
            language,
            strip: None,
            shown: Vec::new(),
            covered: None,
            asking: None,
            drawn: Rc::default(),
            tooltip: Rc::default(),
            seen: Rc::default(),
            _following: following,
            _subscriptions: subscriptions,
        };
        marks.refresh(cx);
        marks
    }

    /// The marks shown, in the order of the text: the line of the contract, the kind, the tooltip.
    pub fn shown(&self, cx: &App) -> Vec<(u32, LineMarkKind, String)> {
        let Some(document) = self.document.upgrade() else {
            return Vec::new();
        };
        let document = document.read(cx);
        let shown = self.shown.iter();
        shown
            .map(|mark| {
                let line = document.position(mark.offset).line;
                (line, mark.kind, mark.tooltip.to_string())
            })
            .collect()
    }

    /// What the last frame drew.
    pub fn drawn(&self) -> Vec<Drawn> {
        self.drawn.borrow().clone()
    }

    /// The text of the last tooltip that the pointer opened.
    pub fn last_tooltip(&self) -> Option<String> {
        self.tooltip.borrow().as_ref().map(ToString::to_string)
    }

    /// Whether the strip before the line numbers is kept for the marks.
    pub fn is_on(&self) -> bool {
        self.strip.is_some()
    }

    /// Whether a question is on its way.
    pub fn is_asking(&self) -> bool {
        self.asking.is_some()
    }

    /// The marks are on when a provider of the language has them and the setting says so.
    fn is_wanted(&self, cx: &App) -> bool {
        let Some(document) = self.document.upgrade() else {
            return false;
        };
        let settings = &document.read(cx).services().settings;
        let setting = settings.get(INHERITANCE_MARKS.into());
        let is_off = matches!(setting, Ok(Value::Boolean(false)));
        !is_off && self.calls.has_feature(self.language, Feature::LineMarks)
    }

    /// Whether the marks are wanted, and asks for the lines on the screen when the answer there is not
    /// for them, or for another text.
    pub(crate) fn refresh(&mut self, cx: &mut Context<Self>) {
        if !self.is_wanted(cx) {
            self.asking = None;
            self.covered = None;
            if !self.shown.is_empty() {
                self.shown.clear();
                cx.notify();
            }
            if let Some(strip) = self.strip.take() {
                strip.dispose(cx);
                cx.notify();
            }
            return;
        }
        if self.strip.is_none() {
            let strip = self.editor.update(cx, |editor, cx| {
                editor.set_gutter_decorations_width(SLOT * SLOTS as f32, cx);
                editor.create_gutter_decorations_collection(Vec::new(), cx)
            });
            self.strip = Some(strip);
            cx.notify();
        }
        let Some(wanted) = self.wanted(cx) else {
            return;
        };
        let covered = self.covered.as_ref();
        if covered.is_some_and(|covered| {
            covered.is_for(&wanted) && covered.contains(wanted.first, wanted.last)
        }) {
            return;
        }
        let asked = self.asking.as_ref().map(|(asked, _)| asked);
        if asked
            .is_some_and(|asked| asked.is_for(&wanted) && asked.contains(wanted.first, wanted.last))
        {
            return;
        }
        // A new text waits until it stays; a scroll asks at once.
        let is_new_text = covered.is_none_or(|covered| !covered.is_for(&wanted));
        let question = Covered {
            first: wanted.first.saturating_sub(MARGIN),
            last: wanted.last.saturating_add(MARGIN),
            ..wanted
        };
        let pause = is_new_text.then(|| cx.background_executor().timer(PAUSE));
        let task = cx.spawn(async move |this, cx| {
            if let Some(pause) = pause {
                pause.await;
            }
            let request = this.update(cx, |this, cx| this.ask(question, cx));
            let Ok(Some(request)) = request else {
                return;
            };
            let answer = request.await;
            let _ = this.update(cx, |this, cx| this.answered(question, answer, cx));
        });
        self.asking = Some((question, task));
    }

    /// The lines of the contract on the screen, the version and the changes of the project.
    fn wanted(&self, cx: &App) -> Option<Covered> {
        let document = self.document.upgrade()?;
        let document = document.read(cx);
        let editor = self.editor.read(cx);
        let rows = editor.visible_row_range()?;
        let display = editor.display_map();
        let first = display.display_row_to_buffer_line(rows.start);
        let last = display.display_row_to_buffer_line(rows.end.saturating_sub(1).max(rows.start));
        let text = editor.text();
        let line_of = |row: usize| {
            let row = row.min(text.lines_len().saturating_sub(1));
            document.position(text.line_start_offset(row)).line
        };
        Some(Covered {
            version: document.version(),
            generation: document.services().generation(),
            first: line_of(first),
            last: line_of(last),
        })
    }

    /// The question, if the text is still the one it is for.
    fn ask(
        &mut self,
        question: Covered,
        cx: &mut Context<Self>,
    ) -> Option<
        webcyclone_core::Request<
            Option<webcyclone_core::Answer<Vec<webcyclone_core::api::languages::LineMark>>>,
        >,
    > {
        let document = self.document.upgrade()?;
        let record = document.read(cx).record();
        if record.version != question.version {
            self.asking = None;
            return None;
        }
        let lines = Range::new(
            Position::new(question.first, 0),
            Position::new(question.last.saturating_add(1), 0),
        );
        match self.calls.line_marks(&record, lines) {
            Ok(request) => Some(request),
            Err(_) => {
                self.asking = None;
                self.covered = Some(question);
                None
            }
        }
    }

    /// The marks of the answer take the place of the ones of its lines. One that failed or says nothing
    /// leaves no marks there: the provider may be gone or not started (nothing is said to the user).
    fn answered(
        &mut self,
        question: Covered,
        answer: Result<
            Option<webcyclone_core::Answer<Vec<webcyclone_core::api::languages::LineMark>>>,
            webcyclone_core::api::errors::ApiError,
        >,
        cx: &mut Context<Self>,
    ) {
        self.asking = None;
        let Some(document) = self.document.upgrade() else {
            return;
        };
        let document = document.read(cx);
        if document.version() != question.version {
            return;
        }
        let locale = rust_i18n::locale().to_string();
        let marks = match answer {
            Ok(Some(answer)) => {
                let provider = answer.provider;
                let marks = answer.value.into_iter().map(|mark| Shown {
                    offset: document.offset(mark.name.start),
                    kind: mark.kind,
                    tooltip: self
                        .calls
                        .provider_text(&provider, &mark.tooltip, &locale)
                        .into(),
                });
                marks.collect()
            }
            Ok(None) | Err(_) => Vec::new(),
        };
        let text = document.text();
        let byte_of = |line: u32| document.offset(Position::new(line, 0));
        let (start, end) = (
            byte_of(question.first),
            byte_of(question.last.saturating_add(1)),
        );
        let end = if end <= start { text.len() } else { end };
        let joins = self.covered.as_ref().filter(|covered| {
            covered.is_for(&question)
                && covered.first <= question.last.saturating_add(1)
                && question.first <= covered.last.saturating_add(1)
        });
        let covered = match joins {
            Some(covered) => {
                self.shown
                    .retain(|mark| mark.offset < start || end <= mark.offset);
                Covered {
                    first: covered.first.min(question.first),
                    last: covered.last.max(question.last),
                    ..question
                }
            }
            None => {
                self.shown.clear();
                question
            }
        };
        self.shown.extend(marks);
        self.shown.sort_by_key(|mark| (mark.offset, mark.kind));
        self.shown.dedup();
        self.covered = Some(covered);
        cx.notify();
    }

    /// A mark moves with its text until the next answer; the one of a name that was replaced goes.
    fn on_edits(
        &mut self,
        _: Entity<EditorState>,
        event: &InputEditsEvent,
        cx: &mut Context<Self>,
    ) {
        if self.shown.is_empty() {
            return;
        }
        for (edit, _) in event.edits() {
            self.shown.retain_mut(|mark| {
                if mark.offset >= edit.old_end_byte {
                    mark.offset = mark.offset - edit.old_end_byte + edit.new_end_byte;
                    true
                } else {
                    mark.offset <= edit.start_byte
                }
            });
        }
        cx.notify();
    }

    /// A click on a mark: the caret goes to the start of the name and the command of its direction runs,
    /// as from its keys and the menu.
    fn clicked(
        &mut self,
        offset: usize,
        kind: LineMarkKind,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let editor = self.editor.clone();
        editor.update(cx, |editor, cx| {
            editor.set_selected_range(offset..offset, cx)
        });
        let focus = editor.read(cx).focus_handle(cx);
        window.focus(&focus, cx);
        if let Some(document) = self.document.upgrade() {
            document.update(cx, |document, cx| document.activate(cx));
        }
        let command = match kind {
            LineMarkKind::Implemented | LineMarkKind::Overridden => assist::GO_TO_IMPLEMENTATION,
            LineMarkKind::Implements | LineMarkKind::Overrides => GO_TO_SUPER_METHOD,
        };
        window.dispatch_action(Box::new(commands::RunCommand::new(command)), cx);
    }
}

/// The column of the strip a mark is in: above first, below next to the numbers.
fn slot(kind: LineMarkKind) -> usize {
    match kind {
        LineMarkKind::Implements | LineMarkKind::Overrides => 0,
        LineMarkKind::Implemented | LineMarkKind::Overridden => 1,
    }
}

/// The element of the marks of a tab, over the editor and after it in the tree.
pub(crate) fn element(marks: &Entity<LineMarks>) -> MarksElement {
    MarksElement {
        marks: marks.clone(),
        icons: Vec::new(),
    }
}

pub(crate) struct MarksElement {
    marks: Entity<LineMarks>,
    icons: Vec<AnyElement>,
}

impl Element for MarksElement {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        Some(LINE_MARK_ID.into())
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    /// Over the whole text of the tab, taking no place.
    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let style = Style {
            position: gpui_kit::Position::Absolute,
            inset: gpui_kit::Edges {
                top: px(0.).into(),
                left: px(0.).into(),
                ..Default::default()
            },
            size: gpui_kit::Size {
                width: relative(1.).into(),
                height: relative(1.).into(),
            },
            ..Style::default()
        };
        (window.request_layout(style, [], cx), ())
    }

    /// After the editor: its lines, scroll and folds are the ones of this frame. Only the marks of the
    /// lines on the screen are looked at, by a binary search.
    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) {
        self.icons.clear();
        let marks = self.marks.read(cx);
        let drawn = marks.drawn.clone();
        drawn.borrow_mut().clear();
        if !marks.is_on() {
            return;
        }
        let editor = marks.editor.read(cx);
        let (Some(rows), Some(line_height)) = (editor.visible_row_range(), editor.line_height())
        else {
            return;
        };
        let display = editor.display_map();
        let text = editor.text();
        let first = display.display_row_to_buffer_line(rows.start);
        let last = display.display_row_to_buffer_line(rows.end.saturating_sub(1).max(rows.start));
        // The editor scrolled in its prepaint: the lines of this frame may want a question.
        let scrolled = marks.seen.replace(Some((first, last))) != Some((first, last));
        let start = text.line_start_offset(first);
        let end = text.line_end_offset(last);
        let from = marks.shown.partition_point(|mark| mark.offset < start);
        let to = marks.shown.partition_point(|mark| mark.offset <= end);
        let left = editor.input_bounds().origin.x;
        let mut taken: Vec<(usize, usize)> = Vec::new();
        let mut placed = Vec::new();
        for mark in &marks.shown[from..to.max(from)] {
            let row = text.offset_to_point(mark.offset).row;
            let column = slot(mark.kind);
            if taken.contains(&(row, column)) {
                continue;
            }
            let line_start = text.line_start_offset(row);
            // A line inside a fold is not laid out: nothing to draw.
            let Some(line) = editor.range_to_bounds(&(line_start..line_start)) else {
                continue;
            };
            taken.push((row, column));
            // In the middle of the line, as the editor puts its folding mark: on a line with the number and
            // the text whatever the size of the font and the height of the line.
            let top = line.origin.y + (line_height - SLOT) / 2.;
            let origin = point(left + SLOT * column as f32, top);
            placed.push((mark.clone(), row, Bounds::new(origin, size(SLOT, SLOT))));
        }
        let tooltip = marks.tooltip.clone();
        if scrolled {
            let marks = self.marks.downgrade();
            cx.defer(move |cx| {
                let _ = marks.update(cx, |marks, cx| marks.refresh(cx));
            });
        }
        window.with_content_mask(Some(ContentMask { bounds }), |window| {
            for (mark, row, place) in placed {
                let picture = icons::line_mark(mark.kind);
                let id =
                    SharedString::from(format!("{LINE_MARK_ID}-{}-{}", row + 1, slot(mark.kind)));
                let (text, seen) = (mark.tooltip.clone(), tooltip.clone());
                let clicked = self.marks.downgrade();
                let (offset, kind) = (mark.offset, mark.kind);
                let mut icon = div()
                    .id(id)
                    .size(SLOT)
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .block_mouse_except_scroll()
                    .tooltip(move |window, cx| {
                        seen.replace(Some(text.clone()));
                        Tooltip::new(text.clone()).build(window, cx)
                    })
                    .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                        cx.stop_propagation();
                        let _ =
                            clicked.update(cx, |marks, cx| marks.clicked(offset, kind, window, cx));
                    })
                    .child(picture.element(cx).size(PICTURE).small())
                    .into_any_element();
                icon.prepaint_as_root(place.origin, place.size.into(), window, cx);
                self.icons.push(icon);
                drawn.borrow_mut().push(Drawn {
                    row,
                    kind: mark.kind,
                    bounds: place,
                });
            }
        });
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        _prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        window.with_content_mask(Some(ContentMask { bounds }), |window| {
            for icon in &mut self.icons {
                icon.paint(window, cx);
            }
        });
    }
}

impl Assist {
    /// Go to Super Method: from the member the caret is in to the declarations it implements or overrides,
    /// the marks above of its name. One opens, more are a list, none is said with the name.
    pub(crate) fn go_to_super_method(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((document, record)) = self.record(cx) else {
            return;
        };
        let caret = self.editor.read(cx).cursor();
        let position = document.read(cx).position(caret);
        let word = self.editor.read(cx).text().word_at(caret);
        let title = t!("tools.super_method").to_string();
        let symbols = match self.calls.document_symbols(&record) {
            Ok(request) => request,
            Err(error) => return self.say(super::tools::failed(title, &error.message), cx),
        };
        let calls = self.calls.clone();
        let waiting = cx
            .background_executor()
            .timer(super::tools::WAITING_NOTE_AFTER);
        self.asking_tool = Some(cx.spawn_in(window, async move |this, cx| {
            let marks = async {
                let symbols = symbols
                    .await?
                    .map(|answer| answer.value)
                    .unwrap_or_default();
                // The innermost member around the caret.
                let is_member =
                    |kind: SymbolKind| matches!(kind, SymbolKind::Method | SymbolKind::Property);
                let member = symbols
                    .into_iter()
                    .filter(|symbol| {
                        is_member(symbol.kind)
                            && symbol.range.start <= position
                            && position <= symbol.range.end
                    })
                    .max_by_key(|symbol| symbol.depth);
                let Some(member) = member else {
                    return Ok((None, Vec::new()));
                };
                let line = member.selection.start.line;
                let lines = Range::new(Position::new(line, 0), Position::new(line + 1, 0));
                let marks = calls.line_marks(&record, lines)?.await?;
                let marks = marks.map(|answer| answer.value).unwrap_or_default();
                let above = marks.into_iter().filter(|mark| {
                    matches!(
                        mark.kind,
                        LineMarkKind::Implements | LineMarkKind::Overrides
                    ) && mark.name.start == member.selection.start
                });
                let targets = above.flat_map(|mark| mark.targets).collect();
                Ok::<_, webcyclone_core::api::errors::ApiError>((Some(member.name), targets))
            };
            let answer = super::tools::said_while_waiting(marks, waiting, &this, &title, cx).await;
            let (name, targets) = match answer {
                Ok(found) => found,
                Err(error) => {
                    let said = super::tools::failed(title, &error.message);
                    let _ = this.update(cx, |this, cx| this.said(said, cx));
                    return;
                }
            };
            if targets.is_empty() {
                let name = name.unwrap_or(word);
                let said = match name.is_empty() {
                    true => t!("tools.nothing", what = title).to_string(),
                    false => t!("tools.no_super_method", name = name).to_string(),
                };
                let _ = this.update(cx, |this, cx| this.said(said, cx));
                return;
            }
            let shared = this
                .update(cx, |_, cx| super::windows::connected(cx))
                .ok()
                .flatten();
            let limit = cx.background_executor().timer(super::tools::LINES_LIMIT);
            let rows = match targets.len() {
                1 => Vec::new(),
                _ => super::tools::rows_of(&targets, shared, limit).await,
            };
            let _ = this.update_in(cx, |this, window, cx| {
                this.asking_tool = None;
                if this.is_current(record.version, cx) {
                    this.places(title, targets, rows, window, cx);
                }
            });
        }));
    }
}
