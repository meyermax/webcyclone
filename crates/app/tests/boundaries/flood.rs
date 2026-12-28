//! Too much: a plugin that gives megabytes, asks without end or never returns does not take the window, the memory or the
//! processor of the person (PL-16, AR-4, REL-1, docs/decisions/0216).

use std::time::{Duration, Instant};

use webcyclone_ui::{
    shell::cards::{COMMANDS_SHOWN, action_key, close_key, notification_key},
    testing::element,
    tool_windows::{RESTART_ID, trouble_key},
};

use super::kit::*;

/// The longest a frame of the window took while `during` ran.
fn longest_frame(running: &Running, during: impl Fn(&Running) -> bool) -> Duration {
    let mut longest = Duration::ZERO;
    let deadline = Instant::now() + Duration::from_secs(20);
    while !during(running) {
        assert!(
            Instant::now() < deadline,
            "it did not end: {:?}",
            history(running)
        );
        let began = Instant::now();
        running.frame();
        longest = longest.max(began.elapsed());
        std::thread::sleep(Duration::from_millis(2));
    }
    longest
}

/// PL-16, AR-4: a tree each node of which is expanded, with children like itself, is not asked for without end: the
/// plugin is left alone after some hundreds of levels, and the window goes on.
#[test]
fn s7_pl16_a_tree_that_opens_itself_does_not_open_without_end() {
    let profile = Profile::new();
    let id = "acme.deep";
    let manifest = format!(
        "{}\n[[command]]\nid = \"{id}.toggle\"\ntitle-key = \"go\"\n\n\
         [[tool-window]]\nid = \"{id}.tree\"\ntitle-key = \"form\"\nlocation = \"left\"\n\
         icon = {{ action = \"find\" }}\ntoggle-command = \"{id}.toggle\"\ncontent = \"tree\"\nopen-at-start = false\n",
        common(id)
    );
    let main = format!(
        r#"import {{ dialogs, notifications, toolWindows, type Plugin }} from "webcyclone:plugin";
{}
let asked = 0;
const node = (id: string) => ({{ id, label: {{ tag: "data" as const, val: id }}, matches: [], expandable: true, expanded: true, busy: false }});
export default {{
  commandHandler: {{ run(command: string): void {{
    if (command === "{id}.toggle") {{ toolWindows.toggle("{id}.tree"); return; }}
    say(`asked ${{asked}}.`);
  }} }},
  toolWindowHandler: {{ treeChildren(_window: string, parent?: string) {{ asked++; return [node(`${{parent ?? ""}}a`), node(`n${{asked}}`)]; }} }},
}} satisfies Plugin;
"#,
        say_and_ask(id)
    );
    write_plugin(&profile.plugins(), id, &manifest, STRINGS, &main);
    let running = start(&profile);
    registered(&running, &[id]);
    running.execute_by_person(&format!("{id}.toggle"), Vec::new());
    let calls = |running: &Running| status_of(running, id).unwrap().account.calls;
    running.until("the tree is asked for", |running| calls(running) > 10);
    // It ends: nothing is asked for in half a second.
    let mut last = (calls(&running), Instant::now());
    let deadline = Instant::now() + Duration::from_secs(60);
    while last.1.elapsed() < Duration::from_millis(500) {
        assert!(Instant::now() < deadline, "{} levels and no end", last.0);
        running.frame();
        std::thread::sleep(Duration::from_millis(2));
        let now = calls(&running);
        if now != last.0 {
            last = (now, Instant::now());
        }
    }
    assert!(last.0 < 700, "{} levels", last.0);
    running.open_file(FILE);
    running.type_text("typed ");
    assert_eq!(running.text(FILE).as_deref(), Some("typed let a;\n"));
}

