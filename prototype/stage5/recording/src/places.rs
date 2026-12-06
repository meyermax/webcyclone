//! Absolute paths in a recording: the directory of the project, the folder of the plugin, the data of the
//! application and the home directory are other ones when the recording is replayed, on another machine or in
//! another temporary directory. A recording keeps them as `$PROJECT`, `$PLUGIN`, `$DATA` and `~`.

use std::path::{Path, PathBuf};

use serde_json::Value;

#[derive(Clone, Debug)]
pub struct Places {
    /// Real prefix and its name, the longest first: a project in the home directory is `$PROJECT`, not `~/…`.
    pairs: Vec<(String, &'static str)>,
    roots: Vec<PathBuf>,
}

impl Places {
    pub fn new(project: &Path, plugin: Option<&Path>, data: Option<&Path>, home: Option<&Path>) -> Self {
        let mut pairs = Vec::new();
        let mut roots = Vec::new();
        let add = |path: &Path, name: &'static str, pairs: &mut Vec<(String, &'static str)>| {
            // `/var/folders/…` is `/private/var/folders/…` on macOS: both spellings.
            for spelling in [Some(path.to_owned()), std::fs::canonicalize(path).ok()].into_iter().flatten() {
                let text = spelling.to_string_lossy().trim_end_matches('/').to_owned();
                if !text.is_empty() && !pairs.iter().any(|(known, _)| *known == text) {
                    pairs.push((text, name));
                }
            }
        };
        add(project, "$PROJECT", &mut pairs);
        roots.extend(pairs.iter().map(|(text, _)| PathBuf::from(text)));
        if let Some(plugin) = plugin {
            add(plugin, "$PLUGIN", &mut pairs);
        }
        if let Some(data) = data {
            add(data, "$DATA", &mut pairs);
        }
        if let Some(home) = home {
            add(home, "~", &mut pairs);
        }
        pairs.sort_by_key(|(text, _)| std::cmp::Reverse(text.len()));
        Self { pairs, roots }
    }

    /// Whether a path that a call names is outside the project: absolute and not under its root.
    pub fn is_outside(&self, path: &str) -> bool {
        let path = Path::new(path);
        path.is_absolute() && !self.roots.iter().any(|root| path.starts_with(root))
    }

    /// The real places of a text as their names.
    pub fn hide(&self, text: &str) -> String {
        let mut text = text.to_owned();
        for (real, name) in &self.pairs {
            if text.contains(real.as_str()) {
                text = replace_prefixes(&text, real, name);
            }
        }
        text
    }

    /// The names of a text as the real places of this machine: the first spelling of each.
    pub fn show(&self, text: &str) -> String {
        let mut text = text.to_owned();
        for name in ["$PROJECT", "$PLUGIN", "$DATA"] {
            if let Some((real, _)) = self.pairs.iter().rev().find(|(_, known)| *known == name) {
                text = text.replace(name, real);
            }
        }
        if let Some((real, _)) = self.pairs.iter().find(|(_, known)| *known == "~") {
            text = replace_prefixes(&text, "~/", &format!("{real}/"));
        }
        text
    }

    pub fn hide_all(&self, value: &mut Value) {
        strings(value, &mut |text| *text = self.hide(text));
    }

    pub fn show_all(&self, value: &mut Value) {
        strings(value, &mut |text| *text = self.show(text));
    }
}

/// Replaces `real` where a path starts: at the start of the text or after a character that cannot be in a name.
fn replace_prefixes(text: &str, real: &str, name: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find(real) {
        let before = rest[..at].chars().last();
        let starts = before.is_none_or(|char| !(char.is_alphanumeric() || char == '_' || char == '-' || char == '.'));
        let after = rest[at + real.len()..].chars().next();
        let ends = after.is_none_or(|char| char == '/' || !(char.is_alphanumeric() || char == '_' || char == '-' || char == '.'));
        out.push_str(&rest[..at]);
        out.push_str(if starts && (ends || real.ends_with('/')) { name } else { real });
        rest = &rest[at + real.len()..];
    }
    out.push_str(rest);
    out
}

/// Every string of a value, keys of objects aside.
pub fn strings(value: &mut Value, change: &mut dyn FnMut(&mut String)) {
    match value {
        Value::String(text) => change(text),
        Value::Array(items) => items.iter_mut().for_each(|item| strings(item, change)),
        Value::Object(map) => map.values_mut().for_each(|item| strings(item, change)),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ag11_paths_become_names_and_back() {
        let places = Places::new(Path::new("/w/home/me/project"), Some(Path::new("/w/config/plugins/acme.x")), None, Some(Path::new("/w/home/me")));
        let text = "/w/home/me/project/src/a.ts and /w/home/me/notes.txt and /w/config/plugins/acme.x/data and /w/home/meow";
        let hidden = places.hide(text);
        assert_eq!(hidden, "$PROJECT/src/a.ts and ~/notes.txt and $PLUGIN/data and /w/home/meow");
        assert_eq!(places.show(&hidden), text);
        assert!(places.is_outside("/w/home/me/notes.txt"));
        assert!(!places.is_outside("/w/home/me/project/src/a.ts"));
        assert!(!places.is_outside("src/a.ts"));
    }
}
