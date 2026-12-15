//! Whether the pictures are seen (UI-5, UI-18): every icon of the contract and every other picture the interface
//! draws, and how much of each stands out against a background. The tests of the icons check them against the
//! backgrounds of gpui-kit, the tests of the themes against the ones of the themes of WebCyclone — the window, a tool
//! window, the bars, the plate of a selected row and of the row under the pointer, a row outside of the project.

use std::sync::Arc;

use gpui_kit::{Hsla, Rgba, SvgRenderer};
use webcyclone_core::api::{
    diagnostics::Severity,
    icons::{ActionIcon, Icon},
    languages::{LineMarkKind, SymbolKind},
};

use super::{Picture, UiAssets, branch, busy, chevron, hide, line_mark, picture, project_arrow};
use crate::look::ICON_SIZE;

/// Every action icon. A new one breaks the build of the guard below, then this list has to name it.
pub const ACTIONS: [ActionIcon; 30] = [
    ActionIcon::Project,
    ActionIcon::Structure,
    ActionIcon::Problems,
    ActionIcon::Find,
    ActionIcon::Search,
    ActionIcon::Settings,
    ActionIcon::Refresh,
    ActionIcon::ExpandAll,
    ActionIcon::CollapseAll,
    ActionIcon::Previous,
    ActionIcon::Next,
    ActionIcon::Close,
    ActionIcon::Run,
    ActionIcon::Stop,
    ActionIcon::Branch,
    ActionIcon::Tag,
    ActionIcon::Stash,
    ActionIcon::Package,
    ActionIcon::Script,
    ActionIcon::Terminal,
    ActionIcon::Commit,
    ActionIcon::History,
    ActionIcon::Plugin,
    ActionIcon::Sleeping,
    ActionIcon::Disabled,
    ActionIcon::Locked,
    ActionIcon::Draft,
    ActionIcon::Frozen,
    ActionIcon::Add,
    ActionIcon::Locate,
];

pub const SYMBOLS: [SymbolKind; 17] = [
    SymbolKind::File,
    SymbolKind::Directory,
    SymbolKind::Module,
    SymbolKind::Class,
    SymbolKind::Interface,
    SymbolKind::TypeAlias,
    SymbolKind::Enum,
    SymbolKind::EnumMember,
    SymbolKind::Function,
    SymbolKind::Method,
    SymbolKind::Constructor,
    SymbolKind::Property,
    SymbolKind::Variable,
    SymbolKind::Constant,
    SymbolKind::TypeParameter,
    SymbolKind::Keyword,
    SymbolKind::Text,
];

pub const SEVERITIES: [Severity; 4] = [
    Severity::Error,
    Severity::Warning,
    Severity::Information,
    Severity::Hint,
];

/// A file of each type that has a picture: the tests of the icons check that they draw every picture of a type.
pub const FILES: [&str; 26] = [
    "a.ts",
    "a.tsx",
    "a.js",
    "a.jsx",
    "a.json",
    "a.css",
    "a.scss",
    "a.html",
    "a.md",
    "a.yaml",
    "a.toml",
    "a.xml",
    "a.png",
    "a.txt",
    "a.sh",
    "a.sql",
    "a.csv",
    "a.map",
    "a.zip",
    "a.woff2",
    "a.patch",
    "a.properties",
    ".gitignore",
    ".editorconfig",
    ".npmrc",
    "Makefile",
];

