//! The tool window Documentation (N29, NV-23, NV-24, docs/decisions/0186): the second press of the keys of Quick
//! Documentation moves the popup there, and while it is shown the documentation a person asks for comes into it. It keeps
//! the pages before, for Back and Forward.
//!
//! As in the reference, the window has no icon at the edge until it is needed for the first time.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use rune::{Cursor, El, ScrollSpec, TextStyle, Tx, col, el, row, text};
use rust_i18n::t;
use webcyclone_core::api::{
    errors::ApiError,
    icons::Icon,
    text::Position,
    tool_windows::{ContentKind, Dock, NativeContent, ToolWindow},
};
use webcyclone_view_api::{Glyph, Look, NativeView, NativeViews, UI_TEXT_SIZE};

use super::{super::GO_TO_DECLARATION, prose, text_size};
use crate::{
    editor::{code_view::place, language::QUICK_DOCUMENTATION},
    icons, scroll_bars,
    window::State,
};

pub const WINDOW: &str = "editor.documentation";
/// Shows and hides the window.
pub const TOGGLE: &str = "editor.toggle-documentation";
/// The keys of the elements.
pub const BACK: &str = "documentation-back";
pub const FORWARD: &str = "documentation-forward";
pub const SOURCE: &str = "documentation-window-source";
pub const PAGE: &str = "documentation-page";
/// How many pages are kept.
const KEPT: usize = 20;
const BAR: f32 = 28.;

/// What was said of a name, and where the name is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Page {
    pub markdown: String,
    pub path: String,
    pub at: Position,
}

/// The pages of the window: the view draws them, the editors put them.
#[derive(Debug, Default)]
pub struct Pages {
    pages: Vec<Page>,
    /// The one that is shown.
    at: usize,
    /// The size of the text.
    size: f32,
    /// Grows with every change.
    version: u64,
}

impl Pages {
    /// A page that was asked for: the ones after the page that is shown go, as in a browser. The same page is there once.
    fn put(&mut self, page: Page) {
        self.version += 1;
        if self.shown() == Some(&page) {
            return;
        }
        self.pages.truncate(self.at + 1);
        self.pages.push(page);
        if self.pages.len() > KEPT {
            self.pages.remove(0);
        }
        self.at = self.pages.len() - 1;
    }

    pub fn shown(&self) -> Option<&Page> {
        self.pages.get(self.at)
    }

    fn can_step(&self, forward: bool) -> bool {
        match forward {
            true => self.at + 1 < self.pages.len(),
            false => self.at > 0,
        }
    }

    fn step(&mut self, forward: bool) {
        if self.can_step(forward) {
            self.at = if forward { self.at + 1 } else { self.at - 1 };
            self.version += 1;
        }
    }
}

/// What the editors keep of the window; its view has the same pages.
#[derive(Default)]
pub struct Kept {
    pub pages: Rc<RefCell<Pages>>,
    is_there: bool,
}

/// The commands of the documentation. Whether it was one that the window does; the first press of Quick Documentation is not.
pub(in crate::editor) fn run(s: &mut State, command: &str) -> bool {
    match command {
        TOGGLE => {
            let is_there = add(s);
            let windows = s.project.as_ref().map(|it| it.host.tool_windows.clone());
            if let Some(windows) = windows.filter(|_| is_there) {
                let _ = windows.toggle(WINDOW.into());
            }
            true
        }
        QUICK_DOCUMENTATION => {
            let hover = s.editor.language.hover.as_ref();
            let is_second = hover.is_some_and(|hover| hover.is_asked);
            is_second && take_the_popup(s, true)
        }
        _ => false,
    }
}

/// The start of a frame: what a person asked for goes into the window while it is shown. Whether something changed.
pub(in crate::editor) fn poll(s: &mut State) -> bool {
    if !s.editor.language.documentation.window.is_there {
        return false;
    }
    let size = text_size(s.editor.link.as_ref().map(|link| &link.settings));
    let is_resized = {
        let mut pages = s.editor.language.documentation.window.pages.borrow_mut();
        let is_resized = pages.size != size;
        if is_resized {
            pages.size = size;
            pages.version += 1;
        }
        is_resized
    };
    let hover = s.editor.language.hover.as_ref();
    let is_asked = hover.is_some_and(|hover| hover.is_asked);
    let is_taken = is_asked && s.shell.places.is_shown(WINDOW) && take_the_popup(s, false);
    is_taken || is_resized
}

/// Moves the documentation of the popup into the window. `false`: there is no window for it.
pub(super) fn take_the_popup(s: &mut State, shows: bool) -> bool {
    if !add(s) {
        return false;
    }
    let editor = &mut s.editor;
    let page = editor.language.hover.as_ref().and_then(|hover| {
        let tab = editor.front()?;
        Some(Page {
            markdown: hover.markdown.clone(),
            path: tab.name.clone(),
            at: crate::editor::text::position(&tab.snapshot, hover.range.start),
        })
    });
    let Some(page) = page else {
        return false;
    };
    editor.language.close_hover();
    let kept = &editor.language.documentation.window;
    kept.pages.borrow_mut().put(page);
    if shows && let Some(project) = &s.project {
        // The text keeps the focus, as in the reference.
        let _ = project.host.tool_windows.show(WINDOW.into(), false);
    }
    true
}

