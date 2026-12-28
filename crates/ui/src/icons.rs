//! The icons of the interface (UI-5, UI-18, docs/decisions/0143) on Rune: what picture an icon of the contract
//! (`icons.wit`) is and how it is drawn in the light and in the dark theme — the same pictures and rules as in `main`
//! (`crates/ui/src/icons.rs` there).
//!
//! The pictures are the ones of the reference (`assets/icons/reference`, under the paths of its repository; `NOTICE`),
//! of two kinds:
//!
//! - a picture of one color — a tool window, a button: a mask Rune paints in the color of its role ([`Tone`],
//!   `El::icon_one_color`), so that the theme and the accent of a button with the focus decide its color;
//! - a picture of its own colors — a directory, the type of a file, a symbol, a severity: the reference draws it for
//!   the light and for the dark theme, and it is drawn so.
//!
//! The types of files TSX, JSX and SCSS are drawings of our own (`assets/icons/README.md`), and the windows of git have a
//! few icons of Lucide, as in `main` ([`LUCIDE`]). `main` drew a few states of a plugin and the mark of what is busy with
//! icons of Lucide too: here the states take pictures of the reference ([`picture`]), and what is busy is a loop of the
//! renderer (`crate::shell::status_bar`). The shell and the tool windows draw their icons with this one module.
//!
//! A third-party plugin may bring pictures of its own ([`of_plugin`], docs/decisions/0216, section 5): each is a mask as
//! the ones of the reference are, so none of them looks out of place in a theme or takes the colors of a severity.

use std::{
    collections::HashMap,
    sync::{Arc, LazyLock, Mutex, PoisonError},
};

use rune::{Color, El, OwnedIcon, icon};
use webcyclone_core::{
    Registry,
    api::{
        diagnostics::Severity,
        icons::{ActionIcon, Icon},
        languages::{LineMarkKind, SymbolKind},
    },
};
use webcyclone_view_api::Glyph;

/// The pictures of our own, by the path they are drawn under.
const OWN: &[(&str, &str)] = &[
    (TSX, include_str!("../assets/icons/file-tsx.svg")),
    (TSX_DARK, include_str!("../assets/icons/file-tsx_dark.svg")),
    (JSX, include_str!("../assets/icons/file-jsx.svg")),
    (JSX_DARK, include_str!("../assets/icons/file-jsx_dark.svg")),
    (HTTP, include_str!("../assets/icons/file-http.svg")),
    (
        HTTP_DARK,
        include_str!("../assets/icons/file-http_dark.svg"),
    ),
    (
        DOCKERFILE,
        include_str!("../assets/icons/file-dockerfile.svg"),
    ),
    (
        DOCKERFILE_DARK,
        include_str!("../assets/icons/file-dockerfile_dark.svg"),
    ),
    (SCSS, include_str!("../assets/icons/file-scss.svg")),
    (
        SCSS_DARK,
        include_str!("../assets/icons/file-scss_dark.svg"),
    ),
    (DELETE, include_str!("../assets/icons/delete.svg")),
    (HIDE_PANEL, include_str!("../assets/icons/hide-panel.svg")),
    (SHOW_PANEL, include_str!("../assets/icons/show-panel.svg")),
    (UPDATE, include_str!("../assets/icons/update.svg")),
    (REMOVE, include_str!("../assets/icons/remove.svg")),
    (FETCH, include_str!("../assets/icons/fetch.svg")),
    (SOFT_WRAP, include_str!("../assets/icons/soft-wrap.svg")),
    (
        SCROLL_TO_END,
        include_str!("../assets/icons/scroll-to-end.svg"),
    ),
    (PIN, include_str!("../assets/icons/pin.svg")),
    (EYE, include_str!("../assets/icons/eye.svg")),
    (LAYOUT_TEXT, include_str!("../assets/icons/layout-text.svg")),
    (LAYOUT_BOTH, include_str!("../assets/icons/layout-both.svg")),
    (
        MARKDOWN_HEADING,
        include_str!("../assets/icons/markdown-heading.svg"),
    ),
    (
        MARKDOWN_BOLD,
        include_str!("../assets/icons/markdown-bold.svg"),
    ),
    (
        MARKDOWN_ITALIC,
        include_str!("../assets/icons/markdown-italic.svg"),
    ),
    (
        MARKDOWN_STRIKETHROUGH,
        include_str!("../assets/icons/markdown-strikethrough.svg"),
    ),
    (
        MARKDOWN_CODE,
        include_str!("../assets/icons/markdown-code.svg"),
    ),
    (
        MARKDOWN_LINK,
        include_str!("../assets/icons/markdown-link.svg"),
    ),
    (
        MARKDOWN_BULLETS,
        include_str!("../assets/icons/markdown-bullets.svg"),
    ),
    (
        MARKDOWN_NUMBERS,
        include_str!("../assets/icons/markdown-numbers.svg"),
    ),
    (
        MARKDOWN_TASKS,
        include_str!("../assets/icons/markdown-tasks.svg"),
    ),
    (
        LAYOUT_PREVIEW,
        include_str!("../assets/icons/layout-preview.svg"),
    ),
    (BULB, include_str!("../assets/icons/bulb.svg")),
    (CLOCK, include_str!("../assets/icons/clock.svg")),
    (FUNNEL, include_str!("../assets/icons/funnel.svg")),
    (BOOKMARK, include_str!("../assets/icons/bookmark.svg")),
    (BELL, include_str!("../assets/icons/bell.svg")),
    (BELL_BIG, include_str!("../assets/icons/bell@20x20.svg")),
    (STEP_OVER, include_str!("../assets/icons/step-over.svg")),
    (STEP_INTO, include_str!("../assets/icons/step-into.svg")),
    (STEP_OUT, include_str!("../assets/icons/step-out.svg")),
    (RESUME, include_str!("../assets/icons/resume.svg")),
    (PAUSE, include_str!("../assets/icons/pause.svg")),
    (
        MUTE_BREAKPOINTS,
        include_str!("../assets/icons/mute-breakpoints.svg"),
    ),
    (COMPOUND, include_str!("../assets/icons/compound.svg")),
    (DEBUG, include_str!("../assets/icons/debug.svg")),
    (MORE, include_str!("../assets/icons/more.svg")),
    (RERUN, include_str!("../assets/icons/rerun.svg")),
    (CLOCK_BIG, include_str!("../assets/icons/clock@20x20.svg")),
    (TODO, include_str!("../assets/icons/todo.svg")),
    (TODO_BIG, include_str!("../assets/icons/todo@20x20.svg")),
    (DEBUG_BIG, include_str!("../assets/icons/debug@20x20.svg")),
    (ENDPOINTS, include_str!("../assets/icons/endpoints.svg")),
    (
        ENDPOINTS_BIG,
        include_str!("../assets/icons/endpoints@20x20.svg"),
    ),
    (REQUESTS, include_str!("../assets/icons/requests.svg")),
    (
        REQUESTS_BIG,
        include_str!("../assets/icons/requests@20x20.svg"),
    ),
    (AUTO_TEST, include_str!("../assets/icons/auto-test.svg")),
    (PASSED, include_str!("../assets/icons/passed.svg")),
    (IGNORED, include_str!("../assets/icons/ignored.svg")),
    (
        SORT_BY_NAME,
        include_str!("../assets/icons/sort-by-name.svg"),
    ),
    (
        SORT_BY_TIME,
        include_str!("../assets/icons/sort-by-time.svg"),
    ),
    (TESTS, include_str!("../assets/icons/tests.svg")),
    (TESTS_BIG, include_str!("../assets/icons/tests@20x20.svg")),
    (
        MERGE_REQUESTS,
        include_str!("../assets/icons/merge-requests.svg"),
    ),
    (
        MERGE_REQUESTS_BIG,
        include_str!("../assets/icons/merge-requests@20x20.svg"),
    ),
    (SERVICES, include_str!("../assets/icons/services.svg")),
    (
        SERVICES_BIG,
        include_str!("../assets/icons/services@20x20.svg"),
    ),
    (AGENT, include_str!("../assets/icons/agent.svg")),
    (AGENT_BIG, include_str!("../assets/icons/agent@20x20.svg")),
];