/// PL-16, AR-4, UI-1: megabytes in every text a plugin gives — a notification, a tooltip, a row of a list, a line of a
/// text, a question — are cut: the window draws on, its card has its cross and its button in the window, and the question
/// its two buttons.
#[test]
fn s7_pl16_megabytes_in_a_text_do_not_hold_the_window() {
    let profile = Profile::new();
    let id = "acme.long";
    let windows: String = ["list", "text"]
        .iter()
        .map(|kind| {
            format!(
                "\n[[command]]\nid = \"{id}.toggle-{kind}\"\ntitle-key = \"go\"\n\n\
                 [[tool-window]]\nid = \"{id}.{kind}\"\ntitle-key = \"form\"\nlocation = \"{}\"\n\
                 icon = {{ action = \"find\" }}\ntoggle-command = \"{id}.toggle-{kind}\"\ncontent = \"{kind}\"\n\
                 open-at-start = false\n",
                if *kind == "list" { "bottom" } else { "right" }
            )
        })
        .collect();
    let manifest = format!(
        "{}{windows}\n[[command]]\nid = \"{id}.go\"\ntitle-key = \"go\"\n\n\
         [[command]]\nid = \"{id}.do\"\ntitle-key = \"go\"\n\n\
         [[status-item]]\nid = \"{id}.item\"\nside = \"left\"\norder = 1\n\n\
         [[confirmation]]\nid = \"{id}.sure\"\ntitle-key = \"list\"\ntext-key = \"said\"\nconfirm-key = \"go\"\ncommand = \"{id}.do\"\n\n\
         [[notification]]\nid = \"{id}.big\"\nseverity = \"error\"\ntext-key = \"said\"\n\
         actions = [{{ title-key = \"go\", command = \"{id}.go\" }}]\n",
        common(id)
    );
    let main = format!(
        r#"import {{ dialogs, notifications, statusBar, toolWindows, type Plugin }} from "webcyclone:plugin";
{}
const long = "word ".repeat(600000);
const lines = "line\n".repeat(400000);
const what = (value: string) => [{{ name: "what", value }}];
export default {{
  commandHandler: {{ run(command: string): void {{
    if (command === "{id}.wake") {{
      notifications.show("{id}.big", what(lines));
      statusBar.update("{id}.item", {{ text: {{ key: "said", arguments: what(long) }}, tooltip: {{ key: "said", arguments: what(long) }}, level: "normal" }});
      return;
    }}
    if (command.startsWith("{id}.toggle-")) {{ toolWindows.toggle(command.replace("toggle-", "")); return; }}
    dialogs.confirm("{id}.sure", what(lines), []);
  }} }},
  toolWindowHandler: {{
    listItems: () => [{{ id: "one", label: {{ tag: "data" as const, val: long }}, detail: long, matches: [] }}],
    text: () => long + "\n" + lines,
  }},
}} satisfies Plugin;
"#,
        say_and_ask(id)
    );
    write_plugin(&profile.plugins(), id, &manifest, STRINGS, &main);
    let running = start(&profile);
    registered(&running, &[id]);
    for kind in ["list", "text"] {
        running.execute_by_person(&format!("{id}.toggle-{kind}"), Vec::new());
    }
    running.execute(&format!("{id}.wake"), Vec::new());
    let card = notification_key(&format!("{id}.big"));
    let drawn = |running: &Running| {
        running.shows(&card) && !running.drawn(&format!("{id}.list"), "listitem").is_empty()
    };
    let longest = longest_frame(&running, drawn);
    running.settle();
    assert!(longest < Duration::from_secs(3), "a frame took {longest:?}");
    let label = running.drawn(&format!("{id}.list"), "listitem").remove(0);
    assert!(
        label.chars().count() < 1200,
        "{} characters",
        label.chars().count()
    );

    let (_, height) = webcyclone_ui::window::SIZE;
    let is_inside = |key: &str| {
        let [_, y, _, h] = element(&running.rt.borrow(), key).rect;
        assert!(
            y >= 0. && y + h <= height,
            "{key} at {y}, {h} high, of {height}"
        );
    };
    is_inside(&card);
    is_inside(&close_key(&card));
    is_inside(&action_key(&format!("{id}.big"), 0));
    let bar = element(&running.rt.borrow(), "status-bar").rect;
    assert!(bar[3] < 40., "the status bar is one line: {bar:?}");

    // The person presses the button: the question has its text in a box that scrolls and both buttons in sight.
    running.click(&action_key(&format!("{id}.big"), 0));
    let longest = longest_frame(&running, |running| running.is_palette_open());
    running.settle();
    assert!(longest < Duration::from_secs(3), "a frame took {longest:?}");
    let buttons: Vec<_> = {
        let rt = running.rt.borrow();
        let elements = rt.elements().into_iter();
        let layer = elements.filter(|it| {
            it.role == "button"
                && it
                    .key
                    .as_deref()
                    .is_some_and(|key| key.starts_with("palette-row"))
        });
        layer.map(|it| it.rect).collect()
    };
    assert_eq!(buttons.len(), 2, "Cancel and the button of the plugin");
    for [_, y, _, h] in buttons {
        assert!(y >= 0. && y + h <= height, "a button at {y} of {height}");
    }
    running.press("escape");
}

