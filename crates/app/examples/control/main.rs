//! The channel of the control API in a real window (step 3 of stage 5, docs/decisions/0093): the application with a
//! project and its socket, for the measures of the report — the idle process, `webcyclone ctl` against it, a real
//! client of MCP, two processes. The window does not take the focus.
//!
//!   cargo run -p webcyclone-app --example control -- <work directory> [seconds]
//!
//! The work directory gets `config/` — the `WEBCYCLONE_CONFIG_DIR` of `ctl` — and `project/`. The example prints
//! `listening <socket>` once the server runs (`off` when `app.control-api = false` is in the settings there), and
//! quits after `seconds` (600 by default) or when its standard input ends.

use std::{
    io::{Read as _, Write as _},
    path::PathBuf,
    time::Duration,
};

use gpui_kit::App;
use webcyclone_app::{
    Startup,
    control::{self, ControlStartup},
    start,
};
use webcyclone_core::Paths;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let usage = "usage: control <work directory> [seconds]";
    let work = args
        .first()
        .filter(|arg| !arg.starts_with('-'))
        .expect(usage);
    let work = PathBuf::from(work);
    let seconds: u64 = args
        .get(1)
        .filter(|arg| !arg.starts_with('-'))
        .map_or(600, |seconds| seconds.parse().expect(usage));
    let (config, project) = (work.join("config"), work.join("project"));
    std::fs::create_dir_all(&project).expect("the project");
    std::fs::create_dir_all(&config).expect("the files of the user");
    let file = project.join("index.ts");
    if !file.exists() {
        std::fs::write(&file, "export const a = 1;\n").expect("a file");
    }
    // The end of the standard input quits: a thread that waits in `read`, which wakes nothing.
    let (ended, input_ended) = async_channel::bounded::<()>(1);
    std::thread::spawn(move || {
        let _ = std::io::stdin().read_to_end(&mut Vec::new());
        let _ = ended.try_send(());
    });
    webcyclone_app::gpui_application().run(move |cx| {
        let paths = Paths::new(&config);
        let startup = Startup {
            paths: Ok(paths.clone()),
            ..Startup::new(project.clone())
        };
        start(startup, App::quit, cx).expect("the project opens");
        let data = paths.data_dir().to_owned();
        let mut channel = ControlStartup::new(data, Some(paths.settings()), false);
        // As the product: the repository of the configuration comes with the server (docs/decisions/0094).
        channel.configuration = Some(paths.clone());
        let started = control::start(channel, cx);
        cx.spawn(async move |cx| {
            started.await;
            match cx.update(|cx| control::socket_path(cx)) {
                Some(socket) => println!("listening {}", socket.display()),
                None => println!("off"),
            }
            let _ = std::io::stdout().flush();
            let _ = input_ended.recv().await;
            cx.update(|cx| cx.quit());
        })
        .detach();
        cx.spawn(async move |cx| {
            cx.background_executor()
                .timer(Duration::from_secs(seconds))
                .await;
            cx.update(|cx| cx.quit());
        })
        .detach();
    });
}
