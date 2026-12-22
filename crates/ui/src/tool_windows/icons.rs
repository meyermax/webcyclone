//! The pictures of the rows and of the buttons of the tool windows (UI-18, docs/decisions/0157): the icons of the
//! contract (`icons.wit`) drawn with the pictures of the reference, as `crates/ui/src/icons.rs` of `main` drew them on
//! GPUI. A picture with its own colors has a light and a dark one; a mask is drawn as its outline in a color of the theme
//! (`El::icon_one_color`). The shell (R1) draws the buttons of the stripes with its own; R6 joins the two.

use rune::{El, Icon as Picture, icon};
use webcyclone_core::api::{
    diagnostics::Severity,
    icons::{ActionIcon, Icon},
    languages::SymbolKind,
    themes::ColorRole,
};
use webcyclone_view_api::Look;

macro_rules! svg {
    ($name:literal, $path:literal) => {
        Picture::svg(
            $name,
            include_str!(concat!(
                "../../assets/icons/reference/platform/icons/src/expui/",
                $path,
                ".svg"
            )),
        )
    };
}

/// A picture of its own colors, for each theme.
struct Colors {
    light: Picture,
    dark: Picture,
}
static ANY: Colors = Colors {
    light: svg!("fileTypes/anyType", "fileTypes/anyType"),
    dark: svg!("fileTypes/anyType_dark", "fileTypes/anyType_dark"),
};
static ARCHIVE: Colors = Colors {
    light: svg!("fileTypes/archive", "fileTypes/archive"),
    dark: svg!("fileTypes/archive_dark", "fileTypes/archive_dark"),
};
static CONFIG: Colors = Colors {
    light: svg!("fileTypes/config", "fileTypes/config"),
    dark: svg!("fileTypes/config_dark", "fileTypes/config_dark"),
};
static CSV: Colors = Colors {
    light: svg!("fileTypes/csv", "fileTypes/csv"),
    dark: svg!("fileTypes/csv_dark", "fileTypes/csv_dark"),
};
static EDITOR_CONFIG: Colors = Colors {
    light: svg!("fileTypes/editorConfig", "fileTypes/editorConfig"),
    dark: svg!("fileTypes/editorConfig_dark", "fileTypes/editorConfig_dark"),
};
static FONT: Colors = Colors {
    light: svg!("fileTypes/font", "fileTypes/font"),
    dark: svg!("fileTypes/font_dark", "fileTypes/font_dark"),
};
static HTML: Colors = Colors {
    light: svg!("fileTypes/html", "fileTypes/html"),
    dark: svg!("fileTypes/html_dark", "fileTypes/html_dark"),
};
static IGNORED: Colors = Colors {
    light: svg!("fileTypes/ignored", "fileTypes/ignored"),
    dark: svg!("fileTypes/ignored_dark", "fileTypes/ignored_dark"),
};
static IMAGE: Colors = Colors {
    light: svg!("fileTypes/image", "fileTypes/image"),
    dark: svg!("fileTypes/image_dark", "fileTypes/image_dark"),
};
static JAVASCRIPT: Colors = Colors {
    light: svg!("fileTypes/javaScript", "fileTypes/javaScript"),
    dark: svg!("fileTypes/javaScript_dark", "fileTypes/javaScript_dark"),
};
static JSON: Colors = Colors {
    light: svg!("fileTypes/json", "fileTypes/json"),
    dark: svg!("fileTypes/json_dark", "fileTypes/json_dark"),
};
static MARKDOWN: Colors = Colors {
    light: svg!("fileTypes/markdown", "fileTypes/markdown"),
    dark: svg!("fileTypes/markdown_dark", "fileTypes/markdown_dark"),
};
static PATCH: Colors = Colors {
    light: svg!("fileTypes/patch", "fileTypes/patch"),
    dark: svg!("fileTypes/patch_dark", "fileTypes/patch_dark"),
};
static PROPERTIES: Colors = Colors {
    light: svg!("fileTypes/properties", "fileTypes/properties"),
    dark: svg!("fileTypes/properties_dark", "fileTypes/properties_dark"),
};
static SHELL: Colors = Colors {
    light: svg!("fileTypes/shell", "fileTypes/shell"),
    dark: svg!("fileTypes/shell_dark", "fileTypes/shell_dark"),
};
static SOURCE_MAP: Colors = Colors {
    light: svg!("fileTypes/sourceMap", "fileTypes/sourceMap"),
    dark: svg!("fileTypes/sourceMap_dark", "fileTypes/sourceMap_dark"),
};
static SQL: Colors = Colors {
    light: svg!("fileTypes/sql", "fileTypes/sql"),
    dark: svg!("fileTypes/sql_dark", "fileTypes/sql_dark"),
};
static TEXT: Colors = Colors {
    light: svg!("fileTypes/text", "fileTypes/text"),
    dark: svg!("fileTypes/text_dark", "fileTypes/text_dark"),
};
static TOML: Colors = Colors {
    light: svg!("fileTypes/toml", "fileTypes/toml"),
    dark: svg!("fileTypes/toml_dark", "fileTypes/toml_dark"),
};
static TYPESCRIPT: Colors = Colors {
    light: svg!("fileTypes/typeScript", "fileTypes/typeScript"),
    dark: svg!("fileTypes/typeScript_dark", "fileTypes/typeScript_dark"),
};
static XML: Colors = Colors {
    light: svg!("fileTypes/xml", "fileTypes/xml"),
    dark: svg!("fileTypes/xml_dark", "fileTypes/xml_dark"),
};
static YAML: Colors = Colors {
    light: svg!("fileTypes/yaml", "fileTypes/yaml"),
    dark: svg!("fileTypes/yaml_dark", "fileTypes/yaml_dark"),
};
static FOLDER: Colors = Colors {
    light: svg!("nodes/folder", "nodes/folder"),
    dark: svg!("nodes/folder_dark", "nodes/folder_dark"),
};
static PACKAGE: Colors = Colors {
    light: svg!("nodes/package", "nodes/package"),
    dark: svg!("nodes/package_dark", "nodes/package_dark"),
};
static CLASS: Colors = Colors {
    light: svg!("nodes/class", "nodes/class"),
    dark: svg!("nodes/class_dark", "nodes/class_dark"),
};
static INTERFACE: Colors = Colors {
    light: svg!("nodes/interface", "nodes/interface"),
    dark: svg!("nodes/interface_dark", "nodes/interface_dark"),
};
static TYPE: Colors = Colors {
    light: svg!("nodes/type", "nodes/type"),
    dark: svg!("nodes/type_dark", "nodes/type_dark"),
};
static ENUM: Colors = Colors {
    light: svg!("nodes/enum", "nodes/enum"),
    dark: svg!("nodes/enum_dark", "nodes/enum_dark"),
};
static FIELD: Colors = Colors {
    light: svg!("nodes/field", "nodes/field"),
    dark: svg!("nodes/field_dark", "nodes/field_dark"),
};
static FUNCTION: Colors = Colors {
    light: svg!("nodes/function", "nodes/function"),
    dark: svg!("nodes/function_dark", "nodes/function_dark"),
};
static METHOD: Colors = Colors {
    light: svg!("nodes/method", "nodes/method"),
    dark: svg!("nodes/method_dark", "nodes/method_dark"),
};
static CONSTRUCTOR: Colors = Colors {
    light: svg!("nodes/constructor", "nodes/constructor"),
    dark: svg!("nodes/constructor_dark", "nodes/constructor_dark"),
};
static PROPERTY: Colors = Colors {
    light: svg!("nodes/property", "nodes/property"),
    dark: svg!("nodes/property_dark", "nodes/property_dark"),
};
static VARIABLE: Colors = Colors {
    light: svg!("nodes/variable", "nodes/variable"),
    dark: svg!("nodes/variable_dark", "nodes/variable_dark"),
};
static CONSTANT: Colors = Colors {
    light: svg!("nodes/constant", "nodes/constant"),
    dark: svg!("nodes/constant_dark", "nodes/constant_dark"),
};
static PARAMETER: Colors = Colors {
    light: svg!("nodes/parameter", "nodes/parameter"),
    dark: svg!("nodes/parameter_dark", "nodes/parameter_dark"),
};
static TEXT_AREA: Colors = Colors {
    light: svg!("nodes/textArea", "nodes/textArea"),
    dark: svg!("nodes/textArea_dark", "nodes/textArea_dark"),
};
static ERROR: Colors = Colors {
    light: svg!("status/error", "status/error"),
    dark: svg!("status/error_dark", "status/error_dark"),
};
static WARNING: Colors = Colors {
    light: svg!("status/warning", "status/warning"),
    dark: svg!("status/warning_dark", "status/warning_dark"),
};
static INFO: Colors = Colors {
    light: svg!("status/info", "status/info"),
    dark: svg!("status/info_dark", "status/info_dark"),
};
static HINT: Colors = Colors {
    light: svg!(
        "codeInsight/intentionBulbGrey",
        "codeInsight/intentionBulbGrey"
    ),
    dark: svg!(
        "codeInsight/intentionBulbGrey_dark",
        "codeInsight/intentionBulbGrey_dark"
    ),
};