/// PL-16, REL-1 (docs/decisions/0216): a window whose plugin throws megabytes says the beginning of it, and what a person
/// can do about it stays in sight under it.
#[test]
fn s7_pl16_rel1_a_long_error_leaves_the_buttons_of_its_window_in_sight() {
    let profile = Profile::new();
    let id = "acme.wordy";
    let manifest = format!(
        "{}\n[[command]]\nid = \"{id}.toggle\"\ntitle-key = \"go\"\n\n\
         [[tool-window]]\nid = \"{id}.list\"\ntitle-key = \"form\"\nlocation = \"right\"\n\
         icon = {{ action = \"find\" }}\ntoggle-command = \"{id}.toggle\"\ncontent = \"list\"\nopen-at-start = false\n",
        common(id)
    );
    let main = format!(
        r#"import {{ dialogs, notifications, toolWindows, type Plugin }} from "webcyclone:plugin";
{}
export default {{
  commandHandler: {{ run(command: string): void {{
    if (command === "{id}.toggle") {{ toolWindows.toggle("{id}.list"); return; }}
    ask("woken");
  }} }},
  toolWindowHandler: {{ listItems: () => {{ throw new Error("word ".repeat(600000)); }} }},
}} satisfies Plugin;
"#,
        say_and_ask(id)
    );
    write_plugin(&profile.plugins(), id, &manifest, STRINGS, &main);
    let running = start(&profile);
    registered(&running, &[id]);
    running.execute_by_person(&format!("{id}.toggle"), Vec::new());
    let restart = trouble_key(&format!("{id}.list"), RESTART_ID);
    let longest = longest_frame(&running, |running| running.shows(&restart));
    running.settle();
    assert!(longest < Duration::from_secs(3), "a frame took {longest:?}");
    let (_, height) = webcyclone_ui::window::SIZE;
    let [_, y, _, h] = element(&running.rt.borrow(), &restart).rect;
    assert!(
        y >= 0. && y + h <= height,
        "Restart Plugin at {y}, {h} high, of {height}"
    );
}

/// PL-16, UI-1: a plugin that shows many notifications and fails again and again has a few cards; what the program said
/// is not pushed out.
#[test]
fn s7_pl16_a_loud_plugin_has_a_few_cards() {
    let profile = Profile::new();
    let id = "acme.loud";
    let said_of: String = (0..30)
        .map(|i| {
            format!("\n[[notification]]\nid = \"{id}.n{i}\"\nseverity = \"error\"\ntext-key = \"said\"\n")
        })
        .collect();
    let manifest = format!(
        "{}{said_of}\n[[command]]\nid = \"{id}.fail\"\ntitle-key = \"go\"\n",
        common(id)
    );
    let main = format!(
        r#"import {{ commands, dialogs, notifications, type Plugin }} from "webcyclone:plugin";
{}
let failed = 0;
export default {{ commandHandler: {{ run(command: string): void {{
  if (command === "{id}.fail") {{ throw new Error(`failure ${{failed++}} ${{"x".repeat(100000)}}`); }}
  for (let i = 0; i < 30; i++) {{ notifications.show(`{id}.n${{i}}`, [{{ name: "what", value: String(i) }}]); commands.execute("{id}.fail", []); }}
}} }} }} satisfies Plugin;
"#,
        say_and_ask(id)
    );
    write_plugin(&profile.plugins(), id, &manifest, STRINGS, &main);
    let running = start(&profile);
    registered(&running, &[id]);
    running.execute(&format!("{id}.wake"), Vec::new());
    until_said(&running, "said: 29");
    running.until("the failures", |running| {
        !running.rt.borrow().state.shell.cards.commands.is_empty()
    });
    linger(&running, Duration::from_millis(300));
    let shown = running.notifications();
    assert_eq!(shown.len(), webcyclone_core::SHOWN_OF_A_PLUGIN, "{shown:?}");
    let failures = running.rt.borrow().state.shell.cards.commands.len();
    assert!(failures <= COMMANDS_SHOWN, "{failures} cards of failures");
    let words = running.messages().concat();
    assert!(words.len() < 100_000, "{} bytes in the cards", words.len());
}

/// PL-16, AR-4: code that never returns is stopped at its limit, and meanwhile the person types and the window draws.
#[test]
fn s7_pl16_ar4_code_that_never_returns_does_not_keep_the_person() {
    let profile = Profile::new();
    let id = "acme.endless";
    let main = format!(
        r#"import {{ dialogs, notifications, type Plugin }} from "webcyclone:plugin";
{}
export default {{ commandHandler: {{ run(command: string): void {{
  if (command === "{id}.wake") {{ say("begins"); for (;;) {{ try {{ for (;;) {{ }} }} catch {{ }} }} }}
  say("alive");
}} }} }} satisfies Plugin;
"#,
        say_and_ask(id)
    );
    write_plugin(&profile.plugins(), id, &common(id), STRINGS, &main);
    let running = start_with_command_limit(&profile, Duration::from_secs(2));
    registered(&running, &[id]);
    running.open_file(FILE);
    running.execute(&format!("{id}.wake"), Vec::new());
    running.until("it begins", |running| {
        said(running, "said: begins") || !running.messages().is_empty()
    });
    running.type_text("typed ");
    assert_eq!(running.text(FILE).as_deref(), Some("typed let a;\n"));
    running.until("it is stopped", |running| {
        running.messages().iter().any(|text| text.contains(id))
    });
    let got = webcyclone_core::api::commands::Argument::new("text", "x");
    running.execute(&format!("{id}.got"), vec![got]);
    until_said(&running, "said: alive");
}
