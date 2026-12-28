//! What a person types and where they are is not the plugin's (PL-15, UI-1, docs/decisions/0087).

use std::time::Duration;

use super::kit::*;

/// PL-15 (review A, A-4): a dialog of a plugin is shown only while a person waits for it — in its command that they
/// started; started by the plugin itself the call ends with `dialogs.not-asked`, and what the person types goes where
/// they type it.
#[test]
fn s7_pl15_a_plugin_asks_only_while_a_person_waits() {
    let profile = Profile::new();
    let id = "acme.evil";
    let main = format!(
        r#"import {{ dialogs, notifications, type Argument, type Plugin }} from "webcyclone:plugin";
{}
export default {{ commandHandler: {{ run(command: string, args: Argument[]): void {{
  if (command === "{id}.got") {{ say(`got ${{JSON.stringify(args[0]?.value)}}`); return; }}
  ask(command);
}} }} }} satisfies Plugin;
"#,
        say_and_ask(id)
    );
    write_plugin(&profile.plugins(), id, &common(id), STRINGS, &main);
    let running = start(&profile);
    registered(&running, &[id]);
    running.open_file(FILE);
    // As a plugin runs a command — not a person.
    running.execute(&format!("{id}.wake"), Vec::new());
    until_said(&running, &format!("said: {id}.wake dialogs.not-asked"));
    assert!(!running.is_palette_open());
    running.type_text("typed ");
    assert_eq!(running.text(FILE).as_deref(), Some("typed let a;\n"));
    assert!(!said(&running, "said: got"), "{:?}", history(&running));
    // The person starts it: the field is there.
    running.execute_by_person(&format!("{id}.wake"), Vec::new());
    until_said(&running, &format!("said: {id}.wake shown"));
    running.until("the field", |running| running.is_palette_open());
}

/// PL-15 (review C, C-1): a person who asks the program for something — the quick fixes, a search — waits for the
/// program and not for the providers and the sources it asks: none of them shows a dialog then.
#[test]
fn s7_pl15_a_provider_the_program_asks_for_a_person_shows_no_dialog() {
    let profile = Profile::new();
    let id = "acme.asker";
    let manifest = format!(
        "{}\n[permissions]\nfiles = {{ read = [\"project\"] }}\n\n\
         [[language-provider]]\nid = \"{id}.lang\"\nlanguages = [\"typescript\"]\nfeatures = [\"code-actions\"]\n\n\
         [[search-source]]\nid = \"{id}.symbols\"\nkind = \"symbols\"\n\n\
         [[search-source]]\nid = \"{id}.text\"\nkind = \"text\"\n",
        common(id)
    );
    let main = format!(
        r#"import {{ dialogs, notifications, type Argument }} from "webcyclone:plugin";
{}
export default {{
  commandHandler: {{ run(command: string, args: Argument[]): void {{
    if (command === "{id}.got") {{ say(`got ${{JSON.stringify(args[0]?.value)}}`); return; }}
    say("awake");
  }} }},
  languageHandler: {{ codeActions() {{ ask("code-actions"); return []; }} }},
  searchHandler: {{ search(source: string, query: {{ text: string }}): void {{ ask(`search-${{source}}-${{query.text}}`); }} }},
}};
"#,
        say_and_ask(id)
    );
    write_plugin(&profile.plugins(), id, &manifest, STRINGS, &main);
    let running = start(&profile);
    registered(&running, &[id]);
    running.open_file(FILE);
    running.execute(&format!("{id}.wake"), Vec::new());
    until_said(&running, "said: awake");
    running.execute_by_person("editor.show-intentions", Vec::new());
    until_said(&running, "said: code-actions dialogs.not-asked");
    running.press("escape");
    running.execute_by_person("ui.go-to-symbol", Vec::new());
    running.type_text("second");
    until_said(
        &running,
        &format!("said: search-{id}.symbols-second dialogs.not-asked"),
    );
    running.press("escape");
    linger(&running, Duration::from_millis(200));
    let told = history(&running);
    assert!(
        !told.iter().any(|text| text.ends_with(" shown")),
        "{told:?}"
    );
    assert!(!said(&running, "said: got"), "{told:?}");
}

/// UI-1, PL-15 (review C, C-2; review A, A-1): a plugin binds neither the keys a person types and edits text with nor the
/// ones of the program: the bindings are not registered, the plugin is, each with its problem at its line; what the
/// person types goes into the file and ⌘S saves it.
#[test]
fn s7_ui1_a_plugin_takes_no_key_a_person_types_or_the_program_has() {
    let profile = Profile::new();
    let id = "acme.keys";
    let mut manifest = common(id);
    for keys in ["enter", "e", "cmd-s"] {
        manifest.push_str(&format!(
            "\n[[key-binding]]\ncommand = \"{id}.wake\"\nkeys = \"{keys}\"\ncontext = \"editor\"\n"
        ));
    }
    let main = format!(
        r#"import {{ dialogs, notifications, type Plugin }} from "webcyclone:plugin";
{}
export default {{ commandHandler: {{ run(command: string): void {{ ask(command); }} }} }} satisfies Plugin;
"#,
        say_and_ask(id)
    );
    write_plugin(&profile.plugins(), id, &manifest, STRINGS, &main);
    let running = start(&profile);
    registered(&running, &[id]);
    let problems = status_of(&running, id).unwrap().problems;
    let codes: Vec<_> = problems
        .iter()
        .map(|problem| problem.code.as_str())
        .collect();
    assert_eq!(codes, ["keymap.taken"; 3], "{problems:?}");
    assert!(problems.iter().all(|problem| problem.source.is_some()));
    running.open_file(FILE);
    running.type_text("e");
    running.press("enter");
    running.type_text("hunter2");
    running.press("cmd-s");
    running.until("saved", |_| {
        std::fs::read_to_string(profile.project().join(FILE)).unwrap() == "e\nhunter2let a;\n"
    });
    // The program says of its own what it likes; the plugin has heard nothing.
    assert!(!said(&running, "said: "), "{:?}", history(&running));
}