const TSX: &str = "webcyclone/icons/file-tsx.svg";
const TSX_DARK: &str = "webcyclone/icons/file-tsx_dark.svg";
const JSX: &str = "webcyclone/icons/file-jsx.svg";
const JSX_DARK: &str = "webcyclone/icons/file-jsx_dark.svg";
const SCSS: &str = "webcyclone/icons/file-scss.svg";
const SCSS_DARK: &str = "webcyclone/icons/file-scss_dark.svg";
// The files of requests and of images (docs/decisions/0205).
const HTTP: &str = "webcyclone/icons/file-http.svg";
const HTTP_DARK: &str = "webcyclone/icons/file-http_dark.svg";
const DOCKERFILE: &str = "webcyclone/icons/file-dockerfile.svg";
const DOCKERFILE_DARK: &str = "webcyclone/icons/file-dockerfile_dark.svg";
// What the log and the console draw where `main` has icons of gpui-kit (docs/decisions/0163).
const DELETE: &str = "webcyclone/icons/delete.svg";
// What the log and the console of the window Git draw (docs/decisions/0167).
const HIDE_PANEL: &str = "webcyclone/icons/hide-panel.svg";
const SHOW_PANEL: &str = "webcyclone/icons/show-panel.svg";
const UPDATE: &str = "webcyclone/icons/update.svg";
const REMOVE: &str = "webcyclone/icons/remove.svg";
const FETCH: &str = "webcyclone/icons/fetch.svg";
const SOFT_WRAP: &str = "webcyclone/icons/soft-wrap.svg";
const SCROLL_TO_END: &str = "webcyclone/icons/scroll-to-end.svg";
// The buttons of the debugger (docs/decisions/0203).
const STEP_OVER: &str = "webcyclone/icons/step-over.svg";
const STEP_INTO: &str = "webcyclone/icons/step-into.svg";
const STEP_OUT: &str = "webcyclone/icons/step-out.svg";
const RESUME: &str = "webcyclone/icons/resume.svg";
const PAUSE: &str = "webcyclone/icons/pause.svg";
const MUTE_BREAKPOINTS: &str = "webcyclone/icons/mute-breakpoints.svg";
// Several runs that start together (docs/decisions/0201): the contract has no such picture.
const COMPOUND: &str = "webcyclone/icons/compound.svg";
/// The name of a file that has the picture of several runs that start together: a row of a tree and of a palette take their pictures
/// from the contract.
pub const OF_A_COMPOUND: &str = "webcyclone.compound-run";
// Debug beside Run, and what else can be done with a run (docs/decisions/0201).
const DEBUG: &str = "webcyclone/icons/debug.svg";
const MORE: &str = "webcyclone/icons/more.svg";
const RERUN: &str = "webcyclone/icons/rerun.svg";
// The window Services on the stripe (docs/decisions/0202).
const SERVICES: &str = "webcyclone/icons/services.svg";
const SERVICES_BIG: &str = "webcyclone/icons/services@20x20.svg";
// The window Tests: its picture on the stripe, and what its buttons turn on (docs/decisions/0204).
const TESTS: &str = "webcyclone/icons/tests.svg";
const TESTS_BIG: &str = "webcyclone/icons/tests@20x20.svg";
const AUTO_TEST: &str = "webcyclone/icons/auto-test.svg";
const PASSED: &str = "webcyclone/icons/passed.svg";
const IGNORED: &str = "webcyclone/icons/ignored.svg";
const SORT_BY_NAME: &str = "webcyclone/icons/sort-by-name.svg";
const SORT_BY_TIME: &str = "webcyclone/icons/sort-by-time.svg";
// A tab that is pinned (docs/decisions/0176).
const PIN: &str = "webcyclone/icons/pin.svg";
// A text nobody has looked at yet (docs/decisions/0180).
const EYE: &str = "webcyclone/icons/eye.svg";
// Only a text, a text with its preview, only the preview (docs/decisions/0208).
const LAYOUT_TEXT: &str = "webcyclone/icons/layout-text.svg";
const LAYOUT_BOTH: &str = "webcyclone/icons/layout-both.svg";
const LAYOUT_PREVIEW: &str = "webcyclone/icons/layout-preview.svg";
// The buttons over what is chosen in a Markdown text (docs/decisions/0208).
const MARKDOWN_HEADING: &str = "webcyclone/icons/markdown-heading.svg";
const MARKDOWN_BOLD: &str = "webcyclone/icons/markdown-bold.svg";
const MARKDOWN_ITALIC: &str = "webcyclone/icons/markdown-italic.svg";
const MARKDOWN_STRIKETHROUGH: &str = "webcyclone/icons/markdown-strikethrough.svg";
const MARKDOWN_CODE: &str = "webcyclone/icons/markdown-code.svg";
const MARKDOWN_LINK: &str = "webcyclone/icons/markdown-link.svg";
const MARKDOWN_BULLETS: &str = "webcyclone/icons/markdown-bullets.svg";
const MARKDOWN_NUMBERS: &str = "webcyclone/icons/markdown-numbers.svg";
const MARKDOWN_TASKS: &str = "webcyclone/icons/markdown-tasks.svg";
// Something can be done at the caret (docs/decisions/0184).
const BULB: &str = "webcyclone/icons/bulb.svg";
// What was looked for before (docs/decisions/0182).
const CLOCK: &str = "webcyclone/icons/clock.svg";
// What of a text a search looks at (docs/decisions/0182).
const FUNNEL: &str = "webcyclone/icons/funnel.svg";
// A line that the person marked (docs/decisions/0185).
const BOOKMARK: &str = "webcyclone/icons/bookmark.svg";
const BELL: &str = "webcyclone/icons/bell.svg";
const BELL_BIG: &str = "webcyclone/icons/bell@20x20.svg";
// The windows of the core that the contract has no picture for (docs/decisions/0188).
const CLOCK_BIG: &str = "webcyclone/icons/clock@20x20.svg";
const TODO: &str = "webcyclone/icons/todo.svg";
const TODO_BIG: &str = "webcyclone/icons/todo@20x20.svg";
// The same for the window Debug, the routes of the servers and what came for a request (docs/decisions/0203, 0205).
const DEBUG_BIG: &str = "webcyclone/icons/debug@20x20.svg";
const ENDPOINTS: &str = "webcyclone/icons/endpoints.svg";
const ENDPOINTS_BIG: &str = "webcyclone/icons/endpoints@20x20.svg";
const REQUESTS: &str = "webcyclone/icons/requests.svg";
const REQUESTS_BIG: &str = "webcyclone/icons/requests@20x20.svg";
// The same for the window with the sessions of Claude Code, of the plugin `agent` (docs/decisions/0212).
const AGENT_SESSIONS: &str = "agent.sessions";
const AGENT: &str = "webcyclone/icons/agent.svg";
const AGENT_BIG: &str = "webcyclone/icons/agent@20x20.svg";
// The same for the merge requests, of the plugin `git` (docs/decisions/0200).
const REVIEWS: &str = "git.merge-requests";
const MERGE_REQUESTS: &str = "webcyclone/icons/merge-requests.svg";
const MERGE_REQUESTS_BIG: &str = "webcyclone/icons/merge-requests@20x20.svg";