/// Fails to build when the contract has a variant the lists above do not name.
#[allow(dead_code)]
fn guard(icon: &Icon) -> usize {
    match icon {
        Icon::File(_) | Icon::Directory => 0,
        Icon::Symbol(kind) => match kind {
            SymbolKind::File
            | SymbolKind::Directory
            | SymbolKind::Module
            | SymbolKind::Class
            | SymbolKind::Interface
            | SymbolKind::TypeAlias
            | SymbolKind::Enum
            | SymbolKind::EnumMember
            | SymbolKind::Function
            | SymbolKind::Method
            | SymbolKind::Constructor
            | SymbolKind::Property
            | SymbolKind::Variable
            | SymbolKind::Constant
            | SymbolKind::TypeParameter
            | SymbolKind::Keyword
            | SymbolKind::Text => SYMBOLS.len(),
        },
        Icon::Severity(severity) => match severity {
            Severity::Error | Severity::Warning | Severity::Information | Severity::Hint => {
                SEVERITIES.len()
            }
        },
        Icon::Action(action) => match action {
            ActionIcon::Project
            | ActionIcon::Structure
            | ActionIcon::Problems
            | ActionIcon::Find
            | ActionIcon::Search
            | ActionIcon::Settings
            | ActionIcon::Refresh
            | ActionIcon::ExpandAll
            | ActionIcon::CollapseAll
            | ActionIcon::Previous
            | ActionIcon::Next
            | ActionIcon::Close
            | ActionIcon::Run
            | ActionIcon::Stop
            | ActionIcon::Branch
            | ActionIcon::Tag
            | ActionIcon::Stash
            | ActionIcon::Package
            | ActionIcon::Script
            | ActionIcon::Terminal
            | ActionIcon::Commit
            | ActionIcon::History
            | ActionIcon::Plugin
            | ActionIcon::Sleeping
            | ActionIcon::Disabled
            | ActionIcon::Locked
            | ActionIcon::Draft
            | ActionIcon::Frozen
            | ActionIcon::Add
            | ActionIcon::Locate => ACTIONS.len(),
        },
    }
}

/// Every marks of the lines (`languages.line-mark-kind`).
pub const MARKS: [LineMarkKind; 4] = [
    LineMarkKind::Implemented,
    LineMarkKind::Overridden,
    LineMarkKind::Implements,
    LineMarkKind::Overrides,
];

#[allow(dead_code)]
fn mark_guard(kind: LineMarkKind) -> usize {
    match kind {
        LineMarkKind::Implemented
        | LineMarkKind::Overridden
        | LineMarkKind::Implements
        | LineMarkKind::Overrides => MARKS.len(),
    }
}

/// Every icon of the contract, a file of each type.
pub fn every_icon() -> Vec<Icon> {
    let files = FILES.iter().map(|name| Icon::File((*name).into()));
    let mut icons: Vec<Icon> = files.collect();
    icons.push(Icon::Directory);
    icons.extend(SYMBOLS.map(Icon::Symbol));
    icons.extend(SEVERITIES.map(Icon::Severity));
    icons.extend(ACTIONS.map(Icon::Action));
    icons
}

/// Every picture the interface draws: of the icons of the contract, the arrows of the trees, the arrow of the button
/// of the project, the branch of the list of projects, the mark of what is busy, the button Hide and the marks of the
/// lines.
pub fn every_picture() -> Vec<Picture> {
    let mut pictures: Vec<Picture> = every_icon().iter().map(picture).collect();
    pictures.extend([
        chevron(true),
        chevron(false),
        project_arrow(),
        branch(),
        busy(),
        hide(),
    ]);
    pictures.extend(MARKS.map(line_mark));
    pictures
}

