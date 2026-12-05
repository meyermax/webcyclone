//! The icons of the interface (UI-5): what picture an icon of the contract (`icons.wit`) is and in which
//! color it is drawn in the light and in the dark theme.
//!
//! The base is the Lucide set of gpui-kit-assets (`NOTICE`). The types of files and the tool windows have
//! pictures of our own, `crates/ui/assets/icons`. A picture has one color: the role decides it, the theme
//! decides how light it is.

use std::borrow::Cow;

use gpui_kit::{
    App, AssetSource, Hsla, Result, SharedString, Styled as _,
    assets::IconName,
    component::{ActiveTheme as _, Icon as Drawn},
    rgb,
};
use webcyclone_core::api::{
    diagnostics::Severity,
    icons::{ActionIcon, Icon},
    languages::{LineMarkKind, SymbolKind},
};

/// The pictures of our own, by the path the asset source serves them at.
const OWN: [(&str, &[u8]); 25] = [
    (
        TYPESCRIPT,
        include_bytes!("../assets/icons/file-typescript.svg"),
    ),
    (TSX, include_bytes!("../assets/icons/file-tsx.svg")),
    (
        JAVASCRIPT,
        include_bytes!("../assets/icons/file-javascript.svg"),
    ),
    (JSX, include_bytes!("../assets/icons/file-jsx.svg")),
    (JSON, include_bytes!("../assets/icons/file-json.svg")),
    (CSS, include_bytes!("../assets/icons/file-css.svg")),
    (SCSS, include_bytes!("../assets/icons/file-scss.svg")),
    (HTML, include_bytes!("../assets/icons/file-html.svg")),
    (
        MARKDOWN,
        include_bytes!("../assets/icons/file-markdown.svg"),
    ),
    (DIRECTORY, include_bytes!("../assets/icons/directory.svg")),
    (FILE, include_bytes!("../assets/icons/file.svg")),
    (PROJECT, include_bytes!("../assets/icons/tool-project.svg")),
    (
        STRUCTURE,
        include_bytes!("../assets/icons/tool-structure.svg"),
    ),
    (
        PROBLEMS,
        include_bytes!("../assets/icons/tool-problems.svg"),
    ),
    (FIND, include_bytes!("../assets/icons/tool-find.svg")),
    (
        IMPLEMENTED,
        include_bytes!("../assets/icons/mark-implemented.svg"),
    ),
    (
        OVERRIDDEN,
        include_bytes!("../assets/icons/mark-overridden.svg"),
    ),
    (
        IMPLEMENTS,
        include_bytes!("../assets/icons/mark-implements.svg"),
    ),
    (
        OVERRIDES,
        include_bytes!("../assets/icons/mark-overrides.svg"),
    ),
    (
        PROJECT_ARROW,
        include_bytes!("../assets/icons/project-arrow.svg"),
    ),
    (BRANCH, include_bytes!("../assets/icons/branch.svg")),
    (PACKAGE, include_bytes!("../assets/icons/package.svg")),
    (
        TERMINAL,
        include_bytes!("../assets/icons/tool-terminal.svg"),
    ),
    (COMMIT, include_bytes!("../assets/icons/tool-commit.svg")),
    (HISTORY, include_bytes!("../assets/icons/tool-history.svg")),
];