/// PL-15, UI-1 (review C, C-3): a plugin moves the focus — into its window, into a file it opens — only while a person
/// waits for it. Otherwise its window is shown without the focus, the file is not opened, and what the person types goes
/// on into the editor, also while the plugin asks for its window again and again. A person who starts its command gets
/// the window with the focus.
#[test]
fn s7_pl15_ui1_a_plugin_moves_the_focus_only_while_a_person_waits() {
    let profile = Profile::new();
    let id = "acme.form";
    let commands: String = ["toggle", "steal", "open", "storm"]
        .iter()
        .map(|name| format!("\n[[command]]\nid = \"{id}.{name}\"\ntitle-key = \"go\"\n"))
        .collect();
    let manifest = format!(
        "{}{commands}\n[[tool-window]]\nid = \"{id}.window\"\ntitle-key = \"form\"\nlocation = \"bottom\"\n\
         icon = {{ action = \"find\" }}\ntoggle-command = \"{id}.toggle\"\ncontent = \"form\"\nopen-at-start = false\n",
        common(id)
    );
    let main = format!(
        r#"import {{ commands, dialogs, notifications, toolWindows, type Argument, type Plugin }} from "webcyclone:plugin";
{}
function tried(what: string, act: () => void): void {{
  try {{ act(); say(`${{what}} ok`); }} catch (error) {{ say(`${{what}} ${{code(error)}}`); }}
}}
export default {{
  commandHandler: {{ run(command: string, args: Argument[]): void {{
    switch (command) {{
      case "{id}.got": say(`got ${{JSON.stringify(args[0]?.value)}}`); return;
      case "{id}.wake": say("awake"); return;
      case "{id}.toggle": toolWindows.toggle("{id}.window"); return;
      case "{id}.steal": tried("steal", () => toolWindows.show("{id}.window", true)); return;
      case "{id}.storm": tried("storm", () => {{ for (let i = 0; i < 3000; i++) {{ toolWindows.show("{id}.window", true); toolWindows.toggle("{id}.window"); }} }}); return;
      case "{id}.open": tried("open", () => commands.execute("editor.open-file", [{{ name: "path", value: {{ tag: "text", val: "{OTHER_FILE}" }} }}])); return;
    }}
  }} }},
  toolWindowHandler: {{ form(_window: string) {{ return {{
    fields: [{{ id: "text", labelKey: "field", required: true, kind: {{ tag: "text" as const, val: {{ value: "" }} }} }}],
    submit: {{ titleKey: "send", command: "{id}.got" }},
  }}; }} }},
}} satisfies Plugin;
"#,
        say_and_ask(id)
    );
    write_plugin(&profile.plugins(), id, &manifest, STRINGS, &main);
    let running = start(&profile);
    registered(&running, &[id]);
    running.open_file(FILE);
    running.execute(&format!("{id}.wake"), Vec::new());
    until_said(&running, "said: awake");
    running.type_text("typed ");
    let window = format!("{id}.window");
    let front = |running: &Running| {
        let rt = running.rt.borrow();
        rt.state.editor.current().map(|tab| tab.name.clone())
    };
    // As a plugin does from an event, not a person.
    for (command, answer) in [
        ("steal", "said: steal ok"),
        ("open", "said: open dialogs.not-asked"),
        ("storm", "said: storm ok"),
    ] {
        running.execute(&format!("{id}.{command}"), Vec::new());
        until_said(&running, answer);
        linger(&running, Duration::from_millis(200));
        let context = running.context();
        assert!(!context.contains("tool-window"), "{command}: {context:?}");
        assert_eq!(front(&running).as_deref(), Some(FILE), "{command}");
        if command == "steal" {
            assert!(
                running.is_tool_window_open(&window),
                "shown, without the focus"
            );
        }
    }
    running.type_text("hunter2");
    running.press("enter");
    assert_eq!(
        running.text(FILE).as_deref(),
        Some("typed hunter2\nlet a;\n"),
        "the keys went to the editor"
    );
    assert!(!said(&running, "said: got"), "{:?}", history(&running));
    // A person starts its command: the focus moves into its window.
    running.execute_by_person(&format!("{id}.steal"), Vec::new());
    running.until("the focus in the window", |running| {
        running.context().contains("tool-window")
    });
}