/// The icons of Lucide that `main` draws in the views of plugins, by way of gpui-kit (docs/decisions/0173): the files of
/// `assets/icons/lucide` as the set has them.
macro_rules! lucide {
    ($name:literal) => {
        concat!("webcyclone/lucide/", $name, ".svg")
    };
    ($($name:literal),+ $(,)?) => {
        &[$((
            lucide!($name),
            include_str!(concat!("../assets/icons/lucide/", $name, ".svg")),
        )),+]
    };
}

const LUCIDE: &[(&str, &str)] = lucide![
    "arrow-left",
    "arrow-right",
    "arrow-up",
    "check",
    "delete",
    "folder-closed",
    "inbox",
    "minus",
    "replace",
    "undo-2",
    "undo",
];

/// Where the pictures of the reference are drawn from: under it, the path of the file in the repository of the
/// reference, as in `assets/icons/reference`.
pub const REFERENCE_PREFIX: &str = "webcyclone/reference/";

macro_rules! reference {
    ($($path:literal),* $(,)?) => {
        &[$((
            concat!("webcyclone/reference/", $path),
            include_str!(concat!("../assets/icons/reference/", $path)),
        )),*]
    };
}

macro_rules! expui {
    ($path:literal) => {
        concat!("webcyclone/reference/platform/icons/src/expui/", $path)
    };
}

/// A picture of the platform of the reference with its own colors, drawn for both themes: `<name>.svg` for the light
/// one and `<name>_dark.svg` for the dark one.
macro_rules! colors {
    ($name:literal) => {
        Picture::colors(
            concat!(
                "webcyclone/reference/platform/icons/src/expui/",
                $name,
                ".svg"
            ),
            Some(concat!(
                "webcyclone/reference/platform/icons/src/expui/",
                $name,
                "_dark.svg"
            )),
        )
    };
}