static CSS: Picture = svg!("fileTypes/css", "fileTypes/css");
static CHEVRON_DOWN: Picture = svg!("general/chevronDown", "general/chevronDown");
static CHEVRON_RIGHT: Picture = svg!("general/chevronRight", "general/chevronRight");
static HIDE: Picture = svg!("general/hide", "general/hide");
static SEARCH: Picture = svg!("general/search", "general/search");
static SETTINGS: Picture = svg!("general/settings", "general/settings");
static REFRESH: Picture = svg!("general/refresh", "general/refresh");
static EXPAND_ALL: Picture = svg!("general/expandAll", "general/expandAll");
static COLLAPSE_ALL: Picture = svg!("general/collapseAll", "general/collapseAll");
static UP: Picture = svg!("general/up", "general/up");
static DOWN: Picture = svg!("general/down", "general/down");
static CLOSE: Picture = svg!("general/close", "general/close");
static VCS: Picture = svg!("general/vcs", "general/vcs");
static RUN_ANYTHING: Picture = svg!("general/runAnything", "general/runAnything");
static LOCKED: Picture = svg!("general/locked", "general/locked");
static EDIT: Picture = svg!("general/edit", "general/edit");
static ADD: Picture = svg!("general/add", "general/add");
static LOCATE: Picture = svg!("general/locate", "general/locate");
static PLUGIN: Picture = svg!("nodes/plugin", "nodes/plugin");
static RUN: Picture = svg!("run/run_stroke", "run/run_stroke");
static STOP: Picture = svg!("run/stop_stroke", "run/stop_stroke");
static PROJECT_WINDOW: Picture = svg!("toolwindows/project", "toolwindows/project");
static STRUCTURE_WINDOW: Picture = svg!("toolwindows/structure", "toolwindows/structure");
static PROBLEMS_WINDOW: Picture = svg!("toolwindows/problems", "toolwindows/problems");
static FIND_WINDOW: Picture = svg!("toolwindows/find", "toolwindows/find");
static DEPENDENCIES_WINDOW: Picture = svg!("toolwindows/dependencies", "toolwindows/dependencies");
static COMMIT_WINDOW: Picture = svg!("toolwindows/commit", "toolwindows/commit");
static VCS_WINDOW: Picture = svg!("toolwindows/vcs", "toolwindows/vcs");

