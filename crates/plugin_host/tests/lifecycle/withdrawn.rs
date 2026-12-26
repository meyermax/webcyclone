//! AG-6, PL-18 (review B of stage 5, finding B3, docs/decisions/0104): what the person was told about a plugin is
//! taken back when it is not true any more — a later version of the plugin loaded without the error, its manifest
//! was fixed —, so that the person does not keep seeing an error of a version between two saves. What is still true
//! stays, also of another plugin.

use super::*;

fn problems(world: &World, id: &str) -> Vec<ApiError> {
    world.status(id, Origin::Global).unwrap().problems
}

/// A source that does not convert, its error on the line after `lines` empty ones.
fn broken(lines: usize) -> String {
    format!(
        "{}export default {{\n  commandHandler: {{ run(: void {{}} }},\n}};\n",
        "\n".repeat(lines)
    )
}

/// AG-6, PL-18, B3: broken, broken another way, fixed — each error is taken back when the next version does not have
/// it; the one of the second plugin, still broken, stays told and is not taken back.
#[test]
fn ag6_pl18_an_error_of_a_version_is_taken_back_when_the_next_one_loads_without_it() {
    let world = World::with(Options {
        before: Box::new(|global, _| {
            for id in ["acme.first", "acme.second"] {
                write_plugin(global, id, &command(id), &tracing(id, "1"));
            }
        }),
        ..Options::default()
    });
    for id in ["acme.first", "acme.second"] {
        world.wait_for(id, Origin::Global, |state| {
            *state == PluginState::Registered
        });
    }
    world.plugins.first_frame();
    world.run("acme.first.go").unwrap();
    world.run("acme.second.go").unwrap();
    let main = |id: &str| world.global().join(id).join("src/main.ts");

    write(&main("acme.first"), &broken(0));
    write(&main("acme.second"), &broken(0));
    eventually(|| {
        !problems(&world, "acme.first").is_empty() && !problems(&world, "acme.second").is_empty()
    });
    let first_told = world.hears(2);
    assert_eq!(
        first_told.len(),
        2,
        "each plugin's error is told: {first_told:?}"
    );
    assert_eq!(world.withdrawn(), [], "nothing is taken back yet");

    // Broken another way: the first error is not true any more.
    let before = problems(&world, "acme.first");
    write(&main("acme.first"), &broken(3));
    eventually(|| {
        let now = problems(&world, "acme.first");
        !now.is_empty() && now != before
    });
    assert_eq!(
        world.takes_back(before.len()),
        before,
        "the error of the version before is taken back"
    );
    let second_told = world.hears(1);
    assert_eq!(
        second_told,
        problems(&world, "acme.first"),
        "the new error is told"
    );

    // Fixed: its error goes too; the second plugin's stays.
    write(&main("acme.first"), &tracing("acme.first", "2"));
    eventually(|| problems(&world, "acme.first").is_empty());
    assert_eq!(
        world.takes_back(second_told.len()),
        second_told,
        "the fixed one's error is taken back"
    );
    assert_eq!(
        problems(&world, "acme.second").len(),
        1,
        "the other plugin is still broken"
    );
    world.run("acme.first.go").unwrap();
    assert_eq!(
        world.withdrawn(),
        [],
        "nothing of the second plugin is taken back"
    );
}

/// AG-6, B3: an error of the manifest of a plugin that is not registered is taken back when its manifest is fixed.
#[test]
fn ag6_an_error_of_a_manifest_is_taken_back_when_it_is_fixed() {
    let world = World::with(Options {
        before: Box::new(|global, _| {
            let manifest = "[[command]]\nid = \"acme.texts.go\"\ntitle-key = \"nowhere\"\n";
            write_plugin(global, "acme.texts", manifest, &tracing("acme.texts", "1"));
        }),
        ..Options::default()
    });
    let failed = world.wait_for("acme.texts", Origin::Global, |state| {
        matches!(state, PluginState::Failed(_))
    });
    let told = world.hears(1);
    assert!(!told.is_empty(), "the error is told: {failed:?}");
    write(
        &world.global().join("acme.texts/plugin.toml"),
        "id = \"acme.texts\"\nname-key = \"name\"\nversion = \"0.1.0\"\napi-version = \"0.4.0\"\n\
         implementation = \"ts\"\n[[command]]\nid = \"acme.texts.go\"\ntitle-key = \"go\"\n",
    );
    world.wait_for("acme.texts", Origin::Global, |state| {
        *state == PluginState::Registered
    });
    let taken_back = world.takes_back(told.len());
    assert_eq!(taken_back, told, "taken back when it is fixed");
}
