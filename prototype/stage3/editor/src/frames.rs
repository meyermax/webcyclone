//! A window of the probe and the time of its frames: an action, then the next frame drawn on purpose and
//! timed, as `crates/app/src/benchmark.rs` does for a keystroke.

use std::{
    path::Path,
    process::Command,
    time::{Duration, Instant},
};

use gpui_kit::{
    AnyWindowHandle, App, AppContext as _, AsyncApp, Bounds, Modifiers, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, PlatformInput, Point, ScrollDelta,
    ScrollEvent, WindowBounds, WindowOptions, px, size,
};

/// Opens without the focus: the owner works at this machine. Frames are not limited while inactive.
pub fn options(cx: &App) -> WindowOptions {
    let bounds = Bounds::centered(None, size(px(1400.), px(900.)), cx);
    WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        focus: std::env::var_os("PROBE_FOCUS").is_some(),
        show: true,
        inactive_frame_interval: None,
        // Above the other windows without taking the focus: a window under others gets no frames.
        kind: if std::env::var_os("PROBE_NORMAL").is_some() {
            gpui_kit::WindowKind::Normal
        } else {
            gpui_kit::WindowKind::PopUp
        },
        ..WindowOptions::default()
    }
}

/// Runs `action` in the window, then draws the next frame and returns how long the drawing took.
pub async fn frame_after(
    window: AnyWindowHandle,
    cx: &mut AsyncApp,
    action: impl FnOnce(&mut gpui_kit::Window, &mut App) + 'static,
) -> Duration {
    let (send, receive) = async_channel::bounded(1);
    let updated = cx.update_window(window, move |_, window, cx| {
        if std::env::var_os("PROBE_DEBUG").is_some() {
            eprintln!(
                "frame: visible {} active {}",
                window.is_visible(),
                window.is_window_active()
            );
        }
        action(window, cx);
        window.on_next_frame(move |window, cx| {
            let began = Instant::now();
            window.draw(cx).clear(cx);
            let _ = send.try_send(began.elapsed());
        });
    });
    if updated.is_err() {
        return Duration::ZERO;
    }
    receive.recv().await.unwrap_or_default()
}

pub async fn pause(cx: &mut AsyncApp, millis: u64) {
    cx.background_executor()
        .timer(Duration::from_millis(millis))
        .await;
}

pub fn scroll(window: &mut gpui_kit::Window, cx: &mut App, at: Point<Pixels>, by: Pixels) {
    window.dispatch_event(
        PlatformInput::Scroll(ScrollEvent {
            position: at,
            delta: ScrollDelta::Pixels(Point::new(px(0.), -by)),
            ..ScrollEvent::default()
        }),
        cx,
    );
}

/// A click of the left button, as AppKit would send it, from inside the process.
pub fn click(window: &mut gpui_kit::Window, cx: &mut App, at: Point<Pixels>) {
    window.dispatch_event(
        PlatformInput::MouseMove(MouseMoveEvent {
            position: at,
            pressed_button: None,
            modifiers: Modifiers::default(),
        }),
        cx,
    );
    window.dispatch_event(
        PlatformInput::MouseDown(MouseDownEvent {
            button: MouseButton::Left,
            position: at,
            modifiers: Modifiers::default(),
            click_count: 1,
            first_mouse: false,
        }),
        cx,
    );
    window.dispatch_event(
        PlatformInput::MouseUp(MouseUpEvent {
            button: MouseButton::Left,
            position: at,
            modifiers: Modifiers::default(),
            click_count: 1,
        }),
        cx,
    );
}

/// p50 / p95 / p99 / max, ms.
pub fn percentiles(times: &mut [Duration]) -> String {
    if times.is_empty() {
        return "-".into();
    }
    times.sort();
    let at = |share: f64| times[((times.len() as f64 - 1.) * share).round() as usize];
    format!(
        "{} / {} / {} / {}",
        crate::bench::ms(at(0.5)),
        crate::bench::ms(at(0.95)),
        crate::bench::ms(at(0.99)),
        crate::bench::ms(times[times.len() - 1])
    )
}

/// The picture of the window of this process on the screen, by its PID (`screencapture -l`).
pub fn picture(file: &Path) {
    let _ = std::fs::remove_file(file);
    let Some(id) = window_number() else {
        println!(
            "NO PICTURE {}: no window of this process on the screen",
            file.display()
        );
        return;
    };
    let taken = Command::new("screencapture")
        .args(["-x", "-o", "-l", &id])
        .arg(file)
        .status();
    if taken.is_ok_and(|status| status.success()) && file.exists() {
        let _ = Command::new("sips")
            .args(["--resampleWidth", "1400"])
            .arg(file)
            .output();
        println!("PICTURE {}", file.display());
    } else {
        println!("NO PICTURE {}", file.display());
    }
}

/// The number of the front window of this process, by `CGWindowListCopyWindowInfo` and the PID.
fn window_number() -> Option<String> {
    let script = format!(
        "ObjC.import('CoreGraphics');\
         var list = ObjC.castRefToObject($.CGWindowListCopyWindowInfo($.kCGWindowListOptionOnScreenOnly, 0));\
         var found = [];\
         for (var i = 0; i < list.count; i++) {{\
           var w = list.objectAtIndex(i);\
           if (w.objectForKey('kCGWindowOwnerPID').js != {pid}) continue;\
           var b = w.objectForKey('kCGWindowBounds');\
           var area = b.objectForKey('Width').js * b.objectForKey('Height').js;\
           found.push([area, String(w.objectForKey('kCGWindowNumber').js)]);\
         }}\
         found.sort(function(a, b) {{ return b[0] - a[0]; }});\
         found.map(function(f) {{ return f[1]; }}).join('\\n');",
        pid = std::process::id()
    );
    let found = Command::new("osascript")
        .args(["-l", "JavaScript", "-e", &script])
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&found.stdout).into_owned();
    text.lines()
        .find(|line| !line.trim().is_empty())
        .map(str::to_owned)
}
