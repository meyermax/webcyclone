//! What an agent of the control API did to a third-party plugin (AG-5, PL-15, review A of stage 5,
//! docs/decisions/0102): the question about the permissions of the plugin tells the person, who answers for it. One
//! file in the data directory next to the answers of the person, not in the folder of the plugin and not in the
//! configuration directory that an agent changes; written whole under a lock that other processes take too.
//!
//! A program of the same user may change the file as it may change the answers (the boundary of docs/decisions/0089):
//! a running process still says a mark it takes away, and the next start believes the file (docs/decisions/0108).

use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::Arc,
};

use crate::{
    api::errors::ApiError,
    error::ErrorCode,
    paths::{lock_for_writing, write_whole},
    writes::{self, Kind, Patience, Place, Written},
};

use super::grants::GrantPlace;

/// The name of the file in the data directory.
pub const AGENT_MARKS_FILE: &str = "plugins-of-agents.toml";

const FORMAT: i64 = 1;

const HEADER: &str = "# What agents of the control API did to third-party plugins: the questions about their \
                      permissions say so. WebCyclone writes this file.\n";

/// What agents did to one plugin in one place.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgentMark {
    pub id: String,
    pub place: GrantPlace,
    /// An agent made the plugin (`plugins.create`).
    pub created: bool,
    /// An agent changed its code — created it, committed its files, rolled them back to its own — after the person
    /// last answered for it: the clipboard and the secrets were taken back until they answer again (part 2 of finding 1
    /// of review A, docs/decisions/0102).
    pub code_changed: bool,
}

impl AgentMark {
    pub fn new(id: &str, place: GrantPlace) -> Self {
        Self {
            id: id.to_owned(),
            place,
            created: false,
            code_changed: false,
        }
    }
}

/// The file of the marks of the process.
#[derive(Clone, Debug)]
pub struct AgentMarksFile {
    file: PathBuf,
}

impl AgentMarksFile {
    /// `<data directory>/plugins-of-agents.toml`.
    pub fn new(file: PathBuf) -> Self {
        Self { file }
    }

    pub fn path(&self) -> &Path {
        &self.file
    }

    /// Every mark; no file: none. A file that is not the one WebCyclone writes says nothing. Reads the disk: not for
    /// the thread that draws (AR-4).
    pub fn read(&self) -> Vec<AgentMark> {
        let text = match fs::read_to_string(&self.file) {
            Ok(text) => text,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Vec::new(),
            Err(_) => return Vec::new(),
        };
        let Ok(table) = text.parse::<toml::Table>() else {
            return Vec::new();
        };
        if table.get("format").and_then(toml::Value::as_integer) != Some(FORMAT) {
            return Vec::new();
        }
        let plugins = table.get("plugin").and_then(toml::Value::as_array);
        plugins.into_iter().flatten().filter_map(mark_of).collect()
    }

    /// Changes the mark of one plugin under the lock other processes take too; the file is written whole. The end is
    /// every mark as the file has them then. A write the system refused this process is done again whole, after the
    /// earlier changes of the file (docs/decisions/0114).
    pub fn change(
        &self,
        id: &str,
        place: &GrantPlace,
        change: Arc<dyn Fn(&mut AgentMark) + Send + Sync>,
    ) -> Written<Vec<AgentMark>> {
        let (this, id, place) = (self.clone(), id.to_owned(), place.clone());
        writes::write(
            &self.file,
            Place::Data,
            Kind::Change,
            Patience::Again,
            None,
            move || this.change_now(&id, &place, &*change),
        )
    }

