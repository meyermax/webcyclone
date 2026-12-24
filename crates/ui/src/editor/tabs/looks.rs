//! How a tab looks, as the person wants it (ED-15, E53, docs/decisions/0176): its icon, the extension of its file, the
//! mark of a file with changes and the place of its cross.

use webcyclone_core::api::{settings::Settings as _, values::Value};

use crate::editor::Editor;

pub const ICONS: &str = "editor.tabs-icons";
pub const EXTENSIONS: &str = "editor.tabs-extensions";
pub const MARK_MODIFIED: &str = "editor.tabs-mark-modified";
pub const CROSS: &str = "editor.tabs-close-button";

/// Where the button that closes a tab is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Cross {
    #[default]
    Right,
    Left,
    /// A tab closes by its keys, its menu and the middle button only.
    Hidden,
}

/// The values of [`CROSS`] and the keys of their texts, the default one first.
pub const CROSSES: [(&str, &str, Cross); 3] = [
    ("right", "editor.tab.settings.on_the_right", Cross::Right),
    ("left", "editor.tab.settings.on_the_left", Cross::Left),
    ("hidden", "editor.tab.settings.hidden", Cross::Hidden),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Looks {
    pub icon: bool,
    pub extension: bool,
    /// The asterisk of a file with changes that are not saved.
    pub mark: bool,
    pub cross: Cross,
}

/// What the person chose; without settings everything is shown.
pub fn of(editor: &Editor) -> Looks {
    let link = editor.link.as_ref();
    let value = |key: &str| link.and_then(|link| link.settings.get(key.into()).ok());
    let is_on = |key: &str| value(key) != Some(Value::Boolean(false));
    let cross = value(CROSS);
    let mut crosses = CROSSES.into_iter();
    let cross = crosses.find(|(name, ..)| cross == Some(Value::Text((*name).into())));
    Looks {
        icon: is_on(ICONS),
        extension: is_on(EXTENSIONS),
        mark: is_on(MARK_MODIFIED),
        cross: cross.map(|(.., cross)| cross).unwrap_or_default(),
    }
}

/// The name of a file without its extension. A name that begins with a dot, such as `.gitignore`, has none.
pub fn without_extension(name: &str) -> &str {
    match name.rsplit_once('.') {
        Some((stem, _)) if !stem.is_empty() => stem,
        _ => name,
    }
}
