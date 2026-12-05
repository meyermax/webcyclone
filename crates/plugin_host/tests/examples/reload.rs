//! PL-21, QA-2: the examples as drafts and frozen, with the watcher of the folder of the global plugins. An edit of
//! the source of a draft is its new behaviour without a restart; an edit of the source of a frozen example is not,
//! until it is unfrozen.

use super::*;

/// What `acme.hello` greets with in its `src/main.ts`, and an edit of it.
const WHOM: &str = "{ name: \"name\", value: name() },";
const LOUDER: &str = "{ name: \"name\", value: name().toUpperCase() },";
/// How `acme.todo` writes the text of a mark in its module `src/marks.ts`, and an edit of it.
const MARK_TEXT: &str =
    "marks.push({ path, line: index, character: found.index, word: found[0], text: rest });";
const MARK_LOUDER: &str = "marks.push({ path, line: index, character: found.index, word: found[0], text: rest.toUpperCase() });";

/// Replaces the first `from` in a file of a plugin; the test follows the code of the example.
fn edit(path: &Path, from: &str, to: &str) {
    let text = std::fs::read_to_string(path).unwrap();
    assert!(text.contains(from), "{} has no `{from}`", path.display());
    write(path, &text.replacen(from, to, 1));
}

impl World {
    /// Runs the command every few milliseconds until a notification says `start`; how long it took.
    fn run_until_greeted(&self, command: &str, start: &str) -> Duration {
        let started = Instant::now();
        loop {
            self.run(command)
                .unwrap_or_else(|error| panic!("{command}: {error}"));
            if self
                .notifications()
                .iter()
                .any(|text| text.starts_with(start))
            {
                return started.elapsed();
            }
            assert!(
                started.elapsed() < Duration::from_secs(30),
                "no notification `{start}…`: {:?}\n{:#?}",
                self.notifications(),
                self.plugins.statuses()
            );
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// What the notifications said, the latest first.
    fn history(&self) -> Vec<String> {
        let said = self.test.services.notifications.history("en").into_iter();
        said.map(|shown| shown.text).collect()
    }

    /// The labels of the list of `acme.todo`.
    fn todo_rows(&self) -> Vec<String> {
        let call = self.test.calls.list_items("acme.todo.list").unwrap();
        let items = wait(call).unwrap_or_else(|error| panic!("{error}"));
        let labels = items.into_iter().map(|item| match item.label {
            webcyclone_core::api::texts::Label::Data(text) => text,
            other => format!("{other:?}"),
        });
        labels.collect()
    }
}

/// PL-21, QA-2: the draft of the command example, woken; its source edited: the command that runs after the new
/// version has loaded greets the new way, without a restart, and the host counts one reload. The time from the
/// write to the first command with the new behaviour is printed; the threshold of the acceptance, 1 s, is checked in
/// the window by `crates/app/examples/plugin_examples`.
#[test]
fn pl21_qa2_an_edit_of_the_source_of_an_example_is_its_new_behaviour_without_a_restart() {
    let world = World::with(&["acme.hello"], &[]);
    world.run_until_greeted("acme.hello.greet", "Hello, world!");
    assert_eq!(world.status("acme.hello").unwrap().account.reloads, 0);

    edit(
        &world.folder("acme.hello").join("src/main.ts"),
        WHOM,
        LOUDER,
    );
    let took = world.run_until_greeted("acme.hello.greet", "Hello, WORLD!");
    println!(
        "acme.hello: from the write to the new behaviour {:.1} ms",
        took.as_secs_f64() * 1000.0
    );
    let status = world.status("acme.hello").unwrap();
    assert_eq!(status.account.reloads, 1, "{status:#?}");
    assert_eq!(status.problems, [], "{status:#?}");
}

/// PL-21, QA-2: an edit of a module that the entry imports (`src/marks.ts` of the list example) is the new behaviour
/// too: the list that is asked for after the reload has the new texts.
#[test]
fn pl21_qa2_an_edit_of_an_imported_module_of_an_example_is_its_new_behaviour() {
    let text = "// TODO: count the marks\n";
    let world = World::with(&["acme.todo"], &[("src/app.ts", text)]);
    world.run("acme.todo.refresh").unwrap();
    assert_eq!(world.todo_rows(), ["TODO: count the marks"]);

    edit(
        &world.folder("acme.todo").join("src/marks.ts"),
        MARK_TEXT,
        MARK_LOUDER,
    );
    world.wait_until("acme.todo", "reloaded", |status| {
        status.account.reloads == 1
    });
    world.run("acme.todo.refresh").unwrap();
    assert_eq!(world.todo_rows(), ["TODO: COUNT THE MARKS"]);
}

/// PL-21, QA-2: the command example frozen with the command of the host greets the same way after its source is
/// edited — the edit is seen (the draft differs) and not run; unfrozen, the edit runs.
#[test]
fn pl21_qa2_an_edit_of_the_source_of_a_frozen_example_waits_until_it_is_unfrozen() {
    let world = World::with(&["acme.hello"], &[]);
    world.run_until_greeted("acme.hello.greet", "Hello, world!");
    wait(world.plugins.freeze("acme.hello")).unwrap_or_else(|error| panic!("{error}"));
    let frozen = world.folder("acme.hello").join("frozen");
    assert!(frozen.join("frozen.toml").is_file());
    assert!(frozen.join("src/main.ts").is_file());
    world.run_until_greeted("acme.hello.greet", "Hello, world!");

    edit(
        &world.folder("acme.hello").join("src/main.ts"),
        WHOM,
        LOUDER,
    );
    world.wait_until(
        "acme.hello",
        "a frozen plugin whose draft differs",
        |status| status.frozen && status.draft_differs,
    );
    let before = world.history().len();
    world.run("acme.hello.greet").unwrap();
    let said = world.history();
    assert_eq!(said.len(), before + 1, "{said:?}");
    assert!(
        said[0].starts_with("Hello, world!"),
        "the snapshot answers: {said:?}"
    );

    wait(world.plugins.unfreeze("acme.hello")).unwrap_or_else(|error| panic!("{error}"));
    assert!(!frozen.exists());
    world.run_until_greeted("acme.hello.greet", "Hello, WORLD!");
}
