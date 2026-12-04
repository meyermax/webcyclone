//! The names of the types of the plugin API are unique in the whole package: the TypeScript of the SDK and
//! the bindings of the engine put them side by side, so `tool-windows.location` and `languages.location`
//! could not both be there (docs/decisions/0070). The interfaces are namespaces of their own, the cases and
//! the fields are not types.

use std::{collections::BTreeMap, path::Path};

use wit_parser::Resolve;

/// `name` → the interfaces that define a type with it.
fn type_names(resolve: &Resolve, package: wit_parser::PackageId) -> BTreeMap<String, Vec<String>> {
    let mut names: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (interface_name, &id) in &resolve.packages[package].interfaces {
        let interface = &resolve.interfaces[id];
        for (name, &ty) in &interface.types {
            // `use other.{name}` brings the type of another interface: not one of its own.
            let defined_here =
                matches!(
                    resolve.types[ty].owner,
                    wit_parser::TypeOwner::Interface(owner) if owner == id
                ) && !matches!(resolve.types[ty].kind, wit_parser::TypeDefKind::Type(_));
            if defined_here {
                names
                    .entry(name.clone())
                    .or_default()
                    .push(interface_name.clone());
            }
        }
    }
    names
}

fn twice(names: &BTreeMap<String, Vec<String>>) -> Vec<String> {
    let twice = names.iter().filter(|(_, interfaces)| interfaces.len() > 1);
    twice
        .map(|(name, interfaces)| format!("`{name}` in {}", interfaces.join(", ")))
        .collect()
}

#[test]
fn pl1_ar2_the_names_of_the_types_are_unique_in_the_package() {
    let wit = Path::new(env!("CARGO_MANIFEST_DIR")).join("../wit");
    let mut resolve = Resolve::default();
    let (package, _) = resolve.push_dir(&wit).expect("the WIT files parse");
    let names = type_names(&resolve, package);
    assert!(names.len() > 100, "{} types", names.len());
    let twice = twice(&names);
    assert!(twice.is_empty(), "rename one of each: {twice:?}");
}

#[test]
fn pl1_a_name_of_two_interfaces_is_found() {
    let mut resolve = Resolve::default();
    let package = resolve
        .push_str(
            "a.wit",
            "package a:b@0.1.0;
            interface one { enum location { left } record place { at: location } }
            interface two { use one.{place}; record location { path: string } }",
        )
        .expect("valid WIT");
    let names = type_names(&resolve, package);
    assert_eq!(twice(&names), ["`location` in one, two"]);
    assert_eq!(
        names["place"],
        ["one"],
        "a type that is used is not defined again"
    );
}
