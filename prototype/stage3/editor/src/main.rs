//! The probe of stage 3, step 1: the diff of gpui-kit and the gutter of the editor (GIT-1, GIT-2, GIT-3,
//! GIT-6). Reference code, not a part of the product. Commands — `README.md`.

mod bench;
mod diff_view;
mod frames;
mod gutter;
mod patch;
mod texts;

use std::path::PathBuf;

use gpui_kit::component::{ThemeMode, diff::DiffMode};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let flag = |name: &str| args.iter().any(|arg| arg == name);
    let value = |name: &str| {
        args.iter()
            .position(|arg| arg == name)
            .and_then(|ix| args.get(ix + 1))
            .cloned()
    };
    let theme = if args.iter().any(|arg| arg == "dark") {
        ThemeMode::Dark
    } else {
        ThemeMode::Light
    };
    match args.first().map(String::as_str) {
        Some("bench") => {
            bench::algorithms();
            bench::patches();
            bench::states();
        }
        Some("diff") => diff_view::run(diff_view::Options {
            case: args.get(1).cloned().unwrap_or_else(|| "p10k".into()),
            mode: if args.iter().any(|arg| arg == "split") {
                DiffMode::Split
            } else {
                DiffMode::Unified
            },
            theme,
            frames: value("--frames")
                .and_then(|n| n.parse().ok())
                .unwrap_or(300),
            cards: flag("--cards"),
            builtin: flag("--builtin"),
            picture: value("--picture").map(PathBuf::from),
        }),
        Some("gutter") => gutter::run(gutter::Options {
            lines: args.get(1).and_then(|n| n.parse().ok()).unwrap_or(5_000),
            theme,
            wrap: flag("--wrap"),
            fold: flag("--fold"),
            blame: !flag("--no-blame"),
            git: !flag("--no-git"),
            keys: value("--keys").and_then(|n| n.parse().ok()).unwrap_or(0),
            picture: value("--picture").map(PathBuf::from),
        }),
        _ => eprintln!(
            "probe bench | probe gutter <lines> <light|dark> [--wrap] [--fold] [--no-blame] [--no-git] [--keys N] [--picture FILE] | probe diff <case> <split|unified> <light|dark> [--frames N] [--cards] [--builtin] [--picture FILE]"
        ),
    }
}
