//! AG-10, AR-2: every function of the contract has a class of what a recording keeps of it; a new function
//! without one stops the generation of the recorder, with its name.

use std::path::{Path, PathBuf};

#[allow(dead_code)]
#[path = "../src/codegen.rs"]
mod codegen;

use webcyclone_stage5_recording_probe::generated::FUNCTIONS;

fn wit() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../crates/plugin_api/wit")
}

fn classes() -> String {
    std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("src/classes.txt")).unwrap()
}

/// The WIT files with `change` made to one of them, in a temporary directory.
fn changed_wit(file: &str, what: &str, with: &str) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    for entry in std::fs::read_dir(wit()).unwrap() {
        let entry = entry.unwrap();
        let mut text = std::fs::read_to_string(entry.path()).unwrap();
        if entry.file_name() == file {
            assert!(text.contains(what), "{file} has no {what:?}");
            text = text.replacen(what, with, 1);
        }
        std::fs::write(dir.path().join(entry.file_name()), text).unwrap();
    }
    dir
}

#[test]
fn ag10_every_function_of_the_contract_has_a_class() {
    let count = codegen::check_classes(&wit(), &classes()).unwrap_or_else(|problem| panic!("{problem}"));
    assert_eq!(count, FUNCTIONS.len());
    let mut by_class = std::collections::BTreeMap::<&str, Vec<&str>>::new();
    for function in FUNCTIONS {
        by_class.entry(function.class).or_default().push(function.name);
    }
    println!("{count} functions: {:?}", by_class.iter().map(|(class, names)| (*class, names.len())).collect::<Vec<_>>());
    println!("{by_class:#?}");
    assert_eq!(by_class["withheld"], ["clipboard.read-text", "clipboard.write-text", "secrets.get", "secrets.set"]);
}

#[test]
fn ag10_a_new_function_without_a_class_stops_the_generation() {
    let dir = changed_wit("secrets.wit", "  delete: async func(name: string) -> result<_, api-error>;", "  delete: async func(name: string) -> result<_, api-error>;\n  peek: async func(name: string) -> result<option<string>, api-error>;");
    let problem = codegen::check_classes(dir.path(), &classes()).unwrap_err();
    println!("{problem}");
    assert!(problem.contains("[\"secrets.peek\"]"), "{problem}");
    let problem = codegen::generate(dir.path(), &classes()).unwrap_err();
    assert!(problem.contains("secrets.peek"), "{problem}");
}

#[test]
fn ag10_a_class_of_a_function_the_contract_does_not_have_stops_the_generation() {
    let classes = format!("{}secrets.forget withheld secret answer.ok\n", classes());
    let problem = codegen::check_classes(&wit(), &classes).unwrap_err();
    assert!(problem.contains("[\"secrets.forget\"]"), "{problem}");
}

#[test]
fn ag10_a_class_names_what_it_keeps_out() {
    let classes = classes().replace("secrets.get                           withheld secret answer.ok", "secrets.get withheld secret");
    let problem = codegen::check_classes(&wit(), &classes).unwrap_err();
    assert!(problem.contains("secrets.get: withheld names the parts"), "{problem}");
}

/// A tap that writes down the functions it sees.
#[derive(Default)]
struct Seen(std::sync::Mutex<Vec<&'static str>>);

impl webcyclone_stage5_recording_probe::tap::Tap for Seen {
    fn call_begin(&self, function: &'static str, _args: webcyclone_stage5_recording_probe::tap::Args) -> u64 {
        self.0.lock().unwrap().push(function);
        0
    }
    fn call_end(&self, _call: u64, _answer: Option<serde_json::Value>) {}
    fn host_begin(&self, function: &'static str, args: &dyn Fn() -> webcyclone_stage5_recording_probe::tap::Args) -> Option<u64> {
        let _ = args();
        self.0.lock().unwrap().push(function);
        Some(0)
    }
    fn host_end(&self, _host: u64, _answer: serde_json::Value) {}
}

/// AG-9: the recorder generated from the WIT files records every function, a service the plugin calls and a
/// handler the core calls.
#[test]
fn ag9_every_function_of_the_contract_is_recorded() {
    use std::sync::Arc;
    use webcyclone_stage5_recording_probe::{generated::*, player::{Matching, Player}, places::Places};

    let seen = Arc::new(Seen::default());
    let player = Arc::new(Player::new("x.json", Places::new(Path::new("/p"), None, None, None), Matching::Ordered, [0; 32]));
    let host = recording_host(replaying_host(player), seen.clone());
    let handlers = recording_handlers(zero_handlers(), seen.clone());
    // The code of a plugin calls services on the threads of the host.
    std::thread::Builder::new()
        .name("plugins 0".into())
        .spawn(move || {
            futures_lite::future::block_on(every_service(&host));
            futures_lite::future::block_on(every_handler(&handlers));
        })
        .unwrap()
        .join()
        .unwrap();
    let seen = seen.0.lock().unwrap().clone();
    let all: Vec<&str> = FUNCTIONS.iter().map(|function| function.name).collect();
    let missing: Vec<&&str> = all.iter().filter(|name| !seen.contains(name)).collect();
    assert!(missing.is_empty(), "AG-9: not recorded: {missing:?}");
    assert_eq!(seen.len(), all.len(), "{seen:?}");
}