/// Every picture of the reference the product carries (docs/decisions/0143 says which name it stands for).
pub const REFERENCE: &[(&str, &str)] = reference![
    "platform/dvcs-impl/shared/resources/icons/new/branchLabel.svg",
    "platform/icons/src/expui/codeInsight/intentionBulbGrey_dark.svg",
    "platform/icons/src/expui/codeInsight/intentionBulbGrey.svg",
    "platform/icons/src/expui/fileTypes/anyType_dark.svg",
    "platform/icons/src/expui/fileTypes/anyType.svg",
    "platform/icons/src/expui/fileTypes/archive_dark.svg",
    "platform/icons/src/expui/fileTypes/archive.svg",
    "platform/icons/src/expui/fileTypes/config_dark.svg",
    "platform/icons/src/expui/fileTypes/config.svg",
    "platform/icons/src/expui/fileTypes/css.svg",
    "platform/icons/src/expui/fileTypes/csv_dark.svg",
    "platform/icons/src/expui/fileTypes/csv.svg",
    "platform/icons/src/expui/fileTypes/editorConfig_dark.svg",
    "platform/icons/src/expui/fileTypes/editorConfig.svg",
    "platform/icons/src/expui/fileTypes/font_dark.svg",
    "platform/icons/src/expui/fileTypes/font.svg",
    "platform/icons/src/expui/fileTypes/html_dark.svg",
    "platform/icons/src/expui/fileTypes/html.svg",
    "platform/icons/src/expui/fileTypes/ignored_dark.svg",
    "platform/icons/src/expui/fileTypes/ignored.svg",
    "platform/icons/src/expui/fileTypes/image_dark.svg",
    "platform/icons/src/expui/fileTypes/image.svg",
    "platform/icons/src/expui/fileTypes/javaScript_dark.svg",
    "platform/icons/src/expui/fileTypes/javaScript.svg",
    "platform/icons/src/expui/fileTypes/json_dark.svg",
    "platform/icons/src/expui/fileTypes/json.svg",
    "platform/icons/src/expui/fileTypes/markdown_dark.svg",
    "platform/icons/src/expui/fileTypes/markdown.svg",
    "platform/icons/src/expui/fileTypes/patch_dark.svg",
    "platform/icons/src/expui/fileTypes/patch.svg",
    "platform/icons/src/expui/fileTypes/properties_dark.svg",
    "platform/icons/src/expui/fileTypes/properties.svg",
    "platform/icons/src/expui/fileTypes/shell_dark.svg",
    "platform/icons/src/expui/fileTypes/shell.svg",
    "platform/icons/src/expui/fileTypes/sourceMap_dark.svg",
    "platform/icons/src/expui/fileTypes/sourceMap.svg",
    "platform/icons/src/expui/fileTypes/sql_dark.svg",
    "platform/icons/src/expui/fileTypes/sql.svg",
    "platform/icons/src/expui/fileTypes/text_dark.svg",
    "platform/icons/src/expui/fileTypes/text.svg",
    "platform/icons/src/expui/fileTypes/toml_dark.svg",
    "platform/icons/src/expui/fileTypes/toml.svg",
    "platform/icons/src/expui/fileTypes/typeScript_dark.svg",
    "platform/icons/src/expui/fileTypes/typeScript.svg",
    "platform/icons/src/expui/fileTypes/xml_dark.svg",
    "platform/icons/src/expui/fileTypes/xml.svg",
    "platform/icons/src/expui/fileTypes/yaml_dark.svg",
    "platform/icons/src/expui/fileTypes/yaml.svg",
    "platform/icons/src/expui/general/add.svg",
    "platform/icons/src/expui/general/chevronDown.svg",
    "platform/icons/src/expui/general/chevronRight.svg",
    "platform/icons/src/expui/general/close.svg",
    "platform/icons/src/expui/general/collapseAll.svg",
    "platform/icons/src/expui/general/down.svg",
    "platform/icons/src/expui/general/edit.svg",
    "platform/icons/src/expui/general/expandAll.svg",
    "platform/icons/src/expui/general/hide.svg",
    "platform/icons/src/expui/general/locate.svg",
    "platform/icons/src/expui/general/locked.svg",
    "platform/icons/src/expui/general/refresh.svg",
    "platform/icons/src/expui/general/runAnything.svg",
    "platform/icons/src/expui/general/search.svg",
    "platform/icons/src/expui/general/settings.svg",
    "platform/icons/src/expui/general/up.svg",
    "platform/icons/src/expui/general/vcs.svg",
    "platform/icons/src/expui/gutter/implementedMethod_dark.svg",
    "platform/icons/src/expui/gutter/implementedMethod.svg",
    "platform/icons/src/expui/gutter/implementingMethod_dark.svg",
    "platform/icons/src/expui/gutter/implementingMethod.svg",
    "platform/icons/src/expui/gutter/overridenMethod_dark.svg",
    "platform/icons/src/expui/gutter/overridenMethod.svg",
    "platform/icons/src/expui/gutter/overridingMethod_dark.svg",
    "platform/icons/src/expui/gutter/overridingMethod.svg",
    "platform/icons/src/expui/nodes/class_dark.svg",
    "platform/icons/src/expui/nodes/class.svg",
    "platform/icons/src/expui/nodes/constant_dark.svg",
    "platform/icons/src/expui/nodes/constant.svg",
    "platform/icons/src/expui/nodes/constructor_dark.svg",
    "platform/icons/src/expui/nodes/constructor.svg",
    "platform/icons/src/expui/nodes/enum_dark.svg",
    "platform/icons/src/expui/nodes/enum.svg",
    "platform/icons/src/expui/nodes/field_dark.svg",
    "platform/icons/src/expui/nodes/field.svg",
    "platform/icons/src/expui/nodes/folder_dark.svg",
    "platform/icons/src/expui/nodes/folder.svg",
    "platform/icons/src/expui/nodes/function_dark.svg",
    "platform/icons/src/expui/nodes/function.svg",
    "platform/icons/src/expui/nodes/interface_dark.svg",
    "platform/icons/src/expui/nodes/interface.svg",
    "platform/icons/src/expui/nodes/method_dark.svg",
    "platform/icons/src/expui/nodes/method.svg",
    "platform/icons/src/expui/nodes/package_dark.svg",
    "platform/icons/src/expui/nodes/package.svg",
    "platform/icons/src/expui/nodes/parameter_dark.svg",
    "platform/icons/src/expui/nodes/parameter.svg",
    "platform/icons/src/expui/nodes/plugin.svg",
    "platform/icons/src/expui/nodes/property_dark.svg",
    "platform/icons/src/expui/nodes/property.svg",
    "platform/icons/src/expui/nodes/textArea_dark.svg",
    "platform/icons/src/expui/nodes/textArea.svg",
    "platform/icons/src/expui/nodes/type_dark.svg",
    "platform/icons/src/expui/nodes/type.svg",
    "platform/icons/src/expui/nodes/variable_dark.svg",
    "platform/icons/src/expui/nodes/variable.svg",
    "platform/icons/src/expui/run/run_stroke.svg",
    "platform/icons/src/expui/run/stop_stroke.svg",
    "platform/icons/src/expui/status/error_dark.svg",
    "platform/icons/src/expui/status/error.svg",
    "platform/icons/src/expui/status/info_dark.svg",
    "platform/icons/src/expui/status/info.svg",
    "platform/icons/src/expui/status/warning_dark.svg",
    "platform/icons/src/expui/status/warning.svg",
    "platform/icons/src/expui/toolwindows/commit.svg",
    "platform/icons/src/expui/toolwindows/commit@20x20.svg",
    "platform/icons/src/expui/toolwindows/dependencies.svg",
    "platform/icons/src/expui/toolwindows/dependencies@20x20.svg",
    "platform/icons/src/expui/toolwindows/find.svg",
    "platform/icons/src/expui/toolwindows/find@20x20.svg",
    "platform/icons/src/expui/toolwindows/problems.svg",
    "platform/icons/src/expui/toolwindows/problems@20x20.svg",
    "platform/icons/src/expui/toolwindows/project.svg",
    "platform/icons/src/expui/toolwindows/project@20x20.svg",
    "platform/icons/src/expui/toolwindows/structure.svg",
    "platform/icons/src/expui/toolwindows/structure@20x20.svg",
    "platform/icons/src/expui/toolwindows/vcs.svg",
    "platform/icons/src/expui/toolwindows/vcs@20x20.svg",
    "platform/vcs-impl/resources/icons/new/stash.svg",
    "plugins/terminal/resources/icons/expui/toolwindow/terminal.svg",
    "plugins/terminal/resources/icons/expui/toolwindow/terminal@20x20.svg",
];

/// From this size on a picture that has one made for 20 points is drawn with it: the buttons of the stripes.
pub const LARGE: f32 = 20.;

/// The color of a picture of one color: the role, not the shade.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Tone {
    /// Like the text next to it, a little lighter: the gray of the icons of the reference.
    Plain,
    Blue,
    Yellow,
    Orange,
    Purple,
    Pink,
    Red,
    Green,
    Teal,
}

impl Tone {
    /// Every tone, for the tests.
    pub const ALL: [Self; 9] = [
        Self::Plain,
        Self::Blue,
        Self::Yellow,
        Self::Orange,
        Self::Purple,
        Self::Pink,
        Self::Red,
        Self::Green,
        Self::Teal,
    ];

    /// The shade in a theme: the light shades stand out on a light background, the dark ones on a dark one (the
    /// numbers of `main`, docs/decisions/0143).
    pub fn color(self, dark: bool) -> Color {
        let [light, dark_shade] = match self {
            Self::Plain => [0x6c707e, 0xced0d6],
            Self::Blue => [0x3574f0, 0x548af7],
            Self::Yellow => [0x8a6100, 0xe2c06f],
            Self::Orange => [0xb4500a, 0xf0995a],
            Self::Purple => [0x7a3fcf, 0xc39bff],
            Self::Pink => [0xb82e72, 0xf27ab8],
            Self::Red => [0xc62f2f, 0xdb5c5c],
            Self::Green => [0x208a3c, 0x57965c],
            Self::Teal => [0x0d7480, 0x5fd1d8],
        };
        Color::srgb(if dark { dark_shade } else { light })
    }
}

