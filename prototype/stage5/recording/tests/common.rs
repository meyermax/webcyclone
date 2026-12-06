//! What the tests share: the engine made once per test process, the examples of the repository.

#![allow(dead_code)]

use std::{
    path::{Path, PathBuf},
    sync::OnceLock,
};

use webcyclone_stage5_recording_probe::session::{Engine, PluginFiles};

pub fn repository() -> PathBuf {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().nth(3);
    root.expect("the probe is in prototype/stage5/recording").to_owned()
}

pub fn example(id: &str) -> PathBuf {
    repository().join("plugins/examples").join(id)
}

pub fn probe_plugin(id: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("plugins").join(id)
}

pub fn engine() -> &'static Engine {
    static ENGINE: OnceLock<Engine> = OnceLock::new();
    ENGINE.get_or_init(|| Engine::new(&PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("probe-cache")))
}

pub fn draft(folder: &Path) -> PluginFiles {
    engine().draft(folder).unwrap_or_else(|error| panic!("{error:?}"))
}

pub fn pretty(value: &serde_json::Value) -> String {
    webcyclone_stage5_recording_probe::format::write(value)
}
