//! The one place that decides whether the code of a plugin may be loaded, and with what it was granted (PL-14,
//! PL-15, docs/decisions/0068, 0076). Step 5 of stage 4 brings the person who answers, the store of what was
//! granted and the check of every call; until then the product loads only a plugin that asks for nothing.

use webcyclone_core::api::manifest::{Manifest, Permissions};

use super::Origin;

/// Whether a plugin may be registered and loaded.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Decision {
    /// With what a person granted, which may be less than it asks for.
    Load(Permissions),
    /// A person has not answered yet: nothing of the plugin is registered or run.
    Wait,
}

/// Asked before a plugin is registered, and again when its manifest changes. Answers at once: it may read a
/// store in memory, not the disk (AR-4).
pub trait LoadDecision: Send + Sync + 'static {
    fn decide(&self, manifest: &Manifest, origin: Origin) -> Decision;
}

/// The product until step 5: a plugin that asks for nothing is loaded; one that asks for anything waits for a
/// person, who cannot answer yet.
pub struct AskedForNothing;

impl LoadDecision for AskedForNothing {
    fn decide(&self, manifest: &Manifest, _: Origin) -> Decision {
        match asks_for_nothing(manifest.permissions.as_ref()) {
            true => Decision::Load(Permissions::default()),
            false => Decision::Wait,
        }
    }
}

/// For tests: a plugin gets what it asks for, as if a person had allowed it.
pub struct GrantAsked;

impl LoadDecision for GrantAsked {
    fn decide(&self, manifest: &Manifest, _: Origin) -> Decision {
        Decision::Load(manifest.permissions.clone().unwrap_or_default())
    }
}

fn asks_for_nothing(permissions: Option<&Permissions>) -> bool {
    permissions.is_none_or(|permissions| *permissions == Permissions::default())
}

#[cfg(test)]
mod tests {
    use webcyclone_core::api::manifest::{ClipboardAccess, FileScope};

    use super::*;

    fn manifest(permissions: Option<Permissions>) -> Manifest {
        Manifest {
            id: "acme.test".into(),
            name_key: "name".into(),
            version: "0.1.0".into(),
            api_version: "0.4.0".into(),
            contributions: Vec::new(),
            strings: Vec::new(),
            implementation: None,
            main: None,
            activation: Vec::new(),
            permissions,
        }
    }

    /// PL-15: until a person answers (step 5), only a plugin that asks for nothing is loaded; the test decision
    /// grants what is asked.
    #[test]
    fn pl15_a_plugin_that_asks_for_permissions_waits_for_a_person() {
        let mut files = Permissions::default();
        files.files.read.push(FileScope::Project);
        let clipboard = Permissions {
            clipboard: vec![ClipboardAccess::Write],
            ..Permissions::default()
        };
        for (permissions, product) in [
            (None, Decision::Load(Permissions::default())),
            (
                Some(Permissions::default()),
                Decision::Load(Permissions::default()),
            ),
            (Some(files.clone()), Decision::Wait),
            (Some(clipboard.clone()), Decision::Wait),
        ] {
            let manifest = manifest(permissions.clone());
            assert_eq!(AskedForNothing.decide(&manifest, Origin::Global), product);
            assert_eq!(
                GrantAsked.decide(&manifest, Origin::Project),
                Decision::Load(permissions.unwrap_or_default())
            );
        }
    }
}