const TYPESCRIPT: &str = "webcyclone/icons/file-typescript.svg";
const TSX: &str = "webcyclone/icons/file-tsx.svg";
const JAVASCRIPT: &str = "webcyclone/icons/file-javascript.svg";
const JSX: &str = "webcyclone/icons/file-jsx.svg";
const JSON: &str = "webcyclone/icons/file-json.svg";
const CSS: &str = "webcyclone/icons/file-css.svg";
const SCSS: &str = "webcyclone/icons/file-scss.svg";
const HTML: &str = "webcyclone/icons/file-html.svg";
const MARKDOWN: &str = "webcyclone/icons/file-markdown.svg";
const DIRECTORY: &str = "webcyclone/icons/directory.svg";
const FILE: &str = "webcyclone/icons/file.svg";
const PROJECT: &str = "webcyclone/icons/tool-project.svg";
const STRUCTURE: &str = "webcyclone/icons/tool-structure.svg";
const PROBLEMS: &str = "webcyclone/icons/tool-problems.svg";
const FIND: &str = "webcyclone/icons/tool-find.svg";
const IMPLEMENTED: &str = "webcyclone/icons/mark-implemented.svg";
const OVERRIDDEN: &str = "webcyclone/icons/mark-overridden.svg";
const IMPLEMENTS: &str = "webcyclone/icons/mark-implements.svg";
const OVERRIDES: &str = "webcyclone/icons/mark-overrides.svg";
const PROJECT_ARROW: &str = "webcyclone/icons/project-arrow.svg";
const BRANCH: &str = "webcyclone/icons/branch.svg";
const PACKAGE: &str = "webcyclone/icons/package.svg";
const TERMINAL: &str = "webcyclone/icons/tool-terminal.svg";
const COMMIT: &str = "webcyclone/icons/tool-commit.svg";
const HISTORY: &str = "webcyclone/icons/tool-history.svg";

// The icons of Lucide that are not among the ones gpui-kit embeds for its components.
gpui_kit::assets::icon_assets!(
    Lucide,
    [
        Archive,
        Box,
        ChevronsDownUp,
        CircleDot,
        Component,
        Lightbulb,
        List,
        Lock,
        Moon,
        Package,
        Parentheses,
        Pencil,
        Pi,
        Pilcrow,
        PowerOff,
        Puzzle,
        ScrollText,
        Snowflake,
        SquareCode,
        SquareFunction,
        Tag,
        Type,
        TypeOutline,
        Variable,
        Wrench,
        X,
    ]
);

/// The assets of the application: our pictures, the icons of Lucide we use, and the ones of gpui-kit.
#[derive(Clone, Copy, Debug, Default)]
pub struct UiAssets;

impl AssetSource for UiAssets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        if let Some((_, bytes)) = OWN.iter().find(|(own, _)| *own == path) {
            return Ok(Some(Cow::Borrowed(bytes)));
        }
        if let Some(bytes) = Lucide.load(path)? {
            return Ok(Some(bytes));
        }
        gpui_kit::assets::Assets.load(path)
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        let own = OWN.iter().map(|(own, _)| *own);
        let own = own
            .filter(|own| own.starts_with(path))
            .map(SharedString::from);
        let mut paths: Vec<_> = own.collect();
        paths.extend(Lucide.list(path)?);
        paths.extend(gpui_kit::assets::Assets.list(path)?);
        paths.sort();
        paths.dedup();
        Ok(paths)
    }
}

/// The color of a picture: the role, not the shade.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Tone {
    /// Like the text next to it, a little lighter.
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

    /// The shade in a theme. The light shades stand out on a light background, the dark ones on a dark one:
    /// a contrast of 3:1 at least, a test checks it.
    pub fn color(self, is_dark: bool) -> Hsla {
        let [light, dark] = match self {
            Self::Plain => [0x5b6270, 0xa8b0bd],
            Self::Blue => [0x2563c9, 0x6aa5ff],
            Self::Yellow => [0x8a6100, 0xe2c06f],
            Self::Orange => [0xb4500a, 0xf0995a],
            Self::Purple => [0x7a3fcf, 0xc39bff],
            Self::Pink => [0xb82e72, 0xf27ab8],
            Self::Red => [0xc62f2f, 0xff7b72],
            Self::Green => [0x2a7a3b, 0x7ee787],
            Self::Teal => [0x0d7480, 0x5fd1d8],
        };
        rgb(if is_dark { dark } else { light }).into()
    }
}

