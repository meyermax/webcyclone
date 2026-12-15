//! The icons of the interface (UI-5, UI-18): what picture an icon of the contract (`icons.wit`) is and how it is
//! drawn in the light and in the dark theme.
//!
//! The pictures are the ones of the reference (`assets/icons/reference`, under the paths of its repository; `NOTICE`,
//! docs/decisions/0143), of two kinds:
//!
//! - a picture of one color — a tool window, a button: a mask the interface paints in the color of its role
//!   ([`Tone`]), so that the theme and the accent of a button with the focus decide its color;
//! - a picture of its own colors — a directory, the type of a file, a symbol, a severity: the reference draws it for
//!   the light and for the dark theme, and it is drawn so.
//!
//! What the reference does not have: the types of files TSX, JSX and SCSS are drawings of our own
//! (`assets/icons/README.md`); a few states of a plugin and the mark of what is busy are icons of Lucide (`NOTICE`).

use std::{borrow::Cow, collections::HashMap, sync::Arc};

use gpui_kit::{
    App, AssetSource, Global, Hsla, ImageSource, IntoElement, Pixels, RenderImage, RenderOnce,
    Result, SharedString, StyleRefinement, Styled, Window,
    assets::IconName,
    component::{ActiveTheme as _, Icon as Drawn, Sizable, Size},
    div, img, px, rgb,
};
use webcyclone_core::api::{
    diagnostics::Severity,
    icons::{ActionIcon, Icon},
    languages::{LineMarkKind, SymbolKind},
};

/// The pictures of our own, by the path the asset source serves them at.
const OWN: &[(&str, &[u8])] = &[
    (TSX, include_bytes!("../assets/icons/file-tsx.svg")),
    (
        TSX_DARK,
        include_bytes!("../assets/icons/file-tsx_dark.svg"),
    ),
    (JSX, include_bytes!("../assets/icons/file-jsx.svg")),
    (
        JSX_DARK,
        include_bytes!("../assets/icons/file-jsx_dark.svg"),
    ),
    (SCSS, include_bytes!("../assets/icons/file-scss.svg")),
    (
        SCSS_DARK,
        include_bytes!("../assets/icons/file-scss_dark.svg"),
    ),
];

const TSX: &str = "webcyclone/icons/file-tsx.svg";
const TSX_DARK: &str = "webcyclone/icons/file-tsx_dark.svg";
const JSX: &str = "webcyclone/icons/file-jsx.svg";
const JSX_DARK: &str = "webcyclone/icons/file-jsx_dark.svg";
const SCSS: &str = "webcyclone/icons/file-scss.svg";
const SCSS_DARK: &str = "webcyclone/icons/file-scss_dark.svg";

/// Where the asset source serves the pictures of the reference: under it, the path of the file in the repository of
/// the reference, as in `assets/icons/reference`.
pub const REFERENCE_PREFIX: &str = "webcyclone/reference/";

/// The pictures of the reference, by the path in its repository, as they are in `assets/icons/reference`.
macro_rules! reference {
    ($($path:literal),* $(,)?) => {
        &[$((
            concat!("webcyclone/reference/", $path),
            include_bytes!(concat!("../assets/icons/reference/", $path)) as &[u8],
        )),*]
    };
}

/// The path a picture of the platform of the reference is served at (`platform/icons/src/expui`).
macro_rules! expui {
    ($path:literal) => {
        concat!("webcyclone/reference/platform/icons/src/expui/", $path)
    };
}

/// A picture of the platform of the reference with its own colors, drawn for both themes: `<name>.svg` for the
/// light one and `<name>_dark.svg` for the dark one.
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