/// How a picture gets its colors.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Paint {
    /// One color, of the role: the picture is a mask.
    Tone(Tone),
    /// Its own colors; the picture of the dark theme, when it has one.
    Colors { dark: Option<&'static str> },
}

/// What is drawn for an icon.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Picture {
    /// The picture of the light theme; of a mask, the only one.
    pub path: &'static str,
    /// The same picture made for [`LARGE`], when the reference has one.
    pub large: Option<&'static str>,
    pub paint: Paint,
}

impl Picture {
    const fn mask(path: &'static str, tone: Tone) -> Self {
        Self {
            path,
            large: None,
            paint: Paint::Tone(tone),
        }
    }

    /// A mask of the reference with a picture made for [`LARGE`]: `<name>.svg` and `<name>@20x20.svg`.
    const fn tool_window(path: &'static str, large: &'static str) -> Self {
        Self {
            path,
            large: Some(large),
            paint: Paint::Tone(Tone::Plain),
        }
    }

    const fn colors(light: &'static str, dark: Option<&'static str>) -> Self {
        Self {
            path: light,
            large: None,
            paint: Paint::Colors { dark },
        }
    }

    /// The tone of a mask; none for a picture of its own colors.
    pub fn tone(&self) -> Option<Tone> {
        match self.paint {
            Paint::Tone(tone) => Some(tone),
            Paint::Colors { .. } => None,
        }
    }

    /// The picture drawn in a theme at a size: the one of the dark theme in the dark theme, the one made for 20 points
    /// from 20 points on.
    pub fn path_for(&self, dark: bool, size: f32) -> &'static str {
        if let Some(large) = self.large
            && size >= LARGE
        {
            return large;
        }
        match self.paint {
            Paint::Colors { dark: Some(path) } if dark => path,
            _ => self.path,
        }
    }

    /// Every picture it may draw.
    pub fn paths(&self) -> Vec<&'static str> {
        let mut paths = vec![self.path];
        paths.extend(self.large);
        if let Paint::Colors { dark: Some(dark) } = self.paint {
            paths.push(dark);
        }
        paths
    }

    /// The element of the picture, `size` points square: a mask in the color of its tone, or `color` when it is given
    /// (the foreground of an accent); a picture of its own colors as it is drawn. `None` only for a path that is not
    /// carried, which a test rules out.
    pub fn element(&self, dark: bool, size: f32, color: Option<Color>) -> El {
        let path = self.path_for(dark, size);
        let Some(drawn) = loaded(path) else {
            return rune::el().size(size, size);
        };
        let element = icon(drawn, size);
        match self.paint {
            Paint::Tone(tone) => element
                .icon_one_color()
                .color(color.unwrap_or_else(|| tone.color(dark))),
            Paint::Colors { .. } => element,
        }
    }
}

/// The text of a picture as Rune draws it: the file without its first line, the comment with the owner and the
/// license of the reference (Rune takes a body that begins with `<svg`).
fn body(text: &str) -> &str {
    text.find("<svg").map_or(text, |at| &text[at..])
}

/// The pictures, made once for the process.
static LOADED: LazyLock<HashMap<&'static str, OwnedIcon>> = LazyLock::new(|| {
    let pictures = OWN.iter().chain(LUCIDE).chain(REFERENCE);
    let loaded = pictures.map(|(path, text)| (*path, OwnedIcon::svg(*path, body(text))));
    loaded.collect()
});

/// The picture under a path, as Rune draws it.
pub fn loaded(path: &str) -> Option<&'static OwnedIcon> {
    LOADED.get(path)
}

/// The picture of an icon of the contract.
pub fn picture(icon: &Icon) -> Picture {
    match icon {
        Icon::File(name) => file_picture(name),
        Icon::Directory => directory(),
        Icon::Symbol(kind) => symbol(*kind),
        Icon::Severity(severity) => severity_picture(*severity),
        Icon::Action(action) => action_picture(*action),
        // The picture is of a plugin, which this does not know ([`of_plugin`] does).
        Icon::Picture(_) => action_picture(ActionIcon::Plugin),
    }
}

/// The element of an icon of the contract, for a row or a button, in its own color.
pub fn element(icon: &Icon, dark: bool, size: f32) -> El {
    picture(icon).element(dark, size, None)
}

/// An icon that a plugin names, as it is drawn: one of the program, or a picture of the plugin itself.
#[derive(Clone, Debug, PartialEq)]
pub enum Shown {
    Icon(Icon),
    Picture(OwnedIcon),
}

impl Shown {
    /// The element of the icon ([`Picture::element`]). A picture of a plugin is a mask, whatever colors its file has.
    pub fn element(&self, dark: bool, size: f32, color: Option<Color>) -> El {
        match self {
            Self::Icon(icon) => picture(icon).element(dark, size, color),
            Self::Picture(drawn) => icon(drawn, size)
                .icon_one_color()
                .color(color.unwrap_or_else(|| Tone::Plain.color(dark))),
        }
    }
}

impl From<Icon> for Shown {
    fn from(icon: Icon) -> Self {
        Self::Icon(icon)
    }
}

/// So many pictures of plugins are kept as Rune draws them. A plugin has a hundred at most; the rest are the ones of
/// code that was loaded before, and all of them are made again when they are too many.
const KEPT: usize = 1000;

/// Pictures as Rune draws them, by the text of their files. `None`: Rune does not draw it.
type Made = HashMap<Arc<[u8]>, Option<OwnedIcon>>;

/// The pictures of third-party plugins, each made once. They are found by their texts and not by the plugin: two windows may
/// have two versions of one.
static OF_PLUGINS: LazyLock<Mutex<Made>> = LazyLock::new(Mutex::default);

/// An icon as `plugin` names it. A picture the plugin does not have, or has with something Rune does not draw, is the
/// icon of plugins.
pub fn of_plugin(registry: &Registry, plugin: &str, icon: &Icon) -> Shown {
    let own = match icon {
        Icon::Picture(path) => registry
            .picture(plugin, path)
            .and_then(|text| own_picture(path, &text)),
        _ => None,
    };
    own.map_or_else(|| Shown::Icon(icon.clone()), Shown::Picture)
}

/// The picture of a file of a plugin. The core has checked that it has nothing but shapes; Rune reads it as what is not
/// trusted too.
fn own_picture(path: &str, text: &Arc<[u8]>) -> Option<OwnedIcon> {
    let mut made = OF_PLUGINS.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(known) = made.get(text) {
        return known.clone();
    }
    if made.len() >= KEPT {
        made.clear();
    }
    let drawn = std::str::from_utf8(text).ok();
    let drawn = drawn.and_then(|text| OwnedIcon::from_restricted_svg(path, text).ok());
    made.insert(text.clone(), drawn.clone());
    drawn
}

