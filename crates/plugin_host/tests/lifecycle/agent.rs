//! What a method of an agent of the control API makes the code of a plugin do (AG-5, review A of stage 5,
//! docs/decisions/0102): its load and the handlers the core calls because of it are calls of the agent — the
//! secrets a person allowed it are refused there as the clipboard is. The secrets here are the service of the tests,
//! which never reaches the keychain of the system.

use webcyclone_core::{
    api::values::Value,
    testing::{eventually, wait},
};

use super::{World, command, write_plugin};
use webcyclone_plugin_host::lifecycle::{Origin, PluginState};

const SECRETIVE: &str = r#"import { secrets, type Plugin } from "webcyclone:plugin";
async function tell(where: string): Promise<void> {
  try { console.log(`${where}: ${await secrets.get("token")}`); }
  catch (error) { console.log(`${where}: ${(error as { code: string }).code}`); }
}
await tell("loaded");
export default {
  commandHandler: { async run(): Promise<void> { await tell("command"); } },
  settingsHandler: { async changed(): Promise<void> { await tell("changed"); } },
} satisfies Plugin;
"#;

fn lines(world: &World) -> Vec<String> {
    world
        .plugins
        .console("acme.secretive", 50)
        .unwrap_or_default()
        .into_iter()
        .map(|line| line.text)
        .collect()
}

/// AG-5, SEC-1 (docs/decisions/0102): a plugin allowed its secrets runs its top level when a method of an agent
/// reloads it and its handler of settings when one changes a setting — both calls of the agent: `secrets.get` is
/// refused there (`control.person-only`), while the command a person runs reaches the service.
#[test]
fn ag5_sec1_the_secrets_are_refused_to_code_a_method_of_an_agent_makes_run() {
    let world = World::new();
    write_plugin(
        &world.global(),
        "acme.secretive",
        &format!(
            "[permissions]\nsecrets = true\n{}\n[[setting]]\nkey = \"acme.secretive.go\"\nkind = \"boolean\"\n\
             default = false\ndescription-key = \"go\"\n",
            command("acme.secretive")
        ),
        SECRETIVE,
    );
    world.process.saw(&world.global().join("acme.secretive"));
    world.wait_for("acme.secretive", Origin::Global, |state| {
        *state == PluginState::Registered
    });
    world.plugins.first_frame();
    // The person: the service answers, whatever it says (the tests have no keychain).
    world.run("acme.secretive.go").unwrap();
    eventually(|| {
        lines(&world)
            .iter()
            .any(|line| line.starts_with("command:"))
    });
    let person: Vec<String> = lines(&world);
    assert!(
        person
            .iter()
            .all(|line| !line.ends_with("control.person-only")),
        "{person:?}"
    );
    // A reload an agent asked for.
    wait(webcyclone_core::for_agent(|| {
        world.plugins.reload("acme.secretive")
    }))
    .unwrap();
    eventually(|| lines(&world).iter().any(|line| line.starts_with("loaded:")));
    // A setting an agent's method changed.
    let changed = webcyclone_core::for_agent(|| {
        world
            .test
            .calls
            .setting_changed("acme.secretive.go", Value::Boolean(true))
    });
    let _ = wait(changed.unwrap());
    eventually(|| {
        lines(&world)
            .iter()
            .any(|line| line.starts_with("changed:"))
    });
    assert_eq!(
        lines(&world),
        [
            "loaded: control.person-only",
            "changed: control.person-only"
        ]
    );
}
