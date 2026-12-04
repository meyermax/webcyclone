//! The table and the form in a real window, the time of a frame, and the pictures (PL-9, PL-15, AR-4):
//!
//!     cargo run --release --example live -- <directory for the pictures> [--rows <n>] -NSAppSleepDisabled YES
//!
//! Opens a window without taking the focus, with a table of 10 000 rows that a plugin gives in pages and a form,
//! both described with data. Measures, makes the pictures in both themes with the renderer
//! (`Window::render_to_image`: the window is not in front and gets no frames of the screen), and quits.
//!
//! What is measured is the work of the main thread for a frame: `Window::draw` after the change, layout and
//! paint of the whole window. The display is not waited for. `-NSAppSleepDisabled YES` keeps App Nap away
//! from the window that is not in front (it stalls timings by 100 ms and more).

use std::{
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use gpui_kit::{
    AnyWindowHandle, AppContext as _, AsyncApp, Bounds, Entity, WindowBounds, WindowOptions, point, px, size,
    component::{
        Root, Theme, ThemeMode,
        table::{ColumnSort, TableDelegate as _, TableState},
    },
};
use webcyclone_stage4_views_probe::{
    content::TableCell,
    dialogs::{self, PermissionRequest},
    form::PluginForm,
    sample,
    shell::Surface,
    table::{self, PluginTable},
};

const ROW: f32 = 32.;

fn main() {
    let mut args = std::env::args().skip(1);
    let out = PathBuf::from(args.next().expect("a directory for the pictures"));
    let mut rows = 10_000;
    while let Some(arg) = args.next() {
        if arg == "--rows" {
            rows = args.next().and_then(|n| n.parse().ok()).expect("a count");
        }
    }
    std::fs::create_dir_all(&out).unwrap();
    let application = gpui_kit::application().with_assets(webcyclone_ui::icons::UiAssets);
    application.run(move |cx| {
        gpui_kit::init(cx);
        let bounds = Bounds::centered(None, size(px(1400.), px(760.)), cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            // The owner works at this machine: the window does not take the focus.
            focus: false,
            show: true,
            ..WindowOptions::default()
        };
        let opened = Instant::now();
        let (content, source) = sample::big_table(rows);
        let mut surface = None;
        let window = cx
            .open_window(options, |window, cx| {
                let table = table::table(PluginTable::new(content, source, sample::resolve()), window, cx);
                let form = cx.new(|cx| PluginForm::new(sample::form(), sample::resolve(), window, cx));
                let view = cx.new(|_| Surface { table, form: Some(form) });
                surface = Some(view.clone());
                cx.new(|cx| Root::new(view, window, cx))
            })
            .expect("the window opens");
        let surface = surface.expect("the view");
        cx.spawn(async move |cx| {
            measure(window.into(), surface, opened, &out, cx).await;
            cx.update(|cx| cx.quit());
        })
        .detach();
    });
}

fn rss_kib() -> u64 {
    let output = std::process::Command::new("ps").args(["-o", "rss=", "-p", &std::process::id().to_string()]).output();
    let text = output.map(|output| String::from_utf8_lossy(&output.stdout).trim().to_owned());
    text.ok().and_then(|text| text.parse().ok()).unwrap_or(0)
}

struct Times(Vec<Duration>);

impl Times {
    fn line(mut self, name: &str) {
        self.0.sort();
        let at = |q: f64| self.0[((self.0.len() - 1) as f64 * q).round() as usize];
        let ms = |d: Duration| d.as_secs_f64() * 1000.0;
        println!(
            "{name:<48} frames {:>4}  p50 {:6.2} ms  p95 {:6.2} ms  max {:6.2} ms",
            self.0.len(),
            ms(at(0.5)),
            ms(at(0.95)),
            ms(at(1.0))
        );
    }
}

/// Does `change`, then draws the window and returns how long both took in the main thread.
fn frame(window: AnyWindowHandle, cx: &mut AsyncApp, change: impl FnOnce(&mut gpui_kit::Window, &mut gpui_kit::App)) -> Duration {
    cx.update_window(window, |_, window, cx| {
        let began = Instant::now();
        change(window, cx);
        window.draw(cx).clear(cx);
        began.elapsed()
    })
    .expect("the window is open")
}

async fn pause(cx: &AsyncApp, ms: u64) {
    cx.background_executor().timer(Duration::from_millis(ms)).await;
}

fn table_of(surface: &Entity<Surface>, cx: &mut AsyncApp) -> Entity<TableState<PluginTable>> {
    cx.update(|cx| surface.read(cx).table.clone())
}

fn scroll_to(table: &Entity<TableState<PluginTable>>, y: f32, cx: &mut gpui_kit::App) {
    table.update(cx, |table, cx| {
        table.vertical_scroll_handle.0.borrow().base_handle.set_offset(point(px(0.), px(-y)));
        cx.notify();
    });
}

async fn measure(window: AnyWindowHandle, surface: Entity<Surface>, opened: Instant, out: &Path, cx: &mut AsyncApp) {
    let rss_before = rss_kib();
    let table = table_of(&surface, cx);
    // The first rows: the plugin answers on another thread, the window draws meanwhile.
    loop {
        frame(window, cx, |_, _| {});
        let ready = cx.update(|cx| table.read(cx).delegate().row(0).is_some());
        if ready {
            break;
        }
        pause(cx, 1).await;
    }
    println!("first rows of {} in the window after {:.1} ms", rows_of(&table, cx), opened.elapsed().as_secs_f64() * 1000.0);
    for _ in 0..5 {
        frame(window, cx, |_, _| {});
    }
    println!("memory: RSS {} MiB", rss_before / 1024);

    let mut idle = Vec::new();
    for _ in 0..60 {
        idle.push(frame(window, cx, |_, cx| table.update(cx, |_, cx| cx.notify())));
    }
    Times(idle).line("idle frame (the table notified)");

    // Scrolling: rows that have not come are drawn as `…`; the frame never waits for the plugin.
    let scrolled = |cx: &mut AsyncApp, px_per_frame: f32, frames: usize, from: f32| -> Times {
        let mut times = Vec::new();
        for step in 0..frames {
            let y = from + px_per_frame * step as f32;
            times.push(frame(window, cx, |_, cx| scroll_to(&table, y, cx)));
        }
        Times(times)
    };
    scrolled(cx, 11., 300, 0.).line("scroll 11 px a frame (trackpad, slow)");
    scrolled(cx, 3. * ROW, 300, 1000. * ROW).line("scroll 3 rows a frame (trackpad, fast)");
    scrolled(cx, 40. * ROW, 200, 2000. * ROW).line("scroll 40 rows a frame (all rows new)");
    pause(cx, 50).await;
    let (requests, stale) = cx.update(|cx| {
        let delegate = table.read(cx).delegate();
        (delegate.requests, delegate.stale_answers)
    });
    println!("pages of {} rows asked for so far: {requests}; answers of an old order dropped: {stale}", table::PAGE);

    let mut jumps = Vec::new();
    let rows = rows_of(&table, cx);
    for round in 0..20 {
        for row in [rows / 2 + round, rows - 1, round * 7] {
            jumps.push(frame(window, cx, |_, cx| table.update(cx, |table, cx| table.scroll_to_row(row, cx))));
        }
    }
    Times(jumps).line("jump: the middle, the end, the start");

    let mut keys = Vec::new();
    for row in 0..300 {
        keys.push(frame(window, cx, |_, cx| table.update(cx, |table, cx| table.set_selected_row(2_000 + row, cx))));
    }
    Times(keys).line("selection one row down (the key Down)");

    // Another order: the frame of the click, then how long until the plugin's sorted rows are drawn.
    let mut clicks = Vec::new();
    let mut sorted = Vec::new();
    for round in 0..10 {
        let (column, sort) = match round % 3 {
            0 => (1, ColumnSort::Ascending),
            1 => (0, ColumnSort::Descending),
            _ => (2, ColumnSort::Ascending),
        };
        let began = Instant::now();
        clicks.push(frame(window, cx, |window, cx| {
            table.update(cx, |table, cx| table.delegate_mut().perform_sort(column, sort, window, cx));
        }));
        loop {
            frame(window, cx, |_, _| {});
            let visible = cx.update(|cx| table.read(cx).visible_range().rows().start);
            let ready = cx.update(|cx| table.read(cx).delegate().row(visible).is_some());
            if ready {
                break;
            }
            pause(cx, 1).await;
        }
        sorted.push(began.elapsed());
    }
    Times(clicks).line("sort: the frame of the click");
    Times(sorted).line("sort: until the sorted rows are drawn");

    let mut checks = Vec::new();
    for row in 0..100 {
        let visible = cx.update(|cx| table.read(cx).visible_range().rows().start);
        checks.push(frame(window, cx, |_, cx| {
            table.update(cx, |table, cx| {
                table.delegate_mut().check(visible + row % 10, 4, row % 2 == 0);
                cx.notify();
            })
        }));
    }
    Times(checks).line("a click on a check box");

    let form = cx.update(|cx| surface.read(cx).form.clone().expect("the form"));
    let mut typing = Vec::new();
    for n in 0..200 {
        let text = format!("TODO|FIXME|{}", "X".repeat(n % 20));
        typing.push(frame(window, cx, |window, cx| form.update(cx, |form, cx| form.set_text("pattern", &text, window, cx))));
    }
    Times(typing).line("form: a field changes (as typing does)");
    let mut submits = Vec::new();
    for _ in 0..50 {
        submits.push(frame(window, cx, |_, cx| {
            form.update(cx, |form, cx| {
                form.submit(cx);
            })
        }));
    }
    Times(submits).line("form: the button (check and collect)");
    println!("memory: RSS {} MiB after the measures", rss_kib() / 1024);
    let check = cx.update(|cx| table.read(cx).delegate().row(0).map(|row| row.cells.len()));
    assert_eq!(check, Some(5), "{:?}", TableCell::Check(true));

    // Pictures: the top of the table, both themes; then the dialogs and the window Plugins.
    cx.update(|cx| table.update(cx, |table, cx| table.scroll_to_row(0, cx)));
    cx.update(|cx| table.update(cx, |table, cx| table.set_selected_row(2, cx)));
    for mode in [ThemeMode::Light, ThemeMode::Dark] {
        let name = if mode == ThemeMode::Light { "light" } else { "dark" };
        let _ = cx.update_window(window, |_, window, cx| Theme::change(mode, Some(window), cx));
        picture(&out.join(format!("table-form-{name}.png")), window, cx).await;

        let request = PermissionRequest {
            name: "TODO".into(),
            id: "acme.todo".into(),
            version: "0.3.0".into(),
            place: dialogs::global_place(),
            lines: dialogs::example_lines(),
        };
        let _ = cx.update_window(window, |_, window, cx| dialogs::ask_permissions(request, |_, _, _| {}, window, cx));
        picture(&out.join(format!("permissions-{name}.png")), window, cx).await;
        let _ = cx.update_window(window, |_, window, cx| gpui_kit::component::WindowExt::close_dialog(window, cx));
        let _ = cx.update_window(window, |_, window, cx| {
            dialogs::confirm(
                "Git".into(),
                "Drop the stash?".into(),
                "stash@{0} \u{2014} WIP on main: 3 files. This cannot be undone.".into(),
                "Drop".into(),
                |_, _, _| {},
                window,
                cx,
            )
        });
        picture(&out.join(format!("confirm-{name}.png")), window, cx).await;
        let _ = cx.update_window(window, |_, window, cx| gpui_kit::component::WindowExt::close_dialog(window, cx));
    }
    // The window Plugins: the same table of the core with another source.
    let (content, source) = sample::plugins_table();
    let _ = cx.update_window(window, |_, window, cx| {
        let plugins = table::table(PluginTable::new(content, source, sample::resolve()), window, cx);
        surface.update(cx, |surface, cx| {
            surface.table = plugins;
            surface.form = None;
            cx.notify();
        });
    });
    pause(cx, 50).await;
    for mode in [ThemeMode::Light, ThemeMode::Dark] {
        let name = if mode == ThemeMode::Light { "light" } else { "dark" };
        let _ = cx.update_window(window, |_, window, cx| Theme::change(mode, Some(window), cx));
        picture(&out.join(format!("plugins-{name}.png")), window, cx).await;
    }
    println!("done");
}

fn rows_of(table: &Entity<TableState<PluginTable>>, cx: &mut AsyncApp) -> usize {
    cx.update(|cx| table.read(cx).delegate().total().unwrap_or(0))
}

/// The frame of the renderer: the window is not in front and gets no frames of the screen.
async fn picture(file: &Path, window: AnyWindowHandle, cx: &mut AsyncApp) {
    // Dialogs fade in and out: frames for a second, so that the animations are over.
    for _ in 0..20 {
        let _ = cx.update_window(window, |_, window, cx| {
            window.refresh();
            window.draw(cx).clear(cx);
        });
        pause(cx, 50).await;
    }
    match cx.update_window(window, |_, window, _| window.render_to_image()) {
        Ok(Ok(image)) => {
            image.save(file).expect("the picture is written");
            println!("PICTURE {}", file.display());
        }
        Ok(Err(error)) | Err(error) => println!("NO PICTURE {}: {error}", file.display()),
    }
}
