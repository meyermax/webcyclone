//! What a person allowed is for the code they saw (SEC-1, PL-14, PL-15, docs/decisions/0214): a plugin of the tests whose
//! folder changes after the answer, `tests/fixtures/acme.shifty`, tries to keep what it was allowed — with a manifest that
//! cannot be read or is refused, with a program that is swapped before anybody looks, with an answer about less than it has.

use webcyclone_core::{GrantPlace, Permission, api::manifest::Permissions};

use super::*;

const ID: &str = "acme.shifty";
const SERVE: &str = "bin/acme-serve";
const REFUSED: &str = "caught permissions.not-granted";

fn copy_folder(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap().map(Result::unwrap) {
        let target = to.join(entry.file_name());
        match entry.file_type().unwrap().is_dir() {
            true => copy_folder(&entry.path(), &target),
            false => write(&target, &std::fs::read_to_string(entry.path()).unwrap()),
        }
    }
}

/// The world with the plugin, which waits for an answer. `watches`: the system tells of its folder; without it only
/// [`Shifty::look`] does.
struct Shifty(World);

impl Shifty {
    fn new(watches: bool) -> Self {
        let world = World::with(Options {
            person: true,
            watches_the_folder: watches,
            before: Box::new(|global, _| {
                let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
                copy_folder(&fixture.join(ID), &global.join(ID));
            }),
            ..Options::default()
        });
        write(&world.project.path().join("notes.txt"), "a note\n");
        world.test.documents.add_file("notes.txt", "a note\n");
        world.wait_for(ID, Origin::Global, |state| {
            *state == PluginState::WaitsForPermissions
        });
        world.plugins.first_frame();
        Self(world)
    }

    /// The person allows everything the plugin asks for now; `follows`: for its later code too.
    fn allow(&self, follows: bool) {
        let (requested, code) = self.asked();
        let all = Permission::all(&requested);
        let answers = self.0.process.answers();
        answers
            .answer(ID, &GrantPlace::Global, &requested, &all, &code, follows)
            .unwrap();
        eventually(|| self.granted() == all.iter().map(ToString::to_string).collect::<Vec<_>>());
    }

    /// What the question about the plugin shows.
    fn asked(&self) -> (Permissions, String) {
        let status = self.0.status(ID, Origin::Global).unwrap();
        (status.requested.unwrap(), status.code.unwrap())
    }

    fn granted(&self) -> Vec<String> {
        let status = self.0.status(ID, Origin::Global).unwrap();
        let granted = Permission::all(&status.granted.unwrap_or_default());
        granted.iter().map(ToString::to_string).collect()
    }

    fn is_asked_about(&self) -> bool {
        let status = self.0.status(ID, Origin::Global).unwrap();
        status.asking.is_some()
    }

    fn has_problems(&self) -> bool {
        let status = self.0.status(ID, Origin::Global).unwrap();
        !status.problems.is_empty()
    }

    fn file(&self, path: &str) -> PathBuf {
        self.0.global().join(ID).join(path)
    }

    fn change(&self, path: &str, from: &str, to: &str) {
        let text = std::fs::read_to_string(self.file(path)).unwrap();
        assert!(text.contains(from), "{from} in {path}");
        write(&self.file(path), &text.replace(from, to));
    }

    /// The program of its server is another one: `exit 1` instead of `exit 0`.
    fn swap_the_program(&self) {
        self.change(SERVE, "exit 0", "exit 1");
    }

    /// The host looks at the folder.
    fn look(&self) {
        self.0.process.saw(&self.file("plugin.toml"));
    }

    fn may_run(&self) -> bool {
        self.0.test.registry.may_run(ID, SERVE).is_ok()
    }

    /// Whether the client of its server would start the program: it asks for the folder, then for the right
    /// (`described_program` of the plugin `lsp`).
    fn starts(&self) -> bool {
        let folder = self.0.plugins.program_folders()(ID);
        folder.is_some() && self.may_run()
    }

    fn reads(&self) -> String {
        self.0.run("acme.shifty.go").unwrap();
        let log = self.0.log();
        let line = log
            .iter()
            .find_map(|line| line.strip_prefix("refresh file: "));
        line.unwrap_or_else(|| panic!("{log:?}")).to_owned()
    }
}

