use std::collections::BTreeSet;

use webcyclone_core::PERMISSION_RULES;

use crate::generated::SERVICES;

/// PL-14, AR-2: every function of the world that a plugin calls has its check in the generated bridge, and the
/// rules of the core name the same functions: a new function of the contract does not reach a plugin unchecked.
#[test]
fn pl14_every_function_of_the_bridge_is_checked_by_a_rule() {
    let checked: BTreeSet<&str> = SERVICES.iter().copied().collect();
    let ruled: BTreeSet<&str> = PERMISSION_RULES
        .iter()
        .map(|(function, _)| *function)
        .collect();
    assert_eq!(checked.len(), SERVICES.len(), "a function is listed twice");
    let unruled: Vec<_> = checked.difference(&ruled).collect();
    let unchecked: Vec<_> = ruled.difference(&checked).collect();
    assert!(
        unruled.is_empty(),
        "checked functions without a rule: {unruled:?}"
    );
    assert!(
        unchecked.is_empty(),
        "rules of functions the bridge does not have: {unchecked:?}"
    );
}

/// PL-14 (docs/decisions/0214): a place that a person allowed and that is not there yet is allowed once it is: the plugin
/// makes the directory it keeps its files in, and reads them without a restart.
#[test]
fn s7_pl14_a_place_that_comes_later_is_allowed() {
    use std::sync::Arc;

    use futures_lite::future::block_on;
    use webcyclone_core::api::manifest::{FileScope, Permissions};

    let dir = tempfile::tempdir().unwrap();
    let real = std::fs::canonicalize(dir.path()).unwrap();
    let (root, home) = (real.join("project"), real.join("home"));
    std::fs::create_dir_all(&root).unwrap();
    std::fs::create_dir_all(&home).unwrap();
    let files = super::ProjectFiles::new(&root, []).unwrap();
    let files = Arc::new(files.with_home(home.clone()));
    let place = FileScope::Path("~/.cache/remote".into());
    let mut granted = Permissions::default();
    granted.files.read.push(place.clone());
    let granted = Arc::new(granted);
    let file = home.join(".cache/remote/a.txt");
    let may_read = || {
        let asked = vec![file.display().to_string()];
        let found = block_on(files.find(asked, granted.clone()));
        let found = found[0].real.as_ref().ok().cloned();
        found.is_some_and(|real| files.allows(&[&place], &real, false, "acme.remote"))
    };
    assert!(!may_read(), "there is no such directory");
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(&file, "a").unwrap();
    assert!(may_read());
}
