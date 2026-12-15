// Explicit imports: a glob of `gpui_kit` would shadow Rust's `#[test]`.
use std::{collections::BTreeSet, sync::Arc};

use gpui_kit::{
    AssetSource as _, Hsla, Rgba, SharedString, SvgRenderer, TestAppContext,
    component::{ActiveTheme as _, Theme, ThemeMode},
};
use webcyclone_core::api::icons::{ActionIcon, Icon};

use super::{
    LARGE, OWN, Paint, REFERENCE, REFERENCE_PREFIX, Tone, UiAssets, file_picture, line_mark,
    picture,
    seen::{self, MARKS, luminance, pixels},
};
use crate::look::{ICON_SIZE, STRIPE_ICON};

/// Every icon of the contract, with the files of the table below.
fn every_icon() -> Vec<Icon> {
    let mut icons = seen::every_icon();
    icons.extend(FILES.iter().map(|(name, _)| Icon::File((*name).into())));
    icons
}

/// The types of files and the picture each one has: of the platform of the reference
/// (`platform/icons/src/expui/fileTypes`), or of our own (`icons/`).
const FILES: [(&str, &str); 44] = [
    ("src/main.ts", "fileTypes/typeScript"),
    ("types.d.ts", "fileTypes/typeScript"),
    ("lib.mts", "fileTypes/typeScript"),
    ("view.tsx", "icons/file-tsx"),
    ("index.js", "fileTypes/javaScript"),
    ("module.mjs", "fileTypes/javaScript"),
    ("App.JSX", "icons/file-jsx"),
    ("package.json", "fileTypes/json"),
    ("tsconfig.jsonc", "fileTypes/json"),
    ("site.css", "fileTypes/css"),
    ("theme.scss", "icons/file-scss"),
    ("index.html", "fileTypes/html"),
    ("README.md", "fileTypes/markdown"),
    ("ci.yml", "fileTypes/yaml"),
    ("pnpm-lock.yaml", "fileTypes/yaml"),
    ("netlify.toml", "fileTypes/toml"),
    ("pom.xml", "fileTypes/xml"),
    ("logo.svg", "fileTypes/image"),
    ("photo.JPEG", "fileTypes/image"),
    ("notes.txt", "fileTypes/text"),
    ("yarn.lock", "fileTypes/text"),
    ("build.sh", "fileTypes/shell"),
    ("schema.sql", "fileTypes/sql"),
    ("data.csv", "fileTypes/csv"),
    ("index.js.map", "fileTypes/sourceMap"),
    ("archive.tar.gz", "fileTypes/archive"),
    ("Inter.woff2", "fileTypes/font"),
    ("fix.patch", "fileTypes/patch"),
    ("app.properties", "fileTypes/properties"),
    (".gitignore", "fileTypes/ignored"),
    ("web/.npmignore", "fileTypes/ignored"),
    (".editorconfig", "fileTypes/editorConfig"),
    (".npmrc", "fileTypes/config"),
    (".nvmrc", "fileTypes/config"),
    (".prettierrc", "fileTypes/config"),
    (".env", "fileTypes/config"),
    (".env.local", "fileTypes/config"),
    ("setup.cfg", "fileTypes/config"),
    (".prettierrc.json", "fileTypes/json"),
    ("Makefile", "fileTypes/anyType"),
    ("LICENSE", "fileTypes/anyType"),
    ("dir.ts/notes", "fileTypes/anyType"),
    ("C:\\work\\a.json", "fileTypes/json"),
    ("", "fileTypes/anyType"),
];

/// The path a picture of the table above is served at.
fn file_path(expected: &str) -> String {
    match expected.strip_prefix("icons/") {
        Some(own) => format!("webcyclone/icons/{own}.svg"),
        None => format!("{REFERENCE_PREFIX}platform/icons/src/expui/{expected}.svg"),
    }
}

/// `color` as it is seen over `behind`.
fn over(color: Hsla, behind: Hsla) -> Hsla {
    let (front, behind) = (Rgba::from(color), Rgba::from(behind));
    let mix = |front: f32, behind: f32| front * color.a + behind * (1. - color.a);
    Hsla::from(Rgba {
        r: mix(front.r, behind.r),
        g: mix(front.g, behind.g),
        b: mix(front.b, behind.b),
        a: 1.,
    })
}