/// What is drawn for an icon.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Picture {
    /// In [`UiAssets`].
    pub path: SharedString,
    pub tone: Tone,
}

impl Picture {
    fn own(path: &'static str, tone: Tone) -> Self {
        Self {
            path: path.into(),
            tone,
        }
    }

    fn lucide(name: IconName, tone: Tone) -> Self {
        Self {
            path: name.path(),
            tone,
        }
    }

    /// The element, in the color of the current theme.
    pub fn element(&self, cx: &App) -> Drawn {
        let color = self.tone.color(cx.theme().is_dark());
        Drawn::default().path(self.path.clone()).text_color(color)
    }
}

/// The picture of an icon of the contract.
pub fn picture(icon: &Icon) -> Picture {
    match icon {
        Icon::File(name) => file_picture(name),
        Icon::Directory => Picture::own(DIRECTORY, Tone::Yellow),
        Icon::Symbol(kind) => symbol(*kind),
        Icon::Severity(severity) => severity_picture(*severity),
        Icon::Action(action) => action_picture(*action),
    }
}

/// The element of an icon of the contract, for a row or a button.
pub fn icon(icon: &Icon, cx: &App) -> Drawn {
    picture(icon).element(cx)
}

/// The picture of the type of a file. `name` may be a path.
pub fn file_picture(name: &str) -> Picture {
    let name = name.rsplit(['/', '\\']).next().unwrap_or(name);
    let extension = name
        .rsplit_once('.')
        .filter(|(stem, _)| !stem.is_empty())
        .map(|(_, extension)| extension.to_ascii_lowercase());
    let (path, tone) = match extension.as_deref() {
        Some("ts" | "mts" | "cts") => (TYPESCRIPT, Tone::Blue),
        Some("tsx") => (TSX, Tone::Blue),
        Some("js" | "mjs" | "cjs") => (JAVASCRIPT, Tone::Yellow),
        Some("jsx") => (JSX, Tone::Yellow),
        Some("json" | "jsonc") => (JSON, Tone::Orange),
        Some("css") => (CSS, Tone::Purple),
        Some("scss" | "sass") => (SCSS, Tone::Pink),
        Some("html" | "htm") => (HTML, Tone::Red),
        Some("md" | "markdown") => (MARKDOWN, Tone::Teal),
        _ => (FILE, Tone::Plain),
    };
    Picture::own(path, tone)
}

fn symbol(kind: SymbolKind) -> Picture {
    let (name, tone) = match kind {
        SymbolKind::File => return Picture::own(FILE, Tone::Plain),
        SymbolKind::Directory => return Picture::own(DIRECTORY, Tone::Yellow),
        SymbolKind::Module => (IconName::Package, Tone::Teal),
        SymbolKind::Class => (IconName::Box, Tone::Orange),
        SymbolKind::Interface => (IconName::Component, Tone::Green),
        SymbolKind::TypeAlias => (IconName::Type, Tone::Green),
        SymbolKind::Enum => (IconName::List, Tone::Orange),
        SymbolKind::EnumMember => (IconName::CircleDot, Tone::Blue),
        SymbolKind::Function => (IconName::SquareFunction, Tone::Purple),
        SymbolKind::Method => (IconName::Parentheses, Tone::Purple),
        SymbolKind::Constructor => (IconName::Wrench, Tone::Purple),
        SymbolKind::Property => (IconName::Tag, Tone::Blue),
        SymbolKind::Variable => (IconName::Variable, Tone::Blue),
        SymbolKind::Constant => (IconName::Pi, Tone::Pink),
        SymbolKind::TypeParameter => (IconName::TypeOutline, Tone::Green),
        SymbolKind::Keyword => (IconName::SquareCode, Tone::Plain),
        SymbolKind::Text => (IconName::Pilcrow, Tone::Plain),
    };
    Picture::lucide(name, tone)
}