/// How a picture is drawn: with its own colors, or as an outline in a color of the theme.
enum Drawn {
    Colors(&'static Colors),
    /// The same picture of its own colors in both themes.
    Own(&'static Picture),
    Mask(&'static Picture, Tone),
}

/// The color of an outline.
#[derive(Clone, Copy)]
enum Tone {
    Plain,
    Green,
    Red,
    Yellow,
    Purple,
    Blue,
}

impl Tone {
    fn color(self, look: &Look) -> rune::Color {
        match self {
            Self::Plain => look.muted(),
            Self::Green => look.color(ColorRole::Success),
            Self::Red => look.color(ColorRole::Error),
            Self::Yellow => look.color(ColorRole::Warning),
            Self::Purple => look.color(ColorRole::Graph4),
            Self::Blue => look.color(ColorRole::Info),
        }
    }
}

impl Drawn {
    fn element(self, size: f32, look: &Look) -> El {
        match self {
            Self::Colors(colors) => icon(
                if look.dark {
                    &colors.dark
                } else {
                    &colors.light
                },
                size,
            ),
            Self::Own(picture) => icon(picture, size),
            Self::Mask(picture, tone) => {
                icon(picture, size).icon_one_color().color(tone.color(look))
            }
        }
    }
}

/// The element of an icon of the contract, `size` points square.
pub(crate) fn of(icon: &Icon, size: f32, look: &Look) -> El {
    drawn(icon).element(size, look)
}

/// The element of an icon of the contract drawn as its outline in `color`: a button of the title of a window, whose
/// color says whether it can be pressed.
pub(crate) fn outline(icon: &Icon, size: f32, color: rune::Color) -> El {
    let picture = match drawn(icon) {
        Drawn::Colors(colors) => &colors.light,
        Drawn::Own(picture) | Drawn::Mask(picture, _) => picture,
    };
    rune::icon(picture, size).icon_one_color().color(color)
}

/// The arrow of a node of a tree: down when the node is expanded, right when it is not.
pub(crate) fn chevron(expanded: bool, size: f32, look: &Look) -> El {
    let picture = if expanded {
        &CHEVRON_DOWN
    } else {
        &CHEVRON_RIGHT
    };
    Drawn::Mask(picture, Tone::Plain).element(size, look)
}

/// The button that minimizes a tool window (UI-11).
pub(crate) fn hide(size: f32, color: rune::Color) -> El {
    rune::icon(&HIDE, size).icon_one_color().color(color)
}

fn drawn(icon: &Icon) -> Drawn {
    match icon {
        // The reference draws CSS with one picture of its own colors in both themes.
        Icon::File(name) if extension(name).as_deref() == Some("css") => Drawn::Own(&CSS),
        Icon::File(name) => Drawn::Colors(file(name)),
        Icon::Directory => Drawn::Colors(&FOLDER),
        Icon::Symbol(kind) => Drawn::Colors(symbol(*kind)),
        Icon::Severity(severity) => Drawn::Colors(match severity {
            Severity::Error => &ERROR,
            Severity::Warning => &WARNING,
            Severity::Information => &INFO,
            Severity::Hint => &HINT,
        }),
        Icon::Action(action) => action_picture(*action),
    }
}

fn extension(name: &str) -> Option<String> {
    let name = name.rsplit(['/', '\\']).next().unwrap_or(name);
    let (stem, extension) = name.rsplit_once('.')?;
    (!stem.is_empty()).then(|| extension.to_ascii_lowercase())
}

/// The picture of the type of a file, by its name and then by its extension. `name` may be a path.
fn file(name: &str) -> &'static Colors {
    let name = name.rsplit(['/', '\\']).next().unwrap_or(name);
    let name = name.to_ascii_lowercase();
    match name.as_str() {
        ".gitignore" | ".npmignore" | ".dockerignore" | ".prettierignore" | ".eslintignore"
        | ".stylelintignore" => return &IGNORED,
        ".editorconfig" => return &EDITOR_CONFIG,
        ".npmrc" | ".yarnrc" | ".nvmrc" | ".prettierrc" | ".eslintrc" | ".babelrc"
        | ".browserslistrc" | ".stylelintrc" | ".gitattributes" | ".env" => return &CONFIG,
        name if name.starts_with(".env.") => return &CONFIG,
        _ => {}
    }
    match extension(&name).as_deref() {
        Some("ts" | "mts" | "cts" | "tsx") => &TYPESCRIPT,
        Some("js" | "mjs" | "cjs" | "jsx") => &JAVASCRIPT,
        Some("json" | "jsonc" | "json5") => &JSON,
        Some("html" | "htm" | "xhtml") => &HTML,
        Some("md" | "markdown" | "mdx") => &MARKDOWN,
        Some("yaml" | "yml") => &YAML,
        Some("toml") => &TOML,
        Some("xml" | "xsd" | "xsl" | "plist") => &XML,
        Some(
            "png" | "jpg" | "jpeg" | "gif" | "webp" | "ico" | "bmp" | "svg" | "avif" | "tif"
            | "tiff",
        ) => &IMAGE,
        Some("txt" | "text" | "log" | "lock") => &TEXT,
        Some("sh" | "bash" | "zsh" | "fish" | "command") => &SHELL,
        Some("sql") => &SQL,
        Some("csv" | "tsv") => &CSV,
        Some("map") => &SOURCE_MAP,
        Some("zip" | "tar" | "gz" | "tgz" | "bz2" | "xz" | "7z" | "rar" | "jar") => &ARCHIVE,
        Some("ttf" | "otf" | "woff" | "woff2" | "eot") => &FONT,
        Some("patch" | "diff") => &PATCH,
        Some("properties") => &PROPERTIES,
        Some("ini" | "cfg" | "conf") => &CONFIG,
        _ => &ANY,
    }
}

fn symbol(kind: SymbolKind) -> &'static Colors {
    match kind {
        SymbolKind::File => &ANY,
        SymbolKind::Directory => &FOLDER,
        SymbolKind::Module => &PACKAGE,
        SymbolKind::Class => &CLASS,
        SymbolKind::Interface => &INTERFACE,
        SymbolKind::TypeAlias => &TYPE,
        SymbolKind::Enum => &ENUM,
        SymbolKind::EnumMember => &FIELD,
        SymbolKind::Function => &FUNCTION,
        SymbolKind::Method => &METHOD,
        SymbolKind::Constructor => &CONSTRUCTOR,
        SymbolKind::Property => &PROPERTY,
        SymbolKind::Variable => &VARIABLE,
        SymbolKind::Constant => &CONSTANT,
        SymbolKind::TypeParameter => &PARAMETER,
        SymbolKind::Keyword => &TEXT_AREA,
        SymbolKind::Text => &TEXT,
    }
}

fn action_picture(action: ActionIcon) -> Drawn {
    use Tone::{Blue, Green, Plain, Purple, Red, Yellow};
    let (picture, tone) = match action {
        ActionIcon::Project => (&PROJECT_WINDOW, Plain),
        ActionIcon::Structure => (&STRUCTURE_WINDOW, Plain),
        ActionIcon::Problems => (&PROBLEMS_WINDOW, Plain),
        ActionIcon::Find => (&FIND_WINDOW, Plain),
        ActionIcon::Search => (&SEARCH, Plain),
        ActionIcon::Settings => (&SETTINGS, Plain),
        ActionIcon::Refresh => (&REFRESH, Plain),
        ActionIcon::ExpandAll => (&EXPAND_ALL, Plain),
        ActionIcon::CollapseAll => (&COLLAPSE_ALL, Plain),
        ActionIcon::Previous => (&UP, Plain),
        ActionIcon::Next => (&DOWN, Plain),
        ActionIcon::Close => (&CLOSE, Plain),
        ActionIcon::Run => (&RUN, Green),
        ActionIcon::Stop => (&STOP, Red),
        ActionIcon::Branch | ActionIcon::Tag | ActionIcon::Stash => (&VCS, Plain),
        ActionIcon::Package => (&DEPENDENCIES_WINDOW, Plain),
        ActionIcon::Script => (&RUN_ANYTHING, Plain),
        ActionIcon::Terminal => (&RUN_ANYTHING, Plain),
        ActionIcon::Commit => (&COMMIT_WINDOW, Plain),
        ActionIcon::History => (&VCS_WINDOW, Plain),
        // The states of a plugin of the window Plugins (docs/decisions/0081); the pictures of Lucide that `main` drew
        // for three of them came with gpui-kit, which the branch does not have: the color tells the state.
        ActionIcon::Plugin => (&PLUGIN, Plain),
        ActionIcon::Sleeping => (&PLUGIN, Blue),
        ActionIcon::Disabled => (&PLUGIN, Plain),
        ActionIcon::Locked => (&LOCKED, Yellow),
        ActionIcon::Draft => (&EDIT, Purple),
        ActionIcon::Frozen => (&PLUGIN, Blue),
        ActionIcon::Add => (&ADD, Plain),
        ActionIcon::Locate => (&LOCATE, Plain),
    };
    Drawn::Mask(picture, tone)
}
