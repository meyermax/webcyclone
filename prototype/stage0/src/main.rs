//! WebCyclone stage 0 prototype.
//!
//! Throwaway code that checks the risks of the chosen stack (GPUI and
//! gpui-component): a window with a dock layout, the code editor on a large
//! file, the TypeScript language server, and measurements. See
//! `docs/plans/stage-0.md`.

mod bench;
mod cli;
mod editor_panel;
#[cfg(test)]
mod editor_probe;
mod fs_tree;
mod language;
mod log_panel;
mod lsp;
mod project_panel;
mod scripted_keys;
mod syntax_ext;
mod workspace;
#[cfg(test)]
mod workspace_events_tests;

use gpui_kit::*;

use crate::{cli::Options, workspace::Workspace};

actions!(webcyclone, [Quit]);

fn main() {
    // First thing: the reading is the "main entered" mark of the startup bench.
    let clock = bench::ProcessClock::capture();
    let usage = format!("{}\n\n{}", cli::USAGE, bench::USAGE);
    let fail = |message: String| -> ! {
        eprintln!("error: {message}\n\n{usage}");
        std::process::exit(2);
    };

    // The bench flags are taken out first; the rest is the normal command line.
    let bench::Args { mode, rest } =
        bench::parse_args(std::env::args().skip(1)).unwrap_or_else(|message| fail(message));
    let bench_options = match mode {
        Some(bench::Mode::Summarize(dir)) => {
            if let Err(message) = bench::summarize_dir(&dir) {
                eprintln!("error: {message}");
                std::process::exit(1);
            }
            return;
        }
        Some(bench::Mode::Scenario(options)) => Some(options),
        None => None,
    };
    let options = match cli::parse(rest) {
        Ok(cli::Parsed::Run(options)) => options,
        Ok(cli::Parsed::Help) => {
            println!("{usage}");
            return;
        }
        Err(message) => fail(message),
    };

    application().with_assets(assets::Assets).run(move |cx| {
        bench::mark("app_run");
        init(cx);
        bench::mark("kit_init");
        // ED-1: SCSS grammar and the TSX and JSX queries the bundled set lacks.
        let missing = syntax_ext::register(component::highlighter::LanguageRegistry::singleton());
        if !missing.is_empty() {
            eprintln!("warning: could not register languages: {missing:?}");
        }
        cx.bind_keys([KeyBinding::new("cmd-q", Quit, None)]);
        lsp::bind_keys(cx);
        cx.on_action(|_: &Quit, cx| cx.quit());
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();

        // The frame profiler must be recording before the first frame is drawn.
        let session = bench_options.map(|bench| bench::Session::begin(bench, clock));
        let file = options.file.clone();
        let (window, workspace) = open_main_window(options, cx);
        bench::mark("window_opened");
        cx.activate(true);
        if let Some(session) = session {
            session.attach(file, window, workspace, cx);
        }
    });
}

fn open_main_window(options: Options, cx: &mut App) -> (AnyWindowHandle, Entity<Workspace>) {
    let bounds = Bounds::centered(None, size(px(1440.), px(900.)), cx);
    let window_options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        titlebar: Some(TitlebarOptions {
            title: Some(format!("WebCyclone (stage 0): {}", options.project.display()).into()),
            ..Default::default()
        }),
        ..Default::default()
    };

    let Options { project, file } = options;
    let (window, workspace) = open_window(window_options, cx, |window, cx| {
        cx.new(|cx| {
            let mut workspace = Workspace::new(project, window, cx);
            if let Some(file) = file {
                workspace.open_file(file, window, cx);
            }
            workspace
        })
    })
    .expect("failed to open the main window");
    scripted_keys::run_from_env(window, cx);
    (window, workspace)
}
