//! The template of a new plugin of the SDK in this binary (`plugins.create`, step 5 of stage 5, docs/decisions/0097):
//! the files of `plugin-sdk/template` themselves — one source, `include_str!` —, its id `author.my-plugin` and its
//! name `My Plugin` replaced. The test below fails when the folder has a file this list does not.

/// The id of the template, in its manifest, its code and its texts.
pub(super) const ID: &str = "author.my-plugin";

/// The name of the template, in its texts.
const NAME: &str = "My Plugin";

/// The files of the template, relative to the folder of the plugin.
pub(super) const FILES: [(&str, &str); 5] = [
    (
        "plugin.toml",
        include_str!("../../../../../../plugin-sdk/template/plugin.toml"),
    ),
    (
        "src/main.ts",
        include_str!("../../../../../../plugin-sdk/template/src/main.ts"),
    ),
    (
        "strings/en.toml",
        include_str!("../../../../../../plugin-sdk/template/strings/en.toml"),
    ),
    (
        "tsconfig.json",
        include_str!("../../../../../../plugin-sdk/template/tsconfig.json"),
    ),
    (
        "webcyclone.d.ts",
        include_str!("../../../../../../plugin-sdk/template/webcyclone.d.ts"),
    ),
];

/// The files of a new plugin `id` called `name`: the id of the template replaced everywhere, its name in the texts
/// (TOML strings: a quote and a backslash of the name are escaped).
pub(super) fn files(id: &str, name: &str) -> Vec<(&'static str, String)> {
    let escaped = name.replace('\\', "\\\\").replace('"', "\\\"");
    FILES
        .iter()
        .map(|(path, text)| {
            let text = text.replace(ID, id);
            let text = match path.ends_with(".toml") {
                true => text.replace(NAME, &escaped),
                false => text,
            };
            (*path, text)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use super::{FILES, ID, NAME, files};

    fn template() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plugin-sdk/template")
    }

    fn walk(folder: &Path, prefix: &str, found: &mut Vec<String>) {
        for entry in std::fs::read_dir(folder).unwrap().flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') {
                continue;
            }
            let relative = format!("{prefix}{name}");
            match entry.file_type().unwrap().is_dir() {
                true => walk(&entry.path(), &format!("{relative}/"), found),
                false => found.push(relative),
            }
        }
    }

    /// AG-3, AG-8: the template in the binary is the folder of the SDK: every file of it, each as it is there.
    #[test]
    fn ag3_the_template_in_the_binary_is_the_one_of_the_sdk() {
        let mut found = Vec::new();
        walk(&template(), "", &mut found);
        found.sort();
        let mut listed: Vec<String> = FILES.iter().map(|(path, _)| (*path).to_owned()).collect();
        listed.sort();
        assert_eq!(
            listed, found,
            "plugin-sdk/template and the template of plugins.create differ: add the file to FILES"
        );
        for (path, text) in FILES {
            assert_eq!(
                std::fs::read_to_string(template().join(path)).unwrap(),
                text,
                "{path}"
            );
        }
        assert!(FILES[0].1.contains(&format!("id = \"{ID}\"")));
        assert!(FILES[2].1.contains(NAME));
    }

    /// AG-3: the id and the name are replaced everywhere, a name with a quote stays one TOML string.
    #[test]
    fn ag3_a_new_plugin_has_its_id_and_its_name() {
        let made = files("acme.word-count", "Word \"Count\"");
        for (path, text) in &made {
            assert!(!text.contains(ID), "{path}");
            assert!(!text.contains(NAME), "{path}");
        }
        let manifest = &made
            .iter()
            .find(|(path, _)| *path == "plugin.toml")
            .unwrap()
            .1;
        assert!(manifest.contains("id = \"acme.word-count\""), "{manifest}");
        assert!(
            manifest.contains("id = \"acme.word-count.hello\""),
            "{manifest}"
        );
        let strings = &made
            .iter()
            .find(|(path, _)| *path == "strings/en.toml")
            .unwrap()
            .1;
        let table: toml::Table = strings.parse().unwrap();
        assert_eq!(table["name"].as_str(), Some("Word \"Count\""));
        let main = &made
            .iter()
            .find(|(path, _)| *path == "src/main.ts")
            .unwrap()
            .1;
        assert!(main.contains("\"acme.word-count.hello\""), "{main}");
    }
}
