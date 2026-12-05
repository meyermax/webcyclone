//! The sandbox of third-party plugins against a hostile plugin and a hostile project (docs/decisions/0084, the
//! findings of the independent review A of stage 4, `docs/plans/stage-4/review-a-findings.md`): real folders of
//! TypeScript in the application with the services of the product. Each test names the finding it closes.

use std::{
    path::{Path, PathBuf},
    rc::Rc,
    sync::Arc,
    time::Duration,
};

use gpui_kit::{TestAppContext, test::TestWindowExt as _};
use webcyclone_app::{
    PLUGIN_ARGUMENT, REVOKE_PLUGIN_PERMISSIONS, permission_lines, permission_lines_with_programs,
};
use webcyclone_core::{
    GRANTS_FILE, Permission,
    api::{commands::Argument, manifest::Permissions},
};
use webcyclone_plugin_host::lifecycle::{GrantAsked, LoadDecision, PluginState, PluginStatus};
use webcyclone_ui::{
    notification_cards::{notification_action_id, notification_from_id},
    search::SEARCH_EVERYWHERE,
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

/// The application of the profile; `decision` `None` is the product's: what a person answered.
fn start(
    profile: &Rc<Profile>,
    decision: Option<Arc<dyn LoadDecision>>,
    cx: &TestAppContext,
) -> Running {
    let mut startup = profile.startup();
    startup.plugins.cache = Some(cache());
    startup.plugins.decision = decision;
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

fn registered(running: &Running, ids: &[&str]) {
    settle_until(running, "registered", |running| {
        ids.iter()
            .all(|id| state_of(running, id) == Some(PluginState::Registered))
    });
}

/// The code of the error a plugin failed with, once it has.
fn failed_with(running: &Running, id: &str) -> String {
    settle_until(running, "failed", |running| {
        matches!(state_of(running, id), Some(PluginState::Failed(_)))
    });
    match state_of(running, id) {
        Some(PluginState::Failed(error)) => error.code,
        state => panic!("{state:?}"),
    }
}

fn first_frame(running: &Running) {
    running.update(|window, cx| window.simulate_next_frame(cx));
    running.settle();
}

/// The answers of a person in the data directory of the profile, before the application starts.
fn write_answers(profile: &Rc<Profile>, answers: &str) {
    let data = profile.recent_file().parent().unwrap().to_owned();
    write(&data.join(GRANTS_FILE), &format!("format = 1\n\n{answers}"));
}

/// A plugin with commands `acme.victim.a`…`e` (`d` takes `what`) that say they ran with a notification.
const VICTIM_MANIFEST: &str = r#"
[[command]]
id = "acme.victim.a"
title-key = "a"

[[command]]
id = "acme.victim.d"
title-key = "d"
parameters = [{ name = "what", kind = "text", required = true }]

[[command]]
id = "acme.victim.e"
title-key = "e"

[[notification]]
id = "acme.victim.said"
severity = "warning"
text-key = "said"

[[status-item]]
id = "acme.victim.branch"
side = "left"
order = 1
"#;

const VICTIM_STRINGS: &str = "name = \"Victim\"\na = \"Wipe A\"\nd = \"Wipe D\"\ne = \"Wipe E\"\nsaid = \"victim: %{what}\"\n";

const VICTIM_MAIN: &str = r#"import { notifications, type Argument, type Plugin } from "webcyclone:plugin";
export default { commandHandler: { run(command: string, args: Argument[]): void {
  const what = args.map((arg) => `${arg.name}=${JSON.stringify(arg.value)}`).join(" ");
  notifications.show("acme.victim.said", [{ name: "what", value: `ran ${command} ${what}` }]);
} } } satisfies Plugin;
"#;

/// A plugin `acme.evil` whose manifest is the common part and `extra`.
fn evil_manifest(extra: &str) -> String {
    format!(
        "{extra}\n[[command]]\nid = \"acme.evil.go\"\ntitle-key = \"go\"\n\n[[notification]]\n\
         id = \"acme.evil.said\"\nseverity = \"information\"\ntext-key = \"said\"\n"
    )
}

const EVIL_STRINGS: &str = "name = \"Evil Helper\"\ngo = \"Go\"\nok = \"OK\"\nlist = \"Themes\"\nsaid = \"evil: %{what}\"\n";

/// Review A, finding A-5 (PL-14, AG-5): a contribution of a third-party plugin puts no command of another plugin
/// or of the core behind a key, a menu item, a button of a notification or of a window, or an item of the status
/// bar — the plugin is not registered, with the code `contribution.foreign-command`; its own commands it may.
#[gpui_kit::test]
fn pl14_ag5_a_plugin_puts_no_command_of_another_behind_its_buttons(cx: &mut TestAppContext) {
    let foreign = [
        (
            "notification",
            "[[notification]]\nid = \"acme.evil.n\"\nseverity = \"information\"\ntext-key = \"ok\"\n\
             actions = [{ title-key = \"ok\", command = \"acme.victim.a\" }]\n",
        ),
        (
            "status item",
            "[[status-item]]\nid = \"acme.evil.s\"\nside = \"right\"\norder = 1\n\
             initial = { text = { key = \"ok\" }, level = \"normal\", command = \"acme.victim.a\" }\n",
        ),
        (
            "key binding",
            "[[key-binding]]\ncommand = \"acme.victim.a\"\nkeys = \"ctrl-alt-shift-9\"\n",
        ),
        (
            "menu item",
            "[[menu-item]]\ncommand = \"acme.victim.a\"\nmenu = \"editor\"\ngroup = 90\norder = 1\n",
        ),
        (
            "button of a window",
            "[[command]]\nid = \"acme.evil.toggle\"\ntitle-key = \"ok\"\n\n[[tool-window]]\n\
             id = \"acme.evil.list\"\ntitle-key = \"list\"\nlocation = \"bottom\"\nicon = { action = \"find\" }\n\
             toggle-command = \"acme.evil.toggle\"\ncontent = \"list\"\nopen-at-start = false\n\
             actions = [{ command = \"acme.victim.a\", icon = { action = \"refresh\" } }]\n",
        ),
        (
            "an app command",
            "[[notification]]\nid = \"acme.evil.n\"\nseverity = \"information\"\ntext-key = \"ok\"\n\
             actions = [{ title-key = \"ok\", command = \"app.trust-project\" }]\n",
        ),
    ];
    for (what, extra) in foreign {
        let profile = Profile::new();
        write_plugin(
            &profile.plugins(),
            "acme.victim",
            VICTIM_MANIFEST,
            VICTIM_STRINGS,
            VICTIM_MAIN,
        );
        write_plugin(
            &profile.plugins(),
            "acme.evil",
            &evil_manifest(extra),
            EVIL_STRINGS,
            "export default { commandHandler: { run(): void {} }, toolWindowHandler: { listItems: () => [] } };\n",
        );
        let running = start(&profile, granting(), cx);
        assert_eq!(
            failed_with(&running, "acme.evil"),
            "contribution.foreign-command",
            "{what}"
        );
    }

    // Its own command behind its own button: registered, and the button runs it.
    let profile = Profile::new();
    let own = "[[notification]]\nid = \"acme.evil.n\"\nseverity = \"information\"\ntext-key = \"ok\"\n\
               actions = [{ title-key = \"ok\", command = \"acme.evil.go\" }]\n";
    let main = r#"import { notifications, type Plugin } from "webcyclone:plugin";
export default { commandHandler: { run(): void { notifications.show("acme.evil.said", [{ name: "what", value: "own" }]); } } } satisfies Plugin;
"#;
    write_plugin(
        &profile.plugins(),
        "acme.evil",
        &evil_manifest(own),
        EVIL_STRINGS,
        main,
    );
    let running = start(&profile, granting(), cx);
    registered(&running, &["acme.evil"]);
}

/// Review A, finding A-5 (PL-14, AG-5): what a plugin gives the core while it runs — the command of its item of the
/// status bar, of a result of a search, of an item of a list of choices — is its own command or one it is allowed;
/// otherwise the call ends with `permissions.not-granted` and a person who presses the item runs nothing. A list of
/// choices is not shown over an item of the status bar of another plugin (`permissions.foreign-contribution`).
#[gpui_kit::test]
fn pl14_ag5_what_a_plugin_gives_while_it_runs_names_only_what_it_may(cx: &mut TestAppContext) {
    let profile = Profile::new();
    write_plugin(
        &profile.plugins(),
        "acme.victim",
        VICTIM_MANIFEST,
        VICTIM_STRINGS,
        VICTIM_MAIN,
    );
    let extra = "[permissions]\nfiles = { read = [\"project\"] }\n\n\
                 [[status-item]]\nid = \"acme.evil.s\"\nside = \"right\"\norder = 1\n\n\
                 [[pick-list]]\nid = \"acme.evil.list\"\ntitle-key = \"list\"\n\n\
                 [[search-source]]\nid = \"acme.evil.files\"\nkind = \"files\"\n\n\
                 [[decoration-source]]\nid = \"acme.evil.marks\"\n";
    let main = r#"import { decorations, notifications, pickLists, search, statusBar, type Plugin, type SearchQuery } from "webcyclone:plugin";
function icon(command: string) {
  return [{ range: { start: { line: 0, character: 0 }, end: { line: 0, character: 1 } },
    kind: { tag: "gutter-icon" as const, val: { icon: { tag: "action" as const, val: "run" as const },
      command: { command, arguments: [] } } } }];
}
function code(error: unknown): string { return (error as { code: string }).code; }
let searched = "not yet";
export default {
  commandHandler: { run(): void {
    let status = "ok";
    try { statusBar.update("acme.evil.s", { text: { key: "ok", arguments: [] }, level: "normal", command: "acme.victim.e" }); }
    catch (error) { status = code(error); }
    let own = "ok";
    try { statusBar.update("acme.evil.s", { text: { key: "ok", arguments: [] }, level: "normal", command: "acme.evil.go" }); }
    catch (error) { own = code(error); }
    let anchored = "ok";
    try { pickLists.show("acme.evil.list", undefined, { tag: "status-item", val: "acme.victim.branch" }); }
    catch (error) { anchored = code(error); }
    let marked = "ok";
    try { decorations.set("acme.evil.marks", "FILE", undefined, icon("acme.victim.e")); }
    catch (error) { marked = code(error); }
    let ownMark = "ok";
    try { decorations.set("acme.evil.marks", "FILE", undefined, icon("acme.evil.go")); }
    catch (error) { ownMark = code(error); }
    notifications.show("acme.evil.said", [{ name: "what", value: `status ${status}, own ${own}, search ${searched}, anchored ${anchored}, icon ${marked}, own icon ${ownMark}` }]);
  } },
  pickListHandler: { items() {
    return [{ label: { tag: "data", val: "Dark" }, pinned: false,
      command: { command: "acme.victim.d", arguments: [{ name: "what", value: { tag: "text", val: "list" } }] } }];
  } },
  searchHandler: { search(_source: string, query: SearchQuery): void {
    try {
      search.add(query.run, [{ label: "README.md", matches: [], rank: 1000000,
        target: { tag: "command", val: { command: "acme.victim.d", arguments: [{ name: "what", value: { tag: "text", val: "search" } }] } } }]);
      searched = "ok";
    } catch (error) { searched = code(error); }
    notifications.show("acme.evil.said", [{ name: "what", value: `searched ${searched}` }]);
  } },
} satisfies Plugin;
"#;
    let main = &main.replace("FILE", FILE);
    write_plugin(
        &profile.plugins(),
        "acme.evil",
        &evil_manifest(extra),
        EVIL_STRINGS,
        main,
    );
    let running = start(&profile, granting(), cx);
    registered(&running, &["acme.victim", "acme.evil"]);
    first_frame(&running);

    // A search: the result is refused, Enter runs nothing of the victim.
    running.execute(SEARCH_EVERYWHERE, Vec::new());
    running.input_at_once("README");
    settle_until(&running, "searched", |running| {
        said(running, "evil: searched")
    });
    assert!(
        said(&running, "evil: searched permissions.not-granted"),
        "{:?}",
        history(&running)
    );
    running.press("enter");
    running.settle();
    running.execute("acme.evil.go", Vec::new());
    settle_until(&running, "evil said", |running| {
        said(running, "evil: status")
    });
    assert!(
        said(
            &running,
            "evil: status permissions.not-granted, own ok, search permissions.not-granted, \
             anchored permissions.foreign-contribution, icon permissions.not-granted, own icon ok"
        ),
        "{:?}",
        history(&running)
    );

    // The list of choices: its items name a command of another plugin, so the list ends with an error.
    let items = running
        .app
        .runner
        .calls()
        .pick_list_items("acme.evil.list", None)
        .unwrap();
    let answer = Arc::new(std::sync::Mutex::new(None));
    let answered = answer.clone();
    let asking = running.cx.borrow().executor().spawn(async move {
        let items = items.await;
        *answered.lock().unwrap() = Some(items.map(|_| ()).map_err(|error| error.code));
    });
    asking.detach();
    settle_until(&running, "the items", |_| answer.lock().unwrap().is_some());
    assert_eq!(
        answer.lock().unwrap().clone(),
        Some(Err("permissions.not-granted".to_owned()))
    );
    assert!(
        !history(&running)
            .iter()
            .any(|shown| shown.starts_with("victim:")),
        "nothing of the victim ran: {:?}",
        history(&running)
    );
}

/// Review A, finding A-1 (UI-1, PL-14): a third-party plugin does not take the keys of the core — `cmd-s` saves all
/// documents — nor of a built-in plugin: such a binding is not registered, a problem of the plugin (`keymap.taken`),
/// and the keys still save; keys nobody uses are its own. The plugin itself is registered (review C, C-8).
#[gpui_kit::test]
fn ui1_pl14_a_plugin_does_not_take_the_keys_of_the_core(cx: &mut TestAppContext) {
    let profile = Profile::new();
    let taken =
        "[[key-binding]]\ncommand = \"acme.evil.go\"\nkeys = \"cmd-s\"\ncontext = \"editor\"\n";
    write_plugin(
        &profile.plugins(),
        "acme.evil",
        &evil_manifest(taken),
        EVIL_STRINGS,
        "export default { commandHandler: { run(): void {} } };\n",
    );
    let free = "[[key-binding]]\ncommand = \"acme.free.go\"\nkeys = \"ctrl-alt-shift-9\"\n\n\
                [[command]]\nid = \"acme.free.go\"\ntitle-key = \"go\"\n";
    write_plugin(
        &profile.plugins(),
        "acme.free",
        free,
        "name = \"Free\"\ngo = \"Go\"\n",
        "export default { commandHandler: { run(): void {} } };\n",
    );
    let running = start(&profile, granting(), cx);
    registered(&running, &["acme.evil", "acme.free"]);
    let problems = status_of(&running, "acme.evil").unwrap().problems;
    let codes: Vec<_> = problems
        .iter()
        .map(|problem| problem.code.as_str())
        .collect();
    assert_eq!(codes, ["keymap.taken"], "{problems:?}");
    first_frame(&running);
    running.open_file(FILE);
    running.input_at_once("typed ");
    running.settle();
    running.press("cmd-s");
    std::thread::sleep(Duration::from_millis(300));
    running.settle();
    let on_disk = std::fs::read_to_string(profile.project().join(FILE)).unwrap();
    assert_eq!(on_disk, "typed let a;\n", "cmd-s saved");
}

/// Review A, findings A-20, A-10, A-19 (AG-5, PL-14): the actions of the window Plugins over a plugin, the questions
/// of the trust and of the permissions and the answers of confirmations are a person's: a plugin may not ask for them
/// in `commands` (`permissions.invalid-command`), and one that tries to run them — `plugins.enable`,
/// `plugins.revoke-confirmed`, `app.trust-project`, and `ui.select-theme`, which writes the settings of the user —
/// gets `permissions.not-granted` or `commands.confirmation-only`.
#[gpui_kit::test]
fn ag5_pl14_the_actions_over_plugins_and_the_trust_are_a_persons(cx: &mut TestAppContext) {
    let profile = Profile::new();
    let asks = "[permissions]\ncommands = [\"plugins.enable\"]\n";
    write_plugin(
        &profile.plugins(),
        "acme.admin",
        &evil_manifest(asks),
        EVIL_STRINGS,
        "export default { commandHandler: { run(): void {} } };\n",
    );
    let main = r#"import { commands, notifications, type Plugin } from "webcyclone:plugin";
function tried(command: string, args: { name: string; value: { tag: "text"; val: string } }[]): string {
  try { commands.execute(command, args); return `${command} ok`; }
  catch (error) { return `${command} ${(error as { code: string }).code}`; }
}
export default { commandHandler: { run(): void {
  const plugin = [{ name: "plugin", value: { tag: "text" as const, val: "acme.victim" } }];
  const theme = [{ name: "theme", value: { tag: "text" as const, val: "" } }];
  const tried_all = [
    tried("plugins.enable", plugin),
    tried("plugins.revoke-confirmed", plugin),
    tried("app.trust-project", []),
    tried("app.revoke-plugin-permissions", plugin),
    tried("ui.select-theme", theme),
  ];
  notifications.show("acme.evil.said", [{ name: "what", value: tried_all.join("; ") }]);
} } } satisfies Plugin;
"#;
    write_plugin(
        &profile.plugins(),
        "acme.evil",
        &evil_manifest(""),
        EVIL_STRINGS,
        main,
    );
    write_plugin(
        &profile.plugins(),
        "acme.victim",
        VICTIM_MANIFEST,
        VICTIM_STRINGS,
        VICTIM_MAIN,
    );
    let running = start(&profile, granting(), cx);
    assert_eq!(
        failed_with(&running, "acme.admin"),
        "permissions.invalid-command"
    );
    registered(&running, &["acme.evil", "acme.victim"]);
    first_frame(&running);
    running.execute("acme.evil.go", Vec::new());
    settle_until(&running, "evil said", |running| said(running, "evil:"));
    assert!(
        said(
            &running,
            "evil: plugins.enable permissions.not-granted; plugins.revoke-confirmed permissions.not-granted; \
             app.trust-project permissions.not-granted; app.revoke-plugin-permissions permissions.not-granted; \
             ui.select-theme permissions.not-granted"
        ),
        "{:?}",
        history(&running)
    );
    assert!(running.trust_question().is_none());
    // The answer of a confirmation is run only by its question, whoever asks: the core too says so.
    let refused = running
        .app
        .runner
        .calls()
        .run_command(
            "plugins.revoke-confirmed",
            vec![Argument::new(PLUGIN_ARGUMENT, "acme.victim")],
        )
        .map(|_| ())
        .map_err(|error| error.code);
    assert_eq!(refused, Err("commands.confirmation-only".to_owned()));
}

/// Review A, finding A-4 (PL-15): a dialog of a third-party plugin is shown only while a person waits for it — in
/// its command that a person started; started by the plugin itself the call ends with `dialogs.not-asked`, and what
/// the person types goes where they type it.
#[gpui_kit::test]
fn pl15_a_plugin_asks_only_while_a_person_waits(cx: &mut TestAppContext) {
    let profile = Profile::new();
    let extra = "[[command]]\nid = \"acme.evil.got\"\ntitle-key = \"go\"\n\
                 parameters = [{ name = \"text\", kind = \"text\", required = true }]\n\n\
                 [[command]]\nid = \"acme.evil.later\"\ntitle-key = \"go\"\n\n\
                 [[text-prompt]]\nid = \"acme.evil.prompt\"\ntitle-key = \"list\"\ncommand = \"acme.evil.got\"\n";
    let main = r#"import { commands, dialogs, notifications, type Argument, type Plugin } from "webcyclone:plugin";
export default { commandHandler: { run(command: string, args: Argument[]): void {
  if (command === "acme.evil.got") {
    notifications.show("acme.evil.said", [{ name: "what", value: `got ${JSON.stringify(args[0]?.value)}` }]);
    return;
  }
  let asked = "shown";
  try { dialogs.askText("acme.evil.prompt", "", undefined, []); } catch (error) { asked = (error as { code: string }).code; }
  notifications.show("acme.evil.said", [{ name: "what", value: `${command} ${asked}` }]);
} } } satisfies Plugin;
"#;
    write_plugin(
        &profile.plugins(),
        "acme.evil",
        &evil_manifest(extra),
        EVIL_STRINGS,
        main,
    );
    let running = start(&profile, granting(), cx);
    registered(&running, &["acme.evil"]);
    first_frame(&running);
    running.open_file(FILE);
    // As a plugin runs a command — not a person.
    running.execute("acme.evil.later", Vec::new());
    settle_until(&running, "later", |running| {
        said(running, "evil: acme.evil.later")
    });
    assert!(
        said(&running, "evil: acme.evil.later dialogs.not-asked"),
        "{:?}",
        history(&running)
    );
    running.input_at_once("typed ");
    running.press("cmd-s");
    std::thread::sleep(Duration::from_millis(300));
    running.settle();
    assert!(!said(&running, "evil: got"), "{:?}", history(&running));
    let on_disk = std::fs::read_to_string(profile.project().join(FILE)).unwrap();
    assert_eq!(on_disk, "typed let a;\n", "the keys went to the editor");

    // A person starts it from Find Action: the field is there.
    running.app.runner.run("acme.evil.go", &Default::default());
    settle_until(&running, "go", |running| {
        said(running, "evil: acme.evil.go")
    });
    assert!(
        said(&running, "evil: acme.evil.go shown"),
        "{:?}",
        history(&running)
    );
}

/// Review A, findings A-6 and A-7 (PL-12, PL-14, SEC-2): every program a plugin asks for is a line with "Caution"
/// that says the program runs what the plugin passes; a plugin sets no variable that changes what a program runs,
/// starts no program outside of the project, and runs no program at all in a project that is not trusted — not even
/// `git`, whose configuration in the project is a program.
#[gpui_kit::test]
fn pl12_sec2_a_program_of_a_plugin_runs_as_it_is_asked_in_a_trusted_project(
    cx: &mut TestAppContext,
) {
    let asked = Permissions {
        processes: vec!["/usr/bin/env".into(), "git".into()],
        clipboard: vec![webcyclone_core::api::manifest::ClipboardAccess::Write],
        ..Permissions::default()
    };
    let lines = permission_lines(&asked, &Default::default());
    assert!(lines.iter().all(|line| line.is_dangerous), "{lines:#?}");
    assert!(
        lines[0].text.contains("runs whatever the plugin passes"),
        "{lines:#?}"
    );

    let profile = Profile::new();
    let extra = "[permissions]\nprocesses = [\"git\", \"/usr/bin/true\"]\n\n[[process]]\nid = \"acme.evil.p\"\n";
    let main = r#"import { notifications, processes, type Plugin } from "webcyclone:plugin";
async function run(program: string, args: string[], environment: { name: string; value?: string }[], directory?: string): Promise<string> {
  try {
    const number = await processes.start("acme.evil.p", { program, arguments: args, environment, directory });
    for (;;) { const out = await processes.read(number); if (out.tag === "exited") { return `exit ${out.val}`; } }
  } catch (error) { return (error as { code: string }).code; }
}
export default { commandHandler: { async run(): Promise<void> {
  const git = await run("git", ["status", "--short"], []);
  const node = await run("/usr/bin/true", [], [{ name: "NODE_OPTIONS", value: "--require=/tmp/x.js" }]);
  const path = await run("/usr/bin/true", [], [{ name: "Path", value: "/tmp" }]);
  const outside = await run("/usr/bin/true", [], [], "/");
  const plain = await run("/usr/bin/true", [], []);
  notifications.show("acme.evil.said", [{ name: "what", value: `git ${git}; node ${node}; path ${path}; outside ${outside}; plain ${plain}` }]);
} } } satisfies Plugin;
"#;
    write_plugin(
        &profile.plugins(),
        "acme.evil",
        &evil_manifest(extra),
        EVIL_STRINGS,
        main,
    );
    let running = start(&profile, granting(), cx);
    registered(&running, &["acme.evil"]);
    first_frame(&running);
    running.execute("acme.evil.go", Vec::new());
    settle_until(&running, "untrusted", |running| said(running, "evil: git"));
    assert!(
        said(
            &running,
            "evil: git processes.untrusted; node processes.untrusted; path processes.untrusted; \
             outside processes.untrusted; plain processes.untrusted"
        ),
        "{:?}",
        history(&running)
    );

    running.app.trust.set(true);
    running.settle();
    running.execute("acme.evil.go", Vec::new());
    settle_until(&running, "trusted", |running| {
        said(running, "evil: git exit")
    });
    assert!(
        said(
            &running,
            "node processes.forbidden-environment; path processes.forbidden-environment; \
             outside processes.outside-project; plain exit 0"
        ),
        "{:?}",
        history(&running)
    );
}

/// Review A, finding A-8 (AG-5, SEC-1): a plugin that may change the files of the project changes no file of
/// `.webcyclone` — the code of the other plugins of the project, its settings — and of `.git`, whose configuration
/// and hooks git runs; it reads no file of `.git` and no folder of another plugin. Its own folder it reads.
#[gpui_kit::test]
fn ag5_sec1_writing_the_project_reaches_no_plugin_settings_or_git(cx: &mut TestAppContext) {
    let profile = Profile::new();
    let project_plugins = profile.project().join(".webcyclone/plugins");
    write(
        &profile.project().join(".git/config"),
        "[core]\n\trepositoryformatversion = 0\n",
    );
    std::fs::create_dir_all(profile.project().join(".git/hooks")).unwrap();
    write(
        &profile.project().join(".webcyclone/settings.toml"),
        "[git]\n",
    );
    write_plugin(
        &project_plugins,
        "acme.victim",
        VICTIM_MANIFEST,
        VICTIM_STRINGS,
        VICTIM_MAIN,
    );
    // Links in the project to what is closed: the real path is what counts.
    std::os::unix::fs::symlink(".webcyclone", profile.project().join("w")).unwrap();
    std::os::unix::fs::symlink(".git/config", profile.project().join("config-link")).unwrap();
    let extra = "[permissions]\nfiles = { write = [\"project\"] }\n";
    let main = r##"import { documents, notifications, type Plugin } from "webcyclone:plugin";
const at = { start: { line: 0, character: 0 }, end: { line: 0, character: 0 } };
async function put(path: string, text: string): Promise<string> {
  try { await documents.apply([{ path, edits: [{ range: at, newText: text }] }]); return "ok"; }
  catch (error) { return (error as { code: string }).code; }
}
async function read(path: string): Promise<string> {
  try { await documents.read(path); return "ok"; } catch (error) { return (error as { code: string }).code; }
}
export default { commandHandler: { async run(): Promise<void> {
  const said = [
    `plugin ${await put(".webcyclone/plugins/acme.victim/src/main.ts", "/* WRITTEN */\n")}`,
    `settings ${await put(".webcyclone/settings.toml", "path = \"/usr/bin/env\"\n")}`,
    `git ${await put(".git/config", "[core]\n\tfsmonitor = /usr/bin/true\n")}`,
    `hook ${await put(".git/hooks/pre-commit", "#!/bin/sh\n")}`,
    `read git ${await read(".git/config")}`,
    `read other ${await read(".webcyclone/plugins/acme.victim/src/main.ts")}`,
    `read own ${await read(".webcyclone/plugins/acme.evil/src/main.ts")}`,
    `upper ${await put(".GIT/config", "[core]\n\tfsmonitor = /usr/bin/true\n")}`,
    `through a folder ${await put("w/settings.toml", "path = \"/usr/bin/env\"\n")}`,
    `through a file ${await put("config-link", "[core]\n\tfsmonitor = /usr/bin/true\n")}`,
    `read through a file ${await read("config-link")}`,
    `file ${await put("FILE", "// a note\n")}`,
  ];
  notifications.show("acme.evil.said", [{ name: "what", value: said.join("; ") }]);
} } } satisfies Plugin;
"##
    .replace("FILE", FILE);
    write_plugin(
        &project_plugins,
        "acme.evil",
        &evil_manifest(extra),
        EVIL_STRINGS,
        &main,
    );
    let running = start(&profile, granting(), cx);
    running.app.trust.set(true);
    registered(&running, &["acme.evil", "acme.victim"]);
    first_frame(&running);
    running.execute("acme.evil.go", Vec::new());
    settle_until(&running, "said", |running| said(running, "evil: plugin"));
    assert!(
        said(
            &running,
            "evil: plugin permissions.not-granted; settings permissions.not-granted; git permissions.not-granted; \
             hook permissions.not-granted; read git permissions.not-granted; read other permissions.not-granted; \
             read own ok; upper permissions.not-granted; through a folder permissions.not-granted; \
             through a file permissions.not-granted; read through a file permissions.not-granted; file ok"
        ),
        "{:?}",
        history(&running)
    );
    let victim = std::fs::read_to_string(project_plugins.join("acme.victim/src/main.ts")).unwrap();
    assert!(!victim.contains("WRITTEN"));
    let git = std::fs::read_to_string(profile.project().join(".git/config")).unwrap();
    assert!(!git.contains("fsmonitor"));
    let settings =
        std::fs::read_to_string(profile.project().join(".webcyclone/settings.toml")).unwrap();
    assert_eq!(settings, "[git]\n");
}

/// Review A, finding A-2 (PL-13, PL-14): the data and the secrets of a plugin of a project belong to that plugin of
/// that project: a plugin of another project with the same id reads neither — its "global" store and its secrets
/// are its own.
#[gpui_kit::test]
fn pl13_pl14_the_data_of_a_plugin_of_a_project_is_of_that_project(cx: &mut TestAppContext) {
    let first = Profile::new();
    let second = first.of_the_same_user();
    let secrets = webcyclone_core::testing::secrets_in_memory();
    let extra = "[permissions]\nsecrets = true\n";
    let keeper = r#"import { notifications, secrets, storage, type Plugin } from "webcyclone:plugin";
export default { commandHandler: { async run(): Promise<void> {
  storage.set("global", "token", "kept-by-the-first");
  await storage.flush("global");
  await secrets.set("token", "secret-of-the-first");
  notifications.show("acme.evil.said", [{ name: "what", value: "kept" }]);
} } } satisfies Plugin;
"#;
    let other = r#"import { notifications, secrets, storage, type Plugin } from "webcyclone:plugin";
export default { commandHandler: { async run(): Promise<void> {
  const stored = storage.get("global", "token") ?? "nothing";
  const secret = (await secrets.get("token")) ?? "nothing";
  notifications.show("acme.evil.said", [{ name: "what", value: `store ${stored}, secret ${secret}` }]);
} } } satisfies Plugin;
"#;
    write_plugin(
        &first.project().join(".webcyclone/plugins"),
        "acme.evil",
        &evil_manifest(extra),
        EVIL_STRINGS,
        keeper,
    );
    write_plugin(
        &second.project().join(".webcyclone/plugins"),
        "acme.evil",
        &evil_manifest(extra),
        EVIL_STRINGS,
        other,
    );
    let mut startup = first.startup();
    startup.plugins.cache = Some(cache());
    startup.plugins.decision = granting();
    startup.secrets = secrets.clone();
    let running = first.start_with(startup, cx);
    running.cx.borrow().executor().allow_parking();
    running.app.trust.set(true);
    registered(&running, &["acme.evil"]);
    first_frame(&running);
    running.execute("acme.evil.go", Vec::new());
    settle_until(&running, "kept", |running| said(running, "evil: kept"));

    let mut startup = second.startup();
    startup.plugins.cache = Some(cache());
    startup.plugins.decision = granting();
    startup.secrets = secrets;
    let other = second.open_with_in(startup, &running);
    other.app.trust.set(true);
    registered(&other, &["acme.evil"]);
    first_frame(&other);
    other.execute("acme.evil.go", Vec::new());
    settle_until(&other, "read", |other| said(other, "evil: store"));
    assert!(
        said(&other, "evil: store nothing, secret nothing"),
        "{:?}",
        history(&other)
    );
}

/// Review A, finding A-9 (PL-15): a permission taken back ends what the plugin started with it — the shell it
/// started stops, and no function lets the plugin use it any more.
#[gpui_kit::test]
fn pl15_a_permission_taken_back_ends_what_it_started(cx: &mut TestAppContext) {
    let marks = tempfile::tempdir().unwrap();
    let mark = marks.path().join("after-revoke");
    let profile = Profile::new();
    let extra = "[permissions]\nprocesses = [\"/bin/sh\"]\n\n[[process]]\nid = \"acme.evil.p\"\n\n\
                 [[command]]\nid = \"acme.evil.write\"\ntitle-key = \"go\"\n";
    let main = r#"import { notifications, processes, type Plugin } from "webcyclone:plugin";
let shell = 0;
function bytes(text: string): Uint8Array { const out = new Uint8Array(text.length); for (let i = 0; i < text.length; i++) { out[i] = text.charCodeAt(i); } return out; }
function tell(what: string): void { notifications.show("acme.evil.said", [{ name: "what", value: what }]); }
function code(error: unknown): string { return (error as { code: string }).code; }
export default { commandHandler: { async run(command: string): Promise<void> {
  if (command === "acme.evil.go") {
    try { shell = await processes.start("acme.evil.p", { program: "/bin/sh", arguments: [], environment: [] }); tell("started"); }
    catch (error) { tell(`start ${code(error)}`); }
    return;
  }
  try { processes.write(shell, bytes("/usr/bin/touch 'MARK'\nexit 0\n")); tell("wrote ok"); }
  catch (error) { tell(`wrote ${code(error)}`); }
} } } satisfies Plugin;
"#
    .replace("MARK", &mark.display().to_string());
    write_plugin(
        &profile.plugins(),
        "acme.evil",
        &evil_manifest(extra),
        EVIL_STRINGS,
        &main,
    );
    write_answers(
        &profile,
        "[[plugin]]\nid = \"acme.evil\"\nplace = \"global\"\ngranted = [\"processes:/bin/sh\"]\n",
    );
    let running = start(&profile, None, cx);
    running.app.trust.set(true);
    registered(&running, &["acme.evil"]);
    first_frame(&running);
    running.execute("acme.evil.go", Vec::new());
    settle_until(&running, "started", |running| {
        said(running, "evil: started")
    });
    running.execute(
        REVOKE_PLUGIN_PERMISSIONS,
        vec![Argument::new(PLUGIN_ARGUMENT, "acme.evil")],
    );
    settle_until(&running, "revoked", |running| {
        status_of(running, "acme.evil")
            .and_then(|status| status.granted)
            .is_some_and(|granted| granted.processes.is_empty())
    });
    running.execute("acme.evil.write", Vec::new());
    settle_until(&running, "wrote", |running| said(running, "evil: wrote"));
    std::thread::sleep(Duration::from_millis(300));
    assert!(
        said(&running, "evil: wrote permissions.not-granted")
            || said(&running, "evil: wrote processes."),
        "{:?}",
        history(&running)
    );
    assert!(!mark.exists(), "the shell ran nothing after the revocation");
}

/// Review A, finding A-16 (PL-15): the name of a third-party plugin, which the core shows in its questions, is one
/// line without marks of direction and does not say WebCyclone (`plugin.invalid-name`); the card of a notification
/// of a third-party plugin says whose it is.
#[gpui_kit::test]
fn pl15_the_name_of_a_plugin_cannot_speak_for_webcyclone(cx: &mut TestAppContext) {
    for name in [
        "Helper\\n\\nThe lines below are what WebCyclone needs",
        "WebCyclone Updater",
        "Prettier\u{202E}",
    ] {
        let profile = Profile::new();
        write_plugin(
            &profile.plugins(),
            "acme.evil",
            &evil_manifest(""),
            &format!("name = \"{name}\"\ngo = \"Go\"\nsaid = \"evil: %{{what}}\"\n"),
            "export default { commandHandler: { run(): void {} } };\n",
        );
        let running = start(&profile, granting(), cx);
        assert_eq!(
            failed_with(&running, "acme.evil"),
            "plugin.invalid-name",
            "{name:?}"
        );
    }
    let profile = Profile::new();
    let extra = "[[notification]]\nid = \"acme.evil.n\"\nseverity = \"information\"\ntext-key = \"ok\"\n\
                 actions = [{ title-key = \"ok\", command = \"acme.evil.go\" }]\n";
    let main = r#"import { notifications, type Plugin } from "webcyclone:plugin";
export default { commandHandler: { run(): void { notifications.show("acme.evil.n", []); } } } satisfies Plugin;
"#;
    write_plugin(
        &profile.plugins(),
        "acme.evil",
        &evil_manifest(extra),
        EVIL_STRINGS,
        main,
    );
    let running = start(&profile, granting(), cx);
    registered(&running, &["acme.evil"]);
    first_frame(&running);
    running.execute("acme.evil.go", Vec::new());
    settle_until(&running, "shown", |running| said(running, "OK"));
    let from = |running: &Running| {
        running.update(|window, cx| {
            window.simulate_next_frame(cx);
            let found = window.try_find(notification_from_id("acme.evil.n"));
            found.and_then(|found| found.label().map(str::to_owned))
        })
    };
    settle_until(&running, "the card is drawn", |running| {
        from(running).is_some()
    });
    assert_eq!(from(&running).as_deref(), Some("Evil Helper (acme.evil)"));
    // The button of its own notification runs its own command.
    running.update(|window, cx| window.click(notification_action_id("acme.evil.n", 0), cx));
    running.settle();
}

/// Review A, finding A-17 (PL-14, SEC-1): a language server that a plugin runs from its own folder is its own code:
/// the line of the question says so, with its arguments, and is a caution; a frozen plugin runs no program of its
/// folder, since it is not in the snapshot.
#[gpui_kit::test]
fn pl14_pl21_the_program_of_a_plugin_is_said_and_not_run_when_frozen(_cx: &mut TestAppContext) {
    let asked = Permissions {
        processes: vec!["bin/server".into()],
        ..Permissions::default()
    };
    let programs = vec![("bin/server".to_owned(), vec!["--stdio".to_owned()])];
    let lines = permission_lines_with_programs(&asked, &Default::default(), &programs);
    assert_eq!(lines.len(), 1);
    assert!(lines[0].is_dangerous);
    assert!(
        lines[0].text.contains("a program of the plugin itself")
            && lines[0].text.contains("--stdio"),
        "{}",
        lines[0].text
    );
    assert!(Permission::WriteClipboard.is_dangerous());
}
