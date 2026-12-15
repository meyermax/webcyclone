//! File Structure (NAV-7): the symbols of the document of the editor in a palette, indented by how deep
//! they are. Typing filters them, Enter puts the caret on the name of the one that is highlighted; at the
//! start it is the one with the caret. The palette opens at once and shows the symbols when the provider
//! answers (AR-4); what the window Structure has for this version is shown without asking.

use std::{rc::Rc, sync::Arc};

use gpui_kit::{
    App, AppContext as _, Context, Entity, FocusHandle, Focusable, InteractiveElement as _,
    IntoElement, ParentElement as _, Render, SharedString, StatefulInteractiveElement as _,
    Styled as _, Task, TestSupportExt as _, WeakEntity, Window,
    base::actions::Cancel,
    component::{
        ActiveTheme as _, IndexPath,
        command::{Command, CommandItem, CommandState},
    },
    div, px,
};
use rust_i18n::t;
use webcyclone_core::{
    Calls,
    api::{commands::Argument, languages::SymbolKind, text::Position, values::Value},
    fuzzy_score,
};

use super::{
    UserPlace,
    inspect::{OpenPalette, Row as InspectedRow},
    plugin::OPEN_FILE,
    structure::Symbols,
    symbols::{MarkColor, SymbolTree, mark},
};
use crate::{commands::CommandRunner, main_window::MainWindow};

/// Element id of the palette.
pub const FILE_STRUCTURE_ID: &str = "file-structure";
/// Where the palette says why there is nothing to choose.
pub const FILE_STRUCTURE_NOTE_ID: &str = "file-structure-note";
/// Element id of the name of a symbol in a row: where it starts shows how deep the symbol is.
pub const SYMBOL_NAME_ID: &str = "symbol-name";

const WIDTH: gpui_kit::Pixels = px(560.);
const INDENT: gpui_kit::Pixels = px(16.);

/// Opens the palette for the place of the user, unless it is open already.
pub fn open_file_structure(
    main_window: &mut MainWindow,
    place: Option<UserPlace>,
    window: &mut Window,
    cx: &mut Context<MainWindow>,
) {
    if main_window.palette::<FileStructure>().is_some() {
        return;
    }
    main_window.close_palette(window, cx);
    let this = cx.weak_entity();
    let (runner, calls) = (main_window.runner().clone(), main_window.calls().clone());
    let palette = cx.new(|cx| FileStructure::new(this, (runner, calls), place, window, cx));
    main_window.open_palette(palette, WIDTH, window, cx);
}

/// A row: a symbol of the tree.
#[derive(Clone, Copy)]
struct Row {
    symbol: usize,
    /// A row around a match, shown for where the match is.
    is_around: bool,
}

pub(crate) struct FileStructure {
    main_window: WeakEntity<MainWindow>,
    runner: CommandRunner,
    place: Option<UserPlace>,
    palette: Entity<CommandState>,
    query: SharedString,
    symbols: Symbols,
    /// What is drawn; `on_confirm` takes the row from here.
    rows: Rc<[Row]>,
    /// The row to highlight after the next frame.
    highlighted: Option<usize>,
    /// Why the symbol could not be opened.
    refusal: Option<SharedString>,
    _asking: Option<Task<()>>,
}

impl FileStructure {
    fn new(
        main_window: WeakEntity<MainWindow>,
        (runner, calls): (CommandRunner, Calls),
        place: Option<UserPlace>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut this = Self {
            main_window,
            runner,
            place: place.clone(),
            palette: cx.new(|cx| CommandState::new(window, cx)),
            query: SharedString::default(),
            symbols: Symbols::Nothing,
            rows: Rc::from([]),
            highlighted: None,
            refusal: None,
            _asking: None,
        };
        let Some(place) = place else {
            return this;
        };
        let follower = super::following(window.window_handle().window_id(), cx);
        let known = follower.and_then(|follower| follower.read(cx).symbols_of(&place.document));
        match known {
            Some(tree) => this.show(Symbols::Found {
                version: place.document.version,
                tree,
            }),
            None => {
                this.symbols = Symbols::Asking;
                this._asking = Some(Self::ask(calls, place, cx));
            }
        }
        this
    }

    fn ask(calls: Calls, place: UserPlace, cx: &mut Context<Self>) -> Task<()> {
        let document = place.document;
        cx.spawn(async move |this, cx| {
            let answer = match calls.document_symbols(&document) {
                Ok(request) => request.await,
                Err(error) => Err(error),
            };
            let symbols = Symbols::of_answer(&document, answer);
            let _ = this.update(cx, |this, cx| {
                this.show(symbols);
                cx.notify();
            });
        })
    }