    /// One try of [`Self::change`].
    fn change_now(
        &self,
        id: &str,
        place: &GrantPlace,
        change: &dyn Fn(&mut AgentMark),
    ) -> io::Result<Vec<AgentMark>> {
        let lock = self.file.with_extension("toml.lock");
        let held = lock_for_writing(&lock)?;
        let mut marks = self.read();
        let index = marks
            .iter()
            .position(|mark| mark.id == id && mark.place == *place);
        let mut mark = match index {
            Some(index) => marks.remove(index),
            None => AgentMark::new(id, place.clone()),
        };
        change(&mut mark);
        marks.push(mark);
        marks.sort_by(|a, b| (&a.id, &a.place).cmp(&(&b.id, &b.place)));
        let partial = self
            .file
            .with_extension(format!("toml.{}", std::process::id()));
        let written = write_whole(&self.file, &partial, text_of(&marks).as_bytes());
        drop(held);
        written.map(|()| marks)
    }

    /// The end of [`Self::change`]: why the file was not written, and what to do (docs/decisions/0047, 0114).
    pub fn ended(&self, ended: io::Result<Vec<AgentMark>>) -> Result<Vec<AgentMark>, ApiError> {
        ended.map_err(|error| {
            ErrorCode::PermissionsUnreadable.error(
                format!("file {}", self.file.display()),
                format!("what an agent did to a plugin is not written: {error}; it holds until the application quits"),
                "a data directory that the application may write",
                super::grants::unwritten_fix(&error, "repeat what the agent did"),
            )
        })
    }
}

fn mark_of(plugin: &toml::Value) -> Option<AgentMark> {
    let id = plugin.get("id")?.as_str()?.to_owned();
    let place = GrantPlace::parse(plugin.get("place")?.as_str()?)?;
    let flag = |key: &str| {
        plugin
            .get(key)
            .and_then(toml::Value::as_bool)
            .unwrap_or_default()
    };
    Some(AgentMark {
        id,
        place,
        created: flag("created"),
        code_changed: flag("code-changed"),
    })
}

fn text_of(marks: &[AgentMark]) -> String {
    let mut document = toml::Table::new();
    document.insert("format".into(), toml::Value::Integer(FORMAT));
    let plugins = marks.iter().map(|mark| {
        let mut table = toml::Table::new();
        table.insert("id".into(), mark.id.clone().into());
        table.insert("place".into(), mark.place.key().into());
        if mark.created {
            table.insert("created".into(), true.into());
        }
        if mark.code_changed {
            table.insert("code-changed".into(), true.into());
        }
        toml::Value::Table(table)
    });
    document.insert("plugin".into(), toml::Value::Array(plugins.collect()));
    let body = toml::to_string(&document).unwrap_or_default();
    format!("{HEADER}\n{body}")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// AG-5 (docs/decisions/0102): a mark is kept for a plugin in a place, read back by another process, and a file
    /// that is not WebCyclone's says nothing.
    #[test]
    fn ag5_a_mark_of_an_agent_is_kept_by_plugin_and_place() {
        let directory = tempfile::tempdir().unwrap();
        let file = AgentMarksFile::new(directory.path().join(AGENT_MARKS_FILE));
        assert_eq!(file.read(), []);
        let project = GrantPlace::Project("/projects/one".into());
        let change = |change: fn(&mut AgentMark)| {
            Arc::new(change) as Arc<dyn Fn(&mut AgentMark) + Send + Sync>
        };
        crate::testing::wait(file.change(
            "acme.one",
            &GrantPlace::Global,
            change(|mark| {
                mark.created = true;
                mark.code_changed = true;
            }),
        ))
        .unwrap();
        crate::testing::wait(file.change("acme.one", &project, change(|_| {}))).unwrap();
        let other = AgentMarksFile::new(directory.path().join(AGENT_MARKS_FILE));
        let marks = other.read();
        assert_eq!(
            marks,
            [
                AgentMark {
                    created: true,
                    code_changed: true,
                    ..AgentMark::new("acme.one", GrantPlace::Global)
                },
                AgentMark::new("acme.one", project),
            ]
        );
        fs::write(other.path(), "plugin = 5\n").unwrap();
        assert_eq!(other.read(), []);
    }
}
