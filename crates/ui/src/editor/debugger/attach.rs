//! Attach to Process (R12, RN-61, RN-62, RN-64, docs/decisions/0203): the list of the programs of this computer that let a
//! debugger in, and what a person types when theirs is not among them.

use std::path::PathBuf;

use rust_i18n::t;
use webcyclone_core::{
    api::{
        commands::Argument,
        errors::ApiError,
        icons::{ActionIcon, Icon},
        pick_lists::PickItem,
        search::CommandTarget,
        texts::{Label, Message},
    },
    debugger::{attach, socket::Address},
};

use super::{
    plugin::{ANOTHER_PORT, ATTACH_TO, PORT_FIELD, Parts, TEXT},
    wanted,
};
use crate::{bell::Bell, project::Project};

/// Where a person attaches: a port of this computer, and where the project is for the program, when it sees other files.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Target {
    port: u16,
    root: Option<PathBuf>,
}

/// `9229`, `localhost:9229`, `9229 /app`, or the address that Node.js writes at its start.
fn target(typed: &str) -> Option<Target> {
    let typed = typed.trim();
    if typed.starts_with("ws://") {
        // A container says that it listens at every address of its own.
        let here = typed.replacen("ws://0.0.0.0:", "ws://127.0.0.1:", 1);
        let port = Address::parse(&here)?.port();
        return Some(Target { port, root: None });
    }
    let (place, root) = match typed.split_once(char::is_whitespace) {
        Some((place, root)) => (place, Some(PathBuf::from(root.trim()))),
        None => (typed, None),
    };
    let port = match place.rsplit_once(':') {
        Some(("localhost" | "127.0.0.1" | "[::1]" | "", port)) => port,
        Some(_) => return None,
        None => place,
    };
    let port = port.parse().ok().filter(|port| *port != 0)?;
    // The path of another file system may be of another system too; here only `/app` is known.
    let is_whole = root.as_ref().is_none_or(|root| root.is_absolute());
    is_whole.then_some(Target { port, root })
}

/// The items of the list.
pub(super) async fn items() -> Vec<PickItem> {
    let run = |command: &str, text: Option<String>| CommandTarget {
        command: command.to_owned(),
        arguments: text
            .map(|text| Argument::new(TEXT, text))
            .into_iter()
            .collect(),
    };
    let found = attach::found().await.into_iter();
    let found = found.map(|program| {
        let path = program
            .program
            .map(|path| path.to_string_lossy().into_owned());
        let port = t!("editor.debugger.at_port", port = program.port).into_owned();
        PickItem {
            label: Label::Data(program.title),
            detail: Some(match path {
                Some(path) => format!("{port}, {path}"),
                None => port,
            }),
            icon: Some(Icon::Action(ActionIcon::Run)),
            group_key: None,
            pinned: false,
            command: run(ATTACH_TO, Some(program.port.to_string())),
        }
    });
    let another = PickItem {
        label: Label::Message(Message::new("editor.debugger.commands.another_port")),
        detail: None,
        icon: None,
        group_key: None,
        pinned: true,
        command: run(ANOTHER_PORT, None),
    };
    std::iter::once(another).chain(found).collect()
}

/// The field for a port; after something that is none, with it and why.
pub(super) fn ask(parts: &Parts, wrong: Option<&str>) -> Result<(), ApiError> {
    let now = wrong.map_or_else(|| attach::PORT.to_string(), str::to_owned);
    let error = wrong.map(|_| Message::new("editor.debugger.no_port"));
    parts
        .host
        .dialogs
        .ask_text(PORT_FIELD.into(), now, error, Vec::new())
}

/// Attaches to the program that a person named. Nothing of the project runs for it, but what its breakpoints write and its
/// watches ask for does, in the program, so a project that is not trusted has no debugger (SEC-2).
pub(super) fn attach_to(project: &Project, bell: &Bell, typed: &str) -> Result<(), ApiError> {
    let parts = &project.debugger;
    let Some(Target { port, root }) = target(typed) else {
        return ask(parts, Some(typed));
    };
    let refused = |code: &str, message: String, expected: &str, fix: &str| ApiError {
        code: code.into(),
        place: format!("port {port}"),
        message,
        expected: expected.into(),
        fix: fix.into(),
        source: None,
    };
    if !project.trust.is_trusted() {
        return Err(refused(
            "debugger.not-trusted",
            "the project is not trusted, so nothing is debugged in it".into(),
            "a project that the person trusts",
            "ask the person to trust the project",
        ));
    }
    let wanted = wanted(parts, &project.settings);
    let attached = parts.runs.attach(port, root, wanted, bell);
    attached.map_err(|error| {
        refused(
            "debugger.cannot-start",
            format!("the debugger has no thread of its own: {error}"),
            "a system that starts another thread",
            "close some programs, then attach again",
        )
    })?;
    parts
        .host
        .tool_windows
        .show(super::plugin::WINDOW.into(), false)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// R12: what a person types, and what Node.js writes at its start. Another computer is reached through `ssh -L`.
    #[test]
    fn r12_where_a_person_attaches() {
        let at = |port: u16, root: Option<&str>| {
            Some(Target {
                port,
                root: root.map(PathBuf::from),
            })
        };
        assert_eq!(target(" 9229 "), at(9229, None));
        assert_eq!(target("localhost:9230"), at(9230, None));
        assert_eq!(target(":9230"), at(9230, None));
        assert_eq!(target("9229 /app"), at(9229, Some("/app")));
        assert_eq!(
            target("127.0.0.1:1  /srv/my api "),
            at(1, Some("/srv/my api"))
        );
        assert_eq!(target("ws://127.0.0.1:9229/04e8-6a"), at(9229, None));
        assert_eq!(target("ws://0.0.0.0:9229/04e8-6a"), at(9229, None));
        for wrong in [
            "",
            "0",
            "port",
            "99999",
            "example.com:9229",
            "9229 app",
            "ws://example.com:1/a",
        ] {
            assert_eq!(target(wrong), None, "{wrong}");
        }
    }
}
