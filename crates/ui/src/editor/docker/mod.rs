//! Docker (R31, R30, docs/decisions/0205): a Dockerfile is code with completion, checks and Structure ([`language`]), and a
//! mark that builds its image. The plugin `docker` ([`plugin`]) does it with the program `docker` of the person ([`cli`]);
//! what a file says is in `webcyclone_core::docker`.

pub mod cli;
pub mod follow;
pub mod language;
pub mod plugin;
#[cfg(test)]
mod tests;
pub mod things;

use rune::Tx;
use rust_i18n::t;
use webcyclone_core::{
    api::{commands::Argument, icons::ActionIcon},
    docker::{self, Dockerfile, State as Of, is_compose, parse},
};

use super::{
    Editor, Tab,
    code_view::menu::{self, Act, Item, Line, Menu, Place},
    run_marks::{Mark, Press, lines_of},
};
use crate::window::State;

/// A longer file is a text without marks and checks.
const LONGEST: usize = 1024 * 1024;

pub fn mark_key(offset: usize) -> String {
    format!("docker-build-{offset}")
}

pub fn service_key(offset: usize) -> String {
    format!("docker-service-{offset}")
}

/// What an item of the menu of a service runs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Choice {
    command: &'static str,
    /// The name of its argument and what it is.
    argument: (&'static str, String),
    service: Option<String>,
}

/// What the part keeps for the window.
#[derive(Default)]
pub struct InWindow {
    /// A file of Compose was in front: the state of its services is followed from then on.
    looks: bool,
    /// What Docker said last when the marks were drawn.
    version: u32,
}

/// What it keeps for the tab of a document.
#[derive(Default)]
pub struct InTab {
    /// The marks of a version of the text; `None`: it is no file of Docker.
    marks: Option<(u32, Vec<Mark>)>,
}

/// The text of a tab is another one, or was read for the first time.
pub fn read(editor: &mut Editor, id: u64) {
    let Some(tab) = editor.tab_mut(id) else {
        return;
    };
    let text = &tab.snapshot;
    let marks = match text.len() <= LONGEST {
        true if tab.language == language::DOCKERFILE => Some(marks_of(text, &parse(text))),
        true if is_compose(&tab.name) => Some(marks_of_services(text)),
        _ => None,
    };
    tab.parts.docker.marks = marks.map(|marks| (tab.version, marks));
}

/// The start of a frame: the state of the services is wanted once a file of Compose is in front of a project that a person
/// trusts.
pub fn poll(s: &mut State) -> bool {
    let is_wanted =
        !s.editor.parts.docker.looks && s.editor.front().is_some_and(|tab| is_compose(&tab.name));
    if let Some(project) = s.project.as_ref().filter(|_| is_wanted)
        && project.trust.is_trusted()
    {
        s.editor.parts.docker.looks = true;
        project.docker.look_for(&s.bell);
    }
    if !s.editor.parts.docker.looks {
        return false;
    }
    // The marks have the state of their services.
    let version = s
        .project
        .as_ref()
        .map(|project| project.docker.lock().version);
    let version = version.unwrap_or_default();
    std::mem::replace(&mut s.editor.parts.docker.version, version) != version
}

/// One for all the services and one for each.
fn marks_of_services(text: &str) -> Vec<Mark> {
    let file = docker::services(text);
    let all = file.all.iter().map(|range| (range.start, None));
    let each = file.services.iter();
    let each = each.map(|service| (service.range.start, Some(service.name.as_str())));
    let starts: Vec<(usize, Option<&str>)> = all.chain(each).collect();
    let lines = lines_of(text, starts.iter().map(|(start, _)| *start));
    let marks = starts.iter().zip(lines).map(|((start, name), line)| Mark {
        key: service_key(*start),
        line,
        title: match name {
            Some(name) => t!("editor.docker.start_service", name = name).into_owned(),
            None => t!("editor.docker.start_services").into_owned(),
        },
        press: Press::Service(*start),
    });
    marks.collect()
}

/// The service of a mark, as the file says it now; `None`: the mark is the one of all of them.
fn service_at(tab: &Tab, start: usize) -> Option<String> {
    let mut services = docker::services(&tab.snapshot).services.into_iter();
    let found = services.find(|service| service.range.start == start);
    found.map(|service| service.name)
}

/// What the mark of a service says while it runs: another picture and other words.
pub fn running(s: &State, tab: &Tab, mark: &Mark) -> Option<(ActionIcon, String)> {
    let Press::Service(_) = mark.press else {
        return None;
    };
    // The name is what the mark is about: the text of a frame is not read for it.
    let name = tab.snapshot[mark_start(mark)..]
        .split([':', '"', '\'', '\n'])
        .next()?;
    let file = tab.file.to_string_lossy();
    let known = s.project.as_ref()?.docker.lock();
    let own = known.things.of_service(&file, name);
    let container = own.max_by_key(|container| container.state == Of::Running)?;
    let title = t!(
        "editor.docker.service_is",
        name = name,
        status = container.status
    );
    let icon = match container.state {
        Of::Running => ActionIcon::Refresh,
        Of::Paused => ActionIcon::Sleeping,
        Of::Restarting => ActionIcon::Refresh,
        Of::Stopped => ActionIcon::Run,
    };
    Some((icon, title.into_owned()))
}

