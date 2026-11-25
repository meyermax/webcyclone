//! Probes A and B in a real window. The input is events of AppKit that this process sends to itself:
//!
//!   cargo run --example live -- <directory for screenshots>
//!
//! It prints what came out of every gesture and quits.

#[cfg(target_os = "macos")]
fn main() {
    live::main();
}

#[cfg(not(target_os = "macos"))]
fn main() {}

#[cfg(target_os = "macos")]
mod live {
    use std::{
        path::{Path, PathBuf},
        process::Command,
        time::Duration,
    };

    use gpui_kit::{
        AnyWindowHandle, App, AppContext as _, AsyncApp, Bounds, Entity, Focusable as _, Global,
        KeyBinding, ParentElement as _, Pixels, Point, SharedString, WindowBounds, WindowOptions,
        actions, application,
        assets::Assets,
        component::{
            Placement, WindowExt as _,
            input::{Input, InputState},
        },
        point, px, size,
        test::TestWindowExt as _,
    };
    use objc2::{MainThreadMarker, rc::Retained};
    use objc2_app_kit::{NSApplication, NSEvent, NSEventModifierFlags, NSEventType, NSWindow};
    use objc2_foundation::{NSPoint, NSString};
    use webcyclone_stage2_probes::{
        double_tap,
        splits::{EditorArea, Shell, tab_id},
    };

    actions!(live, [SearchEverywhere]);

    /// How many times the double Shift ran its action.
    #[derive(Default)]
    struct Opened(usize);

    impl Global for Opened {}