/// Every picture of the reference the interface draws (docs/decisions/0143 says which name it stands for).
pub const REFERENCE: &[(&str, &[u8])] = reference![
    "platform/dvcs-impl/shared/resources/icons/new/branchLabel.svg",
    "platform/icons/src/expui/codeInsight/intentionBulbGrey.svg",
    "platform/icons/src/expui/codeInsight/intentionBulbGrey_dark.svg",
    "platform/icons/src/expui/fileTypes/anyType.svg",
    "platform/icons/src/expui/fileTypes/anyType_dark.svg",
    "platform/icons/src/expui/fileTypes/archive.svg",
    "platform/icons/src/expui/fileTypes/archive_dark.svg",
    "platform/icons/src/expui/fileTypes/config.svg",
    "platform/icons/src/expui/fileTypes/config_dark.svg",
    "platform/icons/src/expui/fileTypes/css.svg",
    "platform/icons/src/expui/fileTypes/csv.svg",
    "platform/icons/src/expui/fileTypes/csv_dark.svg",
    "platform/icons/src/expui/fileTypes/editorConfig.svg",
    "platform/icons/src/expui/fileTypes/editorConfig_dark.svg",
    "platform/icons/src/expui/fileTypes/font.svg",
    "platform/icons/src/expui/fileTypes/font_dark.svg",
    "platform/icons/src/expui/fileTypes/html.svg",
    "platform/icons/src/expui/fileTypes/html_dark.svg",
    "platform/icons/src/expui/fileTypes/ignored.svg",
    "platform/icons/src/expui/fileTypes/ignored_dark.svg",
    "platform/icons/src/expui/fileTypes/image.svg",
    "platform/icons/src/expui/fileTypes/image_dark.svg",
    "platform/icons/src/expui/fileTypes/javaScript.svg",
    "platform/icons/src/expui/fileTypes/javaScript_dark.svg",
    "platform/icons/src/expui/fileTypes/json.svg",
    "platform/icons/src/expui/fileTypes/json_dark.svg",
    "platform/icons/src/expui/fileTypes/markdown.svg",
    "platform/icons/src/expui/fileTypes/markdown_dark.svg",
    "platform/icons/src/expui/fileTypes/patch.svg",
    "platform/icons/src/expui/fileTypes/patch_dark.svg",
    "platform/icons/src/expui/fileTypes/properties.svg",
    "platform/icons/src/expui/fileTypes/properties_dark.svg",
    "platform/icons/src/expui/fileTypes/shell.svg",
    "platform/icons/src/expui/fileTypes/shell_dark.svg",
    "platform/icons/src/expui/fileTypes/sourceMap.svg",
    "platform/icons/src/expui/fileTypes/sourceMap_dark.svg",
    "platform/icons/src/expui/fileTypes/sql.svg",
    "platform/icons/src/expui/fileTypes/sql_dark.svg",
    "platform/icons/src/expui/fileTypes/text.svg",
    "platform/icons/src/expui/fileTypes/text_dark.svg",
    "platform/icons/src/expui/fileTypes/toml.svg",
    "platform/icons/src/expui/fileTypes/toml_dark.svg",
    "platform/icons/src/expui/fileTypes/typeScript.svg",
    "platform/icons/src/expui/fileTypes/typeScript_dark.svg",
    "platform/icons/src/expui/fileTypes/xml.svg",
    "platform/icons/src/expui/fileTypes/xml_dark.svg",
    "platform/icons/src/expui/fileTypes/yaml.svg",
    "platform/icons/src/expui/fileTypes/yaml_dark.svg",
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
    "platform/icons/src/expui/gutter/implementedMethod.svg",
    "platform/icons/src/expui/gutter/implementedMethod_dark.svg",
    "platform/icons/src/expui/gutter/implementingMethod.svg",
    "platform/icons/src/expui/gutter/implementingMethod_dark.svg",
    "platform/icons/src/expui/gutter/overridenMethod.svg",
    "platform/icons/src/expui/gutter/overridenMethod_dark.svg",
    "platform/icons/src/expui/gutter/overridingMethod.svg",
    "platform/icons/src/expui/gutter/overridingMethod_dark.svg",
    "platform/icons/src/expui/nodes/class.svg",
    "platform/icons/src/expui/nodes/class_dark.svg",
    "platform/icons/src/expui/nodes/constant.svg",
    "platform/icons/src/expui/nodes/constant_dark.svg",
    "platform/icons/src/expui/nodes/constructor.svg",
    "platform/icons/src/expui/nodes/constructor_dark.svg",
    "platform/icons/src/expui/nodes/enum.svg",
    "platform/icons/src/expui/nodes/enum_dark.svg",
    "platform/icons/src/expui/nodes/field.svg",
    "platform/icons/src/expui/nodes/field_dark.svg",
    "platform/icons/src/expui/nodes/folder.svg",
    "platform/icons/src/expui/nodes/folder_dark.svg",
    "platform/icons/src/expui/nodes/function.svg",
    "platform/icons/src/expui/nodes/function_dark.svg",
    "platform/icons/src/expui/nodes/interface.svg",
    "platform/icons/src/expui/nodes/interface_dark.svg",
    "platform/icons/src/expui/nodes/method.svg",
    "platform/icons/src/expui/nodes/method_dark.svg",
    "platform/icons/src/expui/nodes/package.svg",
    "platform/icons/src/expui/nodes/package_dark.svg",
    "platform/icons/src/expui/nodes/parameter.svg",
    "platform/icons/src/expui/nodes/parameter_dark.svg",
    "platform/icons/src/expui/nodes/plugin.svg",
    "platform/icons/src/expui/nodes/property.svg",
    "platform/icons/src/expui/nodes/property_dark.svg",
    "platform/icons/src/expui/nodes/textArea.svg",
    "platform/icons/src/expui/nodes/textArea_dark.svg",
    "platform/icons/src/expui/nodes/type.svg",
    "platform/icons/src/expui/nodes/type_dark.svg",
    "platform/icons/src/expui/nodes/variable.svg",
    "platform/icons/src/expui/nodes/variable_dark.svg",
    "platform/icons/src/expui/run/run_stroke.svg",
    "platform/icons/src/expui/run/stop_stroke.svg",
    "platform/icons/src/expui/status/error.svg",
    "platform/icons/src/expui/status/error_dark.svg",
    "platform/icons/src/expui/status/info.svg",
    "platform/icons/src/expui/status/info_dark.svg",
    "platform/icons/src/expui/status/warning.svg",
    "platform/icons/src/expui/status/warning_dark.svg",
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

/// From this size on a picture that has one made for 20 pixels is drawn with it: the buttons of the stripes.
pub const LARGE: Pixels = px(20.);

// The icons of Lucide that are not among the ones gpui-kit embeds for its components.
gpui_kit::assets::icon_assets!(Lucide, [PowerOff, Snowflake]);

/// The assets of the application: our pictures, the ones of the reference, the icons of Lucide we use, and the ones of
/// gpui-kit.
#[derive(Clone, Copy, Debug, Default)]
pub struct UiAssets;

impl AssetSource for UiAssets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        let mut pictures = OWN.iter().chain(REFERENCE);
        if let Some((_, bytes)) = pictures.find(|(own, _)| *own == path) {
            return Ok(Some(Cow::Borrowed(bytes)));
        }
        if let Some(bytes) = Lucide.load(path)? {
            return Ok(Some(bytes));
        }
        gpui_kit::assets::Assets.load(path)
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        let own = OWN.iter().chain(REFERENCE).map(|(own, _)| *own);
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

    /// The shade in a theme. The light shades stand out on a light background, the dark ones on a dark one:
    /// a contrast of 3:1 at least, a test checks it. Plain, blue, red and green are the ones the icons of the
    /// reference are drawn with (docs/decisions/0143).
    pub fn color(self, is_dark: bool) -> Hsla {
        let [light, dark] = match self {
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
        rgb(if is_dark { dark } else { light }).into()
    }
}

/// How a picture gets its colors.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Paint {
    /// One color, of the role: the picture is a mask.
    Tone(Tone),
    /// Its own colors; the picture of the dark theme, when it has one.
    Colors { dark: Option<SharedString> },
}

