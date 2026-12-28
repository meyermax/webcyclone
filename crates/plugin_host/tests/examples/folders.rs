//! PL-1, PL-2, PL-3, QA-2: each example and the template is a folder of a plugin the way a user has one — copied
//! into the folder of the plugins, it is a plugin that works.

use super::*;

fn read(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

/// PL-1, PL-2: what each folder has: the manifest named after the folder, the texts in English, the entry, what the
/// editor needs for the types without npm (the same `tsconfig.json` everywhere), a README for an example; no
/// snapshot of a frozen plugin. One example at least joins modules with a relative import.
#[test]
fn pl1_pl2_qa2_every_example_and_the_template_is_a_whole_folder_of_a_plugin() {
    let tsconfig = read(&source_of(TEMPLATE).join("tsconfig.json"));
    let mut joined = Vec::new();
    for id in EXAMPLES.into_iter().chain([TEMPLATE]) {
        let folder = source_of(id);
        let manifest = webcyclone_plugin_host::manifest::read_folder(&folder, id)
            .unwrap_or_else(|error| panic!("{id}: {error}"))
            .manifest;
        assert_eq!(manifest.id, id, "the id of {}", folder.display());
        if id != TEMPLATE {
            assert_eq!(
                folder.file_name().unwrap(),
                id,
                "the folder is named after the id"
            );
            assert!(folder.join("README.md").is_file(), "{id}: README.md");
        }
        for file in ["strings/en.toml", "src/main.ts", "webcyclone.d.ts"] {
            assert!(folder.join(file).is_file(), "{id}: {file}");
        }
        assert_eq!(
            read(&folder.join("tsconfig.json")),
            tsconfig,
            "{id}: tsconfig.json"
        );
        assert!(
            !folder.join("frozen").exists(),
            "{id}: a draft in the repository"
        );
        let modules = std::fs::read_dir(folder.join("src")).unwrap().count();
        if modules > 1 && read(&folder.join("src/main.ts")).contains(" from \"./") {
            joined.push(id);
        }
    }
    assert!(!joined.is_empty(), "no example imports a module of its own");
}

/// PL-3, QA-2: copied into the folder of the global plugins, every example and the template is registered and none
/// of its code runs; what it contributes wakes it — a command, a document of its language — and its code has a
/// handler for each of its contributions: no problem is told.
#[test]
fn pl3_qa2_every_example_and_the_template_wakes_by_what_it_contributes() {
    let all = [EXAMPLES[0], EXAMPLES[1], EXAMPLES[2], EXAMPLES[3], TEMPLATE];
    let text = "export function f(): void {\n  // TODO: say why\n  console.log(\"f\");\n}\n";
    let world = World::with(&all, &[("src/app.ts", text)]);
    for id in all {
        let status = world.status(id).unwrap();
        assert_eq!(status.state, PluginState::Registered, "{id}: no line ran");
    }
    assert!(
        world.status_items().contains(&"TODO".to_owned()),
        "{:?}",
        world.status_items()
    );

    world.run("acme.hello.greet").unwrap();
    world.run("author.my-plugin.hello").unwrap();
    world.run("acme.headings.refresh").unwrap();
    let said = world.notifications();
    assert!(
        said.contains(&"Hello, world! Greeting number 1.".to_owned()),
        "{said:?}"
    );
    assert!(
        said.contains(&"Hello from My Plugin".to_owned()),
        "{said:?}"
    );

    world.test.documents.open("src/app.ts");
    eventually(|| {
        let published = world.test.services.diagnostics.of("src/app.ts");
        published
            .iter()
            .map(|published| published.diagnostics.len())
            .sum::<usize>()
            == 1
    });
    eventually(|| world.status_items().contains(&"TODO: 1".to_owned()));
    for id in all {
        let status = world.wait_until(id, "running", |status| status.state == PluginState::Running);
        assert_eq!(status.problems, [], "{id}");
    }
    assert_eq!(world.told(), [], "nothing is told about the examples");
}
