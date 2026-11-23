//! WebCyclone stage 0 prototype.
//!
//! Throwaway code that checks the risks of the chosen stack (GPUI and
//! gpui-component): a window with a dock layout, the code editor on a large
//! file, the TypeScript language server, and measurements. See
//! `docs/plans/stage-0.md`.

mod cli;
mod editor_panel;
mod fs_tree;
mod language;
mod log_panel;
mod lsp;
mod project_panel;
mod scripted_keys;
mod workspace;

use gpui_kit::*;

use crate::{cli::Options, workspace::Workspace};

actions!(webcyclone, [Quit]);

fn main() {
    let options = match cli::parse(std::env::args().skip(1)) {
        Ok(cli::Parsed::Run(options)) => options,
        Ok(cli::Parsed::Help) => {
            println!("{}", cli::USAGE);
            return;
        }
        Err(message) => {
            eprintln!("error: {message}\n\n{}", cli::USAGE);
            std::process::exit(2);
        }
    };

    application().with_assets(assets::Assets).run(move |cx| {
        init(cx);
        cx.bind_keys([KeyBinding::new("cmd-q", Quit, None)]);
        lsp::bind_keys(cx);
        cx.on_action(|_: &Quit, cx| cx.quit());
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();

        open_main_window(options, cx);
        cx.activate(true);
    });
}

fn open_main_window(options: Options, cx: &mut App) {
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
    let (window, _) = open_window(window_options, cx, |window, cx| {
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
}
