//! The debugger against an inspector that a test plays: its messages have the shapes of the ones of Node.js 26, written
//! down from the real one (docs/plans/stage-e/report-r-debug.md).

mod isolate;
mod node;
mod session;

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
};

use serde_json::{Value, json};

use super::{
    isolate::{Files, Isolate, News},
    *,
};

/// The root of the project of the tests.
const ROOT: &str = "/work";

/// The files of a test.
#[derive(Default)]
struct Written(HashMap<PathBuf, Vec<u8>>);

impl Written {
    fn with(mut self, path: &str, text: &str) -> Self {
        self.0.insert(path.into(), text.into());
        self
    }
}

impl Files for Written {
    fn read(&self, path: &Path) -> Option<Vec<u8>> {
        self.0.get(path).cloned()
    }

    fn is_there(&self, path: &Path) -> bool {
        self.0.contains_key(path)
    }
}

/// A frame of a stop: the function, the script, the line and the column.
type At<'a> = (&'a str, &'a str, u32, u32);

fn frames(frames: &[At<'_>]) -> Value {
    let frames = frames.iter().map(|(function, script, line, column)| {
        json!({
            "callFrameId": format!("frame of {function}"),
            "functionName": function,
            // Every function of the tests has a name of its own.
            "functionLocation": {"scriptId": script, "functionName": function},
            "location": {"scriptId": script, "lineNumber": line, "columnNumber": column},
            "url": "",
            "scopeChain": [
                {"type": "local", "name": function, "object": {"type": "object", "objectId": format!("locals of {function}")}},
                {"type": "global", "object": {"type": "object", "className": "global", "objectId": "globals"}},
            ],
            "this": {"type": "undefined"},
        })
    });
    frames.collect()
}

fn breakpoint(id: u64, file: &str, line: u32) -> Breakpoint {
    Breakpoint::new(id, file.into(), Spot::new(line, 0))
}

fn wanted(breakpoints: impl IntoIterator<Item = Breakpoint>) -> Wanted {
    Wanted {
        root: ROOT.into(),
        breakpoints: breakpoints.into_iter().collect(),
        ..Wanted::default()
    }
}
