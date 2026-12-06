//! The server of the control API next to GPUI, as the product would have it: the server on its thread, the jobs
//! of the main thread through a channel that a task of GPUI reads (the way `application.rs` of the product takes
//! what the system sends), the state of the registry a global of GPUI. No window.
//!
//! `webcyclone-probe-gpui --version`: prints and ends before GPUI starts — what `webcyclone ctl` costs before its
//! `main` in a binary with GPUI. `webcyclone-probe-gpui --data-dir <dir> [--no-server] [--quit-after-ms <ms>]`.

use std::{path::PathBuf, sync::Arc, time::Duration};

use gpui_kit::{App, Global};
use webcyclone_stage5_control_probe::{
    server::{self, Gone, MainJob, MainThread, Options, Running},
    state::State,
};

struct Registry(State);

impl Global for Registry {}

/// Keeps the server for as long as the application runs.
struct Server(Option<Running>);

impl Global for Server {}

/// The main thread of GPUI as the server sees it: a channel that never waits.
struct GpuiMain(async_channel::Sender<MainJob>);

impl MainThread for GpuiMain {
    fn post(&self, job: MainJob) -> Result<(), Gone> {
        self.0.try_send(job).map_err(|_| Gone)
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) == Some("--version") {
        println!("webcyclone-probe-gpui 0.0.0");
        return;
    }
    let mut data_dir = None;
    let mut with_server = true;
    let mut quit_after = None;
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--data-dir" => data_dir = args.next().map(PathBuf::from),
            "--no-server" => with_server = false,
            "--quit-after-ms" => {
                quit_after = args
                    .next()
                    .and_then(|ms| ms.parse().ok())
                    .map(Duration::from_millis)
            }
            other => {
                eprintln!("unknown argument {other}");
                std::process::exit(2);
            }
        }
    }
    let Some(data_dir) = data_dir else {
        eprintln!("--data-dir <dir> is needed");
        std::process::exit(2);
    };
    gpui_kit::application().run(move |cx: &mut App| {
        let projects = vec![PathBuf::from("/project/a")];
        cx.set_global(Registry(State::sample(std::process::id(), false, projects)));
        let (sender, jobs) = async_channel::unbounded::<MainJob>();
        let running = match with_server {
            true => {
                let mut options = Options::new(data_dir, false);
                options.projects = vec!["/project/a".to_owned()];
                match server::start(options, Arc::new(GpuiMain(sender))) {
                    Ok(running) => {
                        println!("listening {}", running.name().display());
                        Some(running)
                    }
                    Err(error) => {
                        eprintln!("{}", error.to_text());
                        None
                    }
                }
            }
            false => {
                println!("listening nothing");
                None
            }
        };
        cx.set_global(Server(running));
        // The jobs of the server: woken by the channel only, nothing polls.
        cx.spawn(async move |cx| {
            while let Ok(job) = jobs.recv().await {
                cx.update(|cx| job(&mut cx.global_mut::<Registry>().0));
            }
        })
        .detach();
        // Quitting: the requests in flight are answered with app.quitting, the socket goes.
        cx.on_app_quit(|cx| {
            let running = cx.global_mut::<Server>().0.take();
            async move {
                if let Some(running) = running {
                    running.stop();
                }
            }
        })
        .detach();
        if let Some(after) = quit_after {
            cx.spawn(async move |cx| {
                cx.background_executor().timer(after).await;
                cx.update(|cx| cx.quit());
            })
            .detach();
        }
    });
}
