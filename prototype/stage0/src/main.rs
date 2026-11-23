//! WebCyclone stage 0 prototype.
//!
//! Throwaway code that checks the risks of the chosen stack (GPUI and
//! gpui-component): a window with a dock layout, the code editor on a large
//! file, the TypeScript language server, and measurements. See
//! `docs/plans/stage-0.md`.

mod cli;
mod editor_panel;
#[cfg(test)]
mod editor_probe;
mod fs_tree;
mod language;
mod log_panel;
mod project_panel;
mod syntax_ext;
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
        // ED-1: SCSS grammar and the TSX and JSX queries the bundled set lacks.
        let missing = syntax_ext::register(component::highlighter::LanguageRegistry::singleton());
        if !missing.is_empty() {
            eprintln!("warning: could not register languages: {missing:?}");
        }
        cx.bind_keys([KeyBinding::new("cmd-q", Quit, None)]);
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
    open_window(window_options, cx, |window, cx| {
        cx.new(|cx| {
            let mut workspace = Workspace::new(project, window, cx);
            if let Some(file) = file {
                workspace.open_file(file, window, cx);
            }
            workspace
        })
    })
    .expect("failed to open the main window");
}
