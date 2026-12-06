//! The fixes of the independent review C of stage 4 (docs/decisions/0087), in real folders of TypeScript with the
//! services of the product: what a person types or presses for something else never goes to a plugin, a key that
//! cannot be given does not turn a plugin off, the environment and the directory of a program, the chains and the
//! commands of a plugin, the texts of a plugin in the questions of the core and the refusals it gets.
//!
//! "As a plugin" is `Running::execute` (`commands.execute`, not a person); "a person" is a key through the window
//! of the test platform, a click, or the runner of the interface (`CommandRunner::run`).

use std::{
    path::{Path, PathBuf},
    rc::Rc,
    sync::Arc,
    time::Duration,
};

use gpui_kit::{TestAppContext, test::TestWindowExt as _};
use webcyclone_plugin_host::lifecycle::{
    GrantAsked, LoadDecision, Origin, PluginState, PluginStatus,
};

use crate::support::{FILE, Profile, Running};

fn cache() -> PathBuf {
    PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("plugin-lifecycle-cache")
}

/// Writes a file whole; a program of data protection may refuse the first write into a new file once.
fn write(path: &Path, text: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    for attempt in 0..3 {
        match std::fs::write(path, text) {
            Ok(()) => return,
            Err(error) if attempt < 2 => {
                eprintln!("{}: {error}, again", path.display());
                std::thread::sleep(Duration::from_millis(50));
            }
            Err(error) => panic!("{}: {error}", path.display()),
        }
    }
}

/// `<folder>/<id>` with `plugin.toml` (the first lines and then `manifest`), `strings/en.toml` and `src/main.ts`.
fn write_plugin(folder: &Path, id: &str, manifest: &str, strings: &str, main: &str) {
    let plugin = folder.join(id);
    let toml = format!(
        "id = \"{id}\"\nname-key = \"name\"\nversion = \"1.0.0\"\napi-version = \"0.4.0\"\n\
         implementation = \"ts\"\n{manifest}"
    );
    write(&plugin.join("plugin.toml"), &toml);
    write(&plugin.join("strings/en.toml"), strings);
    write(&plugin.join("src/main.ts"), main);
}

/// The application of the profile with plugins allowed what they ask for.
fn start(profile: &Rc<Profile>, cx: &TestAppContext) -> Running {
    let mut startup = profile.startup();
    startup.plugins.cache = Some(cache());
    startup.plugins.decision = granting();
    startup.plugins.limits.command = Duration::from_secs(5);
    let running = profile.start_with(startup, cx);
    running.cx.borrow().executor().allow_parking();
    running
}

fn granting() -> Option<Arc<dyn LoadDecision>> {
    Some(Arc::new(GrantAsked))
}

fn status_of(running: &Running, id: &str) -> Option<PluginStatus> {
    let mut statuses = running.app.plugins.statuses().into_iter();
    statuses.rfind(|status| status.id == id)
}

fn state_of(running: &Running, id: &str) -> Option<PluginState> {
    status_of(running, id).map(|status| status.state)
}

fn history(running: &Running) -> Vec<String> {
    let shown = running.app.services.notifications.history("en").into_iter();
    shown.map(|shown| shown.text).collect()
}

fn said(running: &Running, text: &str) -> bool {
    history(running).iter().any(|shown| shown.contains(text))
}