/// The relative luminance of WCAG 2.
pub fn luminance(color: Hsla) -> f32 {
    let rgba = Rgba::from(color);
    let channel = |value: f32| {
        if value <= 0.039_28 {
            value / 12.92
        } else {
            ((value + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * channel(rgba.r) + 0.7152 * channel(rgba.g) + 0.0722 * channel(rgba.b)
}

/// The contrast of WCAG 2.
pub fn contrast(a: Hsla, b: Hsla) -> f32 {
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

/// A picture as a renderer of GPUI draws it, at twice its size: per pixel blue, green, red and alpha.
pub fn pixels(renderer: &SvgRenderer, path: &str) -> Result<Vec<[u8; 4]>, String> {
    use gpui_kit::AssetSource as _;
    let bytes = UiAssets.load(path).map_err(|error| error.to_string())?;
    let bytes = bytes.ok_or_else(|| format!("nothing at {path}"))?;
    let image = renderer
        .render_single_frame(&bytes, 1.0)
        .map_err(|error| format!("{path} is not a picture: {error}"))?;
    let bytes = image
        .as_bytes(0)
        .ok_or_else(|| format!("{path}: no frame"))?;
    let (pixels, _) = bytes.as_chunks::<4>();
    Ok(pixels.to_vec())
}

/// Of the pixels of a picture that are drawn at least half opaque, the share that stands out at 3:1 against an opaque
/// `background`, as each is seen over it.
pub fn standing_out(pixels: &[[u8; 4]], background: Hsla) -> f32 {
    let behind = Rgba::from(background);
    let solid: Vec<_> = pixels.iter().filter(|pixel| pixel[3] >= 128).collect();
    let out = solid
        .iter()
        .filter(|pixel| contrast(seen_over(pixel, behind), background) >= 3.)
        .count();
    out as f32 / solid.len().max(1) as f32
}

/// The highest contrast of a pixel of a picture drawn at least half opaque against `background`.
pub fn best_contrast(pixels: &[[u8; 4]], background: Hsla) -> f32 {
    let behind = Rgba::from(background);
    let solid = pixels.iter().filter(|pixel| pixel[3] >= 128);
    let seen = solid.map(|pixel| seen_over(pixel, behind));
    seen.map(|color| contrast(color, background))
        .fold(1., f32::max)
}

/// A pixel, blue, green, red and alpha, as it is seen over `behind`.
fn seen_over(pixel: &[u8; 4], behind: Rgba) -> Hsla {
    let alpha = f32::from(pixel[3]) / 255.;
    let over = |front: u8, back: f32| f32::from(front) / 255. * alpha + back * (1. - alpha);
    Hsla::from(Rgba {
        r: over(pixel[2], behind.r),
        g: over(pixel[1], behind.g),
        b: over(pixel[0], behind.b),
        a: 1.,
    })
}

/// What a picture of its own colors needs to be seen: a tenth of it at 3:1 — the letters of a type on its square, the
/// outline of a folder.
pub const SEEN_SHARE: f32 = 0.1;

/// The pictures that are not seen on the backgrounds of a theme, named: a mask whose tone is not at 3:1 against one,
/// a picture of its own colors — the one of the theme — of which less than [`SEEN_SHARE`] stands out.
pub fn problems(backgrounds: &[(&str, Hsla)], is_dark: bool) -> Vec<String> {
    let mut pictures = every_picture();
    pictures.dedup();
    problems_of(&pictures, backgrounds, is_dark)
}

/// The same for some pictures only, such as the marks of the lines on the backgrounds of the editor.
pub fn problems_of(
    pictures: &[Picture],
    backgrounds: &[(&str, Hsla)],
    is_dark: bool,
) -> Vec<String> {
    let renderer = SvgRenderer::new(Arc::new(UiAssets));
    let mut problems = Vec::new();
    for picture in pictures {
        let path = picture.path_for(is_dark, ICON_SIZE);
        let pixels = match picture.tone() {
            Some(_) => None,
            None => match pixels(&renderer, &path) {
                Ok(pixels) => Some(pixels),
                Err(error) => {
                    problems.push(error);
                    continue;
                }
            },
        };
        for (name, background) in backgrounds {
            match (picture.tone(), &pixels) {
                (Some(tone), _) => {
                    let ratio = contrast(tone.color(is_dark), *background);
                    if ratio < 3. {
                        problems.push(format!("{path} in {tone:?} on {name}: {ratio:.2}"));
                    }
                }
                (None, Some(pixels)) => {
                    let share = standing_out(pixels, *background);
                    if share < SEEN_SHARE {
                        let best = best_contrast(pixels, *background);
                        problems.push(format!(
                            "{path} on {name}: {share:.2} stands out at 3:1, the best is {best:.2}"
                        ));
                    }
                }
                (None, None) => {}
            }
        }
    }
    problems
}