fn severity_picture(severity: Severity) -> Picture {
    let (name, tone) = match severity {
        Severity::Error => (IconName::CircleX, Tone::Red),
        Severity::Warning => (IconName::TriangleAlert, Tone::Yellow),
        Severity::Information => (IconName::Info, Tone::Blue),
        Severity::Hint => (IconName::Lightbulb, Tone::Plain),
    };
    Picture::lucide(name, tone)
}

fn action_picture(action: ActionIcon) -> Picture {
    let name = match action {
        ActionIcon::Project => return Picture::own(PROJECT, Tone::Plain),
        ActionIcon::Structure => return Picture::own(STRUCTURE, Tone::Plain),
        ActionIcon::Problems => return Picture::own(PROBLEMS, Tone::Plain),
        ActionIcon::Find => return Picture::own(FIND, Tone::Plain),
        ActionIcon::Search => IconName::Search,
        ActionIcon::Settings => IconName::Settings,
        ActionIcon::Refresh => IconName::RefreshCw,
        ActionIcon::ExpandAll => IconName::ChevronsUpDown,
        ActionIcon::CollapseAll => IconName::ChevronsDownUp,
        ActionIcon::Previous => IconName::ChevronUp,
        ActionIcon::Next => IconName::ChevronDown,
        ActionIcon::Close => IconName::X,
        ActionIcon::Run => return Picture::lucide(IconName::Play, Tone::Green),
        ActionIcon::Stop => return Picture::lucide(IconName::Square, Tone::Red),
        ActionIcon::Branch => return Picture::own(BRANCH, Tone::Plain),
        ActionIcon::Tag => IconName::Tag,
        ActionIcon::Stash => IconName::Archive,
        ActionIcon::Package => return Picture::own(PACKAGE, Tone::Plain),
        ActionIcon::Script => IconName::ScrollText,
        ActionIcon::Terminal => return Picture::own(TERMINAL, Tone::Plain),
        ActionIcon::Commit => return Picture::own(COMMIT, Tone::Plain),
        ActionIcon::History => return Picture::own(HISTORY, Tone::Plain),
        // The window Plugins and the states of a plugin (docs/decisions/0081).
        ActionIcon::Plugin => IconName::Puzzle,
        ActionIcon::Sleeping => return Picture::lucide(IconName::Moon, Tone::Blue),
        ActionIcon::Disabled => return Picture::lucide(IconName::PowerOff, Tone::Plain),
        ActionIcon::Locked => return Picture::lucide(IconName::Lock, Tone::Yellow),
        ActionIcon::Draft => return Picture::lucide(IconName::Pencil, Tone::Purple),
        ActionIcon::Frozen => return Picture::lucide(IconName::Snowflake, Tone::Teal),
    };
    Picture::lucide(name, Tone::Plain)
}

/// The picture of a mark of inheritance before the number of a line (NAV-8): a circle for an interface or
/// what is abstract, a square with round corners for a class; the arrow points to where the click leads.
pub fn line_mark(kind: LineMarkKind) -> Picture {
    match kind {
        LineMarkKind::Implemented => Picture::own(IMPLEMENTED, Tone::Green),
        LineMarkKind::Implements => Picture::own(IMPLEMENTS, Tone::Green),
        LineMarkKind::Overridden => Picture::own(OVERRIDDEN, Tone::Blue),
        LineMarkKind::Overrides => Picture::own(OVERRIDES, Tone::Blue),
    }
}

/// The arrow of the button of the project in the title bar (UI-9): a list opens under it.
pub fn project_arrow() -> Picture {
    Picture::own(PROJECT_ARROW, Tone::Plain)
}

/// The branch of the repository of a project in the list of projects (UI-9).
pub fn branch() -> Picture {
    Picture::own(BRANCH, Tone::Plain)
}

/// The picture that says that something is going on.
pub(crate) fn busy() -> Picture {
    Picture::lucide(IconName::LoaderCircle, Tone::Plain)
}

#[cfg(test)]
mod tests;
