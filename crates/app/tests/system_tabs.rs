//! UI-8, patch 0008 of `third_party/gpui-pre-macos` (docs/decisions/0043): in a real window of macOS the tab
//! bar of the system is shown. GPUI 0.3.14 hid it: two windows merged into tabs had the title bar of one.
//!
//! The platform of macOS runs only in the main thread, which a test of libtest never has, so this is a test
//! binary of its own (`harness = false`) that answers nextest as libtest does. It opens real windows for about
//! two seconds, so it is ignored by default and is run on demand:
//!
//!   cargo nextest run -p webcyclone-app --test system_tabs --run-ignored only

const TEST: &str = "ui8_the_system_tab_bar_is_shown";

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let has = |flag: &str| args.iter().any(|arg| arg == flag);
    let is_here = cfg!(target_os = "macos");
    if has("--list") {
        // Ignored: listed only when nextest asks for the ignored tests.
        if is_here && has("--ignored") {
            println!("{TEST}: test");
        }
        return;
    }
    let asked = args.iter().any(|arg| arg == TEST) || !args.iter().any(|arg| !arg.starts_with('-'));
    if !is_here || !asked {
        return;
    }
    #[cfg(target_os = "macos")]
    ui8_the_system_tab_bar_is_shown();
}

/// Two windows of one group of tabs: the title area of the first one grows by the tab bar.
#[cfg(target_os = "macos")]
fn ui8_the_system_tab_bar_is_shown() {
    macos::run();
}

#[cfg(target_os = "macos")]
mod macos {
    use std::{
        process::exit,
        time::{Duration, Instant},
    };

    use gpui_kit::{
        AnyWindowHandle, App, AppContext as _, AsyncApp, Context, IntoElement, Pixels, Render,
        Styled as _, TitlebarOptions, Window, WindowOptions, div, px,
    };

    struct Empty;

    impl Render for Empty {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div().size_full()
        }
    }

    const GROUP: &str = "dev.webcyclone.test-tabs";

    fn open(title: &str, cx: &mut App) -> AnyWindowHandle {
        let options = WindowOptions {
            titlebar: Some(TitlebarOptions {
                title: Some(title.to_owned().into()),
                ..Default::default()
            }),
            tabbing_identifier: Some(GROUP.to_owned()),
            focus: false,
            ..Default::default()
        };
        let window = cx.open_window(options, |_, cx| cx.new(|_| Empty));
        window.expect("a window opens").into()
    }

    /// The height of the frame of the window above its content: the title bar, and the tab bar when it is
    /// shown; the number of its tabs.
    fn title_area(window: AnyWindowHandle, cx: &mut AsyncApp) -> (Pixels, usize) {
        cx.update_window(window, |_, window, _| {
            let frame = window.bounds().size.height;
            let content = window.viewport_size().height;
            let tabs = window.tabbed_windows().map_or(1, |tabs| tabs.len());
            (frame - content, tabs)
        })
        .expect("the window is open")
    }

    pub(super) fn run() {
        gpui_kit::application().run(|cx| {
            gpui_kit::init(cx);
            let first = open("first", cx);
            cx.spawn(async move |cx| {
                let executor = cx.background_executor().clone();
                let wait = |ms| executor.timer(Duration::from_millis(ms));
                wait(500).await;
                let (alone, tabs) = title_area(first, cx);
                assert_or_exit(tabs == 1, format!("one window alone has {tabs} tabs"));
                let second = cx.update(|cx| open("second", cx));
                wait(300).await;
                let _ = cx.update_window(first, |_, window, _| window.merge_all_windows());
                // The tab bar is laid out when the system has merged the windows.
                let deadline = Instant::now() + Duration::from_secs(5);
                let mut found = title_area(first, cx);
                while Instant::now() < deadline && (found.1 < 2 || found.0 <= alone) {
                    wait(100).await;
                    found = title_area(first, cx);
                }
                let (merged, tabs) = found;
                println!("title area alone {alone:?}, of two tabs {merged:?}, tabs {tabs}");
                assert_or_exit(tabs == 2, format!("the windows are not tabs: {tabs}"));
                assert_or_exit(
                    merged >= alone + px(10.),
                    format!(
                        "the tab bar of the system is not shown: the title area is {merged:?} with two tabs, \
                         {alone:?} alone"
                    ),
                );
                let _ = cx.update_window(second, |_, window, _| window.remove_window());
                let _ = cx.update_window(first, |_, window, _| window.remove_window());
                println!("test {}: ok", super::TEST);
                exit(0);
            })
            .detach();
        });
    }

    fn assert_or_exit(holds: bool, why: String) {
        if !holds {
            eprintln!("test {} failed: {why}", super::TEST);
            exit(1);
        }
    }
}
