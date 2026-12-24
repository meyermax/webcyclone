//! What an agent sees of the words of third-party plugins in the views of the program itself (RS-4, SEC-1,
//! docs/decisions/0165, 0171): the list of context actions, the operations, the questions before leaving. The windows a
//! plugin contributes are in `crates/app/tests/agents/visible.rs`.

use rune::Runtime;
use webcyclone_core::{
    OperationText, TrustLevel,
    api::{
        languages::{CodeAction, CodeActionKind, Feature, LanguageProvider},
        leaving::Leaving as _,
        manifest::{ClipboardAccess, Permissions, StringResource},
        processes::{ProcessCommand, Processes as _},
        text::Position,
        texts::{Label, Message},
    },
    testing::{handlers, language_provider, plugin, process},
};

use super::Seen;
use crate::{
    editor::{
        self,
        language::{
            sample::{Answers, SampleLanguage},
            view::pick_key,
        },
    },
    leaving,
    shell::status_bar,
    testing::{TestProject, click, headless, open_file, press_keys, settle, wait_until},
    window::State,
};

const PLUGIN: &str = "acme.notes";
/// What the plugin says everywhere: it may have read it from the clipboard.
const SAID: &str = "the words the person copied";
/// The program that changes the files.
const SLEEP: &str = "/bin/sleep";

/// A window with the plugin, which asks to read the clipboard or for nothing.
fn opened(project: &TestProject, reads_the_clipboard: bool) -> Runtime<State> {
    let mut rt = headless(State::opening(project.startup(), None), false);
    wait_until(&mut rt, "the project is open", |s| s.project.is_some());
    let provider = LanguageProvider {
        features: vec![Feature::CodeActions],
        completion_triggers: Vec::new(),
        signature_triggers: Vec::new(),
        ..language_provider("acme.notes.checks")
    };
    let work = process("acme.notes.work");
    let mut notes = plugin(PLUGIN, vec![provider.into(), work.into()]);
    notes.manifest.strings = vec![StringResource {
        locale: "en".into(),
        toml: "title = \"Notes\"\nsays = \"%{what}\"".into(),
    }];
    let mut permissions = Permissions {
        processes: vec![SLEEP.into()],
        ..Permissions::default()
    };
    if reads_the_clipboard {
        permissions.clipboard = vec![ClipboardAccess::Read];
    }
    notes.manifest.permissions = Some(permissions.clone());
    notes.handlers = handlers(|_| std::future::pending());
    notes.handlers.language_handler = Some(SampleLanguage::new(Answers {
        actions: vec![CodeAction {
            title: SAID.into(),
            kind: CodeActionKind::QuickFix,
            preferred: true,
            data: "paste".into(),
        }],
        ..Answers::default()
    }));
    let registry = &rt.state.project.as_ref().unwrap().registry;
    registry.register(notes, TrustLevel::ThirdParty).unwrap();
    // The person allows it what it asks for.
    assert!(registry.set_granted(PLUGIN, permissions));
    rt
}

/// The person sees what the plugin says in the element `key`; whether an agent does.
fn is_read(rt: &Runtime<State>, key: &str) -> bool {
    let elements = rt.elements();
    let of_person = format!("{elements:?}");
    assert!(rt.find(key).is_some(), "no {key}");
    assert!(of_person.contains(SAID), "{key}: {of_person}");
    let seen = Seen::of(&elements, true);
    let of_agent = format!("{:?}", seen.elements);
    assert_eq!(
        of_agent.contains(SAID),
        seen.withheld.is_empty(),
        "{key}: what is not read is withheld from the picture too: {of_agent}"
    );
    of_agent.contains(SAID)
}

/// RS-4, SEC-1: a third-party plugin that reads the clipboard or the secrets may show them to the person in the words of
/// its context actions, of its work and of what it would lose, and an agent does not read them there; it reads the words
/// of a plugin that cannot have them.
#[test]
fn sa_sec1_rs4_an_agent_does_not_read_what_a_plugin_with_the_clipboard_says_in_the_window() {
    for reads_the_clipboard in [false, true] {
        let project = TestProject::new().file("a.ts", "let a;\n");
        let mut rt = opened(&project, reads_the_clipboard);
        let read = |rt: &Runtime<State>, key: &str| {
            assert_eq!(is_read(rt, key), !reads_the_clipboard, "{key}");
        };

        open_file(&mut rt, "a.ts");
        rt.update(|s, _| {
            let front = s.editor.front().expect("a tab").id;
            editor::put_caret(&mut s.editor, front, Position::new(0, 4));
        });
        press_keys(&mut rt, "alt-enter");
        wait_until(&mut rt, "the context actions", |s| {
            s.editor.language.tools.pick().is_some()
        });
        settle(&mut rt, 20);
        read(&rt, &pick_key(0));
        press_keys(&mut rt, "escape");
        settle(&mut rt, 20);

        let project = rt.state.project.as_ref().unwrap();
        let title = OperationText::of_plugin(&project.registry, PLUGIN, Label::Data(SAID.into()));
        let operation = project.operations.begin(title);
        wait_until(&mut rt, "the indicator", |s| {
            !s.shell.status.operations.is_empty()
        });
        settle(&mut rt, 2);
        read(&rt, status_bar::INDICATOR_KEY);
        rt.update(|s, _| status_bar::toggle_list(s));
        settle(&mut rt, 20);
        read(&rt, &status_bar::operation_key(operation.id()));
        drop(operation);
        wait_until(&mut rt, "no operation", |s| {
            s.shell.status.operations.is_empty()
        });
        settle(&mut rt, 20);

        let saying = || Message::new("says").with("what", SAID);
        let project = rt.state.project.as_ref().unwrap();
        project.own.leaving.of(PLUGIN).mark(Some(saying())).unwrap();
        let command = ProcessCommand {
            program: SLEEP.into(),
            arguments: vec!["60".into()],
            directory: None,
            environment: Vec::new(),
            argv0: None,
            terminal: None,
        };
        project.trust.set(true);
        let processes = &project.processes;
        let starting = processes.start("acme.notes.work".into(), command);
        let id = futures_lite::future::block_on(starting).unwrap();
        processes.finish_before_leaving(id, saying()).unwrap();
        rt.request_close();
        settle(&mut rt, 20);
        read(&rt, leaving::questions::MARKS_LIST_ID);
        click(&mut rt, leaving::questions::LEAVE_ANYWAY_ID);
        settle(&mut rt, 20);
        read(&rt, leaving::questions::FINISHING_LIST_ID);
    }
}