/// The window is one of the windows of the project from now on. Whether it is.
fn add(s: &mut State) -> bool {
    if s.editor.language.documentation.window.is_there {
        return true;
    }
    let Some(project) = &s.project else {
        return false;
    };
    let window = ToolWindow {
        id: WINDOW.into(),
        title_key: "editor.code_view.commands.documentation".into(),
        location: Dock::Right,
        icon: Some(Icon::File("documentation.md".into())),
        toggle_command: TOGGLE.into(),
        content: ContentKind::Native(NativeContent { key_context: None }),
        open_at_start: false,
        actions: Vec::new(),
    };
    if added(project.registry.contribute("editor", window)).is_none() {
        return false;
    }
    let kept = &mut s.editor.language.documentation.window;
    kept.is_there = true;
    let pages = kept.pages.clone();
    let mut views = NativeViews::new();
    views.add(WINDOW, move |_| {
        Box::new(View {
            pages: pages.clone(),
            drawn: Cell::default(),
        })
    });
    s.tool_windows.native_views.push(views);
    true
}

/// A refusal is a mistake of this module: the popup stays then, and the tests see it.
fn added<T>(added: Result<T, ApiError>) -> Option<T> {
    debug_assert!(added.is_ok(), "{:?}", added.as_ref().err());
    added.ok()
}

struct View {
    pages: Rc<RefCell<Pages>>,
    /// The version of the pages that was drawn last.
    drawn: Cell<u64>,
}

impl NativeView for View {
    fn title(&self) -> String {
        t!("editor.code_view.commands.documentation").into_owned()
    }

    fn view(&self, look: &Look) -> El {
        let pages = self.pages.borrow();
        self.drawn.set(pages.version);
        let view = col().w_full().h_full().min_h(0.).child(bar(&pages, look));
        let Some(page) = pages.shown() else {
            let nothing = t!("editor.code_view.documentation.nothing").into_owned();
            let nothing = text(nothing.clone())
                .role("status")
                .label(nothing)
                .color(look.muted());
            return view.child(col().w_full().padding(12.).child(nothing.wrap()));
        };
        let body = col()
            .key(format!("{PAGE}-{}", pages.at))
            .w_full()
            .grow(1.)
            .min_h(0.)
            .px(12.)
            .py(8.)
            .scroll(ScrollSpec::default())
            .child(prose::with_links(&page.markdown, pages.size, look));
        view.child(scroll_bars::down(body, look).grow(1.).min_h(0.))
    }

    fn poll(&self, _now: f64) -> bool {
        self.pages.borrow().version != self.drawn.get()
    }
}

fn step(s: &mut State, forward: bool) {
    let kept = &s.editor.language.documentation.window;
    kept.pages.borrow_mut().step(forward);
}

/// Edit Source of the page that is shown: to the declaration of its name, if its document is in front.
fn edit_source(s: &mut State, tx: &mut Tx) {
    let kept = &s.editor.language.documentation.window;
    let page = kept.pages.borrow().shown().cloned();
    if let Some(page) = page {
        place::run_at(s, &page.path, page.at, GO_TO_DECLARATION, tx);
    }
}

/// Back, Forward and Edit Source, over the page.
fn bar(pages: &Pages, look: &Look) -> El {
    let button = |key: &'static str, label: String, is_on: bool| {
        let button = row()
            .key(key)
            .role("button")
            .label(label.clone())
            .help(label)
            .disabled(!is_on)
            .h(22.)
            .px(4.)
            .center()
            .radius(4.);
        match is_on {
            true => button.hover(look.button_hover()).cursor(Cursor::Pointer),
            false => button,
        }
    };
    let arrow = |key, forward: bool| {
        let (label, glyph) = match forward {
            true => (t!("editor.code_view.documentation.forward"), Glyph::Forward),
            false => (t!("editor.code_view.documentation.back"), Glyph::Back),
        };
        let is_on = pages.can_step(forward);
        let color = if is_on { look.text() } else { look.muted() };
        let button = button(key, label.into_owned(), is_on);
        let button = button.child(
            icons::glyph(glyph)
                .element(look.dark, 16., Some(color))
                .a11y_hidden(),
        );
        match is_on {
            true => button.on_press(move |s: &mut State, _: &mut Tx| step(s, forward)),
            false => button,
        }
    };
    let bar = row()
        .w_full()
        .h(BAR)
        .px(6.)
        .gap(2.)
        .center_y()
        .child(arrow(BACK, false))
        .child(arrow(FORWARD, true))
        .child(el().grow(1.));
    if pages.shown().is_none() {
        return bar;
    }
    let source = t!("editor.code_view.documentation.edit_source").into_owned();
    let words = text(source.clone()).font(TextStyle::new(UI_TEXT_SIZE, 420.));
    bar.child(
        button(SOURCE, source, true)
            .on_press(edit_source)
            .child(words.color(look.text())),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page(name: &str) -> Page {
        Page {
            markdown: name.into(),
            path: "a.ts".into(),
            at: Position::new(0, 0),
        }
    }

    /// N29, NV-24: the pages are the ones of a browser: a new one ends the way forward, the same one is there once, and
    /// the oldest goes.
    #[test]
    fn n29_nv24_the_pages_go_back_and_forward() {
        let mut pages = Pages::default();
        let shown = |pages: &Pages| pages.shown().map(|page| page.markdown.clone());
        assert_eq!(shown(&pages), None);
        for name in ["a", "b", "b", "c"] {
            pages.put(page(name));
        }
        assert_eq!(pages.pages.len(), 3);
        assert!(!pages.can_step(true) && pages.can_step(false));
        pages.step(false);
        pages.step(false);
        pages.step(false);
        assert_eq!(shown(&pages).as_deref(), Some("a"));
        pages.step(true);
        assert_eq!(shown(&pages).as_deref(), Some("b"));
        pages.put(page("d"));
        assert_eq!(shown(&pages).as_deref(), Some("d"));
        assert!(!pages.can_step(true));
        for number in 0..KEPT {
            pages.put(page(&number.to_string()));
        }
        assert_eq!(pages.pages.len(), KEPT);
        assert_eq!(pages.pages[0].markdown, "0");
    }
}
