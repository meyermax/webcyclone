//! Nothing of a plugin outlives its removal (PL-5, PL-15, SEC-1).

use webcyclone_core::api::{
    commands::{Command, Commands as _},
    status_bar::StatusItem,
};

use super::kit::*;

/// PL-5, SEC-1: a plugin whose folder is gone leaves nothing in the program: its program ends, its window, its item of the
/// status bar, its notification and its warnings go, its commands are unknown, and its window that a person left open does
/// not break the layout.
#[test]
fn s7_pl5_nothing_of_a_plugin_outlives_its_removal() {
    let marks = tempfile::tempdir().unwrap();
    let alive = marks.path().join("alive");
    let profile = Profile::new();
    let id = "acme.sticky";
    let manifest = format!(
        "{}\n[permissions]\nprocesses = [\"/bin/sh\"]\nfiles = {{ read = [\"project\"] }}\n\n[[process]]\nid = \"{id}.p\"\n\n\
         [[status-item]]\nid = \"{id}.item\"\nside = \"left\"\norder = 1\n\n\
         [[language-provider]]\nid = \"{id}.lint\"\nlanguages = [\"typescript\"]\nfeatures = [\"code-actions\"]\n\n\
         [[command]]\nid = \"{id}.toggle\"\ntitle-key = \"go\"\n\n\
         [[tool-window]]\nid = \"{id}.text\"\ntitle-key = \"form\"\nlocation = \"right\"\nicon = {{ action = \"find\" }}\n\
         toggle-command = \"{id}.toggle\"\ncontent = \"text\"\nopen-at-start = true\n",
        common(id)
    );
    let main = format!(
        r#"import {{ diagnostics, dialogs, notifications, processes, statusBar, type Plugin }} from "webcyclone:plugin";
{}
export default {{
  commandHandler: {{ async run(): Promise<void> {{
    statusBar.update("{id}.item", {{ text: {{ key: "go", arguments: [] }}, level: "normal" }});
    diagnostics.publish("{id}.lint", "{FILE}", undefined, [{{ range: {{ start: {{ line: 0, character: 0 }}, end: {{ line: 0, character: 3 }} }},
      severity: "warning", message: "sticky", tags: [], related: [] }}]);
    const shell = await processes.start("{id}.p", {{ program: "/bin/sh", environment: [],
      arguments: ["-c", "trap '' HUP; i=0; while :; do i=$((i+1)); echo $i > '{alive}'; /bin/sleep 0.05; done"] }});
    say(`started ${{shell}}`);
  }} }},
  toolWindowHandler: {{ text: () => "here" }},
}} satisfies Plugin;
"#,
        say_and_ask(id),
        alive = alive.display()
    );
    write_plugin(&profile.plugins(), id, &manifest, STRINGS, &main);
    let running = start(&profile);
    running.app.trust.set(true);
    registered(&running, &[id]);
    let window = format!("{id}.text");
    running.until("its window", |running| running.is_tool_window_open(&window));
    running.execute(&format!("{id}.wake"), Vec::new());
    until_said(&running, "said: started");
    running.until("the program works", |_| alive.exists());
    let warnings = |running: &Running| {
        let published = running.app.services.diagnostics.of(FILE);
        let of_it = published.iter().filter(|it| it.provider.starts_with(id));
        of_it.map(|it| it.diagnostics.len()).sum::<usize>()
    };
    assert!(warnings(&running) > 0);

    std::fs::remove_dir_all(profile.plugins().join(id)).unwrap();
    // The tests do not watch the disk: Reload reads the folders again.
    let _ = running.wait(running.app.plugins.reload(id));
    running.until("the plugin is gone", |running| {
        status_of(running, id).is_none()
    });
    linger(&running, std::time::Duration::from_millis(500));
    let registry = &running.app.registry;
    assert!(registry.plugin(id).is_none());
    assert!(registry.find::<StatusItem>(&format!("{id}.item")).is_none());
    assert!(registry.find::<Command>(&format!("{id}.wake")).is_none());
    assert_eq!(warnings(&running), 0);
    assert!(!running.is_tool_window_open(&window));
    assert!(
        running.notifications().is_empty(),
        "{:?}",
        running.notifications()
    );
    let screen = running.state();
    assert!(!screen.contains(id), "{screen}");
    // Its program has ended: the file does not change any more.
    let mark = || std::fs::read_to_string(&alive).unwrap_or_default();
    let before = mark();
    linger(&running, std::time::Duration::from_millis(400));
    assert_eq!(mark(), before, "the program of the plugin goes on");
    assert!(
        running
            .app
            .runner
            .execute(format!("{id}.wake"), Vec::new())
            .is_err()
    );
}
