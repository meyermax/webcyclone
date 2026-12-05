// Explicit imports: a glob of `gpui_kit` would shadow Rust's `#[test]`.
use std::sync::Arc;

use gpui_kit::{
    AssetSource as _, Hsla, Rgba, SvgRenderer, TestAppContext,
    component::{ActiveTheme as _, Theme, ThemeMode},
};
use webcyclone_core::api::{
    diagnostics::Severity,
    icons::{ActionIcon, Icon},
    languages::{LineMarkKind, SymbolKind},
};

use super::{FILE, OWN, Picture, Tone, UiAssets, file_picture, line_mark, picture};

/// Every variant of every icon of the contract. A new variant breaks the build of `picture` first, then
/// the guard below: both have to name it.
fn every_icon() -> Vec<Icon> {
    let symbols = [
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
    let severities = [
        Severity::Error,
        Severity::Warning,
        Severity::Information,
        Severity::Hint,
    ];
    let actions = [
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
    ];
    let files = FILES.iter().map(|(name, _)| Icon::File((*name).into()));
    let mut icons: Vec<Icon> = files.collect();
    icons.push(Icon::Directory);
    icons.extend(symbols.map(Icon::Symbol));
    icons.extend(severities.map(Icon::Severity));
    icons.extend(actions.map(Icon::Action));
    icons
}

/// Fails to build when the contract has a variant that `every_icon` does not list.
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
            | SymbolKind::Text => 17,
        },
        Icon::Severity(severity) => match severity {
            Severity::Error | Severity::Warning | Severity::Information | Severity::Hint => 4,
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
            | ActionIcon::Frozen => 28,
        },
    }
}

/// The types of files of UI-5 and the picture each one has.
const FILES: [(&str, &str); 16] = [
    ("src/main.ts", "file-typescript"),
    ("types.d.ts", "file-typescript"),
    ("view.tsx", "file-tsx"),
    ("index.js", "file-javascript"),
    ("module.mjs", "file-javascript"),
    ("App.JSX", "file-jsx"),
    ("package.json", "file-json"),
    ("site.css", "file-css"),
    ("theme.scss", "file-scss"),
    ("index.html", "file-html"),
    ("README.md", "file-markdown"),
    ("Makefile", "file"),
    (".gitignore", "file"),
    ("archive.tar.gz", "file"),
    ("dir.ts/notes", "file"),
    ("C:\\work\\a.json", "file-json"),
];