fn directory() -> Picture {
    colors!("nodes/folder")
}

/// The picture of the type of a file, by its name and then by its extension. `name` may be a path.
pub fn file_picture(name: &str) -> Picture {
    let name = name.rsplit(['/', '\\']).next().unwrap_or(name);
    let name = name.to_ascii_lowercase();
    match name.as_str() {
        ".gitignore" | ".npmignore" | ".dockerignore" | ".prettierignore" | ".eslintignore"
        | ".stylelintignore" => return colors!("fileTypes/ignored"),
        ".editorconfig" => return colors!("fileTypes/editorConfig"),
        OF_A_COMPOUND => return Picture::mask(COMPOUND, Tone::Plain),
        ".npmrc" | ".yarnrc" | ".nvmrc" | ".prettierrc" | ".eslintrc" | ".babelrc"
        | ".browserslistrc" | ".stylelintrc" | ".gitattributes" | ".env" => {
            return colors!("fileTypes/config");
        }
        name if name.starts_with(".env.") => return colors!("fileTypes/config"),
        name if name == "containerfile" || name.split('.').next() == Some("dockerfile") => {
            return Picture::colors(DOCKERFILE, Some(DOCKERFILE_DARK));
        }
        _ => {}
    }
    let extension = name
        .rsplit_once('.')
        .filter(|(stem, _)| !stem.is_empty())
        .map(|(_, extension)| extension);
    match extension {
        Some("ts" | "mts" | "cts") => colors!("fileTypes/typeScript"),
        Some("tsx") => Picture::colors(TSX, Some(TSX_DARK)),
        Some("js" | "mjs" | "cjs") => colors!("fileTypes/javaScript"),
        Some("jsx") => Picture::colors(JSX, Some(JSX_DARK)),
        Some("json" | "jsonc" | "json5") => colors!("fileTypes/json"),
        // The reference draws CSS with the same colors in both themes.
        Some("css") => Picture::colors(expui!("fileTypes/css.svg"), None),
        Some("scss" | "sass") => Picture::colors(SCSS, Some(SCSS_DARK)),
        Some("http" | "rest") => Picture::colors(HTTP, Some(HTTP_DARK)),
        Some("dockerfile") => Picture::colors(DOCKERFILE, Some(DOCKERFILE_DARK)),
        Some("html" | "htm" | "xhtml") => colors!("fileTypes/html"),
        Some("md" | "markdown" | "mdx") => colors!("fileTypes/markdown"),
        Some("yaml" | "yml") => colors!("fileTypes/yaml"),
        Some("toml") => colors!("fileTypes/toml"),
        Some("xml" | "xsd" | "xsl" | "plist") => colors!("fileTypes/xml"),
        Some(
            "png" | "jpg" | "jpeg" | "gif" | "webp" | "ico" | "bmp" | "svg" | "avif" | "tif"
            | "tiff",
        ) => colors!("fileTypes/image"),
        Some("txt" | "text" | "log" | "lock") => colors!("fileTypes/text"),
        Some("sh" | "bash" | "zsh" | "fish" | "command") => colors!("fileTypes/shell"),
        Some("sql") => colors!("fileTypes/sql"),
        Some("csv" | "tsv") => colors!("fileTypes/csv"),
        Some("map") => colors!("fileTypes/sourceMap"),
        Some("zip" | "tar" | "gz" | "tgz" | "bz2" | "xz" | "7z" | "rar" | "jar") => {
            colors!("fileTypes/archive")
        }
        Some("ttf" | "otf" | "woff" | "woff2" | "eot") => colors!("fileTypes/font"),
        Some("patch" | "diff") => colors!("fileTypes/patch"),
        Some("properties") => colors!("fileTypes/properties"),
        Some("ini" | "cfg" | "conf") => colors!("fileTypes/config"),
        _ => colors!("fileTypes/anyType"),
    }
}

fn symbol(kind: SymbolKind) -> Picture {
    match kind {
        SymbolKind::File => colors!("fileTypes/anyType"),
        SymbolKind::Directory => directory(),
        SymbolKind::Module => colors!("nodes/package"),
        SymbolKind::Class => colors!("nodes/class"),
        SymbolKind::Interface => colors!("nodes/interface"),
        SymbolKind::TypeAlias => colors!("nodes/type"),
        SymbolKind::Enum => colors!("nodes/enum"),
        SymbolKind::EnumMember => colors!("nodes/field"),
        SymbolKind::Function => colors!("nodes/function"),
        SymbolKind::Method => colors!("nodes/method"),
        SymbolKind::Constructor => colors!("nodes/constructor"),
        SymbolKind::Property => colors!("nodes/property"),
        SymbolKind::Variable => colors!("nodes/variable"),
        SymbolKind::Constant => colors!("nodes/constant"),
        SymbolKind::TypeParameter => colors!("nodes/parameter"),
        SymbolKind::Keyword => colors!("nodes/textArea"),
        SymbolKind::Text => colors!("fileTypes/text"),
    }
}

fn severity_picture(severity: Severity) -> Picture {
    match severity {
        Severity::Error => colors!("status/error"),
        Severity::Warning => colors!("status/warning"),
        Severity::Information => colors!("status/info"),
        Severity::Hint => colors!("codeInsight/intentionBulbGrey"),
    }
}

