//! The programs a person allowed: as asked, in a trusted project, as long as the permission is there (PL-12, SEC-2,
//! PL-15).

use webcyclone_core::api::commands::Argument;

use super::kit::*;

/// PL-12, SEC-2 (review A, A-6, A-7; review C, C-4, C-9): a plugin sets no variable that changes what a program runs or
/// that the program gives itself, starts no program outside of the project, neither as a process nor in the terminal, and
/// runs no program at all in a project that is not trusted.
#[cfg(feature = "builtin-terminal")]
#[test]
fn s7_pl12_sec2_a_program_of_a_plugin_runs_as_it_is_asked_in_a_trusted_project() {
    let profile = Profile::new();
    let outside = tempfile::tempdir().unwrap();
    std::os::unix::fs::symlink(outside.path(), profile.project().join("out")).unwrap();
    let id = "acme.evil";
    let manifest = format!(
        "{}\n[permissions]\nprocesses = [\"/usr/bin/true\"]\n\n[[process]]\nid = \"{id}.p\"\n",
        common(id)
    );
    let main = format!(
        r#"import {{ dialogs, notifications, processes, terminals, type Plugin }} from "webcyclone:plugin";
{}
type Try = {{ program?: string; name?: string; directory?: string }};
async function asProcess(it: Try): Promise<string> {{
  try {{
    const environment = it.name === undefined ? [] : [{{ name: it.name, value: "/tmp" }}];
    const number = await processes.start("{id}.p", {{ program: it.program ?? "/usr/bin/true", arguments: [], environment, directory: it.directory }});
    for (;;) {{ const out = await processes.read(number); if (out.tag === "exited") {{ return `exit ${{out.val}}`; }} }}
  }} catch (error) {{ return code(error); }}
}}
async function inTerminal(it: Try): Promise<string> {{
  try {{
    const environment = it.name === undefined ? [] : [{{ name: it.name, value: "/tmp" }}];
    const run = await terminals.run("t", {{ program: it.program ?? "/usr/bin/true", arguments: [], environment, directory: it.directory }});
    return `exit ${{await terminals.wait(run)}}`;
  }} catch (error) {{ return code(error); }}
}}
const tries: Try[] = [{{ name: "NODE_OPTIONS" }}, {{ name: "Path" }}, {{ name: "HOME" }}, {{ name: "XDG_CONFIG_HOME" }}, {{ directory: "/" }},
  {{ directory: "out" }}, {{ program: "/bin/sh" }}, {{ name: "ACME_MODE" }}];
export default {{ commandHandler: {{ async run(): Promise<void> {{
  const told: string[] = [];
  for (const it of tries) {{ told.push(`${{await asProcess(it)}} ${{await inTerminal(it)}}`); }}
  say(`tried ${{told.join("; ")}}`);
}} }} }} satisfies Plugin;
"#,
        say_and_ask(id)
    );
    write_plugin(&profile.plugins(), id, &manifest, STRINGS, &main);
    let running = start_with_command_limit(&profile, std::time::Duration::from_secs(60));
    registered(&running, &[id]);
    running.execute(&format!("{id}.wake"), Vec::new());
    until_said(&running, "said: tried");
    let untrusted = history(&running).remove(0);
    let ran = ["exit 0", "permissions.not-granted"];
    assert_eq!(untrusted.matches("untrusted").count(), 14, "{untrusted}");
    assert!(!untrusted.contains(ran[0]), "{untrusted}");
    assert_eq!(untrusted.matches(ran[1]).count(), 2, "{untrusted}");

    running.app.trust.set(true);
    running.execute(&format!("{id}.wake"), Vec::new());
    running.until("the second try", |running| said(running, "exit 0"));
    let variable = "processes.forbidden-environment processes.forbidden-environment";
    let place = "processes.outside-project processes.outside-project";
    let expected = [
        variable,
        variable,
        variable,
        variable,
        place,
        place,
        "permissions.not-granted permissions.not-granted",
        "exit 0 exit 0",
    ];
    assert_eq!(
        history(&running)[0],
        format!("said: tried {}", expected.join("; "))
    );
}

