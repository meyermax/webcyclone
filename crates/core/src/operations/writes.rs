//! The writes the system refused that wait for their next try (`core::writes`, docs/decisions/0114) are operations of
//! the process (UI-10, docs/decisions/0115): one a file, "Waiting to write" its name, with how many times it was tried.
//! It ends when the file is written or its tries end — the card of the refusal says then what happened. The store of the
//! writes says when they change; nothing runs between two changes.

use std::{collections::BTreeMap, path::PathBuf, sync::Arc};

use super::{CoreText, Operation, OperationText, Operations};
use crate::runtime::Runtime;

/// Shows the writes that wait in `operations`, as operations of the process, from now on: a task of `runtime` follows
/// them as long as the process lives.
pub fn show_waiting_writes(operations: &Operations, runtime: &Arc<dyn Runtime>) {
    let operations = operations.of_process();
    let mut updates = crate::writes::subscribe_waiting();
    let mut shown = BTreeMap::new();
    follow(&operations, &mut shown);
    runtime.spawn(Box::pin(async move {
        while updates.next().await.is_some() {
            follow(&operations, &mut shown);
        }
    }));
}

/// The operations as the writes that wait are now.
fn follow(operations: &Operations, shown: &mut BTreeMap<PathBuf, Operation>) {
    let mut now: BTreeMap<PathBuf, u32> = BTreeMap::new();
    for waiting in crate::writes::waiting() {
        let tries = now.entry(waiting.file).or_default();
        *tries = (*tries).max(waiting.tries);
    }
    // Written, or its tries ended: the operation ends.
    shown.retain(|file, _| now.contains_key(file));
    for (file, tries) in now {
        let operation = shown.entry(file.clone()).or_insert_with(|| {
            let name = file.file_name().map_or_else(
                || file.to_string_lossy().into_owned(),
                |name| name.to_string_lossy().into_owned(),
            );
            operations.begin(OperationText::Core(CoreText::WaitingToWrite { file: name }))
        });
        let detail = OperationText::Core(CoreText::Tries { count: tries });
        operation.report(Some(detail), None);
    }
}

#[cfg(test)]
mod tests {
    use std::{fs, path::Path};

    use super::*;
    use crate::{
        operations::{SHOWN_AFTER, SHOWN_AT_LEAST, ShownText, TOLD_EVERY},
        paths::write_whole,
        testing::ManualRuntime,
        writes::{self, FIRST_PAUSE, Kind, Patience, Place, refuse_times},
    };

    /// UI-10, REL-1: a write that waits for its next try is shown in every window, under the name of its file and with
    /// its tries, and goes when the file is written.
    #[test]
    fn ui10_rel1_a_write_that_waits_is_an_operation_of_the_process() {
        let runtime = ManualRuntime::new();
        writes::begin(runtime.clone());
        let operations = Operations::new(runtime.clone());
        show_waiting_writes(
            &operations.of_project(Path::new("/project")),
            &(runtime.clone() as Arc<dyn Runtime>),
        );
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path().join("data");
        fs::create_dir_all(&data).unwrap();
        let file = data.join("trusted-projects.toml");
        // 1 is EPERM, "Operation not permitted".
        let _refusal = refuse_times(&data, 1, 1);
        let writing = file.clone();
        let mut written = writes::write(
            &file,
            Place::Data,
            Kind::Whole,
            Patience::Again,
            None,
            move || {
                write_whole(
                    &writing,
                    &writing.with_extension("partial"),
                    b"projects = []\n",
                )
            },
        );
        assert!(written.now().is_none(), "it waits");
        runtime.advance(SHOWN_AFTER + TOLD_EVERY);
        let shown = operations.shown("en", None);
        assert_eq!(shown.len(), 1, "an operation of the process: {shown:?}");
        assert_eq!(
            shown[0].title,
            ShownText::Core(CoreText::WaitingToWrite {
                file: "trusted-projects.toml".into()
            })
        );
        assert_eq!(
            shown[0].detail,
            Some(ShownText::Core(CoreText::Tries { count: 1 }))
        );
        assert!(
            !shown[0].can_stop,
            "the card of the refusal decides, not the indicator"
        );
        runtime.advance(FIRST_PAUSE);
        written.now().expect("ended").expect("written");
        runtime.advance(SHOWN_AT_LEAST + TOLD_EVERY);
        assert_eq!(operations.shown("en", None), Vec::new(), "written: it goes");
        assert_eq!(operations.running(), 0);
    }
}