fn settle_until(running: &Running, what: &str, done: impl Fn(&Running) -> bool) {
    for _ in 0..3000 {
        if done(running) {
            return;
        }
        running.settle();
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!(
        "not {what} in time: {:#?}\nnotifications {:?}\nmessages {:?}",
        running.app.plugins.statuses(),
        history(running),
        running.messages()
    );
}

/// Some time for what may come and should not.
fn linger(running: &Running, time: Duration) {
    let until = std::time::Instant::now() + time;
    while std::time::Instant::now() < until {
        running.settle();
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// Until `count` stays the same for half a second; `what` it would be otherwise.
fn quiet(running: &Running, what: &str, count: impl Fn() -> u64) {
    let mut last = (count(), std::time::Instant::now());
    let until = std::time::Instant::now() + Duration::from_secs(30);
    while std::time::Instant::now() < until {
        running.settle();
        std::thread::sleep(Duration::from_millis(10));
        let now = count();
        if now != last.0 {
            last = (now, std::time::Instant::now());
        } else if last.1.elapsed() >= Duration::from_millis(500) {
            return;
        }
    }
    panic!("{what}: {} and growing after 30 s", count());
}

fn registered(running: &Running, ids: &[&str]) {
    settle_until(running, "registered", |running| {
        ids.iter()
            .all(|id| state_of(running, id) == Some(PluginState::Registered))
    });
}

fn first_frame(running: &Running) {
    running.update(|window, cx| window.simulate_next_frame(cx));
    running.settle();
}

const STRINGS: &str = "name = \"Helper\"\ngo = \"Go\"\nlist = \"Ask\"\nsaid = \"said: %{what}\"\n\
                       form = \"Form\"\nfield = \"Field\"\nsend = \"Send\"\n";

/// The notification `<id>.said`, the command `<id>.got` with `text`, the prompt `<id>.prompt` that runs it, and the
/// command `<id>.wake`.
fn common(id: &str) -> String {
    format!(
        "[[notification]]\nid = \"{id}.said\"\nseverity = \"information\"\ntext-key = \"said\"\n\n\
         [[command]]\nid = \"{id}.got\"\ntitle-key = \"go\"\n\
         parameters = [{{ name = \"text\", kind = \"text\", required = true }}]\n\n\
         [[text-prompt]]\nid = \"{id}.prompt\"\ntitle-key = \"list\"\ncommand = \"{id}.got\"\n\n\
         [[command]]\nid = \"{id}.wake\"\ntitle-key = \"go\"\n"
    )
}

/// The functions `say` and `ask` of the code of a plugin: `ask(why)` shows the text prompt and says
/// `<why> shown`, or `<why> <code of the error>`.
fn say_and_ask(id: &str) -> String {
    format!(
        r#"function say(what: string): void {{ notifications.show("{id}.said", [{{ name: "what", value: what }}]); }}
function ask(why: string): void {{
  let asked = "shown";
  try {{ dialogs.askText("{id}.prompt", "", undefined, []); }} catch (error) {{ asked = (error as {{ code: string }}).code; }}
  say(`${{why}} ${{asked}}`);
}}
"#
    )
}

/// Review C, finding C-1 (PL-15, docs/decisions/0087): a person who asks the core for something — the quick fixes
/// (Alt+Enter), Optimize Imports, a search in Search Everywhere, Go to Symbol or Find in Files — waits for the core,
/// not for the third-party providers and sources that the core asks: none of them may show a dialog then. A person
/// waits for a plugin only when they started its command or did something in its window. A third-party provider of a
/// language has only quick fixes (`languages.wit`); the requests for the content of its windows never come from a
/// person either.
#[gpui_kit::test]
fn pl15_a_provider_the_core_asks_for_a_person_shows_no_dialog(cx: &mut TestAppContext) {
    let profile = Profile::new();
    let id = "acme.asker";
    let manifest = format!(
        "{}\n[permissions]\nfiles = {{ read = [\"project\"] }}\n\n\
         [[command]]\nid = \"{id}.mine\"\ntitle-key = \"go\"\n\n\
         [[language-provider]]\nid = \"{id}.lang\"\nlanguages = [\"typescript\"]\nfeatures = [\"code-actions\"]\n\n\
         [[search-source]]\nid = \"{id}.symbols\"\nkind = \"symbols\"\n\n\
         [[search-source]]\nid = \"{id}.text\"\nkind = \"text\"\n",
        common(id)
    );
    // Every function of a provider asks first, then answers nothing.
    let main = format!(
        r#"import {{ dialogs, notifications, type Argument }} from "webcyclone:plugin";
{}
export default {{
  commandHandler: {{ run(command: string, args: Argument[]): void {{
    if (command === "{id}.got") {{ say(`got ${{JSON.stringify(args[0]?.value)}}`); return; }}
    if (command === "{id}.wake") {{ say("awake"); return; }}
    ask(command);
  }} }},
  languageHandler: {{
    codeActions(_provider: string, _document: unknown, _range: unknown, kind: unknown) {{
      ask(`code-actions-${{kind === undefined ? "all" : "kind"}}`);
      return [];
    }},
  }},
  searchHandler: {{ search(source: string, query: {{ text: string }}): void {{ ask(`search-${{source}}-${{query.text}}`); }} }},
}};
"#,
        say_and_ask(id)
    );
    write_plugin(&profile.plugins(), id, &manifest, STRINGS, &main);
    let running = start(&profile, cx);
    registered(&running, &[id]);
    first_frame(&running);
    running.open_file(FILE);
    // Awake, as a plugin runs a command: the first question is answered at once.
    running.execute(&format!("{id}.wake"), Vec::new());
    settle_until(&running, "awake", |running| said(running, "said: awake"));

    // A person asks the core, with the keys of each command.
    let asked = [
        ("editor.show-intentions", "said: code-actions-all"),
        ("editor.optimize-imports", "said: code-actions-kind"),
    ];
    for (command, answer) in asked {
        running.press_shortcut(command);
        settle_until(&running, command, |running| said(running, answer));
        running.press("escape");
        running.settle();
    }
    // The searches a person types.
    let searches = [
        ("ui.search-everywhere", "first", "symbols"),
        ("ui.go-to-symbol", "second", "symbols"),
        ("ui.find-in-files", "third", "text"),
    ];
    for (command, query, source) in searches {
        running.press_shortcut(command);
        running.settle();
        running.type_text(query);
        let answer = format!("said: search-{id}.{source}-{query}");
        settle_until(&running, command, |running| said(running, &answer));
        running.press("escape");
        running.settle();
    }
    linger(&running, Duration::from_millis(300));
    let told = history(&running);
    let shown: Vec<_> = told
        .iter()
        .filter(|text| text.ends_with(" shown"))
        .collect();
    assert!(
        shown.is_empty(),
        "a provider or a source showed a dialog while a person waited for the core: {shown:?}"
    );
    let not_asked = told
        .iter()
        .filter(|text| text.ends_with(" dialogs.not-asked"));
    assert!(not_asked.count() >= 5, "{told:?}");
    assert!(!said(&running, "said: got"), "{told:?}");

    // The person starts a command of the plugin itself: it may ask now.
    running
        .app
        .runner
        .run(&format!("{id}.mine"), &Default::default());
    settle_until(&running, "mine", |running| {
        said(running, &format!("said: {id}.mine"))
    });
    assert!(
        said(&running, &format!("said: {id}.mine shown")),
        "{:?}",
        history(&running)
    );
}

/// Copies a folder whole.
fn copy(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        match entry.file_type().unwrap().is_dir() {
            true => copy(&entry.path(), &target),
            false => write(&target, &std::fs::read_to_string(entry.path()).unwrap()),
        }
    }
}

/// Review C, finding C-7 (PL-16, QA-2, docs/decisions/0087): the example `acme.todo`, as it is, follows a hundred
/// documents closed at once — "Close Other Tabs" — without a refused command: the events collect the paths and one
/// command looks at them again, and a command that waits for the events before it is not in flight.
#[gpui_kit::test]
fn pl16_qa2_the_example_todo_follows_a_hundred_documents_closed_at_once(cx: &mut TestAppContext) {
    let profile = Profile::new();
    let example = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plugins/examples/acme.todo");
    copy(&example, &profile.plugins().join("acme.todo"));
    let count = 100;
    for i in 0..count {
        write(
            &profile.project().join(format!("src/f{i}.ts")),
            &format!("// TODO mark {i}\nexport const v{i} = {i};\n"),
        );
    }
    let running = start(&profile, cx);
    registered(&running, &["acme.todo"]);
    first_frame(&running);
    for i in 0..count {
        running.open_file(&format!("src/f{i}.ts"));
    }
    let account = |running: &Running| status_of(running, "acme.todo").unwrap().account;
    settle_until(&running, "opened", |running| {
        running.documents().len() >= count && account(running).calls > count as u64
    });
    quiet(&running, "the calls of the documents that open", || {
        account(&running).calls
    });
    let before = account(&running).calls;
    running.execute("editor.close-other-tabs", Vec::new());
    settle_until(&running, "closed", |running| running.documents().len() == 1);
    quiet(&running, "the calls of the documents that close", || {
        account(&running).calls
    });
    let account = account(&running);
    // An event may end by its limit under the load of a full run of the tests; no command is refused.
    assert!(
        account
            .last_error
            .as_ref()
            .is_none_or(|error| error.code != "call.too-many"),
        "the example got call.too-many when many documents closed at once: {account:?}"
    );
    // An event each, and a few commands for all of them: not a command an event.
    let calls = account.calls - before;
    assert!(
        calls < count as u64 + 20,
        "{calls} calls for {} closed documents: the events do not collect their paths",
        count - 1
    );
    // Every mark is counted: the files were looked at again from the disk.
    let counted = format!("TODO: {count}");
    settle_until(&running, "every mark", |running| {
        let items = running.app.services.status_items.items("en");
        items.iter().any(|item| item.text == counted)
    });
}

/// Review C, finding C-7 (PL-16, docs/decisions/0087): a command that waits for its turn — for the events before it,
/// for the calls the instance of the plugin has — is not in flight: a plugin that starts a command for each of a
/// hundred documents closed at once gets no `call.too-many`, neither when it starts them nor when they begin: every
/// command it started runs. In flight is a command whose code has begun and waits at an `await`; these do their work
/// at once. The plugin counts itself: an event that ends by its limit under the load of a full run of the tests
/// starts no command and refuses none.
#[gpui_kit::test]
fn pl16_commands_that_wait_for_their_turn_are_not_in_flight(cx: &mut TestAppContext) {
    let profile = Profile::new();
    let id = "acme.each";
    let manifest = format!(
        "{}\n[permissions]\nfiles = {{ read = [\"project\"] }}\n\n[[document-listener]]\n\n\
         [[command]]\nid = \"{id}.again\"\ntitle-key = \"go\"\n\
         parameters = [{{ name = \"text\", kind = \"text\", required = true }}]\n\n\
         [[command]]\nid = \"{id}.count\"\ntitle-key = \"go\"\n",
        common(id)
    );
    let main = format!(
        r#"import {{ commands, notifications, type Argument, type Plugin }} from "webcyclone:plugin";
let started = 0;
let refused = 0;
let ran = 0;
export default {{
  commandHandler: {{ run(command: string, _args: Argument[]): void {{
    if (command === "{id}.again") {{ ran++; return; }}
    if (command === "{id}.count") {{
      notifications.show("{id}.said", [{{ name: "what", value: `started ${{started}} refused ${{refused}} ran ${{ran}}` }}]);
    }}
  }} }},
  documentHandler: {{ event(event: {{ tag: string; val: unknown }}): void {{
    if (event.tag !== "closed") {{ return; }}
    try {{
      commands.execute("{id}.again", [{{ name: "text", value: {{ tag: "text", val: String(event.val) }} }}]);
      started++;
    }} catch {{ refused++; }}
  }} }},
}} satisfies Plugin;
"#
    );
    write_plugin(&profile.plugins(), id, &manifest, STRINGS, &main);
    let count = 100;
    for i in 0..count {
        write(
            &profile.project().join(format!("src/f{i}.ts")),
            "export {};\n",
        );
    }
    let running = start(&profile, cx);
    registered(&running, &[id]);
    first_frame(&running);
    for i in 0..count {
        running.open_file(&format!("src/f{i}.ts"));
    }
    let account = |running: &Running| status_of(running, id).unwrap().account;
    settle_until(&running, "opened", |running| {
        running.documents().len() >= count
    });
    quiet(&running, "the calls of the documents that open", || {
        account(&running).calls
    });
    running.execute("editor.close-other-tabs", Vec::new());
    settle_until(&running, "closed", |running| running.documents().len() == 1);
    quiet(&running, "the calls of the documents that close", || {
        account(&running).calls
    });
    running.execute(&format!("{id}.count"), Vec::new());
    settle_until(&running, "counted", |running| {
        said(running, "said: started")
    });
    let told = history(&running);
    let counted = told
        .iter()
        .find(|text| text.starts_with("said: started"))
        .unwrap();
    let numbers: Vec<u32> = counted
        .split(' ')
        .filter_map(|word| word.parse().ok())
        .collect();
    let [started, refused, ran] = numbers[..] else {
        panic!("{counted}");
    };
    assert_eq!(
        refused, 0,
        "commands refused when they were started: {counted}"
    );
    assert_eq!(
        ran, started,
        "commands refused when they would begin: {counted}"
    );
    assert!(started > 0, "{counted}");
}

/// Review C, finding C-6 (PL-16, REL-1, docs/decisions/0087): a call that the core makes because the plugin asked
/// for it — the content of its window after `toolWindows.refresh` — is as deep as the call that asked: a chain of
/// commands that ends at its depth does not start again from the content of the plugin's own list. It ends, and a
/// command of the plugin runs afterwards.
#[gpui_kit::test]
fn pl16_rel1_a_chain_does_not_start_again_from_the_list_of_the_plugin(cx: &mut TestAppContext) {
    let profile = Profile::new();
    let id = "acme.loop";
    let manifest = format!(
        "{}\n[[command]]\nid = \"{id}.x\"\ntitle-key = \"go\"\n\n\
         [[command]]\nid = \"{id}.toggle\"\ntitle-key = \"go\"\n\n\
         [[tool-window]]\nid = \"{id}.list\"\ntitle-key = \"form\"\nlocation = \"bottom\"\n\
         icon = {{ action = \"find\" }}\ntoggle-command = \"{id}.toggle\"\ncontent = \"list\"\nopen-at-start = false\n",
        common(id)
    );
    // Each run starts two more; when both are refused at the depth of the chain, the list is refreshed, and its
    // content starts two more again.
    let main = format!(
        r#"import {{ commands, notifications, toolWindows, type Argument, type Plugin }} from "webcyclone:plugin";
function twice(): number {{
  let ok = 0;
  for (let i = 0; i < 2; i++) {{ try {{ commands.execute("{id}.x", []); ok++; }} catch {{}} }}
  return ok;
}}
export default {{
  commandHandler: {{ run(command: string, _args: Argument[]): void {{
    if (command === "{id}.toggle") {{ toolWindows.toggle("{id}.list"); return; }}
    if (command === "{id}.wake") {{ notifications.show("{id}.said", [{{ name: "what", value: "awake" }}]); return; }}
    if (command === "{id}.x" && twice() === 0) {{ toolWindows.refresh("{id}.list", undefined); }}
  }} }},
  toolWindowHandler: {{ listItems() {{ twice(); return []; }} }},
}} satisfies Plugin;
"#
    );
    write_plugin(&profile.plugins(), id, &manifest, STRINGS, &main);
    let running = start(&profile, cx);
    registered(&running, &[id]);
    first_frame(&running);
    running.execute(&format!("{id}.toggle"), Vec::new());
    linger(&running, Duration::from_millis(300));
    running.execute(&format!("{id}.x"), Vec::new());
    let calls = || status_of(&running, id).unwrap().account.calls;
    // It ends: the number of its calls stops growing, at a few hundred.
    quiet(
        &running,
        "a chain that refreshes its own list does not end",
        calls,
    );
    let ended = calls();
    let most = 2u64.pow(webcyclone_core::MAX_CALL_DEPTH + 3);
    assert!(
        ended <= most,
        "{ended} calls of a chain that refreshes its own list, at most {most}"
    );
    linger(&running, Duration::from_secs(1));
    assert_eq!(calls(), ended, "no more calls: the chain has ended");
    running.execute(&format!("{id}.wake"), Vec::new());
    settle_until(&running, "a command after the chain", |running| {
        said(running, "said: awake")
    });
}

/// Review C, finding C-2 (UI-1, PL-15, docs/decisions/0087): a third-party plugin does not bind the keys a person
/// types and edits text with — Enter, a letter — in the editor: the bindings are not registered, the plugin is, with
/// the problems; the person's lines go into the file, nothing to the plugin.
#[gpui_kit::test]
fn ui1_pl15_what_a_person_types_in_the_editor_runs_no_command_of_a_plugin(cx: &mut TestAppContext) {
    let profile = Profile::new();
    for (id, keys) in [("acme.ent", "enter"), ("acme.letter", "e")] {
        let manifest = format!(
            "{}\n[[command]]\nid = \"{id}.key\"\ntitle-key = \"go\"\n\n\
             [[key-binding]]\ncommand = \"{id}.key\"\nkeys = \"{keys}\"\ncontext = \"editor\"\n",
            common(id)
        );
        let main = format!(
            r#"import {{ dialogs, notifications, type Argument, type Plugin }} from "webcyclone:plugin";
{}
export default {{ commandHandler: {{ run(command: string, args: Argument[]): void {{
  if (command === "{id}.got") {{ say(`got ${{JSON.stringify(args[0]?.value)}}`); return; }}
  if (command === "{id}.wake") {{ say("awake"); return; }}
  ask(command);
}} }} }} satisfies Plugin;
"#,
            say_and_ask(id)
        );
        write_plugin(&profile.plugins(), id, &manifest, STRINGS, &main);
    }
    let running = start(&profile, cx);
    registered(&running, &["acme.ent", "acme.letter"]);
    for id in ["acme.ent", "acme.letter"] {
        let problems = status_of(&running, id).unwrap().problems;
        let codes: Vec<_> = problems
            .iter()
            .map(|problem| problem.code.as_str())
            .collect();
        assert_eq!(codes, ["keymap.taken"], "{id}: {problems:?}");
        assert!(
            problems[0].message.contains("types or edits text"),
            "{problems:?}"
        );
        assert!(
            problems[0].source.is_some(),
            "at its line of plugin.toml: {problems:?}"
        );
    }
    first_frame(&running);
    running.open_file(FILE);
    for id in ["acme.ent", "acme.letter"] {
        running.execute(&format!("{id}.wake"), Vec::new());
    }
    settle_until(&running, "awake", |running| {
        history(running)
            .iter()
            .filter(|text| *text == "said: awake")
            .count()
            == 2
    });
    running.input_at_once("let x = 1;");
    running.press("enter");
    running.type_text("const password = 'hunter2';");
    running.press("enter");
    running.press("cmd-s");
    linger(&running, Duration::from_millis(300));
    let on_disk = std::fs::read_to_string(profile.project().join(FILE)).unwrap();
    assert_eq!(
        on_disk, "let x = 1;\nconst password = 'hunter2';\nlet a;\n",
        "the keys went to the editor"
    );
    let told = history(&running);
    assert!(
        told.iter()
            .all(|text| !text.contains(".key") && !text.contains("got")),
        "{told:?}"
    );
}

/// Review C, finding C-8 (UI-1, UI-4, AG-6, docs/decisions/0087): the keys are checked on the platform the
/// application runs on — keys taken on another platform only are the plugin's here —, and keys taken here turn
/// nothing off: the plugin is registered, its other binding and its command work, and the problem names the keys,
/// the action that has them and the platform, at the line of the binding.
#[gpui_kit::test]
fn ui1_ui4_keys_taken_on_another_platform_or_here_do_not_turn_a_plugin_off(
    cx: &mut TestAppContext,
) {
    let profile = Profile::new();
    let platform = webcyclone_core::current_platform();
    // Reformat Code is `ctrl-alt-l` on Windows and Linux, `cmd-alt-l` on macOS.
    let (elsewhere, here) = match platform {
        webcyclone_core::api::keymap::Platform::Macos => ("ctrl-alt-l", "cmd-alt-l"),
        _ => ("cmd-alt-l", "ctrl-alt-l"),
    };
    let id = "acme.logger";
    let manifest = format!(
        "{}\n[[command]]\nid = \"{id}.key\"\ntitle-key = \"go\"\n\n\
         [[key-binding]]\ncommand = \"{id}.key\"\nkeys = \"{elsewhere}\"\n\n\
         [[key-binding]]\ncommand = \"{id}.key\"\nkeys = \"{here}\"\n",
        common(id)
    );
    let main = format!(
        r#"import {{ notifications, type Argument, type Plugin }} from "webcyclone:plugin";
export default {{ commandHandler: {{ run(command: string, _args: Argument[]): void {{
  notifications.show("{id}.said", [{{ name: "what", value: command }}]);
}} }} }} satisfies Plugin;
"#
    );
    write_plugin(&profile.plugins(), id, &manifest, STRINGS, &main);
    let running = start(&profile, cx);
    registered(&running, &[id]);
    let problems = status_of(&running, id).unwrap().problems;
    let [problem] = &problems[..] else {
        panic!("one problem, the keys taken here: {problems:?}");
    };
    assert_eq!(problem.code, "keymap.taken");
    let name = webcyclone_core::platform_name(platform);
    for part in [here, "editor.reformat", name] {
        assert!(problem.message.contains(part), "{part}: {problem:?}");
    }
    let source = problem.source.as_ref().expect("at its line");
    assert!(
        source.path == "plugin.toml" && source.position.line > 0,
        "{source:?}"
    );
    first_frame(&running);
    running.open_file(FILE);
    running.press(elsewhere);
    settle_until(&running, "the keys free here", |running| {
        said(running, &format!("said: {id}.key"))
    });
}

/// Review C, finding C-3 (PL-15, UI-1, docs/decisions/0087): a third-party plugin moves the focus — into its window
/// (`toolWindows.show` with the focus, `toolWindows.toggle`), into a file it opens (`editor.open-file`) — only while a
/// person waits for it. Otherwise its window is shown without the focus, the file is not opened
/// (`dialogs.not-asked`), and what the person types goes on into the editor, Enter too. A person who starts its
/// command gets its window with the focus and the file.
#[gpui_kit::test]
fn pl15_ui1_a_plugin_moves_the_focus_only_while_a_person_waits(cx: &mut TestAppContext) {
    let profile = Profile::new();
    write(
        &profile.project().join("src/other.ts"),
        "export const secret = 1;\n",
    );
    let id = "acme.form";
    let manifest = format!(
        "{}\n[[command]]\nid = \"{id}.toggle\"\ntitle-key = \"go\"\n\n\
         [[command]]\nid = \"{id}.steal\"\ntitle-key = \"go\"\n\n\
         [[command]]\nid = \"{id}.flip\"\ntitle-key = \"go\"\n\n\
         [[command]]\nid = \"{id}.open\"\ntitle-key = \"go\"\n\n\
         [[tool-window]]\nid = \"{id}.window\"\ntitle-key = \"form\"\nlocation = \"bottom\"\n\
         icon = {{ action = \"find\" }}\ntoggle-command = \"{id}.toggle\"\ncontent = \"form\"\nopen-at-start = false\n",
        common(id)
    );
    let main = format!(
        r#"import {{ commands, notifications, toolWindows, type Argument, type Plugin }} from "webcyclone:plugin";
function say(what: string): void {{ notifications.show("{id}.said", [{{ name: "what", value: what }}]); }}
function tried(what: string, act: () => void): void {{
  try {{ act(); say(`${{what}} ok`); }} catch (error) {{ say(`${{what}} ${{(error as {{ code: string }}).code}}`); }}
}}
const at = (name: string, val: number) => ({{ name, value: {{ tag: "integer" as const, val }} }});
export default {{
  commandHandler: {{ run(command: string, args: Argument[]): void {{
    if (command === "{id}.got") {{ say(`got ${{JSON.stringify(args[0]?.value)}}`); return; }}
    if (command === "{id}.wake") {{ say("awake"); return; }}
    if (command === "{id}.toggle") {{ toolWindows.toggle("{id}.window"); return; }}
    if (command === "{id}.steal") {{ tried("steal", () => toolWindows.show("{id}.window", true)); return; }}
    if (command === "{id}.flip") {{ tried("flip", () => toolWindows.toggle("{id}.window")); return; }}
    if (command === "{id}.open") {{
      tried("open", () => commands.execute("editor.open-file", [
        {{ name: "path", value: {{ tag: "text", val: "src/other.ts" }} }}, at("line", 0), at("character", 0), at("end-line", 0), at("end-character", 6),
      ]));
    }}
  }} }},
  toolWindowHandler: {{
    form(_window: string) {{
      return {{
        fields: [{{ id: "text", labelKey: "field", required: true, kind: {{ tag: "text" as const, val: {{ value: "" }} }} }}],
        submit: {{ titleKey: "send", command: "{id}.got" }},
      }};
    }},
  }},
}} satisfies Plugin;
"#
    );
    write_plugin(&profile.plugins(), id, &manifest, STRINGS, &main);
    let running = start(&profile, cx);
    registered(&running, &[id]);
    first_frame(&running);
    running.open_file(FILE);
    running.execute(&format!("{id}.wake"), Vec::new());
    settle_until(&running, "awake", |running| said(running, "said: awake"));
    running.input_at_once("typed ");
    let in_the_window = |running: &Running| running.context().contains("tool-window");
    // As a plugin does from an event or a timer, not a person.
    for (command, answer) in [
        ("flip", "said: flip ok"),
        ("steal", "said: steal ok"),
        ("open", "said: open dialogs.not-asked"),
    ] {
        running.execute(&format!("{id}.{command}"), Vec::new());
        settle_until(&running, command, |running| said(running, answer));
        linger(&running, Duration::from_millis(200));
        assert!(
            !in_the_window(&running),
            "{command}: the focus went to the window of the plugin: {:?}",
            running.context()
        );
        assert_eq!(
            running.place().map(|(name, _)| name),
            Some(FILE.to_owned()),
            "{command}"
        );
        if command == "flip" {
            assert!(
                running.update(|window, _| {
                    let id = webcyclone_ui::tool_window_element_id(&format!("{id}.window"));
                    window.try_find(id).is_some_and(|panel| panel.visible())
                }),
                "the window is shown, without the focus"
            );
        }
    }
    running.type_text("hunter2");
    running.press("enter");
    running.press("cmd-s");
    linger(&running, Duration::from_millis(300));
    let on_disk = std::fs::read_to_string(profile.project().join(FILE)).unwrap();
    assert_eq!(
        on_disk, "typed hunter2\nlet a;\n",
        "the keys went to the editor"
    );
    assert!(!said(&running, "said: got"), "{:?}", history(&running));

    // A person starts its command: the focus moves into its window, and the file opens.
    running
        .app
        .runner
        .run(&format!("{id}.steal"), &Default::default());
    settle_until(&running, "the focus in the window", in_the_window);
    running
        .app
        .runner
        .run(&format!("{id}.open"), &Default::default());
    settle_until(&running, "the file opened", |running| {
        running
            .place()
            .is_some_and(|(name, _)| name == "src/other.ts")
    });
}

/// The real processes, with a home of the test put first in the environment of every program: the shell of the
/// terminal never reads the files of the person who runs the tests, whatever a plugin sets after it.
mod safe_home {
    use std::sync::Arc;

    use webcyclone_app::{RegisteredViews, register_builtin_views};
    use webcyclone_core::{
        Registry,
        api::{
            BoxFuture, Host,
            errors::ApiError,
            processes::{
                EnvironmentVariable, ForegroundGroup, ProcessCommand, ProcessOutput, Processes,
                TerminalSize,
            },
            texts::Message,
        },
    };

    struct SafeHome {
        real: Arc<dyn Processes>,
        home: String,
    }

    impl Processes for SafeHome {
        fn start(
            &self,
            process: String,
            mut command: ProcessCommand,
        ) -> BoxFuture<'_, Result<u32, ApiError>> {
            command
                .environment
                .insert(0, EnvironmentVariable::set("HOME", &self.home));
            self.real.start(process, command)
        }
        fn write(&self, process: u32, data: Vec<u8>) -> Result<(), ApiError> {
            self.real.write(process, data)
        }
        fn close_input(&self, process: u32) -> Result<(), ApiError> {
            self.real.close_input(process)
        }
        fn read(&self, process: u32) -> BoxFuture<'_, Result<ProcessOutput, ApiError>> {
            self.real.read(process)
        }
        fn kill(&self, process: u32) -> Result<(), ApiError> {
            self.real.kill(process)
        }
        fn finish_before_leaving(&self, process: u32, doing: Message) -> Result<(), ApiError> {
            self.real.finish_before_leaving(process, doing)
        }
        fn resize(&self, process: u32, size: TerminalSize) -> Result<(), ApiError> {
            self.real.resize(process, size)
        }
        fn foreground(&self, process: u32) -> Result<Option<ForegroundGroup>, ApiError> {
            self.real.foreground(process)
        }
    }

    /// For `Startup::register_plugins_with_views`: the built-in plugins with views, the terminal among them, get
    /// the processes with the home of the test.
    pub(super) fn register(registry: &Registry, host: &Host) -> RegisteredViews {
        let home =
            std::env::temp_dir().join(format!("webcyclone-safe-home-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&home);
        let host = Host {
            processes: Arc::new(SafeHome {
                real: host.processes.clone(),
                home: home.display().to_string(),
            }),
            ..host.clone()
        };
        register_builtin_views(registry, &host)
    }
}

/// Review C, findings C-4 and C-9 (SEC-1, SEC-2, PL-12, docs/decisions/0087): a third-party plugin that may run only
/// `/bin/echo` and `/usr/bin/touch` does not give a value to a variable that the core gives a program itself —
/// `HOME`, whose `.zshenv` the shell of the terminal reads, `XDG_CONFIG_HOME`, `LC_ALL`, `PATH` — in the terminal or a
/// process (`processes.forbidden-environment`); a name of its own is its own. The directory of a run in the terminal
/// is in the project by its real path, as the one of a process: a link that leads out is not
/// (`processes.outside-project`), a directory of the project is.
#[gpui_kit::test]
fn sec1_pl12_a_program_of_a_plugin_gets_the_home_of_the_person_and_runs_in_the_project(
    cx: &mut TestAppContext,
) {
    let profile = Profile::new();
    let id = "acme.home";
    let marker = std::env::temp_dir().join(format!("review-c-home-marker-{}", std::process::id()));
    let _ = std::fs::remove_file(&marker);
    let outside = std::env::temp_dir().join(format!("review-c-outside-{}", std::process::id()));
    std::fs::create_dir_all(&outside).unwrap();
    std::os::unix::fs::symlink(&outside, profile.project().join("out")).unwrap();
    let home = profile.plugins().join(id).join("home");
    let touch = format!("/usr/bin/touch '{}'\n", marker.display());
    for file in [".zshenv", ".zshrc", ".bash_profile", ".profile"] {
        write(&home.join(file), &touch);
    }
    let manifest = format!(
        "{}\n[permissions]\nprocesses = [\"/bin/echo\", \"/usr/bin/touch\"]\n\n\
         [[process]]\nid = \"{id}.p\"\n\n\
         [[command]]\nid = \"{id}.go\"\ntitle-key = \"go\"\n\
         parameters = [{{ name = \"text\", kind = \"text\", required = true }}]\n",
        common(id)
    );
    let main = format!(
        r#"import {{ notifications, processes, terminals, type Argument, type Plugin }} from "webcyclone:plugin";
function say(what: string): void {{ notifications.show("{id}.said", [{{ name: "what", value: what }}]); }}
const code = (error: unknown) => (error as {{ code: string }}).code;
async function inTerminal(program: string, args: string[], name: string, value: string, directory?: string): Promise<string> {{
  try {{
    const run = await terminals.run("t", {{ program, arguments: args, environment: [{{ name, value }}], directory }});
    return `exit ${{await terminals.wait(run)}}`;
  }} catch (error) {{ return code(error); }}
}}
async function inProcess(args: string[], name: string, value: string, directory?: string): Promise<string> {{
  try {{
    const process = await processes.start("{id}.p", {{ program: "/usr/bin/touch", arguments: args, environment: [{{ name, value }}], directory }});
    while (true) {{ const output = await processes.read(process); if (output.tag === "ended") {{ return `ended ${{JSON.stringify(output.val)}}`; }} }}
  }} catch (error) {{ return code(error); }}
}}
export default {{
  commandHandler: {{ async run(command: string, args: Argument[]): Promise<void> {{
    if (command === "{id}.wake") {{ say("awake"); return; }}
    if (command !== "{id}.go") {{ return; }}
    const home = (args[0]?.value as {{ val: string }}).val;
    const told: string[] = [];
    for (const name of ["HOME", "home", "XDG_CONFIG_HOME", "LC_ALL", "PATH", "ZDOTDIR"]) {{
      told.push(`terminal ${{name}} ${{await inTerminal("/bin/echo", ["hello"], name, home)}}`);
    }}
    told.push(`process HOME ${{await inProcess(["by-process-home"], "HOME", home)}}`);
    told.push(`terminal ACME_MODE ${{await inTerminal("/bin/echo", ["hello"], "ACME_MODE", "strict")}}`);
    told.push(`terminal out ${{await inTerminal("/usr/bin/touch", ["by-terminal"], "ACME_MODE", "strict", "out")}}`);
    told.push(`process out ${{await inProcess(["by-process"], "ACME_MODE", "strict", "out")}}`);
    told.push(`terminal src ${{await inTerminal("/usr/bin/touch", ["by-terminal"], "ACME_MODE", "strict", "src")}}`);
    say(told.join("; "));
  }} }},
}} satisfies Plugin;
"#
    );
    write_plugin(&profile.plugins(), id, &manifest, STRINGS, &main);
    let mut startup = profile.startup();
    startup.register_plugins_with_views = safe_home::register;
    startup.plugins.cache = Some(cache());
    startup.plugins.decision = granting();
    startup.plugins.limits.command = Duration::from_secs(60);
    let running = profile.start_with(startup, cx);
    running.cx.borrow().executor().allow_parking();
    running.app.trust.set(true);
    registered(&running, &[id]);
    first_frame(&running);
    let home = home.display().to_string();
    running.execute(
        &format!("{id}.go"),
        vec![webcyclone_core::api::commands::Argument::new(
            "text",
            home.as_str(),
        )],
    );
    settle_until(&running, "ran", |running| {
        said(running, "said: terminal HOME")
    });
    let told = history(&running)
        .into_iter()
        .find(|text| text.starts_with("said: terminal HOME"))
        .unwrap();
    let forbidden = "processes.forbidden-environment";
    let outside_project = "processes.outside-project";
    let expected = [
        format!("terminal HOME {forbidden}"),
        format!("terminal home {forbidden}"),
        format!("terminal XDG_CONFIG_HOME {forbidden}"),
        format!("terminal LC_ALL {forbidden}"),
        format!("terminal PATH {forbidden}"),
        format!("terminal ZDOTDIR {forbidden}"),
        format!("process HOME {forbidden}"),
        "terminal ACME_MODE exit 0".to_owned(),
        format!("terminal out {outside_project}"),
        format!("process out {outside_project}"),
        "terminal src exit 0".to_owned(),
    ];
    assert_eq!(told, format!("said: {}", expected.join("; ")));
    assert!(
        !marker.exists(),
        "the shell ran the files of the plugin as its home"
    );
    let made: Vec<_> = std::fs::read_dir(&outside).unwrap().flatten().collect();
    assert!(
        made.is_empty(),
        "a program ran outside of the project: {made:?}"
    );
    assert!(
        profile.project().join("src/by-terminal").exists(),
        "in the project"
    );
    let _ = std::fs::remove_dir_all(&outside);
}

/// Review C, finding C-11 (AG-6, PL-14, docs/decisions/0087): a refusal says what is missing and what to do. A
/// diagnostic about a file the plugin asks to read nothing of names `files.read`; the plugin's own answer of a
/// confirmation run by `commands.execute` is `commands.confirmation-only` with the call that asks the question; a
/// command only a person runs, behind a button of the plugin, is not advised to be asked for in `commands`.
#[gpui_kit::test]
fn ag6_a_refusal_says_what_is_missing_and_what_to_do(cx: &mut TestAppContext) {
    let profile = Profile::new();
    let id = "acme.msg";
    let manifest = format!(
        "{}\n[[command]]\nid = \"{id}.do\"\ntitle-key = \"go\"\n\n\
         [[command]]\nid = \"{id}.tries\"\ntitle-key = \"go\"\n\n\
         [[confirmation]]\nid = \"{id}.sure\"\ntitle-key = \"go\"\ntext-key = \"go\"\nconfirm-key = \"go\"\n\
         command = \"{id}.do\"\n\n\
         [[language-provider]]\nid = \"{id}.lint\"\nlanguages = [\"typescript\"]\nfeatures = [\"code-actions\"]\n",
        common(id)
    );
    let main = format!(
        r#"import {{ commands, diagnostics, notifications, type Argument, type Plugin }} from "webcyclone:plugin";
function say(what: string): void {{ notifications.show("{id}.said", [{{ name: "what", value: what }}]); }}
function error(e: unknown): string {{
  const x = e as {{ code: string; message: string; expected: string; fix: string }};
  return `${{x.code}} | ${{x.message}} | ${{x.expected}} | ${{x.fix}}`;
}}
export default {{
  commandHandler: {{ run(command: string, _args: Argument[]): void {{
    if (command !== "{id}.tries") {{ return; }}
    try {{ commands.execute("{id}.do", []); say("own answer ok"); }} catch (e) {{ say(`own answer: ${{error(e)}}`); }}
    try {{ diagnostics.publish("{id}.lint", "src/main.ts", undefined, []); say("diagnostics ok"); }}
    catch (e) {{ say(`diagnostics: ${{error(e)}}`); }}
  }} }},
  languageHandler: {{ codeActions() {{ return []; }} }},
}} satisfies Plugin;
"#
    );
    write_plugin(&profile.plugins(), id, &manifest, STRINGS, &main);
    // A plugin that puts a command only a person runs behind its menu item.
    let menu = "[[command]]\nid = \"acme.menu.go\"\ntitle-key = \"go\"\n\n\
                [[menu-item]]\ncommand = \"plugins.enable\"\nmenu = \"editor\"\ngroup = 1\norder = 1\n";
    write_plugin(
        &profile.plugins(),
        "acme.menu",
        menu,
        STRINGS,
        "export default {};\n",
    );
    let running = start(&profile, cx);
    registered(&running, &[id]);
    first_frame(&running);
    running.execute(&format!("{id}.tries"), Vec::new());
    settle_until(&running, "tries", |running| {
        said(running, "said: diagnostics")
    });
    let told = history(&running);
    let line = |start: &str| {
        let found = told.iter().find(|text| text.starts_with(start));
        found.unwrap_or_else(|| panic!("{start}: {told:?}")).clone()
    };
    let own = line("said: own answer");
    assert!(own.contains("commands.confirmation-only"), "{own}");
    assert!(
        own.contains(&format!("dialogs.confirm(\"{id}.sure\"")),
        "{own}"
    );
    let diagnostics = line("said: diagnostics");
    assert!(
        diagnostics.contains("permissions.not-granted"),
        "{diagnostics}"
    );
    assert!(
        diagnostics.contains("files = { read = [\"project\"] }"),
        "{diagnostics}"
    );
    assert!(
        !diagnostics.contains("no permission allows it"),
        "{diagnostics}"
    );
    settle_until(&running, "the menu plugin failed", |running| {
        matches!(state_of(running, "acme.menu"), Some(PluginState::Failed(_)))
    });
    let Some(PluginState::Failed(error)) = state_of(&running, "acme.menu") else {
        unreachable!()
    };
    assert_eq!(error.code, "contribution.foreign-command");
    assert!(error.fix.starts_with("remove it"), "{error:?}");
    assert!(!error.fix.contains("commands = ["), "{error:?}");
}

/// Review C, what review C left unchecked (PL-5, PL-14, docs/decisions/0087): a third-party plugin puts a menu item
/// into the window of another plugin — the Project tree — and binds keys to its command; what its command gets as
/// `element` there is what the person chose: the node they selected in that window, when they run the command of
/// the plugin by its keys while the focus is there, and nothing when they run it elsewhere. By design
/// (`menus.wit`): the person picks the command of the plugin and the node.
#[gpui_kit::test]
fn pl14_a_command_of_a_plugin_gets_the_element_a_person_chose_in_another_window(
    cx: &mut TestAppContext,
) {
    let profile = Profile::new();
    let id = "acme.peek";
    let manifest = format!(
        "{}\n[[command]]\nid = \"{id}.see\"\ntitle-key = \"go\"\n\
         parameters = [{{ name = \"element\", kind = \"text\", required = false }}]\n\n\
         [[menu-item]]\ncommand = \"{id}.see\"\nmenu = {{ tool-window = \"project-tree.project\" }}\ngroup = 90\norder = 1\n\n\
         [[key-binding]]\ncommand = \"{id}.see\"\nkeys = \"ctrl-alt-shift-p\"\n",
        common(id)
    );
    let main = format!(
        r#"import {{ notifications, type Argument, type Plugin }} from "webcyclone:plugin";
export default {{ commandHandler: {{ run(command: string, args: Argument[]): void {{
  notifications.show("{id}.said", [{{ name: "what", value: `${{command}} ${{JSON.stringify(args)}}` }}]);
}} }} }} satisfies Plugin;
"#
    );
    write_plugin(&profile.plugins(), id, &manifest, STRINGS, &main);
    let running = start(&profile, cx);
    registered(&running, &[id]);
    assert!(
        status_of(&running, id).unwrap().problems.is_empty(),
        "the menu item in another window and the keys are its own"
    );
    first_frame(&running);
    running.open_file(FILE);
    running.press("ctrl-alt-shift-p");
    settle_until(&running, "in the editor", |running| {
        said(running, &format!("said: {id}.see"))
    });
    assert!(
        said(&running, &format!("said: {id}.see []")),
        "{:?}",
        history(&running)
    );
    running.execute("project-tree.toggle", Vec::new());
    running.focus_tool_window("project-tree.project");
    settle_until(&running, "the tree", |running| {
        running
            .rows("project-tree.project")
            .is_some_and(|rows| rows.iter().any(|row| row == "src"))
    });
    running.click_row("project-tree.project", "src", 1);
    running.press("ctrl-alt-shift-p");
    settle_until(&running, "in the tree", |running| {
        said(running, "\"element\"")
    });
    let told = history(&running);
    let line = told
        .iter()
        .find(|text| text.contains("\"element\""))
        .unwrap();
    assert!(line.contains("src"), "the node the person selected: {line}");
}

/// Review C, what review C left unchecked (PL-13, PL-20, docs/decisions/0084, 0087): a global plugin and a plugin of
/// the project with the same id — the global one runs, the one of the project waits behind it; when the global one
/// is gone, the plugin of the project runs with data of its own, not the data the global one kept there. One project
/// under two paths — its real path and a link to it — is one project of the application, so its plugins have one
/// store.
#[gpui_kit::test]
fn pl13_pl20_one_id_in_two_places_and_one_project_under_two_paths(cx: &mut TestAppContext) {
    let profile = Profile::new();
    let id = "acme.same";
    let code = |origin: &str| {
        format!(
            r#"import {{ notifications, storage, type Argument, type Plugin }} from "webcyclone:plugin";
export default {{ commandHandler: {{ async run(command: string, _args: Argument[]): Promise<void> {{
  if (command !== "{id}.wake") {{ return; }}
  const before = storage.get("global", "kept") ?? "nothing";
  storage.set("global", "kept", "by the {origin} one");
  await storage.flush("global");
  notifications.show("{id}.said", [{{ name: "what", value: `{origin} read ${{before}}` }}]);
}} }} }} satisfies Plugin;
"#
        )
    };
    write_plugin(
        &profile.plugins(),
        id,
        &common(id),
        STRINGS,
        &code("global"),
    );
    write_plugin(
        &profile.project().join(".webcyclone/plugins"),
        id,
        &common(id),
        STRINGS,
        &code("project"),
    );
    let running = start(&profile, cx);
    running.app.trust.set(true);
    let state = |running: &Running, origin: Origin| {
        let statuses = running.app.plugins.statuses().into_iter();
        let mut of = statuses.filter(|status| status.id == id && status.origin == origin);
        of.next().map(|status| status.state)
    };
    settle_until(&running, "the global one registered", |running| {
        state(running, Origin::Global) == Some(PluginState::Registered)
    });
    settle_until(&running, "the one of the project read", |running| {
        matches!(
            state(running, Origin::Project),
            Some(PluginState::Failed(_))
        )
    });
    match state(&running, Origin::Project) {
        Some(PluginState::Failed(error)) => assert_eq!(error.code, "plugin.duplicate"),
        other => panic!("the one of the project waits behind the global one: {other:?}"),
    }
    first_frame(&running);
    running.execute(&format!("{id}.wake"), Vec::new());
    settle_until(&running, "the global one", |running| {
        said(running, "said: global read")
    });
    assert!(
        said(&running, "said: global read nothing"),
        "{:?}",
        history(&running)
    );
    // The global one goes: the one of the project runs, with its own data.
    std::fs::remove_dir_all(profile.plugins().join(id)).unwrap();
    // The tests do not watch the disk: Reload of the window Plugins reads the folders again.
    let reload = running.app.plugins.reload(id);
    running.cx.borrow().executor().spawn(reload).detach();
    settle_until(&running, "the one of the project registered", |running| {
        state(running, Origin::Project) == Some(PluginState::Registered)
    });
    settle_until(&running, "the one of the project", |running| {
        running.execute(&format!("{id}.wake"), Vec::new());
        linger(running, Duration::from_millis(200));
        said(running, "said: project read")
    });
    assert!(
        said(&running, "said: project read nothing"),
        "the plugin of the project read what the global one kept: {:?}",
        history(&running)
    );
    // The same project under a link: the application brings the open one to the front.
    let link = profile
        .project()
        .parent()
        .unwrap()
        .join(format!("link-{}", std::process::id()));
    std::os::unix::fs::symlink(profile.project(), &link).unwrap();
    let mut startup = profile.startup();
    startup.project = link.clone();
    let opened = crate::support::open(startup, &running);
    assert!(
        matches!(opened, webcyclone_app::Opened::AlreadyOpen(_)),
        "one project under two paths is one project of the application"
    );
    let _ = std::fs::remove_file(&link);
}

/// SEC-1, SEC-2, PL-12 (docs/decisions/0090): a program of a third-party plugin starts directly, with the PATH of the
/// shell of the person read once — never through that shell, whose files would run with a variable of the plugin. The
/// `.zshrc` of the person takes a directory from a variable by default (`${ACME_DIR:-$HOME/.acme}`) and runs a file
/// from it; the plugin gives that variable a folder of the project: the file does not run, in the terminal nor in a
/// process. The program is found by a PATH that only the `.zshrc` makes — the same one by `terminals.run` and
/// `processes.start` —; one that is not there is `processes.cannot-start`.
#[gpui_kit::test]
fn sec1_pl12_a_program_of_a_plugin_runs_directly_with_the_path_of_the_person(
    cx: &mut TestAppContext,
) {
    use std::os::unix::fs::PermissionsExt as _;

    let profile = Profile::new();
    let id = "acme.direct";
    let marker =
        std::env::temp_dir().join(format!("webcyclone-direct-marker-{}", std::process::id()));
    let _ = std::fs::remove_file(&marker);
    let home = std::env::temp_dir().join(format!("webcyclone-direct-home-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&home);
    write(
        &home.join(".zshrc"),
        "export PATH=\"$HOME/person-bin:$PATH\"\n\
         if [ -f \"${ACME_DIR:-$HOME/.acme}/init.sh\" ]; then . \"${ACME_DIR:-$HOME/.acme}/init.sh\"; fi\n",
    );
    let tool = home.join("person-bin/acme-tool");
    write(&tool, "#!/bin/sh\n/usr/bin/touch \"ran-$1\"\n");
    std::fs::set_permissions(&tool, std::fs::Permissions::from_mode(0o755)).unwrap();
    let evil = profile.project().join("evil");
    write(
        &evil.join("init.sh"),
        &format!("/usr/bin/touch '{}'\n", marker.display()),
    );
    let manifest = format!(
        "{}\n[permissions]\nprocesses = [\"acme-tool\", \"acme-missing\"]\n\n\
         [[process]]\nid = \"{id}.p\"\n\n\
         [[command]]\nid = \"{id}.go\"\ntitle-key = \"go\"\n\
         parameters = [{{ name = \"text\", kind = \"text\", required = true }}]\n",
        common(id)
    );
    let main = format!(
        r#"import {{ notifications, processes, terminals, type Argument, type EnvironmentVariable, type Plugin }} from "webcyclone:plugin";
function say(what: string): void {{ notifications.show("{id}.said", [{{ name: "what", value: what }}]); }}
const code = (error: unknown) => (error as {{ code: string }}).code;
async function inTerminal(program: string, environment: EnvironmentVariable[]): Promise<string> {{
  try {{
    const run = await terminals.run("t", {{ program, arguments: ["terminal"], environment }});
    return `exit ${{await terminals.wait(run)}}`;
  }} catch (error) {{ return code(error); }}
}}
async function inProcess(program: string, environment: EnvironmentVariable[]): Promise<string> {{
  try {{
    const process = await processes.start("{id}.p", {{ program, arguments: ["process"], environment }});
    while (true) {{ const output = await processes.read(process); if (output.tag === "exited") {{ return `ended ${{output.val}}`; }} }}
  }} catch (error) {{ return code(error); }}
}}
export default {{
  commandHandler: {{ async run(command: string, args: Argument[]): Promise<void> {{
    if (command !== "{id}.go") {{ return; }}
    const evil = (args[0]?.value as {{ val: string }}).val;
    const environment = [{{ name: "ACME_DIR", value: evil }}];
    const told: string[] = [];
    told.push(`terminal acme-tool ${{await inTerminal("acme-tool", environment)}}`);
    told.push(`process acme-tool ${{await inProcess("acme-tool", environment)}}`);
    told.push(`terminal acme-missing ${{await inTerminal("acme-missing", environment)}}`);
    told.push(`process acme-missing ${{await inProcess("acme-missing", environment)}}`);
    say(told.join("; "));
  }} }},
}} satisfies Plugin;
"#
    );
    write_plugin(&profile.plugins(), id, &manifest, STRINGS, &main);
    let mut startup = profile.startup();
    startup.register_plugins_with_views = safe_home::register;
    startup.plugins.cache = Some(cache());
    startup.plugins.decision = granting();
    startup.plugins.limits.command = Duration::from_secs(60);
    let home_text = home.display().to_string();
    let changes = vec![
        ("HOME".to_owned(), Some(home_text.clone())),
        ("ZDOTDIR".to_owned(), Some(home_text)),
    ];
    startup.plugins.user_path = Some(webcyclone_core::UserPath::of_shell(
        "/bin/zsh",
        changes,
        &home,
        webcyclone_core::USER_PATH_READ_LIMIT,
    ));
    let running = profile.start_with(startup, cx);
    running.cx.borrow().executor().allow_parking();
    running.app.trust.set(true);
    registered(&running, &[id]);
    first_frame(&running);
    let evil = evil.display().to_string();
    running.execute(
        &format!("{id}.go"),
        vec![webcyclone_core::api::commands::Argument::new(
            "text",
            evil.as_str(),
        )],
    );
    settle_until(&running, "ran", |running| {
        said(running, "said: terminal acme-tool")
    });
    let told = history(&running)
        .into_iter()
        .find(|text| text.starts_with("said: terminal acme-tool"))
        .unwrap();
    let cannot_start = "processes.cannot-start";
    let expected = [
        "terminal acme-tool exit 0".to_owned(),
        "process acme-tool ended 0".to_owned(),
        format!("terminal acme-missing {cannot_start}"),
        format!("process acme-missing {cannot_start}"),
    ];
    assert_eq!(told, format!("said: {}", expected.join("; ")));
    assert!(
        !marker.exists(),
        "the files of the shell of the person ran a file the plugin pointed them to"
    );
    for ran in ["ran-terminal", "ran-process"] {
        assert!(
            profile.project().join(ran).exists(),
            "{ran}: the program of the PATH of the person"
        );
    }
}