/// The relative luminance of WCAG 2.
fn luminance(color: Hsla) -> f32 {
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

fn contrast(a: Hsla, b: Hsla) -> f32 {
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

/// The backgrounds an icon is drawn on: the window, a tool window, a tab bar, the status bar.
fn backgrounds(mode: ThemeMode, cx: &mut TestAppContext) -> Vec<Hsla> {
    cx.update(|cx| {
        Theme::change(mode, None, cx);
        let theme = cx.theme();
        assert_eq!(theme.is_dark(), mode.is_dark());
        vec![
            theme.background,
            theme.sidebar,
            theme.tab_bar,
            theme.tab_active,
            theme.list_active,
            theme.secondary,
        ]
    })
}

/// UI-5: whatever a plugin names, the interface has a picture for it, and it is seen in both themes.
#[gpui_kit::test]
fn ui5_every_icon_of_the_contract_has_a_picture_in_both_themes(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let renderer = SvgRenderer::new(Arc::new(UiAssets));
    let icons = every_icon();
    assert!(icons.len() >= 16 + 1 + 17 + 4 + 28, "{}", icons.len());
    for icon in &icons {
        let picture = picture(icon);
        let bytes = UiAssets.load(&picture.path).unwrap();
        let bytes = bytes.unwrap_or_else(|| panic!("{icon:?}: nothing at {}", picture.path));
        let image = renderer
            .render_single_frame(&bytes, 1.0)
            .unwrap_or_else(|error| panic!("{icon:?}: {} is not a picture: {error}", picture.path));
        let pixels = image.as_bytes(0).unwrap();
        // BGRA: what is drawn has some alpha.
        let (pixels, _) = pixels.as_chunks::<4>();
        let drawn = pixels.iter().filter(|pixel| pixel[3] > 0).count();
        let all = pixels.len();
        assert!(
            drawn * 20 > all && drawn * 2 < all,
            "{icon:?}: {drawn} of {all} pixels are drawn in {}",
            picture.path
        );
    }
    for (mode, is_dark) in [(ThemeMode::Light, false), (ThemeMode::Dark, true)] {
        let backgrounds = backgrounds(mode, cx);
        for icon in &icons {
            let color = picture(icon).tone.color(is_dark);
            for background in &backgrounds {
                let ratio = contrast(color, *background);
                assert!(
                    ratio >= 3.0,
                    "{icon:?} in the {mode:?} theme: {ratio:.2} against {background:?}"
                );
            }
        }
    }
}

/// The light and the dark shade of a tone are not the same: each is made for its background.
#[test]
fn ui5_a_tone_has_a_shade_for_each_theme() {
    for tone in Tone::ALL {
        let (light, dark) = (tone.color(false), tone.color(true));
        assert!(luminance(light) < luminance(dark), "{tone:?}");
    }
}

#[test]
fn ui5_the_type_of_a_file_decides_its_picture() {
    for (name, expected) in FILES {
        let picture = file_picture(name);
        let expected = format!("webcyclone/icons/{expected}.svg");
        assert_eq!(picture.path, expected, "{name}");
    }
    assert_eq!(picture(&Icon::File("a.ts".into())), file_picture("a.ts"));
    assert_eq!(file_picture("").path, FILE);
}

/// Our own pictures are served under their paths, and the ones of Lucide we use too: they are not among
/// the icons that gpui-kit embeds for its components.
#[test]
fn ui5_the_assets_serve_our_pictures_and_the_icons_of_lucide() {
    for (path, bytes) in OWN {
        let loaded = UiAssets.load(path).unwrap().expect(path);
        assert_eq!(&*loaded, bytes, "{path}");
    }
    let own = UiAssets.list("webcyclone/icons/").unwrap();
    assert_eq!(own.len(), OWN.len());
    for icon in [
        Icon::Symbol(SymbolKind::Function),
        Icon::Severity(Severity::Hint),
        Icon::Action(ActionIcon::CollapseAll),
        Icon::Action(ActionIcon::Close),
    ] {
        let path = picture(&icon).path;
        assert!(path.starts_with("icons/"), "{path}");
        let is_default = gpui_kit::assets::Assets
            .load(&path)
            .ok()
            .flatten()
            .is_some();
        assert!(!is_default, "{path} is embedded by gpui-kit anyway");
        assert!(UiAssets.load(&path).unwrap().is_some(), "{path}");
    }
    // What the components of gpui-kit draw.
    let chevron = gpui_kit::assets::IconName::ChevronDown.path();
    assert!(UiAssets.load(&chevron).unwrap().is_some());
}

/// Every kind of the marks of the lines (`languages.line-mark-kind`). A new kind breaks the build of
/// `line_mark` first, then the guard: both have to name it.
const MARKS: [LineMarkKind; 4] = [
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

/// The pixels of a picture as a renderer of GPUI draws it, and how many of them are drawn.
fn drawn(renderer: &SvgRenderer, picture: &Picture) -> (Vec<bool>, usize) {
    let bytes = UiAssets.load(&picture.path).unwrap();
    let bytes = bytes.unwrap_or_else(|| panic!("nothing at {}", picture.path));
    let image = renderer
        .render_single_frame(&bytes, 1.0)
        .unwrap_or_else(|error| panic!("{} is not a picture: {error}", picture.path));
    let pixels = image.as_bytes(0).unwrap();
    let (pixels, _) = pixels.as_chunks::<4>();
    let drawn: Vec<bool> = pixels.iter().map(|pixel| pixel[3] > 0).collect();
    let count = drawn.iter().filter(|is| **is).count();
    (drawn, count)
}

/// NAV-8, UI-5: each mark before the line numbers has a picture of its own, seen in both themes on the
/// backgrounds the editor has, and two marks differ in their drawing, not only in their color: the arrow
/// tells the direction, the form tells an interface or what is abstract from a class.
#[gpui_kit::test]
fn ui5_nav8_every_mark_of_a_line_has_a_picture_in_both_themes(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let renderer = SvgRenderer::new(Arc::new(UiAssets));
    let mut pictures = Vec::new();
    for kind in MARKS {
        let picture = line_mark(kind);
        assert!(
            OWN.iter().any(|(path, _)| *path == picture.path.as_ref()),
            "{kind:?}: {} is not a picture of our own",
            picture.path
        );
        let (pixels, count) = drawn(&renderer, &picture);
        let all = pixels.len();
        assert!(
            count * 20 > all && count * 2 < all,
            "{kind:?}: {count} of {all} pixels are drawn in {}",
            picture.path
        );
        pictures.push((kind, picture, pixels));
    }
    for (index, (kind, _, pixels)) in pictures.iter().enumerate() {
        for (other, _, other_pixels) in &pictures[index + 1..] {
            let differ = pixels
                .iter()
                .zip(other_pixels)
                .filter(|(one, two)| one != two)
                .count();
            assert!(
                differ * 20 > pixels.len(),
                "{kind:?} and {other:?} differ in {differ} pixels of {}",
                pixels.len()
            );
        }
    }
    for (mode, is_dark) in [(ThemeMode::Light, false), (ThemeMode::Dark, true)] {
        let backgrounds = backgrounds(mode, cx);
        for (kind, picture, _) in &pictures {
            let color = picture.tone.color(is_dark);
            for background in &backgrounds {
                let ratio = contrast(color, *background);
                assert!(
                    ratio >= 3.0,
                    "{kind:?} in the {mode:?} theme: {ratio:.2} against {background:?}"
                );
            }
        }
    }
}
