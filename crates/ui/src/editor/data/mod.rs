//! The files beside the code (L1, docs/decisions/0207): YAML, `.env`, scripts of the shell, SQL, the components of Vue and
//! others. They are languages of the plugin `editor`, as the requests of HTTP and the Dockerfiles are: the list of the
//! built-in ones is a part of the contract of plugins. A plugin of the person that brings one of them has it instead
//! (`languages.taken`).

mod languages;
pub mod markup;
#[cfg(test)]
mod tests;

use std::sync::LazyLock;

use webcyclone_core::api::{languages::Language, manifest::Contribution};

pub use languages::{contributions, lexer_of};

/// The language of a file by its name where no registry is at hand, such as a row of what a search found: the built-in
/// ones and the ones of the parts of the editor.
pub fn language_of(path: &str) -> &'static str {
    static OWN: LazyLock<Vec<Language>> = LazyLock::new(|| {
        let own = super::parts::contributions().into_iter();
        // It is a language of the plugin `docker`.
        let own = own.chain(super::docker::language::contributions());
        own.filter_map(|contribution| match contribution {
            Contribution::Language(language) => Some(language),
            _ => None,
        })
        .collect()
    });
    let built_in = webcyclone_core::language_of(path);
    match built_in {
        "plaintext" => webcyclone_core::language_of_plugins(path, OWN.iter()).unwrap_or(built_in),
        known => known,
    }
}
