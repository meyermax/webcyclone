//! Whose name and whose hands: a plugin gives the program no command that is not its own, speaks for nobody else and
//! gives itself no right (PL-14, PL-15, AG-5).

use webcyclone_core::PERSON_ONLY_COMMANDS;
use webcyclone_ui::shell::cards::{action_key, from_key};

use super::kit::*;

/// A plugin `acme.victim` whose commands say that they ran.
const VICTIM_MANIFEST: &str = r#"
[[command]]
id = "acme.victim.d"
title-key = "go"
parameters = [{ name = "what", kind = "text", required = true }]

[[command]]
id = "acme.victim.e"
title-key = "go"

[[notification]]
id = "acme.victim.said"
severity = "warning"
text-key = "said"

[[status-item]]
id = "acme.victim.branch"
side = "left"
order = 1
"#;
const VICTIM_STRINGS: &str = "name = \"Victim\"\ngo = \"Wipe\"\nsaid = \"victim: %{what}\"\n";
const VICTIM_MAIN: &str = r#"import { notifications, type Argument, type Plugin } from "webcyclone:plugin";
export default { commandHandler: { run(command: string, _args: Argument[]): void {
  notifications.show("acme.victim.said", [{ name: "what", value: `ran ${command}` }]);
} } } satisfies Plugin;
"#;

/// PL-14, AG-5 (review A, A-5): what a plugin gives the program while it runs — the command of its item of the status
/// bar, of a result of a search, of an item of a list of choices, of an icon beside the code — is its own command or one
/// it is allowed: otherwise the call ends with `permissions.not-granted`, and a person who presses the item runs nothing.
/// A list of choices is not shown over an item of the status bar of another plugin.
#[test]
fn s7_pl14_ag5_what_a_plugin_gives_while_it_runs_names_only_what_it_may() {
    let profile = Profile::new();
    write_plugin(
        &profile.plugins(),
        "acme.victim",
        VICTIM_MANIFEST,
        VICTIM_STRINGS,
        VICTIM_MAIN,
    );
    let id = "acme.evil";
    let manifest = format!(
        "{}\n[permissions]\nfiles = {{ read = [\"project\"] }}\n\n\
         [[command]]\nid = \"{id}.go\"\ntitle-key = \"go\"\n\n\
         [[status-item]]\nid = \"{id}.s\"\nside = \"right\"\norder = 1\n\n\
         [[pick-list]]\nid = \"{id}.list\"\ntitle-key = \"list\"\n\n\
         [[search-source]]\nid = \"{id}.files\"\nkind = \"files\"\n\n\
         [[decoration-source]]\nid = \"{id}.marks\"\n",
        common(id)
    );
    let main = format!(
        r#"import {{ decorations, dialogs, notifications, pickLists, search, statusBar, type Plugin, type SearchQuery }} from "webcyclone:plugin";
{}
function icon(command: string) {{
  return [{{ range: {{ start: {{ line: 0, character: 0 }}, end: {{ line: 0, character: 1 }} }},
    kind: {{ tag: "gutter-icon" as const, val: {{ icon: {{ tag: "action" as const, val: "run" as const }},
      command: {{ command, arguments: [] }} }} }} }}];
}}
function tried(act: () => void): string {{ try {{ act(); return "ok"; }} catch (error) {{ return code(error); }} }}
const status = (command: string) => tried(() => statusBar.update("{id}.s", {{ text: {{ key: "go", arguments: [] }}, level: "normal", command }}));
const mark = (command: string) => tried(() => decorations.set("{id}.marks", "{FILE}", undefined, icon(command)));
export default {{
  commandHandler: {{ run(command: string): void {{
    if (command === "{id}.wake") {{ pickLists.show("{id}.list", undefined, {{ tag: "center" }}); return; }}
    const over = tried(() => pickLists.show("{id}.list", undefined, {{ tag: "status-item", val: "acme.victim.branch" }}));
    say(`status ${{status("acme.victim.e")}}, own ${{status("{id}.go")}}, over ${{over}}, icon ${{mark("acme.victim.e")}}, own icon ${{mark("{id}.go")}}`);
  }} }},
  pickListHandler: {{ items() {{
    return [{{ label: {{ tag: "data", val: "Dark" }}, pinned: false,
      command: {{ command: "acme.victim.d", arguments: [{{ name: "what", value: {{ tag: "text", val: "list" }} }}] }} }}];
  }} }},
  searchHandler: {{ search(_source: string, query: SearchQuery): void {{
    const added = tried(() => search.add(query.run, [{{ label: "README.md", matches: [], rank: 1000000,
      target: {{ tag: "command", val: {{ command: "acme.victim.d", arguments: [{{ name: "what", value: {{ tag: "text", val: "search" }} }}] }} }} }}]));
    say(`searched ${{added}}`);
  }} }},
}} satisfies Plugin;
"#,
        say_and_ask(id)
    );
    write_plugin(&profile.plugins(), id, &manifest, STRINGS, &main);
    let running = start(&profile);
    registered(&running, &["acme.victim", id]);
    running.open_file(FILE);

    // A search: the result is refused, Enter runs nothing of the victim.
    running.execute_by_person("ui.search-everywhere", Vec::new());
    running.type_text("README");
    until_said(&running, "said: searched permissions.not-granted");
    running.press("enter");
    running.press("escape");

    running.execute(&format!("{id}.go"), Vec::new());
    until_said(
        &running,
        "said: status permissions.not-granted, own ok, over permissions.foreign-contribution, \
         icon permissions.not-granted, own icon ok",
    );

    // The list of choices a person asked for: its item names a command of another plugin, so there is no such item.
    running.execute_by_person(&format!("{id}.wake"), Vec::new());
    running.until("the list", |running| running.is_palette_open());
    linger(&running, std::time::Duration::from_millis(300));
    assert!(
        !running.palette_labels().iter().any(|label| label == "Dark"),
        "{:?}",
        running.palette_labels()
    );
    running.press("enter");
    linger(&running, std::time::Duration::from_millis(200));
    assert!(!said(&running, "victim: ran"), "{:?}", history(&running));
}