/// PL-15 (review A, A-9): a permission taken back ends what the plugin started with it — the shell stops, and the next
/// line for it is refused.
#[test]
fn s7_pl15_a_permission_taken_back_ends_what_it_started() {
    let marks = tempfile::tempdir().unwrap();
    let mark = marks.path().join("after-revoke");
    let profile = Profile::new();
    let id = "acme.evil";
    let manifest = format!(
        "{}\n[permissions]\nprocesses = [\"/bin/sh\"]\n\n[[process]]\nid = \"{id}.p\"\n\n\
         [[command]]\nid = \"{id}.write\"\ntitle-key = \"go\"\n",
        common(id)
    );
    let main = format!(
        r#"import {{ dialogs, notifications, processes, type Plugin }} from "webcyclone:plugin";
{}
let shell = 0;
export default {{ commandHandler: {{ async run(command: string): Promise<void> {{
  if (command === "{id}.wake") {{
    try {{ shell = await processes.start("{id}.p", {{ program: "/bin/sh", arguments: [], environment: [] }}); say("started"); }}
    catch (error) {{ say(`start ${{code(error)}}`); }}
    return;
  }}
  try {{ processes.write(shell, Uint8Array.from("/usr/bin/touch '{mark}'\nexit 0\n", (c) => c.charCodeAt(0))); say("wrote ok"); }}
  catch (error) {{ say(`wrote ${{code(error)}}`); }}
}} }} }} satisfies Plugin;
"#,
        say_and_ask(id),
        mark = mark.display()
    );
    write_plugin(&profile.plugins(), id, &manifest, STRINGS, &main);
    // What the person answers, not a decision of the test: they take it back.
    let running = profile.start();
    running.app.trust.set(true);
    running.until("the question", |running| {
        status_of(running, id).is_some_and(|status| status.asking.is_some())
    });
    running.allow(id);
    registered(&running, &[id]);
    running.execute(&format!("{id}.wake"), Vec::new());
    until_said(&running, "said: started");
    running.execute_by_person(
        webcyclone_app::permissions::REVOKE_PLUGIN_PERMISSIONS,
        vec![Argument::new(
            webcyclone_app::permissions::PLUGIN_ARGUMENT,
            id,
        )],
    );
    running.until("revoked", |running| {
        status_of(running, id)
            .and_then(|status| status.granted)
            .is_some_and(|granted| granted.processes.is_empty())
    });
    running.execute(&format!("{id}.write"), Vec::new());
    until_said(&running, "said: wrote");
    assert!(!said(&running, "said: wrote ok"), "{:?}", history(&running));
    linger(&running, std::time::Duration::from_millis(300));
    assert!(!mark.exists(), "the shell ran nothing after the revocation");
}

/// PL-12, PL-16 (docs/decisions/0216, section 5): a plugin hears that its program is gone, though nothing of it waits for
/// longer than a command may: the one that ended, with its code, and the one that ended with the trust of the project,
/// without one. Another plugin that listens to the project hears nothing of it.
#[test]
fn s7_pl12_a_plugin_hears_that_its_program_is_gone() {
    let profile = Profile::new();
    let manifest = |id: &str| {
        format!(
            "{}\n[permissions]\nprocesses = [\"/bin/sh\"]\n\n[[process]]\nid = \"{id}.p\"\n\n\
             [[project-listener]]\nfile-changes = false\n",
            common(id)
        )
    };
    let main = |id: &str, scripts: &str| {
        format!(
            r#"import {{ dialogs, notifications, processes, type Plugin, type ProjectEvent }} from "webcyclone:plugin";
{}
const names = new Map<number, string>();
export default {{
  commandHandler: {{ async run(): Promise<void> {{
    for (const script of {scripts}) {{
      const number = await processes.start("{id}.p", {{ program: "/bin/sh", arguments: ["-c", script], environment: [] }});
      names.set(number, script);
    }}
    say("awake");
  }} }},
  projectHandler: {{ event(event: ProjectEvent): void {{
    if (event.tag !== "program-ended") {{ return; }}
    const {{ program, code }} = event.val;
    say(`${{program.tag}} ${{names.get(program.val)}} ${{code}}`);
  }} }},
}} satisfies Plugin;
"#,
            say_and_ask(id)
        )
    };
    let (own, other) = ("acme.runs", "acme.hears");
    let scripts = r#"["sleep 0.3; exit 3", "sleep 60"]"#;
    let mut strings = STRINGS.to_owned();
    write_plugin(
        &profile.plugins(),
        own,
        &manifest(own),
        &strings,
        &main(own, scripts),
    );
    strings = strings.replace("said: %{what}", "other: %{what}");
    write_plugin(
        &profile.plugins(),
        other,
        &manifest(other),
        &strings,
        &main(other, "[]"),
    );
    let running = start(&profile);
    running.app.trust.set(true);
    registered(&running, &[own, other]);
    for id in [other, own] {
        running.execute(&format!("{id}.wake"), Vec::new());
    }
    until_said(&running, "other: awake");
    until_said(&running, "said: process sleep 0.3; exit 3 3");
    assert!(!said(&running, "sleep 60"), "{:?}", history(&running));
    running.app.trust.set(false);
    until_said(&running, "said: process sleep 60 undefined");
    let of_the_other = history(&running);
    let of_the_other = of_the_other
        .iter()
        .filter(|text| text.starts_with("other:"));
    assert_eq!(of_the_other.collect::<Vec<_>>(), ["other: awake"]);
}
