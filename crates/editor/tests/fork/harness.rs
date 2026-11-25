//! An editor in a window without a screen, set up as an editor tab sets it up.

use std::{cell::RefCell, rc::Rc, time::Duration};

use gpui_kit::{
    AnyWindowHandle, App, AppContext as _, Bounds, Context, Entity, IntoElement,
    ParentElement as _, Point, Render, Styled as _, Subscription, TestAppContext, Window,
    WindowBounds, WindowOptions,
    component::input::{Editor, EditorState, InputEvent},
    div, point, px, size,
    test::TestWindowExt as _,
};

pub struct Probe {
    window: AnyWindowHandle,
    pub editor: Entity<EditorState>,
    changes: Rc<RefCell<usize>>,
    _subscription: Subscription,
}

struct Root(Entity<EditorState>);

impl Render for Root {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let editor = Editor::new(&self.0).appearance(false).size_full();
        div().size_full().child(editor)
    }
}

/// Opens an active window with the editor in focus.
pub fn open(language: &'static str, text: &str, cx: &mut TestAppContext) -> Probe {
    let text = text.to_owned();
    let (window, root) = cx.update(|cx| {
        gpui_kit::init(cx);
        let bounds = Bounds {
            origin: Point::default(),
            size: size(px(900.), px(600.)),
        };
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            ..Default::default()
        };
        gpui_kit::open_window(options, cx, |window, cx| {
            let editor = cx.new(|cx| {
                EditorState::new(window, cx)
                    .language(language)
                    .line_number(true)
                    .folding(true)
                    .soft_wrap(false)
                    .default_value(text)
            });
            cx.new(|_| Root(editor))
        })
        .expect("the window opens")
    });
    let editor = cx.read(|cx| root.read(cx).0.clone());
    let changes = Rc::new(RefCell::new(0));
    let subscription = cx.update(|cx| {
        let changes = changes.clone();
        cx.subscribe(&editor, move |_, event: &InputEvent, _| {
            if matches!(event, InputEvent::Change) {
                *changes.borrow_mut() += 1;
            }
        })
    });
    let probe = Probe {
        window,
        editor,
        changes,
        _subscription: subscription,
    };
    probe.update(cx, |window, cx| {
        window.activate_window();
        window.render_frame(cx);
        probe
            .editor
            .update(cx, |editor, cx| editor.focus(window, cx));
    });
    probe.settle(cx);
    probe
}

impl Probe {
    /// Runs `f` as an event handler of the application would run.
    pub fn update<R>(
        &self,
        cx: &mut TestAppContext,
        f: impl FnOnce(&mut Window, &mut App) -> R,
    ) -> R {
        let result = cx.update_window(self.window, |_, window, cx| f(window, cx));
        result.expect("the window is open")
    }

    pub fn edit<R>(
        &self,
        cx: &mut TestAppContext,
        f: impl FnOnce(&mut EditorState, &mut Window, &mut Context<EditorState>) -> R,
    ) -> R {
        self.update(cx, |window, cx| {
            self.editor.update(cx, |editor, cx| f(editor, window, cx))
        })
    }

    pub fn read<R>(&self, cx: &TestAppContext, f: impl FnOnce(&EditorState) -> R) -> R {
        cx.read(|cx| f(self.editor.read(cx)))
    }

    /// Two frames: the second one shows what the first one scrolled to.
    pub fn draw(&self, cx: &mut TestAppContext) {
        self.update(cx, |window, cx| {
            window.render_frame(cx);
            window.render_frame(cx);
        });
    }

    /// Lets the work in the background end, the parse that waits 150 ms too.
    pub fn settle(&self, cx: &mut TestAppContext) {
        cx.run_until_parked();
        cx.executor().advance_clock(Duration::from_millis(300));
        cx.run_until_parked();
        self.draw(cx);
    }

    pub fn press(&self, keys: &str, cx: &mut TestAppContext) {
        self.update(cx, |window, cx| window.press(keys, cx));
    }

    pub fn type_text(&self, text: &str, cx: &mut TestAppContext) {
        self.update(cx, |window, cx| window.input(text, cx));
    }

    pub fn text(&self, cx: &TestAppContext) -> String {
        self.read(cx, |editor| editor.value().to_string())
    }

    /// How many times the editor said that the text changed, since the last call.
    pub fn changes(&self, cx: &mut TestAppContext) -> usize {
        cx.run_until_parked();
        self.changes.replace(0)
    }

    /// The number of the first visible line, with the part of it that is scrolled away.
    pub fn first_visible_line(&self, cx: &TestAppContext) -> f64 {
        self.read(cx, |editor| {
            let line_height = editor.line_height().expect("the editor is laid out");
            -editor.scroll_y_f64() / f64::from(f32::from(line_height))
        })
    }

    pub fn scroll_to_line(&self, line: f64, cx: &mut TestAppContext) {
        self.edit(cx, |editor, _, cx| {
            let line_height = editor.line_height().expect("the editor is laid out");
            let y = -(line as f32) * line_height;
            editor.set_scroll_offset(point(px(0.), y), cx);
        });
        self.draw(cx);
    }
}

/// The byte range of the `n`th occurrence, from 0.
pub fn nth(text: &str, part: &str, n: usize) -> std::ops::Range<usize> {
    let (start, _) = text
        .match_indices(part)
        .nth(n)
        .unwrap_or_else(|| panic!("no {part:?} number {n} in {text:?}"));
    start..start + part.len()
}