    /// The answer came: the rows of the query, the symbol with the caret highlighted.
    fn show(&mut self, symbols: Symbols) {
        self.symbols = symbols;
        self.find();
    }

    fn row_of(&self, symbol: usize) -> Option<usize> {
        self.rows.iter().position(|row| row.symbol == symbol)
    }

    /// The rows for the query: every symbol without one, the one with the caret highlighted; else the ones
    /// that match and the ones they are inside of, the best match highlighted.
    fn find(&mut self) {
        let Some(tree) = self.symbols.tree().cloned() else {
            self.rows = Rc::from([]);
            return;
        };
        if self.query.trim().is_empty() {
            let rows = (0..tree.len()).map(|symbol| Row {
                symbol,
                is_around: false,
            });
            self.rows = rows.collect();
            // The one with the caret: one row is all symbols, in their order.
            let caret = self.place.as_ref().map(|place| place.caret);
            self.highlighted = Some(caret.and_then(|caret| tree.innermost(caret)).unwrap_or(0));
            return;
        }
        let scores: Vec<Option<i32>> = (0..tree.len())
            .map(|index| fuzzy_score(&self.query, &tree.symbol(index).name))
            .collect();
        let mut is_shown = vec![false; tree.len()];
        for (index, score) in scores.iter().enumerate() {
            if score.is_some() {
                let mut around = Some(index);
                while let Some(symbol) = around {
                    if is_shown[symbol] {
                        break;
                    }
                    is_shown[symbol] = true;
                    around = tree.parent(symbol);
                }
            }
        }
        let rows = (0..tree.len())
            .filter(|&index| is_shown[index])
            .map(|symbol| Row {
                symbol,
                is_around: scores[symbol].is_none(),
            });
        self.rows = rows.collect();
        // The first of the best ones.
        let best = (0..tree.len())
            .filter_map(|index| Some((scores[index]?, index)))
            .min_by_key(|(score, index)| (std::cmp::Reverse(*score), *index));
        self.highlighted = best.and_then(|(_, symbol)| self.row_of(symbol));
    }

    fn on_query(&mut self, query: &str, cx: &mut Context<Self>) {
        self.query = SharedString::new(query);
        self.refusal = None;
        self.find();
        cx.notify();
    }

    /// Puts the caret on the name of the symbol. The editor remembers where it was (NAV-7).
    fn go(&mut self, row: Row, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(tree), Some(place)) = (self.symbols.tree(), &self.place) else {
            return;
        };
        let start = tree.symbol(row.symbol).selection.start;
        let path = place.document.path.clone();
        match open_place(&self.runner, path, start) {
            Ok(()) => self.close(window, cx),
            // A palette that closed would leave nobody to read it.
            Err(error) => {
                self.refusal = Some(t!("file_structure.refused", reason = error.message).into());
                cx.notify();
            }
        }
    }

    fn close(&self, window: &mut Window, cx: &mut Context<Self>) {
        let _ = self.main_window.update(cx, |main_window, cx| {
            main_window.close_palette(window, cx);
        });
    }

    fn highlight(&self, row: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.palette.update(cx, |palette, cx| {
            palette.set_selected_index(Some(IndexPath::new(row)), window, cx);
        });
    }

    /// What the palette says instead of the rows.
    fn note(&self) -> Option<SharedString> {
        if let Some(refusal) = &self.refusal {
            return Some(refusal.clone());
        }
        if let Some(note) = self.symbols.note() {
            return Some(note.into());
        }
        let is_empty = self.rows.is_empty();
        match (is_empty, self.query.trim().is_empty()) {
            (false, _) => None,
            (true, true) => Some(t!("structure.no_symbols").into()),
            (true, false) => Some(t!("file_structure.nothing").into()),
        }
    }

    pub(crate) fn inspect(&self) -> OpenPalette {
        let tree = self.symbols.tree();
        let rows = tree.map_or_else(Vec::new, |tree| {
            let rows = self.rows.iter().map(|row| InspectedRow {
                label: tree.symbol(row.symbol).name.clone(),
                depth: tree.depth(row.symbol),
                is_deleted: false,
            });
            rows.collect()
        });
        OpenPalette {
            name: "File Structure",
            rows,
            note: self.note().map(|note| note.to_string()),
        }
    }

    fn item(tree: &Arc<SymbolTree>, row: Row, index: usize) -> CommandItem {
        let symbol = tree.symbol(row.symbol);
        let (name, detail, kind) = (
            SharedString::from(symbol.name.clone()),
            symbol.detail.clone().map(SharedString::from),
            symbol.kind,
        );
        let depth = tree.depth(row.symbol);
        let is_around = row.is_around;
        CommandItem::new().label(name.clone()).child(move |_, cx| {
            let theme = cx.theme();
            let color = match is_around {
                true => theme.muted_foreground,
                false => theme.foreground,
            };
            div()
                .text_size(crate::look::TEXT_SIZE)
                .flex()
                .flex_1()
                .min_w_0()
                .items_center()
                .gap_2()
                .pl(INDENT * depth as f32)
                .child(kind_mark(kind, cx))
                .child(
                    div()
                        .id((SYMBOL_NAME_ID, index))
                        .test_support()
                        .aria_label(name.clone())
                        .flex_none()
                        .text_color(color)
                        .child(name.clone()),
                )
                .children(detail.clone().map(|detail| {
                    div()
                        .min_w_0()
                        .truncate()
                        .text_color(theme.muted_foreground)
                        .child(detail)
                }))
        })
    }
}

