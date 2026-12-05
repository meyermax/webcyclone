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