/// SEC-1, PL-14: a manifest that cannot be read leaves the plugin with the one before, and other code beside it has nothing
/// of what was allowed; the code before it, back, has it again.
#[test]
fn s7_sec1_a_manifest_that_is_not_read_gives_other_code_nothing() {
    let plugin = Shifty::new(false);
    plugin.allow(false);
    assert!(plugin.starts());
    assert_eq!(plugin.reads(), "read a note");

    plugin.swap_the_program();
    plugin.change("plugin.toml", "[permissions]", "[permissions");
    plugin.look();
    eventually(|| plugin.has_problems());
    assert!(plugin.0.registered(ID), "the manifest before works on");
    assert!(
        !plugin.may_run(),
        "nobody was asked about the program that is there now"
    );
    assert_eq!(plugin.granted(), [""; 0], "the window says it");
    assert_eq!(plugin.reads(), REFUSED);

    plugin.change(SERVE, "exit 1", "exit 0");
    plugin.change("plugin.toml", "[permissions", "[permissions]");
    plugin.look();
    eventually(|| plugin.starts());
    assert!(!plugin.is_asked_about(), "it is the code they allowed");
}

/// SEC-1, PL-14: the same for a manifest that is read and that the registry refuses.
#[test]
fn s7_sec1_a_manifest_that_is_refused_gives_other_code_nothing() {
    let plugin = Shifty::new(false);
    plugin.allow(false);
    assert!(plugin.starts());

    plugin.swap_the_program();
    plugin.change("plugin.toml", "\"0.4.0\"", "\"99.0.0\"");
    plugin.look();
    eventually(|| plugin.has_problems() && plugin.is_asked_about());
    assert!(plugin.0.registered(ID), "the manifest before works on");
    assert!(!plugin.may_run(), "the question is not answered yet");
    assert_eq!(plugin.granted(), [""; 0]);
}

/// PL-15: a person who writes the plugin does not lose what they allowed while its manifest is half written.
#[test]
fn s7_pl15_a_half_written_manifest_keeps_what_later_code_was_allowed() {
    let plugin = Shifty::new(false);
    plugin.allow(true);
    for (from, to) in [
        ("\"0.4.0\"", "\"99.0.0\""),
        ("[permissions]", "[permissions"),
    ] {
        plugin.swap_the_program();
        plugin.change("plugin.toml", from, to);
        plugin.look();
        eventually(|| plugin.has_problems());
        assert!(plugin.starts());
        plugin.change("plugin.toml", to, from);
        plugin.change(SERVE, "exit 1", "exit 0");
        plugin.look();
        eventually(|| !plugin.has_problems());
    }
    assert_eq!(plugin.reads(), "read a note");
}

/// SEC-1, PL-11: the program of a server is the one a person allowed also at the moment it starts: swapped before anybody
/// looked at the folder, it does not run, and the person is asked about it.
#[test]
fn s7_sec1_a_program_that_was_swapped_does_not_start() {
    let plugin = Shifty::new(false);
    plugin.allow(false);
    assert!(plugin.starts());
    plugin.swap_the_program();
    assert!(!plugin.starts());
    // The look comes by itself: nothing else says that the folder changed.
    eventually(|| plugin.is_asked_about());
    plugin.allow(false);
    assert!(plugin.starts());
}

/// PL-15, PL-14: "Don't Allow" gives nothing, whatever the code before was allowed: a plugin that might write the files asks,
/// changed, only to read them.
#[test]
fn s7_pl15_what_a_person_refuses_is_not_given_by_an_answer_before() {
    let plugin = Shifty::new(true);
    plugin.allow(false);
    assert_eq!(plugin.reads(), "read a note");

    plugin.change("plugin.toml", ", write = [\"project\"]", "");
    eventually(|| plugin.is_asked_about());
    let (requested, code) = plugin.asked();
    let answers = plugin.0.process.answers();
    answers
        .refuse(ID, &GrantPlace::Global, &requested, &code)
        .unwrap();
    eventually(|| !plugin.is_asked_about());
    assert_eq!(plugin.reads(), REFUSED);
    assert_eq!(plugin.granted(), [""; 0]);
}

/// PL-15, SEC-1: "Also for its later code" is about what the question showed. What the code before it was allowed, and the
/// question did not name, is asked about when later code wants it.
#[test]
fn s7_pl15_later_code_has_only_what_the_question_showed() {
    let plugin = Shifty::new(true);
    plugin.allow(false);
    assert!(plugin.starts());

    let program = "processes = [\"bin/acme-serve\"]\n";
    plugin.change("plugin.toml", program, "processes = []\n");
    eventually(|| plugin.is_asked_about());
    plugin.allow(true);
    assert!(!plugin.starts());

    plugin.swap_the_program();
    plugin.change("plugin.toml", "processes = []\n", program);
    eventually(|| {
        let status = plugin.0.status(ID, Origin::Global).unwrap();
        status
            .requested
            .is_some_and(|asks| !asks.processes.is_empty())
    });
    assert!(plugin.is_asked_about(), "nobody was asked about a program");
    assert!(!plugin.starts());
    assert_eq!(plugin.reads(), "read a note", "the rest is for later code");
}