fn mark_start(mark: &Mark) -> usize {
    match mark.press {
        Press::Service(start) | Press::Build(start) | Press::Send(start) => start,
    }
}

/// A press of the mark of a service: it starts, or, when it runs already, a menu says what can be done with it.
pub fn press_service(s: &mut State, start: usize, tx: &mut Tx) {
    let (Some(project), Some(tab)) = (&s.project, s.editor.front()) else {
        return;
    };
    let file = tab.file.to_string_lossy().into_owned();
    let service = service_at(tab, start);
    let container = service.as_ref().and_then(|service| {
        let known = project.docker.lock();
        let mut own = known.things.of_service(&file, service);
        own.find(|container| container.state == Of::Running)
            .cloned()
    });
    let up = Choice {
        command: plugin::COMPOSE_UP,
        argument: (plugin::FILE, file),
        service,
    };
    let Some(container) = container else {
        return choose(s, up);
    };
    let id = things::Thing::Container(container.id).id();
    let item = |title: std::borrow::Cow<'static, str>, act: Choice| {
        Line::Item(Item {
            title: title.into_owned(),
            is_checked: false,
            act: Act::Docker(act),
        })
    };
    let of_the_container = |command| Choice {
        command,
        argument: (plugin::ELEMENT, id.clone()),
        service: None,
    };
    let mut lines = vec![
        item(t!("editor.docker.commands.compose_up"), up),
        item(
            t!("editor.docker.commands.restart"),
            of_the_container(plugin::RESTART),
        ),
        item(
            t!("editor.docker.commands.stop"),
            of_the_container(plugin::STOP),
        ),
        Line::Separator,
        item(
            t!("editor.docker.commands.show_log"),
            of_the_container(plugin::SHOW_LOG),
        ),
        item(
            t!("editor.docker.commands.open_terminal"),
            of_the_container(plugin::OPEN_TERMINAL),
        ),
    ];
    if !container.ports.is_empty() {
        lines.push(item(
            t!("editor.docker.commands.open_in_browser"),
            of_the_container(plugin::OPEN_IN_BROWSER),
        ));
    }
    let menu = Menu::new(Place::Under(service_key(start)), lines);
    menu::open_over_the_window(s, menu, tx);
}

/// Runs what a person chose for a service.
pub fn choose(s: &State, choice: Choice) {
    let Some(project) = &s.project else {
        return;
    };
    let (name, value) = choice.argument;
    let mut args = vec![Argument::new(name, value)];
    args.extend(
        choice
            .service
            .map(|service| Argument::new(plugin::SERVICE, service)),
    );
    let done = project
        .runner
        .execute_by_person(choice.command.into(), args);
    if let Err(error) = done {
        project.messages.command_failed(error);
    }
}

/// The first `FROM` builds the image, another one with a name its stage.
fn marks_of(text: &str, file: &Dockerfile) -> Vec<Mark> {
    let stages = file.stages.iter().enumerate();
    let stages = stages.filter(|(number, stage)| *number == 0 || stage.name.is_some());
    let starts: Vec<(usize, Option<&str>)> = stages
        .map(|(number, stage)| {
            let name = stage.name.clone().filter(|_| number > 0);
            let start = file.instructions[stage.from].keyword.start;
            (start, name.map(|name| &text[name]))
        })
        .collect();
    let lines = lines_of(text, starts.iter().map(|(start, _)| *start));
    let marks = starts.iter().zip(lines).map(|((start, name), line)| Mark {
        key: mark_key(*start),
        line,
        title: match name {
            Some(name) => t!("editor.docker.build_stage", name = name).into_owned(),
            None => t!("editor.docker.build").into_owned(),
        },
        press: Press::Build(*start),
    });
    marks.collect()
}

/// The marks of the text as it is now; `None`: it is no file of Docker.
pub fn run_marks(tab: &Tab) -> Option<&[Mark]> {
    let (version, marks) = tab.parts.docker.marks.as_ref()?;
    Some(match *version == tab.version {
        true => marks,
        false => &[],
    })
}

/// A press of a mark: the plugin builds the image of the file in front.
pub fn build(s: &State, start: usize) {
    let (Some(project), Some(tab)) = (&s.project, s.editor.front()) else {
        return;
    };
    let file = parse(&tab.snapshot);
    let mut stages = file.stages.iter();
    let stage = stages.position(|stage| file.instructions[stage.from].keyword.start == start);
    let name = stage.filter(|number| *number > 0);
    let name = name.and_then(|number| file.stages[number].name.clone());
    let mut args = vec![Argument::new(plugin::FILE, tab.name.as_str())];
    args.extend(name.map(|name| Argument::new(plugin::STAGE, &tab.snapshot[name])));
    let done = project
        .runner
        .execute_by_person(plugin::BUILD_IMAGE.into(), args);
    if let Err(error) = done {
        project.messages.command_failed(error);
    }
}
