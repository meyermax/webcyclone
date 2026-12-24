//! The search in the project with the plugin `search` (the tasks N9 and after it of docs/plans/stage-e, the decision
//! 0182): the window Find in Files, the tool window Find that takes its lines, the code beside them. The tests of
//! `gpui-final` they carry over: `crates/app/tests/application/find_in_files.rs`.
//!
//! What comes in parts and what is cancelled is tested with a source of the test in `crates/ui/src/find_in_files`.

#![cfg(feature = "builtin-search")]

mod beside;
mod history;
mod kept;
mod looked_over;
mod replace;
#[path = "../support/mod.rs"]
mod support;
mod tabs;
mod window;
mod within;

use rune::Runtime;
use webcyclone_ui::{
    State,
    find_in_files::{self, FindInFiles, live::place_of},
    testing::{TestProject, focused, headless, press_keys, settle, until_open, wait_until},
};

/// The files of the tests.
const FILES: [(&str, &str); 5] = [
    (
        "src/main.ts",
        "import { menu } from './components/MainMenu';\nmenu(); // needle\n",
    ),
    (
        "src/components/MainMenu.tsx",
        "export const MainMenu = () => null;\nexport function menu() { return 'needle'; }\n",
    ),
    (
        "docs/guide.md",
        "# Guide\n\nA NEEDLE in the guide.\nneedle again\n",
    ),
    (".gitignore", "build/\n"),
    ("build/main.js", "needle\n"),
];

/// The lines of `needle` in them, in the order of their paths.
const NEEDLES: [&str; 5] = [
    "docs/guide.md:3 A NEEDLE in the guide.",
    "docs/guide.md:4 needle again",
    "src/components/MainMenu.tsx:2 export function menu() { return 'needle'; }",
    "src/long.ts:251 const line250 = 'needle';",
    "src/main.ts:2 menu(); // needle",
];

fn project() -> TestProject {
    let long: String = (0..500)
        .map(|line| match line {
            250 => "const line250 = 'needle';\n".to_owned(),
            line => format!("const line{line} = {line};\n"),
        })
        .collect();
    let mut project = support::project().file("src/long.ts", &long);
    for (path, text) in FILES {
        project = project.file(path, text);
    }
    project
}

/// A window of a project and Find in Files in it.
struct Window {
    project: TestProject,
    rt: Runtime<State>,
}

fn window() -> Window {
    window_of(project())
}

fn window_of(project: TestProject) -> Window {
    let mut rt = headless(State::opening(project.startup(), None), false);
    until_open(&mut rt);
    settle(&mut rt, 2);
    Window { project, rt }
}

/// Find in Files looking for a text, with what it found.
fn searching(query: &str) -> Window {
    let mut window = window();
    window.open();
    window.write(query);
    window
}

impl Window {
    fn dialog(&self) -> &FindInFiles {
        &self.rt.state.find_in_files
    }

    /// ⇧⌘F.
    fn open(&mut self) {
        press_keys(&mut self.rt, "cmd-shift-f");
        settle(&mut self.rt, 2);
        assert!(self.dialog().is_open);
        self.ended();
    }

    fn focused(&mut self) -> Option<String> {
        focused(&mut self.rt)
    }

    /// Puts a text into the field with the focus, in place of what is selected there, and waits for the end of the
    /// search.
    fn write(&mut self, text: &str) {
        self.rt.paste(text.to_owned());
        self.ended();
    }

    /// Presses keys and waits for the end of the search.
    fn press(&mut self, keys: &str) {
        press_keys(&mut self.rt, keys);
        self.ended();
    }

    fn click(&mut self, key: &str) {
        webcyclone_ui::testing::click(&mut self.rt, key);
        self.ended();
    }

    /// The search of the window came to its end, and the code of the chosen line is there.
    fn ended(&mut self) {
        settle(&mut self.rt, 1);
        wait_until(&mut self.rt, "the end of the search", |s| {
            let dialog = &s.find_in_files;
            let place = dialog.preview().wanted();
            let shown = dialog.preview().place();
            let is_shown = place.map(|place| (&*place.path, place.range.start.line as usize));
            !dialog.is_open || dialog.live().has_ended() && shown == is_shown
        });
        settle(&mut self.rt, 1);
    }

    /// The lines that were found: `docs/guide.md:4 needle again`.
    fn lines(&self) -> Vec<String> {
        let lines = self.dialog().live().shown().lines.iter();
        let lines = lines.map(|line| {
            let place = place_of(line).expect("a place");
            let (path, number) = (&place.path, place.range.start.line + 1);
            format!("{path}:{number} {}", line.label.trim())
        });
        lines.collect()
    }

    /// What a screen reader reads of an element: its name or its text.
    fn says(&self, key: &str) -> Option<String> {
        let node = webcyclone_ui::testing::element_text(&self.rt, key)?;
        let node: serde_json::Value = serde_json::from_str(&node).unwrap();
        let name = node["name"].as_str().or(node["value"].as_str());
        Some(name.unwrap_or_default().to_owned())
    }

    fn rect(&self, key: &str) -> [f32; 4] {
        webcyclone_ui::testing::rect(&self.rt, key)
    }

    fn status(&self) -> String {
        self.says(find_in_files::STATUS).unwrap_or_default()
    }

    /// The rows of a tool window without their indentation.
    fn rows(&self, id: &str) -> Vec<String> {
        let rows = self.rt.state.tool_windows.rows(id).into_iter();
        rows.map(|row| row.trim().to_owned()).collect()
    }

    /// Runs a command as a person does with Find Action.
    fn execute(&mut self, command: &str, arguments: Vec<webcyclone_core::api::commands::Argument>) {
        let project = self.rt.state.project.as_ref().expect("a project");
        let run = project.runner.execute_by_person(command.into(), arguments);
        run.unwrap_or_else(|error| panic!("{command}: {error}"));
        settle(&mut self.rt, 2);
    }
}