fn action_picture(action: ActionIcon) -> Picture {
    use Tone::{Blue, Green, Plain, Purple, Red, Teal, Yellow};
    match action {
        ActionIcon::Project => Picture::tool_window(
            expui!("toolwindows/project.svg"),
            expui!("toolwindows/project@20x20.svg"),
        ),
        ActionIcon::Structure => Picture::tool_window(
            expui!("toolwindows/structure.svg"),
            expui!("toolwindows/structure@20x20.svg"),
        ),
        ActionIcon::Problems => Picture::tool_window(
            expui!("toolwindows/problems.svg"),
            expui!("toolwindows/problems@20x20.svg"),
        ),
        ActionIcon::Find => Picture::tool_window(
            expui!("toolwindows/find.svg"),
            expui!("toolwindows/find@20x20.svg"),
        ),
        ActionIcon::Search => Picture::mask(expui!("general/search.svg"), Plain),
        ActionIcon::Settings => Picture::mask(expui!("general/settings.svg"), Plain),
        ActionIcon::Refresh => Picture::mask(expui!("general/refresh.svg"), Plain),
        ActionIcon::ExpandAll => Picture::mask(expui!("general/expandAll.svg"), Plain),
        ActionIcon::CollapseAll => Picture::mask(expui!("general/collapseAll.svg"), Plain),
        ActionIcon::Previous => Picture::mask(expui!("general/up.svg"), Plain),
        ActionIcon::Next => Picture::mask(expui!("general/down.svg"), Plain),
        ActionIcon::Close => Picture::mask(expui!("general/close.svg"), Plain),
        // The outlines of the pictures of the reference: a button draws a mask.
        ActionIcon::Run => Picture::mask(expui!("run/run_stroke.svg"), Green),
        ActionIcon::Stop => Picture::mask(expui!("run/stop_stroke.svg"), Red),
        ActionIcon::Branch => Picture::mask(expui!("general/vcs.svg"), Plain),
        ActionIcon::Tag => Picture::mask(
            "webcyclone/reference/platform/dvcs-impl/shared/resources/icons/new/branchLabel.svg",
            Plain,
        ),
        ActionIcon::Stash => Picture::mask(
            "webcyclone/reference/platform/vcs-impl/resources/icons/new/stash.svg",
            Plain,
        ),
        ActionIcon::Package => Picture::tool_window(
            expui!("toolwindows/dependencies.svg"),
            expui!("toolwindows/dependencies@20x20.svg"),
        ),
        ActionIcon::Script => Picture::mask(expui!("general/runAnything.svg"), Plain),
        ActionIcon::Terminal => Picture::tool_window(
            "webcyclone/reference/plugins/terminal/resources/icons/expui/toolwindow/terminal.svg",
            "webcyclone/reference/plugins/terminal/resources/icons/expui/toolwindow/terminal@20x20.svg",
        ),
        ActionIcon::Commit => Picture::tool_window(
            expui!("toolwindows/commit.svg"),
            expui!("toolwindows/commit@20x20.svg"),
        ),
        // The window of the log: the reference draws its window of version control so.
        ActionIcon::History => Picture::tool_window(
            expui!("toolwindows/vcs.svg"),
            expui!("toolwindows/vcs@20x20.svg"),
        ),
        // The window Plugins and the states of a plugin (docs/decisions/0081): the color tells the state too. `main`
        // drew sleeping, turned off and frozen with icons of Lucide, which are not in this branch: here they are the
        // plug of the reference in the color of the state (a question of the report of R1).
        ActionIcon::Plugin => Picture::mask(expui!("nodes/plugin.svg"), Plain),
        ActionIcon::Sleeping => Picture::mask(expui!("nodes/plugin.svg"), Blue),
        ActionIcon::Disabled => Picture::mask(expui!("nodes/plugin.svg"), Plain),
        ActionIcon::Locked => Picture::mask(expui!("general/locked.svg"), Yellow),
        ActionIcon::Draft => Picture::mask(expui!("general/edit.svg"), Purple),
        ActionIcon::Frozen => Picture::mask(expui!("nodes/plugin.svg"), Teal),
        // Added in 0.4.2 (UI-18): New File or Directory… and Select Opened File of the window Project.
        ActionIcon::Add => Picture::mask(expui!("general/add.svg"), Plain),
        ActionIcon::Locate => Picture::mask(expui!("general/locate.svg"), Plain),
    }
}

/// A picture of the interface that the views of plugins draw (`webcyclone_view_api::ViewHost::glyph`).
pub fn glyph(glyph: Glyph) -> Picture {
    match glyph {
        Glyph::Expanded => chevron(true),
        Glyph::Collapsed => chevron(false),
        Glyph::Back => Picture::mask(lucide!("arrow-left"), Tone::Plain),
        Glyph::Forward => Picture::mask(lucide!("arrow-right"), Tone::Plain),
        Glyph::Undo => Picture::mask(lucide!("undo-2"), Tone::Plain),
        Glyph::Check => Picture::mask(lucide!("check"), Tone::Plain),
        Glyph::Minus => Picture::mask(lucide!("minus"), Tone::Plain),
        Glyph::TakeOut => Picture::mask(lucide!("arrow-up"), Tone::Plain),
        Glyph::TakeOutAndDrop => Picture::mask(lucide!("inbox"), Tone::Plain),
        Glyph::Delete => Picture::mask(DELETE, Tone::Plain),
        Glyph::Revert => Picture::mask(lucide!("undo"), Tone::Plain),
        Glyph::Compare => Picture::mask(lucide!("replace"), Tone::Plain),
        Glyph::Directories => Picture::mask(lucide!("folder-closed"), Tone::Plain),
        Glyph::Drop => Picture::mask(lucide!("delete"), Tone::Plain),
        Glyph::HidePanel => Picture::mask(HIDE_PANEL, Tone::Plain),
        Glyph::ShowPanel => Picture::mask(SHOW_PANEL, Tone::Plain),
        Glyph::Update => Picture::mask(UPDATE, Tone::Plain),
        Glyph::Fetch => Picture::mask(FETCH, Tone::Plain),
        Glyph::Remove => Picture::mask(REMOVE, Tone::Plain),
        Glyph::SoftWrap => Picture::mask(SOFT_WRAP, Tone::Plain),
        Glyph::ScrollToEnd => Picture::mask(SCROLL_TO_END, Tone::Plain),
        Glyph::Rerun => Picture::mask(RERUN, Tone::Green),
        Glyph::Stop => picture(&Icon::Action(ActionIcon::Stop)),
        Glyph::Pin => pin(),
        Glyph::Recent => clock(),
        Glyph::Clear => Picture::mask(expui!("general/close.svg"), Tone::Plain),
    }
}

/// The arrow of a node of a tree: down when the node is expanded, right when it is not.
pub fn chevron(expanded: bool) -> Picture {
    if expanded {
        Picture::mask(expui!("general/chevronDown.svg"), Tone::Plain)
    } else {
        Picture::mask(expui!("general/chevronRight.svg"), Tone::Plain)
    }
}

/// The picture of a mark of inheritance after the number of a line (NAV-8), for the editor of R3: the marks of the
/// reference, of their own colors.
pub fn line_mark(kind: LineMarkKind) -> Picture {
    match kind {
        LineMarkKind::Implemented => colors!("gutter/implementedMethod"),
        LineMarkKind::Implements => colors!("gutter/implementingMethod"),
        LineMarkKind::Overridden => colors!("gutter/overridenMethod"),
        LineMarkKind::Overrides => colors!("gutter/overridingMethod"),
    }
}

/// The button Hide in the title of a tool window (UI-11, UI-18).
pub fn hide() -> Picture {
    Picture::mask(expui!("general/hide.svg"), Tone::Plain)
}

/// The arrow of the button of the project in the title bar (UI-9): a list opens under it.
pub fn project_arrow() -> Picture {
    Picture::mask(expui!("general/chevronDown.svg"), Tone::Plain)
}

/// The lens before the field of a query (RS-12).
pub fn search() -> Picture {
    Picture::mask(expui!("general/search.svg"), Tone::Plain)
}