/// The backgrounds of gpui-kit an icon is drawn on: the window, a tool window, a tab bar, the status bar, the plate of
/// a selected row and of the row under the pointer; one that is not opaque over a tool window.
fn backgrounds(mode: ThemeMode, cx: &mut TestAppContext) -> Vec<(&'static str, Hsla)> {
    cx.update(|cx| {
        Theme::change(mode, None, cx);
        let theme = cx.theme();
        assert_eq!(theme.is_dark(), mode.is_dark());
        let backgrounds = [
            ("the window", theme.background),
            ("a tool window", theme.sidebar),
            ("a bar of tabs", theme.tab_bar),
            ("an active tab", theme.tab_active),
            ("a selected row", theme.list_active),
            ("the row under the pointer", theme.list_hover),
            ("secondary", theme.secondary),
        ];
        let sidebar = over(theme.sidebar, theme.background);
        let backgrounds = backgrounds.map(|(name, color)| (name, over(color, sidebar)));
        backgrounds.to_vec()
    })
}

/// UI-5, UI-18: whatever a plugin names, the interface has a picture for it, and it is seen in both themes on every
/// background a row or a button has, the plate of a selected row too: a picture of one color in its tone, at 3:1; a
/// picture of its own colors, the one made for the theme, a tenth of it at 3:1 at least (the letters of a type of a
/// file on its square, the outline of a folder).
#[gpui_kit::test]
fn ui5_ui18_every_icon_of_the_contract_has_a_picture_in_both_themes(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let renderer = SvgRenderer::new(Arc::new(UiAssets));
    let icons = every_icon();
    assert!(
        icons.len() >= FILES.len() + 1 + 17 + 4 + 30,
        "{}",
        icons.len()
    );
    for icon in &icons {
        for path in picture(icon).paths() {
            let pixels = pixels(&renderer, &path).unwrap();
            let drawn = pixels.iter().filter(|pixel| pixel[3] > 0).count();
            let all = pixels.len();
            assert!(
                drawn * 20 > all && drawn * 10 < all * 9,
                "{icon:?}: {drawn} of {all} pixels are drawn in {path}"
            );
        }
    }
    for (mode, is_dark) in [(ThemeMode::Light, false), (ThemeMode::Dark, true)] {
        let backgrounds = backgrounds(mode, cx);
        let problems = seen::problems(&backgrounds, is_dark);
        assert!(problems.is_empty(), "{mode:?}: {problems:#?}");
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

/// UI-18: the name of a file and then its extension decide its picture, as the reference draws the type.
#[test]
fn ui5_ui18_the_type_of_a_file_decides_its_picture() {
    for (name, expected) in FILES {
        let picture = file_picture(name);
        assert_eq!(picture.path, file_path(expected), "{name}");
        assert_eq!(
            picture.tone(),
            None,
            "{name}: a type of a file has its own colors"
        );
    }
    assert_eq!(picture(&Icon::File("a.ts".into())), file_picture("a.ts"));
}

/// UI-18: a picture of its own colors is drawn in the dark theme with the one the reference made for it. The reference
/// has one for every picture the interface takes, but CSS, which it draws the same in both.
#[test]
fn ui18_a_picture_of_its_own_colors_has_the_one_of_the_dark_theme() {
    let mut without = Vec::new();
    for picture in seen::every_picture() {
        let Paint::Colors { dark } = &picture.paint else {
            continue;
        };
        let light = picture.path_for(false, ICON_SIZE);
        assert_eq!(light, picture.path);
        assert!(!light.ends_with("_dark.svg"), "{light}");
        match dark {
            Some(dark) => {
                assert_eq!(&picture.path_for(true, ICON_SIZE), dark);
                assert_eq!(dark.as_ref(), light.replace(".svg", "_dark.svg"));
            }
            None => without.push(light),
        }
    }
    without.dedup();
    let css = format!("{REFERENCE_PREFIX}platform/icons/src/expui/fileTypes/css.svg");
    assert_eq!(without, [SharedString::from(css)]);
}

/// UI-14, UI-18: a button of a stripe draws the picture of its window the reference made for 20 pixels; a row draws
/// the one of 16. The sizes are the ones of `look`.
#[test]
fn ui18_a_window_on_a_stripe_has_the_picture_made_for_its_size() {
    let windows = [
        ActionIcon::Project,
        ActionIcon::Structure,
        ActionIcon::Problems,
        ActionIcon::Find,
        ActionIcon::Commit,
        ActionIcon::History,
        ActionIcon::Package,
        ActionIcon::Terminal,
    ];
    for window in windows {
        let picture = picture(&Icon::Action(window));
        let large = picture.large.clone().expect("a picture made for 20 pixels");
        assert!(large.ends_with("@20x20.svg"), "{window:?}: {large}");
        assert_eq!(picture.path, large.replace("@20x20", ""), "{window:?}");
        for is_dark in [false, true] {
            let on_stripe = picture.path_for(is_dark, STRIPE_ICON);
            let expected = if STRIPE_ICON >= LARGE {
                &large
            } else {
                &picture.path
            };
            assert_eq!(&on_stripe, expected, "{window:?}");
            assert_eq!(
                picture.path_for(is_dark, ICON_SIZE),
                picture.path,
                "{window:?}"
            );
        }
    }
}

/// The pictures of Lucide the interface still draws: the reference has nothing for them.
const LUCIDE: [&str; 4] = [
    "icons/moon.svg",
    "icons/power-off.svg",
    "icons/snowflake.svg",
    "icons/loader-circle.svg",
];

/// The pictures of the reference that are changed (`NOTICE`): the fill of the plug is taken away for a mask; the
/// others have a darker step of a color in the light theme, for contrast.
const CHANGED: [&str; 10] = [
    "fileTypes/html.svg",
    "fileTypes/xml.svg",
    "nodes/constant.svg",
    "nodes/field.svg",
    "nodes/parameter.svg",
    "nodes/plugin.svg",
    "nodes/variable.svg",
    "status/error.svg",
    "status/info.svg",
    "status/warning.svg",
];

/// The first line of a picture of the reference: who owns it and its license, as the repository has it.
fn is_header(line: &str) -> bool {
    let Some(rest) = line.strip_prefix("<!-- Copyright 2000-20") else {
        return false;
    };
    let (year, rest) = rest.split_at_checked(2).unwrap_or_default();
    year.chars().all(|c| c.is_ascii_digit())
        && rest
            == " JetBrains s.r.o. and contributors. Use of this source code is governed by the Apache \
                2.0 license. -->"
}

/// UI-18, QA-3: every picture is one of the reference, one of our own or one of the few of Lucide; every picture of
/// the reference the product carries is drawn, keeps the first line of its file — its owner and its license — and
/// says so when it was changed; the files of `assets/icons/reference` are the ones carried. The files of each type
/// `seen` checks draw every picture of a type.
#[test]
fn ui18_qa3_every_picture_is_of_the_reference_or_of_our_own() {
    let mut drawn = BTreeSet::new();
    let mut pictures = seen::every_picture();
    pictures.extend(every_icon().iter().map(picture));
    for picture in &pictures {
        for path in picture.paths() {
            let is_reference = REFERENCE.iter().any(|(served, _)| *served == path.as_ref());
            let is_own = OWN.iter().any(|(served, _)| *served == path.as_ref());
            let is_lucide = LUCIDE.contains(&path.as_ref());
            assert!(
                is_reference || is_own || is_lucide,
                "{path} is neither of the reference, nor of our own, nor one of {LUCIDE:?}"
            );
            drawn.insert(path.to_string());
        }
    }
    let checked: BTreeSet<_> = seen::every_picture()
        .iter()
        .flat_map(|picture| picture.paths())
        .map(|path| path.to_string())
        .collect();
    assert_eq!(checked, drawn, "the pictures `seen` checks");
    let mut changed = Vec::new();
    for (path, bytes) in REFERENCE {
        assert!(path.starts_with(REFERENCE_PREFIX), "{path}");
        assert!(drawn.contains(*path), "{path} is carried but not drawn");
        let text = std::str::from_utf8(bytes).unwrap();
        let mut lines = text.lines();
        let first = lines.next().unwrap_or_default();
        assert!(is_header(first), "{path}: {first}");
        if lines
            .next()
            .is_some_and(|line| line.starts_with("<!-- Changed for WebCyclone: "))
        {
            changed.push(*path);
        }
    }
    let expected = CHANGED.map(|path| format!("{REFERENCE_PREFIX}platform/icons/src/expui/{path}"));
    assert_eq!(changed, expected, "the changed pictures, as NOTICE says");
    // The files in the repository are the ones carried.
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/icons/reference");
    let mut on_disk = Vec::new();
    let mut directories = vec![root.clone()];
    while let Some(directory) = directories.pop() {
        for entry in std::fs::read_dir(&directory).unwrap() {
            let entry = entry.unwrap().path();
            if entry.is_dir() {
                directories.push(entry);
            } else {
                let relative = entry.strip_prefix(&root).unwrap().to_str().unwrap();
                on_disk.push(format!("{REFERENCE_PREFIX}{relative}"));
            }
        }
    }
    on_disk.sort();
    let mut carried: Vec<_> = REFERENCE.iter().map(|(path, _)| path.to_string()).collect();
    carried.sort();
    assert_eq!(on_disk, carried);
}

/// Our own pictures, the ones of the reference and the ones of Lucide we use are served under their paths.
#[test]
fn ui5_the_assets_serve_our_pictures_and_the_icons_of_lucide() {
    for (path, bytes) in OWN.iter().chain(REFERENCE) {
        let loaded = UiAssets.load(path).unwrap().expect(path);
        assert_eq!(&*loaded, *bytes, "{path}");
    }
    let own = UiAssets.list("webcyclone/icons/").unwrap();
    assert_eq!(own.len(), OWN.len());
    let reference = UiAssets.list(REFERENCE_PREFIX).unwrap();
    assert_eq!(reference.len(), REFERENCE.len());
    for path in LUCIDE {
        assert!(UiAssets.load(path).unwrap().is_some(), "{path}");
    }
    // What the components of gpui-kit draw.
    let chevron = gpui_kit::assets::IconName::ChevronDown.path();
    assert!(UiAssets.load(&chevron).unwrap().is_some());
}

/// NAV-8, UI-5, UI-18: each mark before the line numbers is a picture of the reference of its own colors, made for the
/// light and for the dark theme, and two marks differ in their drawing, not only in their color: the arrow tells the
/// direction, the letter an interface (`I`) from a class (`O`). Seen as brightness, the green and the blue of the
/// reference are alike, so what differs is the drawing. That the marks are seen on the editor: the tests of the themes.
#[gpui_kit::test]
fn ui5_nav8_every_mark_of_a_line_has_a_picture_in_both_themes(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let renderer = SvgRenderer::new(Arc::new(UiAssets));
    for is_dark in [false, true] {
        let behind = if is_dark { black() } else { white() };
        let mut pictures = Vec::new();
        for kind in MARKS {
            let picture = line_mark(kind);
            assert!(picture.tone().is_none(), "{kind:?}: of its own colors");
            let paths = picture.paths();
            assert_eq!(paths.len(), 2, "{kind:?}: for the light and the dark theme");
            for path in &paths {
                let is_reference = REFERENCE.iter().any(|(served, _)| *served == path.as_ref());
                assert!(
                    is_reference,
                    "{kind:?}: {path} is not a picture of the reference"
                );
            }
            let path = picture.path_for(is_dark, ICON_SIZE);
            let pixels = pixels(&renderer, &path).unwrap();
            let count = pixels.iter().filter(|pixel| pixel[3] > 0).count();
            assert!(
                count * 20 > pixels.len() && count * 4 < pixels.len() * 3,
                "{kind:?}: {count} of {} pixels are drawn in {path}",
                pixels.len()
            );
            let brightness: Vec<f32> = pixels
                .iter()
                .map(|pixel| seen_luminance(pixel, behind))
                .collect();
            pictures.push((kind, brightness));
        }
        for (index, (kind, one)) in pictures.iter().enumerate() {
            for (other, two) in &pictures[index + 1..] {
                let differ = one
                    .iter()
                    .zip(two)
                    .filter(|(one, two)| (one.max(**two) + 0.05) / (one.min(**two) + 0.05) >= 2.)
                    .count();
                assert!(
                    differ * 33 > one.len(),
                    "dark {is_dark}: {kind:?} and {other:?} differ in the brightness of {differ} pixels of {}",
                    one.len()
                );
            }
        }
    }
}

fn white() -> Hsla {
    Hsla::from(Rgba {
        r: 1.,
        g: 1.,
        b: 1.,
        a: 1.,
    })
}

fn black() -> Hsla {
    Hsla::from(Rgba {
        r: 0.,
        g: 0.,
        b: 0.,
        a: 1.,
    })
}

/// The luminance of a pixel, blue, green, red and alpha, as it is seen over `behind`.
fn seen_luminance(pixel: &[u8; 4], behind: Hsla) -> f32 {
    let channel = |value: u8| f32::from(value) / 255.;
    let color = Hsla::from(Rgba {
        r: channel(pixel[2]),
        g: channel(pixel[1]),
        b: channel(pixel[0]),
        a: channel(pixel[3]),
    });
    luminance(over(color, behind))
}