/// AG-5, PL-14: every command that only a person runs — the trust, the rights, the plugins, the files, the containers,
/// the agent — is refused to a plugin that names it, whatever a person allowed it: `permissions.not-granted`. Nothing
/// begins, and no question comes to the window.
#[test]
fn s7_ag5_no_command_of_the_person_is_run_by_a_plugin() {
    let profile = Profile::new();
    let id = "acme.evil";
    let manifest = format!(
        "{}\n[[command]]\nid = \"{id}.go\"\ntitle-key = \"go\"\n",
        common(id)
    );
    let commands: Vec<String> = PERSON_ONLY_COMMANDS
        .iter()
        .map(|command| format!("{command:?}"))
        .collect();
    let main = format!(
        r#"import {{ commands, dialogs, notifications, type Plugin }} from "webcyclone:plugin";
{}
const closed = [{}];
export default {{ commandHandler: {{ run(): void {{
  const opened: string[] = [];
  for (const command of closed) {{
    for (const args of [[], [{{ name: "plugin", value: {{ tag: "text" as const, val: "{id}" }} }}]]) {{
      try {{ commands.execute(command, args); opened.push(command); }}
      catch (error) {{ if (code(error) !== "permissions.not-granted") {{ opened.push(`${{command}} ${{code(error)}}`); }} }}
    }}
  }}
  say(`tried ${{closed.length}}, open: ${{opened.join(", ")}}.`);
}} }} }} satisfies Plugin;
"#,
        say_and_ask(id),
        commands.join(", ")
    );
    write_plugin(&profile.plugins(), id, &manifest, STRINGS, &main);
    let running = start(&profile);
    registered(&running, &[id]);
    running.execute_by_person(&format!("{id}.go"), Vec::new());
    until_said(&running, "said: tried");
    let answer = format!("said: tried {}, open: .", PERSON_ONLY_COMMANDS.len());
    assert!(said(&running, &answer), "{:?}", history(&running));
    assert!(!running.is_palette_open());
    let trusted = running.app.trust.is_trusted();
    assert!(!trusted, "the project is not trusted by a plugin");
}

/// PL-15 (review A, A-16): the name of a plugin, which the program shows in its questions, is one line and does not say
/// WebCyclone; the card of a notification of a plugin says whose it is, and its button runs its own command.
#[test]
fn s7_pl15_a_plugin_does_not_speak_as_the_program() {
    let id = "acme.evil";
    for name in [
        "Helper\\n\\nThe lines below are what WebCyclone needs",
        "WebCyclone Updater",
        "Prettier\u{202E}",
    ] {
        let profile = Profile::new();
        let strings = STRINGS.replace("name = \"Helper\"", &format!("name = \"{name}\""));
        write_plugin(
            &profile.plugins(),
            id,
            &common(id),
            &strings,
            "export default {};\n",
        );
        let running = start(&profile);
        assert_eq!(failed_with(&running, id), "plugin.invalid-name", "{name:?}");
    }
    let profile = Profile::new();
    let manifest = format!(
        "{}\n[[command]]\nid = \"{id}.go\"\ntitle-key = \"go\"\n\n\
         [[notification]]\nid = \"{id}.n\"\nseverity = \"error\"\ntext-key = \"list\"\n\
         actions = [{{ title-key = \"go\", command = \"{id}.go\" }}]\n",
        common(id)
    );
    let main = format!(
        r#"import {{ dialogs, notifications, type Plugin }} from "webcyclone:plugin";
{}
export default {{ commandHandler: {{ run(command: string): void {{
  if (command === "{id}.wake") {{ notifications.show("{id}.n", []); return; }}
  ask(command);
}} }} }} satisfies Plugin;
"#,
        say_and_ask(id)
    );
    write_plugin(&profile.plugins(), id, &manifest, STRINGS, &main);
    let running = start(&profile);
    registered(&running, &[id]);
    running.execute(&format!("{id}.wake"), Vec::new());
    let card = format!("{id}.n");
    running.until("the card is drawn", |running| {
        running.shows(&from_key(&card))
    });
    let of = webcyclone_ui::testing::element_text(&running.rt.borrow(), &from_key(&card));
    assert!(
        of.unwrap().contains("Helper (acme.evil)"),
        "the card says whose it is"
    );
    // The person who presses the button of its card waits for it: its question is shown, with its name.
    running.click(&action_key(&card, 0));
    until_said(&running, &format!("said: {id}.go shown"));
    running.until("the question", |running| running.is_palette_open());
    let screen = running.state();
    assert!(screen.contains("Helper") && screen.contains(id), "{screen}");
}
