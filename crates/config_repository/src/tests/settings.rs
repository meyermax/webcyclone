//! The interface for the methods of step 5 on a real change the core makes (AG-3, AG-4): `settings.set` through
//! the service of the settings of the core, in the queue of the repository, without the socket. The commit of the
//! agent is exactly what the service wrote; a person's write a moment later is not in it; the rollback brings the
//! file and the value back.

use std::{fs, sync::Arc};

use futures_lite::future::block_on;
use webcyclone_core::{
    Calls, Registry, Runtime, SettingsFiles, SettingsLayer, SettingsStore, TrustLevel,
    api::values::Value,
    testing::{ThreadRuntime, plugin, setting},
};

use super::support::{World, agent, git};
use crate::{Changes, Kind, Repository, Target, Written};

struct Service {
    store: SettingsStore,
    _registry: Registry,
}

/// The service of the settings of a project whose user file is the one of the world, with a setting `a.size`.
fn service(world: &World) -> Service {
    let registry = Registry::new();
    let runtime: Arc<dyn Runtime> = Arc::new(ThreadRuntime);
    let calls = Calls::new(registry.clone(), runtime.clone());
    registry
        .register(
            plugin("a", vec![setting("a.size", 12).into()]),
            TrustLevel::BuiltIn,
        )
        .unwrap();
    let files = SettingsFiles {
        user: Some(world.path("settings.toml")),
        project: None,
    };
    let store = SettingsStore::new(calls, runtime, files);
    block_on(store.reload()).unwrap();
    Service {
        store,
        _registry: registry,
    }
}

/// `settings.set` as step 5 makes it: the service writes, the write says what it wrote.
fn set(
    changes: &Changes,
    store: &SettingsStore,
    value: i64,
    after_the_write: impl FnOnce() + Send + 'static,
) -> crate::Applied {
    let store = store.clone();
    block_on(changes.change(
        agent(),
        "settings.set",
        &format!("a.size = {value}"),
        vec!["settings.toml".to_owned()],
        move |_root| {
            let call = store.set_written(SettingsLayer::User, "a.size", value)?;
            let written = block_on(call)?;
            after_the_write();
            Ok(written
                .map(|text| Written {
                    path: "settings.toml".to_owned(),
                    bytes: Some(text.into_bytes()),
                })
                .into_iter()
                .collect())
        },
    ))
    .expect("the change of the agent")
}

/// AG-3, AG-4: a setting changed through the service of the settings is one commit of the agent with the bytes the
/// service wrote — the comments of the person stay — and its rollback brings the file and, once it is read, the
/// value back.
#[test]
fn ag3_ag4_a_setting_changed_by_the_service_of_the_core_is_a_commit_and_rolls_back() {
    let world = World::new();
    world.write(
        "settings.toml",
        "# my settings\n[editor]\ntheme = \"dark\"\n",
    );
    let service = service(&world);
    let changes = Changes::start(Repository::new(git(), world.repo.layout().clone()));
    block_on(changes.ensure()).unwrap();
    let applied = set(&changes, &service.store, 14, || {});
    let commit = applied.commit.expect("a commit");
    let file = world.read("settings.toml");
    assert!(
        file.contains("# my settings") && file.contains("size = 14"),
        "{file}"
    );
    assert_eq!(world.show(&commit, "settings.toml"), file);
    assert_eq!(world.kinds(), [Kind::Agent, Kind::Initial]);
    assert_eq!(service.store.get_value("a.size"), Value::Integer(14));

    block_on(changes.rollback(agent(), Target::Last)).unwrap();
    assert_eq!(
        world.read("settings.toml"),
        "# my settings\n[editor]\ntheme = \"dark\"\n"
    );
    block_on(service.store.reload()).unwrap();
    assert_eq!(service.store.get_value("a.size"), Value::Integer(12));
}

/// AG-4: a person writes the file a moment after the service: the commit of the agent holds what the service
/// wrote, and the person's line is found by the next operation and stays after the rollback of the agent.
#[test]
fn ag4_a_write_of_a_person_right_after_the_service_is_not_the_agents() {
    let world = World::new();
    world.write("settings.toml", "[editor]\ntheme = \"dark\"\n");
    let service = service(&world);
    let changes = Changes::start(Repository::new(git(), world.repo.layout().clone()));
    let path = world.path("settings.toml");
    let applied = set(&changes, &service.store, 16, move || {
        let text = fs::read_to_string(&path).unwrap();
        fs::write(&path, format!("# the person\n{text}")).unwrap();
    });
    let commit = applied.commit.expect("a commit");
    let committed = world.show(&commit, "settings.toml");
    assert!(!committed.contains("# the person"), "{committed}");
    block_on(changes.rollback(agent(), Target::Last)).unwrap();
    let file = world.read("settings.toml");
    assert!(
        file.contains("# the person") && !file.contains("size"),
        "{file}"
    );
    assert_eq!(
        &world.kinds()[..3],
        [Kind::Rollback, Kind::Found, Kind::Agent]
    );
}

trait GetValue {
    fn get_value(&self, key: &str) -> Value;
}

impl GetValue for SettingsStore {
    fn get_value(&self, key: &str) -> Value {
        use webcyclone_core::api::settings::Settings as _;
        self.get(key.to_owned()).unwrap()
    }
}
