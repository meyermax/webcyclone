//! `window.*`: the window of a project as the person sees it (AG-2, RS-4 of stage S, docs/decisions/0165). Rune knows the
//! elements of the last frame — what a screen reader is told of them — and gives back the pixels of a frame: an agent
//! reads both. What the terminal shows, what the person typed into a field and what a plugin drew that may read the
//! clipboard or the protected values are withheld from both.

use std::time::Duration;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use webcyclone_core::ErrorCode;

use crate::table::{Example, KIB, Kind, Limits, MIB, Runs, Scope, Source, methods};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WindowElementsInput {
    /// The `id` of an element of an answer before: only it and what is in it. Without it: the whole window.
    #[serde(default)]
    pub under: Option<String>,
    /// The first element to give, 0 without it.
    #[serde(default)]
    #[schemars(range(min = 0, max = 4_294_967_295_u32))]
    pub first: Option<u32>,
    /// The most elements to give, 500 without it.
    #[serde(default)]
    #[schemars(range(min = 1, max = 5000))]
    pub count: Option<u32>,
}

impl WindowElementsInput {
    pub fn first(&self) -> u32 {
        self.first.unwrap_or(0)
    }

    pub fn count(&self) -> u32 {
        self.count.unwrap_or(500)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct WindowElementsAnswer {
    /// The width and the height of the window in points.
    pub size: [i32; 2],
    /// Whether any of the window is on the screen. Not visible: the elements are the ones of its last frame, and what
    /// changed since is not in them.
    pub visible: bool,
    /// In the order of the window, each after the one it is in.
    pub elements: Vec<Element>,
    /// How many elements there are from the first of all.
    pub total: u32,
    /// How many after the last given are left out: ask from `first` plus the number given.
    pub truncated: u32,
}

/// An element the person sees: one that says something, or that the person acts on.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Element {
    /// How deep it is among the elements given; the one it is in is the nearest before it with a smaller depth.
    pub depth: u32,
    /// What it is, as a screen reader says it: `button`, `tab`, `textbox`, `dialog`, `option`, `text`…
    pub role: String,
    /// Names it in `under`. Several elements may have one; the first on the screen is meant.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// The name a screen reader says.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The text drawn, when the name does not say it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// The part on the screen: left, top, width, height in points from the corner of the window.
    pub rect: [i32; 4],
    /// `focused`, `selected`, `disabled`, `busy`, `expanded`, `collapsed`; `checked`, `unchecked`: a check box, a button
    /// that stays pressed; `withheld`: it shows what an agent does not read — the terminal, a text the person typed, what
    /// a plugin drew that may show the person what your calls are refused.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub states: Vec<ElementState>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum ElementState {
    Focused,
    Selected,
    Disabled,
    Busy,
    Expanded,
    Collapsed,
    Checked,
    Unchecked,
    Withheld,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WindowPictureInput {
    /// The `id` of an element of window.elements: a picture of the part of the window it takes. Without it: the whole
    /// window.
    #[serde(default)]
    pub under: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct WindowPictureAnswer {
    /// The picture, a PNG file only the user reads. WebCyclone keeps the last 20 pictures: copy one to keep it.
    pub file: String,
    /// In pixels.
    pub width: u32,
    pub height: u32,
    /// Pixels a point.
    pub scale: f32,
    /// The left and the top of the picture in the window, in points: `rect` of an element less this, times `scale`, is
    /// its place in the picture.
    pub origin: [i32; 2],
    /// The parts of the window painted over, as `rect` of an element: what window.elements says is `withheld`.
    pub withheld: Vec<[i32; 4]>,
}

methods! {
    WindowElements(WindowElementsInput) -> WindowElementsAnswer {
        name: "window.elements",
        summary: "The window of a project as the person sees it: every element on the screen with its role, name, text, place and state.",
        text: "What the window of the project drew last, as a screen reader is told of it: the buttons, tabs, rows, \
               dialogs, cards, fields and texts that are on the screen now, each with its role, its name, the text \
               drawn, its rectangle and its states. Use it to check what the person sees after a change: whether a \
               tool window, a card or a dialog is there and what it says. What is scrolled away or in a closed place \
               is not given. The document in an editor is one `textbox` with the path as its name: read its text with \
               documents.text. The terminal, the texts a person typed into fields and what a plugin drew that may show \
               the person what your calls are refused (closed.md, the services of a plugin in your calls) are \
               `withheld`: the element is there, its content is not. The content of a tool window of a plugin, scrolled \
               away or not, is tool-windows.content, which answers for such a plugin too. For a large window ask by \
               parts with `under`, or `first` and `count`. Runs no code of a plugin and changes nothing.",
        kind: Kind::Read(&[Source::Window]),
        scope: Scope::Project,
        runs: Runs::Long,
        limits: Limits { input: 4 * KIB, output: 2 * MIB, time: Duration::from_secs(5) },
        example: Example {
            input: r#"{"under":"editor-tabs"}"#,
            output: r#"{"size":[1280,820],"visible":true,"elements":[{"depth":0,"role":"tablist","id":"editor-tabs","name":"Editor tabs","rect":[43,35,1234,36]},{"depth":1,"role":"tab","id":"tab-1","name":"src/main.ts","rect":[51,39,84,28],"states":["selected"]},{"depth":2,"role":"text","text":"main.ts","rect":[59,45,44,16]},{"depth":2,"role":"button","id":"close-tab-1","name":"Close main.ts","rect":[109,44,18,18]}],"total":4,"truncated":0}"#,
        },
        errors: &[ErrorCode::WindowUnknownElement],
        since: "0.11.0",
    }
    WindowPicture(WindowPictureInput) -> WindowPictureAnswer {
        name: "window.picture",
        summary: "A picture of the window of a project, or of one of its elements, as a PNG file.",
        text: "The next frame of the window of the project as the person sees it — the colors, the fonts, what covers \
               what —, written as a PNG file into the data directory of WebCyclone; the answer names the file, and an \
               agent opens it with its own tools. Only the window of WebCyclone is in it, never what is over it on the \
               screen. What window.elements says is `withheld` — the terminal, the texts a person typed into fields — is \
               painted over, with what lies on it, and `withheld` says where. A window the system draws no frames of \
               — minimized, hidden, covered whole — is `window.not-seen`: window.elements answers for it. Prefer \
               window.elements to learn what is written; take a picture to see how it looks. Runs no code of a \
               plugin, moves no window and no focus.",
        kind: Kind::Read(&[Source::Window]),
        scope: Scope::Project,
        runs: Runs::Long,
        limits: Limits { input: 4 * KIB, output: 64 * KIB, time: Duration::from_secs(15) },
        example: Example {
            input: r#"{"under":"status-bar"}"#,
            output: r#"{"file":"/Users/ann/Library/Application Support/webcyclone-data/pictures/window-1766400000000.png","width":2560,"height":52,"scale":2.0,"origin":[0,794],"withheld":[]}"#,
        },
        errors: &[
            ErrorCode::WindowNotSeen,
            ErrorCode::WindowNoPicture,
            ErrorCode::WindowUnknownElement,
        ],
        since: "0.11.0",
    }
}

/// The refusals of `window.*`, in the words of the control API (QA-4: the texts for agents are here).
pub mod refusals {
    use webcyclone_core::{ErrorCode, api::errors::ApiError};

    /// No element with this id is on the screen; `known` are the ids that are.
    pub fn unknown<'a>(id: &str, known: impl IntoIterator<Item = &'a str>) -> ApiError {
        let near = webcyclone_core::nearest::nearest(id, known, 3);
        let fix = match near.is_empty() {
            true => {
                "call window.elements without `under` and take an `id` from its answer".to_owned()
            }
            false => format!(
                "call window.elements without `under` and take an `id` from its answer; {}",
                webcyclone_core::nearest::the_nearest(&near)
            ),
        };
        ErrorCode::WindowUnknownElement.error(
            format!("element {id}"),
            "no element of the window with this id is on the screen now",
            "an `id` window.elements answered with",
            fix,
        )
    }

    /// The system draws no frames of the window.
    pub fn not_seen() -> ApiError {
        ErrorCode::WindowNotSeen.error(
            "method window.picture",
            "the window is minimized, hidden or covered whole: the system draws no frame of it",
            "a window at least a part of which is on the screen",
            "call window.elements, which answers for a window nobody sees; for a picture ask the person to show the \
             window",
        )
    }

    /// The frame has no pixels to give, or the file is not written.
    pub fn no_picture(why: &str) -> ApiError {
        ErrorCode::WindowNoPicture.error(
            "method window.picture",
            format!("there is no picture of the window: {why}"),
            "a frame the graphics of this computer give back, and a data directory WebCyclone may write to",
            "call it again; if it fails again, call window.elements",
        )
    }
}
