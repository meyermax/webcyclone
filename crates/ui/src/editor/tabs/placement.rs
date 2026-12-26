//! Where the bar of the tabs is (ED-14, E53, docs/decisions/0176): over the text, under it, at a side of it, or nowhere. At a
//! side the tabs stand one under another.

use webcyclone_core::api::{settings::Settings as _, values::Value};

use crate::editor::Editor;

pub const SETTING: &str = "editor.tabs-placement";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Placement {
    #[default]
    Top,
    Bottom,
    Left,
    Right,
    /// The files are gone to by the keys, the switcher and the recent ones.
    Hidden,
}

/// The values of [`SETTING`] and the keys of their texts, the default one first.
pub const CHOICES: [(&str, &str, Placement); 5] = [
    ("top", "editor.tab.settings.at_the_top", Placement::Top),
    (
        "bottom",
        "editor.tab.settings.at_the_bottom",
        Placement::Bottom,
    ),
    ("left", "editor.tab.settings.on_the_left", Placement::Left),
    (
        "right",
        "editor.tab.settings.on_the_right",
        Placement::Right,
    ),
    ("none", "editor.tab.settings.nowhere", Placement::Hidden),
];

/// How wide a bar at a side is.
pub const WIDTH: f32 = 180.;

impl Placement {
    /// Whether the tabs stand one under another.
    pub fn is_aside(self) -> bool {
        matches!(self, Self::Left | Self::Right)
    }
}

/// What the person chose.
pub fn of(editor: &Editor) -> Placement {
    let link = editor.link.as_ref();
    let value = link.and_then(|link| link.settings.get(SETTING.into()).ok());
    let mut choices = CHOICES.into_iter();
    let chosen = choices.find(|(name, ..)| value == Some(Value::Text((*name).into())));
    chosen.map(|(.., placement)| placement).unwrap_or_default()
}
