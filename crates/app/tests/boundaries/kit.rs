//! What the tests of hostile plugins share: a folder of a plugin, the program with it, what it said.

use std::{
    path::Path,
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant},
};

use webcyclone_plugin_host::lifecycle::{GrantAsked, PluginState, PluginStatus};

pub use crate::agents::support::{FILE, OTHER_FILE, Profile, Running};

/// Writes a file whole; a program of data protection may refuse the first write into a new file once.
pub fn write(path: &Path, text: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    for attempt in 0..3 {
        match std::fs::write(path, text) {
            Ok(()) => return,
            Err(error) if attempt < 2 => {
                eprintln!("{}: {error}, again", path.display());
                std::thread::sleep(Duration::from_millis(50));
            }
            Err(error) => panic!("{}: {error}", path.display()),
        }
    }
}

/// `<folder>/<id>` with `plugin.toml` (the first lines and then `manifest`), `strings/en.toml` and `src/main.ts`.
pub fn write_plugin(folder: &Path, id: &str, manifest: &str, strings: &str, main: &str) {
    let plugin = folder.join(id);
    let toml = format!(
        "id = \"{id}\"\nname-key = \"name\"\nversion = \"1.0.0\"\napi-version = \"0.4.0\"\n\
         implementation = \"ts\"\n{manifest}"
    );
    write(&plugin.join("plugin.toml"), &toml);
    write(&plugin.join("strings/en.toml"), strings);
    write(&plugin.join("src/main.ts"), main);
}

pub const STRINGS: &str = "name = \"Helper\"\ngo = \"Go\"\nlist = \"Ask\"\nsaid = \"said: %{what}\"\n\
                           form = \"Form\"\nfield = \"Field\"\nsend = \"Send\"\n";

/// The notification `<id>.said`, the command `<id>.got` with `text`, the prompt `<id>.prompt` that runs it, and the
/// command `<id>.wake`.
pub fn common(id: &str) -> String {
    format!(
        "[[notification]]\nid = \"{id}.said\"\nseverity = \"information\"\ntext-key = \"said\"\n\n\
         [[command]]\nid = \"{id}.got\"\ntitle-key = \"go\"\n\
         parameters = [{{ name = \"text\", kind = \"text\", required = true }}]\n\n\
         [[text-prompt]]\nid = \"{id}.prompt\"\ntitle-key = \"list\"\ncommand = \"{id}.got\"\n\n\
         [[command]]\nid = \"{id}.wake\"\ntitle-key = \"go\"\n"
    )
}

/// The functions `say`, `code` and `ask` of the code of a plugin: `ask(why)` shows the text prompt and says
/// `<why> shown`, or `<why> <code of the error>`.
pub fn say_and_ask(id: &str) -> String {
    format!(
        r#"function say(what: string): void {{ notifications.show("{id}.said", [{{ name: "what", value: what }}]); }}
function code(error: unknown): string {{ return (error as {{ code: string }}).code; }}
function ask(why: string): void {{
  let asked = "shown";
  try {{ dialogs.askText("{id}.prompt", "", undefined, []); }} catch (error) {{ asked = code(error); }}
  say(`${{why}} ${{asked}}`);
}}
"#
    )
}

/// The program of the profile with the plugins allowed what they ask for: a right a person gave does not open what is
/// closed.
pub fn start(profile: &Rc<Profile>) -> Running {
    start_with_command_limit(profile, Duration::from_secs(5))
}

pub fn start_with_command_limit(profile: &Rc<Profile>, limit: Duration) -> Running {
    let mut startup = profile.startup();
    startup.plugins.decision = Some(Arc::new(GrantAsked));
    startup.plugins.limits.command = limit;
    profile.start_with(startup)
}

pub fn status_of(running: &Running, id: &str) -> Option<PluginStatus> {
    let mut statuses = running.app.plugins.statuses().into_iter();
    statuses.rfind(|status| status.id == id)
}

pub fn state_of(running: &Running, id: &str) -> Option<PluginState> {
    status_of(running, id).map(|status| status.state)
}

/// What was said to the person, the newest first.
pub fn history(running: &Running) -> Vec<String> {
    let shown = running.app.services.notifications.history("en").into_iter();
    shown.map(|shown| shown.text).collect()
}

pub fn said(running: &Running, text: &str) -> bool {
    history(running).iter().any(|shown| shown.contains(text))
}

pub fn until_said(running: &Running, text: &str) {
    running.until(text, |running| said(running, text));
}

pub fn registered(running: &Running, ids: &[&str]) {
    running.until("registered", |running| {
        ids.iter().all(|id| {
            matches!(
                state_of(running, id),
                Some(PluginState::Registered | PluginState::Running)
            )
        })
    });
    running.settle();
}

/// The code of the error a plugin failed with, once it has.
pub fn failed_with(running: &Running, id: &str) -> String {
    running.until("failed", |running| {
        matches!(state_of(running, id), Some(PluginState::Failed(_)))
    });
    match state_of(running, id) {
        Some(PluginState::Failed(error)) => error.code,
        state => panic!("{state:?}"),
    }
}

/// Some time for what may come and should not.
pub fn linger(running: &Running, time: Duration) {
    let until = Instant::now() + time;
    while Instant::now() < until {
        running.settle();
    }
}
