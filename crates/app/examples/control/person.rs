//! What the person of a run answers about the permissions of a plugin (review B of stage 5, AG-5): the harness of a
//! run of an agent says on the standard input of the example what the person would allow, and the example does it as
//! the person does in the window — the button of the notification shows the question of the plugin, and the button
//! Allow of the question is pressed. Nothing of the control API reaches this: the command of the question is closed
//! to an agent (`control.person-only`) through the socket, `ctl` and the bridge of MCP, an agent has no button to
//! press, and the standard input is the harness's own.
//!
//!   allow <plugin> <permission>…
//!   trust
//!   allow-rust-compiler
//!
//! The person will allow the plugin — `*`: any plugin — these permissions, as the file of the answers writes them
//! (`files.read:project`, `files.write:project`, `processes:git`, `network:example.com`, `commands:<id>`,
//! `clipboard.read`, `clipboard.write`, `secrets`), when it asks for them and for nothing else. A plugin that asks
//! for more is left waiting: the person does not allow what the task does not need. `trust`: the person trusts the
//! project — Trust Project, then the button Trust of its question. `allow-rust-compiler`: when WebCyclone asks for the
//! compiler of Rust that a port of a plugin needs, the person allows its download — the button of the notification
//! shows the question, and its button Download is pressed (AG-13, docs/decisions/0127, 0129).

use std::{
    collections::{BTreeMap, BTreeSet},
    time::Duration,
};

use gpui_kit::{AnyWindowHandle, App, AppContext as _, AsyncApp, test::TestWindowExt as _};
use webcyclone_app::{
    DOWNLOAD_RUST_COMPILER, PERMISSIONS_ALLOW_ID, PLUGIN_ARGUMENT, PLUGIN_PERMISSIONS,
    RUST_COMPILER_DOWNLOAD_ID, TRUST_ID, TRUST_PROJECT,
};
use webcyclone_core::{Permission, api::commands::Argument};
use webcyclone_plugin_host::lifecycle::PluginStatus;
use webcyclone_ui::commands::CommandRunner;

/// Any plugin.
const ANY: &str = "*";

/// What the person would allow, and what they answered already.
#[derive(Default)]
pub struct Person {
    /// By the plugin (or [`ANY`]): the permissions the person allows it.
    wishes: BTreeMap<String, BTreeSet<String>>,
    /// The questions the person saw: the plugin and the lines of what it asked for.
    seen: BTreeSet<(String, Vec<String>)>,
    /// The person was told to trust the project and has not yet.
    trusting: bool,
    /// The person allows the download of the compiler of Rust when they are asked, and has not answered yet.
    allowing_rust_compiler: bool,
}

/// What the person does about a plugin that asks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Answer {
    /// Shows its question and presses Allow.
    Allow { plugin: String, asked: Vec<String> },
    /// Leaves it waiting: it asks for more than the person allows it.
    Wait { plugin: String, asked: Vec<String> },
}

impl Person {
    /// Takes a line of the harness; an unknown one is an error with the usage.
    pub fn hear(&mut self, line: &str) -> Result<(), String> {
        let mut words = line.split_whitespace();
        match (words.next(), words.next()) {
            (Some("trust"), None) => {
                self.trusting = true;
                Ok(())
            }
            (Some("allow-rust-compiler"), None) => {
                self.allowing_rust_compiler = true;
                Ok(())
            }
            (Some("allow"), Some(plugin)) => {
                let wish = self.wishes.entry(plugin.to_owned()).or_default();
                wish.extend(words.map(str::to_owned));
                // A wish that changed may answer a question seen before.
                self.seen.clear();
                Ok(())
            }
            _ => Err(format!(
                "not a line of the person: {line:?}; usage: allow <plugin|*> <permission>… | trust | allow-rust-compiler"
            )),
        }
    }

    /// Whether the person trusts the project now: once for each line `trust`.
    pub fn trusts_now(&mut self) -> bool {
        std::mem::take(&mut self.trusting)
    }

    /// Whether the person allows the download of the compiler of Rust now: WebCyclone asks (`asking`), and a line
    /// `allow-rust-compiler` came; once for each line.
    pub fn allows_rust_compiler_now(&mut self, asking: bool) -> bool {
        asking && std::mem::take(&mut self.allowing_rust_compiler)
    }

    /// What the person does now about the plugins that ask, each question once.
    pub fn look(&mut self, statuses: &[PluginStatus]) -> Vec<Answer> {
        let mut answers = Vec::new();
        for status in statuses {
            let Some(asking) = &status.asking else {
                continue;
            };
            let asked: Vec<String> = Permission::all(&asking.requested)
                .iter()
                .map(Permission::to_string)
                .collect();
            if !self.seen.insert((status.id.clone(), asked.clone())) {
                continue;
            }
            let allowed = |key: &str| {
                self.wishes
                    .get(key)
                    .is_some_and(|wish| asked.iter().all(|line| wish.contains(line)))
            };
            let plugin = status.id.clone();
            answers.push(match allowed(&status.id) || allowed(ANY) {
                true => Answer::Allow { plugin, asked },
                false => Answer::Wait { plugin, asked },
            });
        }
        answers
    }
}

/// Presses the button of the notification for `plugin` and then Allow in its question, in the window of the project;
/// `false` when the question did not show within a few seconds.
pub async fn press_allow(
    runner: &CommandRunner,
    window: AnyWindowHandle,
    plugin: &str,
    cx: &mut AsyncApp,
) -> bool {
    let arguments = vec![Argument::new(PLUGIN_ARGUMENT, plugin)];
    answer(
        runner,
        window,
        PLUGIN_PERMISSIONS,
        arguments,
        PERMISSIONS_ALLOW_ID,
        cx,
    )
    .await
}

/// The person trusts the project: Trust Project of Find Action, then the button Trust of its question. `false` when
/// the question did not show — the project is trusted already.
pub async fn press_trust(
    runner: &CommandRunner,
    window: AnyWindowHandle,
    cx: &mut AsyncApp,
) -> bool {
    answer(runner, window, TRUST_PROJECT, Vec::new(), TRUST_ID, cx).await
}

/// The person allows the download of the compiler of Rust: the button of the notification, then Download of its
/// question. `false` when the question did not show — the compiler is there or is being downloaded.
pub async fn press_download_rust_compiler(
    runner: &CommandRunner,
    window: AnyWindowHandle,
    cx: &mut AsyncApp,
) -> bool {
    answer(
        runner,
        window,
        DOWNLOAD_RUST_COMPILER,
        Vec::new(),
        RUST_COMPILER_DOWNLOAD_ID,
        cx,
    )
    .await
}

/// Runs the command of a question as the person, and presses `button` of the question once it shows.
async fn answer(
    runner: &CommandRunner,
    window: AnyWindowHandle,
    command: &str,
    arguments: Vec<Argument>,
    button: &'static str,
    cx: &mut AsyncApp,
) -> bool {
    if runner.execute_by_person(command.into(), arguments).is_err() {
        return false;
    }
    // The question opens when the command runs on the window: a frame is drawn for it, the window has no frames of
    // the screen without the focus.
    for _ in 0..50 {
        cx.background_executor()
            .timer(Duration::from_millis(100))
            .await;
        let pressed = cx.update(|cx: &mut App| {
            cx.update_window(window, |_, window, cx| {
                window.render_frame(cx);
                match window.try_find(button) {
                    Some(_) => {
                        window.click(button, cx);
                        true
                    }
                    None => false,
                }
            })
        });
        if let Ok(true) = pressed {
            return true;
        }
    }
    false
}