    pub fn main() {
        let screenshots = std::env::args().nth(1).map(PathBuf::from);
        application().with_assets(Assets).run(move |cx| {
            gpui_kit::init(cx);
            double_tap::init(double_tap::INTERVAL, cx);
            cx.set_global(Opened::default());
            let keys = double_tap::gpui_keys("shift shift");
            cx.bind_keys([KeyBinding::new(keys, SearchEverywhere, None)]);
            cx.on_action(|_: &SearchEverywhere, cx| cx.global_mut::<Opened>().0 += 1);
            let bounds = Bounds::centered(None, size(px(1200.), px(760.)), cx);
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                ..WindowOptions::default()
            };
            let opened = gpui_kit::open_window(options, cx, |window, cx| {
                cx.new(|cx| Shell::new(window, cx))
            });
            let (window, shell) = opened.expect("the window opens");
            cx.activate(true);
            cx.spawn(async move |cx| {
                let live = Live {
                    window,
                    shell,
                    screenshots,
                };
                live.run(cx).await;
                cx.update(|cx| cx.quit());
            })
            .detach();
        });
    }

    struct Live {
        window: AnyWindowHandle,
        shell: Entity<Shell>,
        screenshots: Option<PathBuf>,
    }

    const PAUSE: Duration = Duration::from_millis(60);
    const SHIFT: NSEventModifierFlags = NSEventModifierFlags::Shift;
    const NONE: NSEventModifierFlags = NSEventModifierFlags::empty();

    impl Live {
        async fn run(&self, cx: &mut AsyncApp) {
            pause(cx, 1500).await;
            for path in ["main.ts", "util.ts", "theme.scss", "Card.tsx"] {
                self.area(cx, |area, window, cx| area.open(path, window, cx));
            }
            pause(cx, 500).await;
            println!(
                "window {} is key: {}",
                window().windowNumber(),
                window().isKeyWindow()
            );
            self.double_shift(cx).await;
            self.drag_tabs(cx).await;
        }

        async fn double_shift(&self, cx: &mut AsyncApp) {
            tap(cx).await;
            tap(cx).await;
            self.report(cx, "two taps in the editor", 1).await;

            for letter in [(0, "a", "A"), (11, "b", "B")] {
                flags(SHIFT);
                pause(cx, 20).await;
                key(letter, SHIFT);
                pause(cx, 20).await;
                flags(NONE);
                pause(cx, 20).await;
            }
            self.report(cx, "capital letters A and B", 0).await;

            for _ in 0..2 {
                flags(SHIFT);
                pause(cx, 20).await;
                key((124, "\u{f703}", "\u{f703}"), SHIFT);
                pause(cx, 20).await;
                flags(NONE);
                pause(cx, 20).await;
            }
            self.report(cx, "Shift with the right arrow, twice", 0)
                .await;

            let editor = self.bounds(cx, "Project").center() + point(px(500.), px(0.));
            for _ in 0..2 {
                flags(SHIFT);
                pause(cx, 20).await;
                mouse(NSEventType::LeftMouseDown, editor, SHIFT);
                mouse(NSEventType::LeftMouseUp, editor, SHIFT);
                pause(cx, 20).await;
                flags(NONE);
                pause(cx, 20).await;
            }
            self.report(cx, "clicks with Shift, twice", 0).await;

            flags(SHIFT);
            pause(cx, 1500).await;
            flags(NONE);
            pause(cx, 50).await;
            tap(cx).await;
            self.report(cx, "Shift held for 1.5 s, then a tap", 0).await;

            tap(cx).await;
            pause(cx, 700).await;
            tap(cx).await;
            self.report(cx, "two taps with 0.7 s between them", 0).await;

            tap(cx).await;
            flags(NSEventModifierFlags::Command);
            pause(cx, 20).await;
            flags(NONE);
            tap(cx).await;
            self.report(cx, "Command between the taps", 0).await;

            let tool_window = self.bounds(cx, "Project").center();
            mouse(NSEventType::LeftMouseDown, tool_window, NONE);
            mouse(NSEventType::LeftMouseUp, tool_window, NONE);
            pause(cx, 100).await;
            tap(cx).await;
            tap(cx).await;
            self.report(cx, "two taps in the tool window", 1).await;

            self.in_window(cx, |window, cx| {
                let field = cx.new(|cx| InputState::new(window, cx));
                let focus = field.read(cx).focus_handle(cx);
                window.open_dialog(cx, move |dialog, _, _| dialog.child(Input::new(&field)));
                window.focus(&focus, cx);
            });
            pause(cx, 400).await;
            tap(cx).await;
            tap(cx).await;
            self.report(cx, "two taps in a dialog", 1).await;
            self.in_window(cx, |window, cx| window.close_dialog(cx));
            pause(cx, 300).await;
        }

        async fn drag_tabs(&self, cx: &mut AsyncApp) {
            self.screenshot("splits-1-one").await;
            let from = self.tab(cx, "util.ts");
            let bar = self.bounds(cx, "tabs");
            let edge = point(bar.right() - px(60.), bar.bottom() + px(250.));
            self.drag(cx, from, edge, Some("splits-2-dragging")).await;
            self.layout(cx, "util.ts dragged to the right edge");

            let from = self.tab(cx, "main.ts");
            let over = self.tab(cx, "util.ts");
            self.drag(cx, from, over, Some("splits-3-over-a-bar")).await;
            self.layout(cx, "main.ts dragged to the bar of the other split");

            self.area(cx, |area, window, cx| {
                area.split_and_move(Placement::Bottom, window, cx)
            });
            pause(cx, 300).await;
            self.layout(cx, "the command that splits downwards");

            let from = self.tab(cx, "theme.scss");
            let tool_window = self.bounds(cx, "Project").center();
            self.drag(cx, from, tool_window, None).await;
            self.layout(cx, "theme.scss dropped on the tool window");
            self.screenshot("splits-4-three").await;

            let from = self.tab(cx, "main.ts");
            let over = self.tab(cx, "theme.scss");
            self.drag(cx, from, over, None).await;
            self.layout(cx, "the only tab of a split dragged away");
        }

        async fn drag(
            &self,
            cx: &mut AsyncApp,
            from: Point<Pixels>,
            to: Point<Pixels>,
            screenshot: Option<&str>,
        ) {
            mouse(NSEventType::LeftMouseDown, from, NONE);
            for step in 1..=10 {
                pause(cx, 20).await;
                let at = from + (to - from) * (step as f32 / 10.);
                mouse(NSEventType::LeftMouseDragged, at, NONE);
            }
            pause(cx, 500).await;
            if let Some(name) = screenshot {
                self.screenshot(name).await;
            }
            mouse(NSEventType::LeftMouseUp, to, NONE);
            pause(cx, 400).await;
        }

        fn layout(&self, cx: &mut AsyncApp, what: &str) {
            let layout = self.area(cx, |area, _, cx| area.layout(cx));
            let focused = self.area(cx, |area, window, cx| {
                let tab = area.current_tab(cx)?;
                let has_focus = tab.read(cx).focus_handle(cx).is_focused(window);
                has_focus.then(|| tab.read(cx).path().to_owned())
            });
            println!("{what}: {layout:?}, the focus is in {focused:?}");
        }

        async fn report(&self, cx: &mut AsyncApp, what: &str, expected: usize) {
            pause(cx, 100).await;
            let opened = cx.update(|cx| std::mem::take(&mut cx.global_mut::<Opened>().0));
            let verdict = if opened == expected { "ok" } else { "WRONG" };
            println!("{verdict}: {what}: the action ran {opened} times");
            pause(cx, 1200).await;
        }

        fn in_window<R>(
            &self,
            cx: &mut AsyncApp,
            f: impl FnOnce(&mut gpui_kit::Window, &mut App) -> R,
        ) -> R {
            let result = self.window.update(cx, |_, window, cx| f(window, cx));
            result.expect("the window is open")
        }

        fn area<R>(
            &self,
            cx: &mut AsyncApp,
            f: impl FnOnce(
                &mut EditorArea,
                &mut gpui_kit::Window,
                &mut gpui_kit::Context<EditorArea>,
            ) -> R,
        ) -> R {
            let shell = self.shell.clone();
            self.in_window(cx, |window, cx| {
                let area = shell.read(cx).editors().clone();
                area.update(cx, |area, cx| f(area, window, cx))
            })
        }

        fn bounds(&self, cx: &mut AsyncApp, id: &str) -> Bounds<Pixels> {
            let id = SharedString::from(id.to_owned());
            self.in_window(cx, |window, cx| {
                window.render_frame(cx);
                window.find(id).bounds()
            })
        }

        fn tab(&self, cx: &mut AsyncApp, path: &str) -> Point<Pixels> {
            self.bounds(cx, &tab_id(path)).center()
        }

        async fn screenshot(&self, name: &str) {
            let Some(directory) = &self.screenshots else {
                return;
            };
            let file = directory.join(format!("{name}.png"));
            let number = window().windowNumber().to_string();
            take(&number, &file);
        }
    }

    fn take(window: &str, file: &Path) {
        let status = Command::new("screencapture")
            .args(["-x", "-o", "-l", window])
            .arg(file)
            .status();
        println!("{}: {status:?}", file.display());
    }

    async fn pause(cx: &mut AsyncApp, milliseconds: u64) {
        let duration = Duration::from_millis(milliseconds);
        cx.background_executor().timer(duration).await;
    }

    async fn tap(cx: &mut AsyncApp) {
        flags(SHIFT);
        pause(cx, PAUSE.as_millis() as u64).await;
        flags(NONE);
        pause(cx, PAUSE.as_millis() as u64).await;
    }

    fn app() -> Retained<NSApplication> {
        let main_thread = MainThreadMarker::new().expect("the main thread");
        NSApplication::sharedApplication(main_thread)
    }

    fn window() -> Retained<NSWindow> {
        let windows = app().windows();
        windows.firstObject().expect("the window is open")
    }

    /// Not from inside an update of GPUI: the event comes back into it.
    fn send(event: Option<Retained<NSEvent>>) {
        let event = event.expect("AppKit makes the event");
        app().sendEvent(&event);
    }

    fn flags(flags: NSEventModifierFlags) {
        let shift = 56;
        send(key_event(NSEventType::FlagsChanged, flags, "", "", shift));
    }

    /// The code of the key, its characters without and with the modifiers.
    fn key((code, plain, typed): (u16, &str, &str), flags: NSEventModifierFlags) {
        send(key_event(NSEventType::KeyDown, flags, typed, plain, code));
        send(key_event(NSEventType::KeyUp, flags, typed, plain, code));
    }

    fn key_event(
        kind: NSEventType,
        flags: NSEventModifierFlags,
        typed: &str,
        plain: &str,
        code: u16,
    ) -> Option<Retained<NSEvent>> {
        let (typed, plain) = (NSString::from_str(typed), NSString::from_str(plain));
        NSEvent::keyEventWithType_location_modifierFlags_timestamp_windowNumber_context_characters_charactersIgnoringModifiers_isARepeat_keyCode(
            kind, NSPoint::new(0., 0.), flags, 0., window().windowNumber(), None, &typed, &plain, false, code,
        )
    }

    fn mouse(kind: NSEventType, at: Point<Pixels>, flags: NSEventModifierFlags) {
        let window = window();
        let content = window.contentView().expect("the window has a view");
        let height = content.frame().size.height;
        let location = NSPoint::new(
            f64::from(f32::from(at.x)),
            height - f64::from(f32::from(at.y)),
        );
        let event = NSEvent::mouseEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_clickCount_pressure(
            kind, location, flags, 0., window.windowNumber(), None, 0, 1, 1.,
        );
        send(event);
    }
}
