//! Docker (R31, R30, docs/decisions/0205): a Dockerfile is code with completion, checks and Structure ([`language`]), and a
//! mark that builds its image. The plugin `docker` ([`plugin`]) does it with the program `docker` of the person ([`cli`]);
//! what a file says is in `webcyclone_core::docker`.

pub mod cli;
pub mod language;
pub mod plugin;
#[cfg(test)]
mod tests;

use rust_i18n::t;
use webcyclone_core::{
    api::commands::Argument,
    docker::{Dockerfile, parse},
};

use super::{
    Editor, Tab,
    run_marks::{Mark, Press, lines_of},
};
use crate::window::State;

/// A longer file is a text without marks and checks.
const LONGEST: usize = 1024 * 1024;

pub fn mark_key(offset: usize) -> String {
    format!("docker-build-{offset}")
}

/// What the part keeps for the tab of a document.
#[derive(Default)]
pub struct InTab {
    /// The marks of a version of the text; `None`: it is no Dockerfile.
    marks: Option<(u32, Vec<Mark>)>,
}

/// The text of a tab is another one, or was read for the first time.
pub fn read(editor: &mut Editor, id: u64) {
    let Some(tab) = editor.tab_mut(id) else {
        return;
    };
    let is_one = tab.language == language::DOCKERFILE && tab.snapshot.len() <= LONGEST;
    let marks = is_one.then(|| marks_of(&tab.snapshot, &parse(&tab.snapshot)));
    tab.parts.docker.marks = marks.map(|marks| (tab.version, marks));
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

/// The marks of the text as it is now; `None`: it is no Dockerfile.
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