/// The branch of the repository of a project (UI-9).
pub fn branch() -> Picture {
    Picture::mask(expui!("general/vcs.svg"), Tone::Plain)
}

/// The pin of a tab, in the place of its cross (ED-08).
pub fn pin() -> Picture {
    Picture::mask(PIN, Tone::Plain)
}

/// The eye in the corner of an editor whose text is not analyzed yet (ED-109).
pub fn eye() -> Picture {
    Picture::mask(EYE, Tone::Plain)
}

/// The formatting of a Markdown text (L27).
pub fn markdown_heading() -> Picture {
    Picture::mask(MARKDOWN_HEADING, Tone::Plain)
}

pub fn markdown_bold() -> Picture {
    Picture::mask(MARKDOWN_BOLD, Tone::Plain)
}

pub fn markdown_italic() -> Picture {
    Picture::mask(MARKDOWN_ITALIC, Tone::Plain)
}

pub fn markdown_strikethrough() -> Picture {
    Picture::mask(MARKDOWN_STRIKETHROUGH, Tone::Plain)
}

pub fn markdown_code() -> Picture {
    Picture::mask(MARKDOWN_CODE, Tone::Plain)
}

pub fn markdown_link() -> Picture {
    Picture::mask(MARKDOWN_LINK, Tone::Plain)
}

pub fn markdown_bullets() -> Picture {
    Picture::mask(MARKDOWN_BULLETS, Tone::Plain)
}

pub fn markdown_numbers() -> Picture {
    Picture::mask(MARKDOWN_NUMBERS, Tone::Plain)
}

pub fn markdown_tasks() -> Picture {
    Picture::mask(MARKDOWN_TASKS, Tone::Plain)
}

/// Only the text of a Markdown file, the text with its preview, only the preview (L5).
pub fn layout_text() -> Picture {
    Picture::mask(LAYOUT_TEXT, Tone::Plain)
}

pub fn layout_both() -> Picture {
    Picture::mask(LAYOUT_BOTH, Tone::Plain)
}

pub fn layout_preview() -> Picture {
    Picture::mask(LAYOUT_PREVIEW, Tone::Plain)
}

/// The bulb beside the line of the caret: something can be done there (NV-129).
pub fn bulb() -> Picture {
    Picture::mask(BULB, Tone::Plain)
}

/// The clock of a field that remembers its texts (N10).
pub fn clock() -> Picture {
    Picture::mask(CLOCK, Tone::Plain)
}

/// The funnel of what a search lets through (N35).
pub fn funnel() -> Picture {
    Picture::mask(FUNNEL, Tone::Plain)
}

/// The bookmark in the place of the number of its line (N39).
pub fn bookmark() -> Picture {
    Picture::mask(BOOKMARK, Tone::Plain)
}

/// The buttons of the window Tests that turn something on (R14): the tests run again after every change, the passed and
/// the ignored ones are in the tree, and the order of it.
pub fn auto_test() -> Picture {
    Picture::mask(AUTO_TEST, Tone::Plain)
}

pub fn passed() -> Picture {
    Picture::mask(PASSED, Tone::Plain)
}

pub fn ignored() -> Picture {
    Picture::mask(IGNORED, Tone::Plain)
}

pub fn sort_by_name() -> Picture {
    Picture::mask(SORT_BY_NAME, Tone::Plain)
}

pub fn sort_by_time() -> Picture {
    Picture::mask(SORT_BY_TIME, Tone::Plain)
}

/// The bell of the window Notifications (U12).
pub fn bell() -> Picture {
    Picture::tool_window(BELL, BELL_BIG)
}

/// Step Over of the debugger (R9).
pub fn step_over() -> Picture {
    Picture::mask(STEP_OVER, Tone::Plain)
}

/// Step Into of the debugger (R9).
pub fn step_into() -> Picture {
    Picture::mask(STEP_INTO, Tone::Plain)
}

/// Step Out of the debugger (R9).
pub fn step_out() -> Picture {
    Picture::mask(STEP_OUT, Tone::Plain)
}

/// Resume of the debugger (R9).
pub fn resume() -> Picture {
    Picture::mask(RESUME, Tone::Plain)
}

/// Pause of the debugger (R9).
pub fn pause() -> Picture {
    Picture::mask(PAUSE, Tone::Plain)
}

/// Debug of the runs (R1), in the green of Run.
pub fn debug() -> Picture {
    Picture::mask(DEBUG, Tone::Green)
}

/// More of what can be done (R1).
pub fn more() -> Picture {
    Picture::mask(MORE, Tone::Plain)
}

/// Mute Breakpoints of the debugger (R9).
pub fn mute_breakpoints() -> Picture {
    Picture::mask(MUTE_BREAKPOINTS, Tone::Plain)
}

/// The picture of a tool window with the icon that its plugin gave it. The contract has none for some windows of the core
/// and of its plugins (`icons.wit`), and the nearest one is the picture of another window: they have drawings of their own.
pub fn of_window(id: &str, icon: Option<&Icon>) -> Option<Picture> {
    match id {
        crate::shell::history::WINDOW => Some(bell()),
        crate::local_history::WINDOW => Some(Picture::tool_window(CLOCK, CLOCK_BIG)),
        crate::editor::todo::plugin::WINDOW => Some(Picture::tool_window(TODO, TODO_BIG)),
        crate::editor::services::plugin::WINDOW => {
            Some(Picture::tool_window(SERVICES, SERVICES_BIG))
        }
        crate::editor::debugger::plugin::WINDOW => Some(Picture::tool_window(DEBUG, DEBUG_BIG)),
        crate::editor::endpoints::plugin::WINDOW => {
            Some(Picture::tool_window(ENDPOINTS, ENDPOINTS_BIG))
        }
        crate::editor::http::window::WINDOW => Some(Picture::tool_window(REQUESTS, REQUESTS_BIG)),
        crate::editor::test_runs::plugin::WINDOW => Some(Picture::tool_window(TESTS, TESTS_BIG)),
        AGENT_SESSIONS => Some(Picture::tool_window(AGENT, AGENT_BIG)),
        REVIEWS => Some(Picture::tool_window(MERGE_REQUESTS, MERGE_REQUESTS_BIG)),
        _ => icon.map(picture),
    }
}

/// The cross of a card, of a list: closes it.
pub fn close() -> Picture {
    Picture::mask(expui!("general/close.svg"), Tone::Plain)
}

/// Whether the picture of a plugin with this text can be drawn, and why not in the words of Rune: its limits are its own, and
/// the plugin hears of them when it is registered (`Registry::set_who_draws`, docs/decisions/0216).
pub fn can_be_drawn(text: &str) -> Result<(), String> {
    let drawn = rune::OwnedIcon::from_restricted_svg("picture", text);
    drawn.map(drop).map_err(|error| error.message)
}

#[cfg(test)]
mod tests;
