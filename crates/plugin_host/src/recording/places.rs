//! Absolute paths in a recording (AG-9): the directory of the project, the folder of the plugin, the data of the
//! application and the home directory are other ones where the recording is replayed — on another machine, in
//! another temporary directory. A recording keeps them as `$PROJECT`, `$PLUGIN`, `$DATA` and `~`.

use std::path::{Path, PathBuf};

use serde_json::Value as Json;

#[derive(Clone, Debug, Default)]
pub(crate) struct Places {
    /// A real prefix and its name, the longest first: a project in the home directory is `$PROJECT`, not `~/…`.
    pairs: Vec<(String, &'static str)>,
    /// The spellings of the root of the project.
    roots: Vec<PathBuf>,
    /// Each name and the path it stands for here, as it was given: what a replay gives the plugin (AG-11).
    shown: Vec<(&'static str, String)>,
}

impl Places {
    pub(crate) fn new(
        project: &Path,
        plugin: &Path,
        data: Option<&Path>,
        home: Option<&Path>,
    ) -> Self {
        let mut pairs = Vec::new();
        let mut shown = Vec::new();
        let given = [
            Some((project, "$PROJECT")),
            Some((plugin, "$PLUGIN")),
            data.map(|data| (data, "$DATA")),
        ];
        for (path, name) in given
            .into_iter()
            .flatten()
            .chain(home.map(|home| (home, "~")))
        {
            let text = path.to_string_lossy().trim_end_matches('/').to_owned();
            if !text.is_empty() {
                shown.push((name, text));
            }
        }
        let add = |path: &Path, name: &'static str, pairs: &mut Vec<(String, &'static str)>| {
            // `/var/folders/…` is `/private/var/folders/…` on macOS: both spellings.
            let spellings = [Some(path.to_owned()), std::fs::canonicalize(path).ok()];
            for spelling in spellings.into_iter().flatten() {
                let text = spelling.to_string_lossy().trim_end_matches('/').to_owned();
                if !text.is_empty() && !pairs.iter().any(|(known, _)| *known == text) {
                    pairs.push((text, name));
                }
            }
        };
        add(project, "$PROJECT", &mut pairs);
        let roots = pairs.iter().map(|(text, _)| PathBuf::from(text)).collect();
        add(plugin, "$PLUGIN", &mut pairs);
        if let Some(data) = data {
            add(data, "$DATA", &mut pairs);
        }
        if let Some(home) = home {
            add(home, "~", &mut pairs);
        }
        pairs.sort_by_key(|(text, _)| std::cmp::Reverse(text.len()));
        Self {
            pairs,
            roots,
            shown,
        }
    }

    /// Whether a path that a call names is outside of the project: absolute and not under its root.
    pub(crate) fn is_outside(&self, path: &str) -> bool {
        let path = Path::new(path);
        path.is_absolute() && !self.roots.iter().any(|root| path.starts_with(root))
    }

    /// The real places in a text as their names.
    pub(crate) fn hide(&self, text: &str) -> String {
        let mut text = text.to_owned();
        for (real, name) in &self.pairs {
            if text.contains(real.as_str()) {
                text = replace_prefixes(&text, real, name);
            }
        }
        text
    }

    pub(crate) fn hide_all(&self, value: &mut Json) {
        strings(value, &mut |text| {
            if self
                .pairs
                .iter()
                .any(|(real, _)| text.contains(real.as_str()))
            {
                *text = self.hide(text);
            }
        });
    }
}

impl Places {
    /// The names of the places in a text as the paths they stand for here: what a replay gives the plugin, which
    /// [`Places::hide`] turns back into the names (AG-11). A name is one where a path starts — at the start of the
    /// text or after a character that cannot be in a name — and ends — at the end, at `/` or before such a
    /// character.
    pub(crate) fn show(&self, text: &str) -> String {
        let mut text = text.to_owned();
        for (name, real) in &self.shown {
            if text.contains(name) {
                text = replace_prefixes(&text, name, real);
            }
        }
        text
    }

    pub(crate) fn show_all(&self, value: &mut Json) {
        strings(value, &mut |text| {
            if self.shown.iter().any(|(name, _)| text.contains(name)) {
                *text = self.show(text);
            }
        });
    }
}

/// Replaces `real` where a path starts: at the start of the text or after a character that cannot be in a name, and
/// where it ends: at the end, at `/` or before a character that cannot be in a name.
fn replace_prefixes(text: &str, real: &str, name: &str) -> String {
    let in_name = |char: char| char.is_alphanumeric() || matches!(char, '_' | '-' | '.');
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find(real) {
        let before = rest[..at].chars().last();
        let starts = before.is_none_or(|char| !in_name(char));
        let after = rest[at + real.len()..].chars().next();
        let ends = after.is_none_or(|char| char == '/' || !in_name(char));
        out.push_str(&rest[..at]);
        out.push_str(if starts && ends { name } else { real });
        rest = &rest[at + real.len()..];
    }
    out.push_str(rest);
    out
}

/// Every string of a value, the keys of objects aside.
pub(crate) fn strings(value: &mut Json, change: &mut dyn FnMut(&mut String)) {
    match value {
        Json::String(text) => change(text),
        Json::Array(items) => items.iter_mut().for_each(|item| strings(item, change)),
        Json::Object(map) => map.values_mut().for_each(|item| strings(item, change)),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// AG-9, AG-11: the places of this machine are names in a recording; a path that only begins like one is not.
    #[test]
    fn ag9_paths_are_names_of_places() {
        let places = Places::new(
            Path::new("/w/home/me/project"),
            Path::new("/w/config/plugins/acme.x"),
            Some(Path::new("/w/data")),
            Some(Path::new("/w/home/me")),
        );
        let text = "/w/home/me/project/src/a.ts and /w/home/me/notes.txt and /w/config/plugins/acme.x/data and \
                    /w/home/meow and /w/data/x and \"/w/home/me/project\"";
        assert_eq!(
            places.hide(text),
            "$PROJECT/src/a.ts and ~/notes.txt and $PLUGIN/data and /w/home/meow and $DATA/x and \"$PROJECT\""
        );
        assert!(places.is_outside("/w/home/me/notes.txt"));
        // A replay gives the plugin the places of this machine for the names, and takes them back the same way.
        let named = "$PROJECT/src/a.ts and ~/notes.txt and $PLUGIN/data and $DATA/x and $PROJECTED and \"$PROJECT\"";
        let shown = places.show(named);
        assert_eq!(
            shown,
            "/w/home/me/project/src/a.ts and /w/home/me/notes.txt and /w/config/plugins/acme.x/data and /w/data/x and \
             $PROJECTED and \"/w/home/me/project\""
        );
        assert_eq!(places.hide(&shown), named);
        assert!(!places.is_outside("/w/home/me/project/src/a.ts"));
        assert!(!places.is_outside("src/a.ts"));
    }
}