/// What is drawn for an icon.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Picture {
    /// In [`UiAssets`]: the picture of the light theme; of a mask, the only one.
    pub path: SharedString,
    /// The same picture made for [`LARGE`], when the reference has one.
    pub large: Option<SharedString>,
    pub paint: Paint,
}

impl Picture {
    fn mask(path: &'static str, tone: Tone) -> Self {
        Self {
            path: path.into(),
            large: None,
            paint: Paint::Tone(tone),
        }
    }

    /// A mask of the reference with a picture made for [`LARGE`]: `<name>.svg` and `<name>@20x20.svg`.
    fn tool_window(path: &'static str, large: &'static str) -> Self {
        Self {
            large: Some(large.into()),
            ..Self::mask(path, Tone::Plain)
        }
    }

    fn colors(light: &'static str, dark: Option<&'static str>) -> Self {
        Self {
            path: light.into(),
            large: None,
            paint: Paint::Colors {
                dark: dark.map(SharedString::from),
            },
        }
    }

    fn lucide(name: IconName, tone: Tone) -> Self {
        Self {
            path: name.path(),
            large: None,
            paint: Paint::Tone(tone),
        }
    }

    /// The tone of a mask; none for a picture of its own colors.
    pub fn tone(&self) -> Option<Tone> {
        match self.paint {
            Paint::Tone(tone) => Some(tone),
            Paint::Colors { .. } => None,
        }
    }