/// Runs `editor.open-file` with the place. Returns at once.
pub(crate) fn open_place(
    runner: &CommandRunner,
    path: String,
    position: Position,
) -> Result<(), webcyclone_core::api::errors::ApiError> {
    use webcyclone_core::api::commands::Commands as _;
    runner.execute(
        OPEN_FILE.into(),
        vec![
            Argument::new("path", path),
            Argument::new("line", Value::Integer(position.line.into())),
            Argument::new("character", Value::Integer(position.character.into())),
        ],
    )
}

/// The mark of a kind of symbol: a letter in a square of its color.
pub(crate) fn kind_mark(kind: SymbolKind, cx: &App) -> impl IntoElement + use<> {
    let (letter, color) = mark(kind);
    let theme = cx.theme();
    let color = match color {
        MarkColor::Blue => theme.blue,
        MarkColor::Green => theme.green,
        MarkColor::Yellow => theme.yellow,
        MarkColor::Red => theme.red,
        MarkColor::Magenta => theme.magenta,
        MarkColor::Cyan => theme.cyan,
        MarkColor::Muted => theme.muted_foreground,
    };
    div()
        .flex_none()
        .size(px(16.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(3.))
        .border_1()
        .border_color(color)
        .text_color(color)
        .text_xs()
        .child(letter)
}

impl Focusable for FileStructure {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.palette.focus_handle(cx)
    }
}

impl Render for FileStructure {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(row) = self.highlighted.take() {
            // The palette knows the new rows after this frame.
            cx.defer_in(window, move |this, window, cx| {
                this.highlight(row, window, cx)
            });
        }
        let this = cx.weak_entity();
        let rows = self.rows.clone();
        let tree = self.symbols.tree().cloned();
        let items = tree.iter().flat_map(|tree| {
            let rows = rows.iter().enumerate();
            rows.map(|(index, row)| Self::item(tree, *row, index))
        });
        let items: Vec<_> = items.collect();
        let note = self.note();
        let muted = cx.theme().muted_foreground;
        let palette = Command::new(&self.palette)
            .items(items)
            .filterable(false)
            .bordered(false)
            .rounded(cx.theme().radius_lg)
            .max_h(px(480.))
            .placeholder(t!("file_structure.placeholder"))
            .empty(|_, _, _| div())
            .on_query({
                let this = this.clone();
                move |query, _, cx| {
                    let _ = this.update(cx, |this, cx| this.on_query(query, cx));
                }
            })
            // What is on the screen now, whatever the list is by the time it is confirmed.
            .on_confirm(move |index, window, cx| {
                if let Some(row) = rows.get(index.row).copied() {
                    let _ = this.update(cx, |this, cx| this.go(row, window, cx));
                }
            });
        div()
            .id(FILE_STRUCTURE_ID)
            .test_support()
            .aria_label(SharedString::from(t!("commands.file_structure")))
            // The palette itself would first clear the query.
            .capture_action(cx.listener(|this, _: &Cancel, window, cx| {
                cx.stop_propagation();
                this.close(window, cx);
            }))
            .child(palette)
            .children(note.map(|note| {
                div()
                    .id(FILE_STRUCTURE_NOTE_ID)
                    .test_support()
                    .aria_label(note.clone())
                    .px_4()
                    .py_3()
                    .text_size(crate::look::TEXT_SIZE)
                    .text_color(muted)
                    .child(note)
            }))
    }
}