    /// The picture drawn in a theme at a size: the one of the dark theme in the dark theme, the one made for 20 pixels
    /// from 20 pixels on.
    pub fn path_for(&self, is_dark: bool, size: Pixels) -> SharedString {
        if let Some(large) = &self.large
            && size >= LARGE
        {
            return large.clone();
        }
        match &self.paint {
            Paint::Colors { dark: Some(dark) } if is_dark => dark.clone(),
            _ => self.path.clone(),
        }
    }

    /// Every picture it may draw.
    pub fn paths(&self) -> Vec<SharedString> {
        let mut paths = vec![self.path.clone()];
        paths.extend(self.large.clone());
        if let Paint::Colors { dark: Some(dark) } = &self.paint {
            paths.push(dark.clone());
        }
        paths
    }

    /// The element, in the current theme.
    pub fn element(&self, cx: &App) -> PictureElement {
        PictureElement {
            picture: self.clone(),
            is_dark: cx.theme().is_dark(),
            style: StyleRefinement::default(),
            size: None,
            color: None,
        }
    }
}

/// A picture as an element: sized and colored as an icon of gpui-kit is (`small`, `with_size`, `size`,
/// `text_color`). A mask is the icon of gpui-kit; a picture of its own colors an image, rendered once (at twice the
/// size, as GPUI renders the masks).
#[derive(IntoElement)]
pub struct PictureElement {
    picture: Picture,
    is_dark: bool,
    style: StyleRefinement,
    size: Option<Size>,
    /// Instead of the tone of a mask, such as the foreground of an accent.
    color: Option<Hsla>,
}

impl PictureElement {
    /// The width it is drawn at, for the choice of the picture made for [`LARGE`].
    fn width(&self, text_size: Pixels) -> Pixels {
        match self.size {
            Some(Size::Size(size)) => size,
            Some(Size::XSmall) => px(12.),
            Some(Size::Small) => px(14.),
            Some(Size::Medium) => px(16.),
            Some(Size::Large) => px(24.),
            None => match self.style.size.width {
                Some(gpui_kit::Length::Definite(gpui_kit::DefiniteLength::Absolute(
                    gpui_kit::AbsoluteLength::Pixels(width),
                ))) => width,
                _ => text_size,
            },
        }
    }

    fn mask(self, path: SharedString) -> Drawn {
        let tone = self.picture.tone().unwrap_or(Tone::Plain);
        let color = self.color.unwrap_or_else(|| tone.color(self.is_dark));
        let mut drawn = Drawn::default().path(path).text_color(color);
        *drawn.style() = self.style;
        match self.size {
            Some(size) => drawn.with_size(size),
            None => drawn,
        }
    }
}

impl Styled for PictureElement {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }

    fn text_color(mut self, color: impl Into<Hsla>) -> Self {
        self.color = Some(color.into());
        self
    }
}

impl Sizable for PictureElement {
    fn with_size(mut self, size: impl Into<Size>) -> Self {
        self.size = Some(size.into());
        self
    }
}

impl RenderOnce for PictureElement {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let text_size = window.text_style().font_size.to_pixels(window.rem_size());
        let width = self.width(text_size);
        let path = self.picture.path_for(self.is_dark, width);
        if self.picture.tone().is_some() {
            return self.mask(path).into_any_element();
        }
        let has_size = self.style.size.width.is_some() || self.style.size.height.is_some();
        let Some(image) = rendered(&path, cx) else {
            return div().flex_shrink_0().size(width).into_any_element();
        };
        let mut image = img(ImageSource::Render(image));
        *image.style() = self.style;
        let image = image.flex_shrink_0();
        let image = match self.size {
            Some(Size::Size(size)) => image.size(size),
            Some(Size::XSmall) => image.size_3(),
            Some(Size::Small) => image.size_3p5(),
            Some(Size::Medium) => image.size_4(),
            Some(Size::Large) => image.size_6(),
            None if has_size => image,
            None => image.size(text_size),
        };
        image.into_any_element()
    }
}

/// A button draws a mask: a picture of its own colors stands there as its outline, in the plain tone.
impl From<PictureElement> for Drawn {
    fn from(element: PictureElement) -> Self {
        let path = element.picture.path_for(element.is_dark, px(16.));
        element.mask(path)
    }
}

/// The pictures of their own colors, rendered.
#[derive(Default)]
struct Rendered(HashMap<SharedString, Option<Arc<RenderImage>>>);

impl Global for Rendered {}

/// A picture of its own colors as an image: rendered the first time it is drawn, at twice its size.
fn rendered(path: &SharedString, cx: &mut App) -> Option<Arc<RenderImage>> {
    if let Some(image) = cx.default_global::<Rendered>().0.get(path) {
        return image.clone();
    }
    let bytes = UiAssets.load(path).ok().flatten();
    let renderer = cx.svg_renderer();
    // A test renders every picture: none is missing or broken.
    let image = bytes.and_then(|bytes| renderer.render_single_frame(&bytes, 1.0).ok());
    cx.default_global::<Rendered>()
        .0
        .insert(path.clone(), image.clone());
    image
}

/// The picture of an icon of the contract.
pub fn picture(icon: &Icon) -> Picture {
    match icon {
        Icon::File(name) => file_picture(name),
        Icon::Directory => directory(),
        Icon::Symbol(kind) => symbol(*kind),
        Icon::Severity(severity) => severity_picture(*severity),
        Icon::Action(action) => action_picture(*action),
    }
}

/// The element of an icon of the contract, for a row or a button.
pub fn icon(icon: &Icon, cx: &App) -> PictureElement {
    picture(icon).element(cx)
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
        ".npmrc" | ".yarnrc" | ".nvmrc" | ".prettierrc" | ".eslintrc" | ".babelrc"
        | ".browserslistrc" | ".stylelintrc" | ".gitattributes" | ".env" => {
            return colors!("fileTypes/config");
        }
        name if name.starts_with(".env.") => return colors!("fileTypes/config"),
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
        // The window Plugins and the states of a plugin (docs/decisions/0081): the color tells the state too.
        ActionIcon::Plugin => Picture::mask(expui!("nodes/plugin.svg"), Plain),
        ActionIcon::Sleeping => Picture::lucide(IconName::Moon, Blue),
        ActionIcon::Disabled => Picture::lucide(IconName::PowerOff, Plain),
        ActionIcon::Locked => Picture::mask(expui!("general/locked.svg"), Yellow),
        ActionIcon::Draft => Picture::mask(expui!("general/edit.svg"), Purple),
        ActionIcon::Frozen => Picture::lucide(IconName::Snowflake, Teal),
        // Added in 0.4.2 (UI-18): New File or Directory… and Select Opened File of the window Project.
        ActionIcon::Add => Picture::mask(expui!("general/add.svg"), Plain),
        ActionIcon::Locate => Picture::mask(expui!("general/locate.svg"), Plain),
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

/// The picture of a mark of inheritance before the number of a line (NAV-8): the marks of the reference, of their own
/// colors — a green circle with `I` for an interface, a blue one with `O` for a class; the arrow points to where the
/// click leads, down to the implementations or the overriding members, up to what is implemented or overridden.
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

/// The branch of the repository of a project in the list of projects (UI-9).
pub fn branch() -> Picture {
    Picture::mask(expui!("general/vcs.svg"), Tone::Plain)
}

/// The picture that says that something is going on.
pub(crate) fn busy() -> Picture {
    Picture::lucide(IconName::LoaderCircle, Tone::Plain)
}

pub mod seen;

#[cfg(test)]
mod tests;
