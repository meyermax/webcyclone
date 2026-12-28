//! The pictures of the icons (UI-5, UI-18, docs/decisions/0143): the rules of `main` (`crates/ui/src/icons/tests.rs`
//! there), and that Rune can draw each picture the product carries.

use webcyclone_core::api::{
    diagnostics::Severity,
    icons::{ActionIcon, Icon},
    languages::{LineMarkKind, SymbolKind},
};

use super::*;
use crate::look::{ICON_SIZE, STRIPE_ICON};

/// The names and the extensions the pictures of the types of files are chosen by, and the picture each gets.
const FILES: [(&str, &str); 12] = [
    ("main.ts", "fileTypes/typeScript"),
    ("App.tsx", "file-tsx"),
    ("index.mjs", "fileTypes/javaScript"),
    ("View.jsx", "file-jsx"),
    ("package.json", "fileTypes/json"),
    ("site.css", "fileTypes/css"),
    ("theme.scss", "file-scss"),
    ("README.md", "fileTypes/markdown"),
    (".gitignore", "fileTypes/ignored"),
    (".env.local", "fileTypes/config"),
    ("src/deep/logo.svg", "fileTypes/image"),
    ("Makefile", "fileTypes/anyType"),
];

/// A name of each type of a file the reference draws.
const EVERY_TYPE: [&str; 16] = [
    "a.zip",
    ".npmrc",
    "a.csv",
    ".editorconfig",
    "a.woff2",
    "a.html",
    "a.properties",
    "a.js.map",
    "a.sql",
    "a.txt",
    "a.toml",
    "a.xml",
    "a.yaml",
    "a.patch",
    "a.sh",
    "a.png",
];

fn file_path(expected: &str) -> String {
    if expected.starts_with("file-") {
        format!("webcyclone/icons/{expected}.svg")
    } else {
        format!("{REFERENCE_PREFIX}platform/icons/src/expui/{expected}.svg")
    }
}

/// Every icon of the contract a plugin can name, but the types of files, which [`FILES`] stand for.
fn every_icon() -> Vec<Icon> {
    use ActionIcon::*;
    let mut icons = vec![Icon::Directory];
    icons.extend(FILES.iter().map(|(name, _)| Icon::File((*name).into())));
    icons.extend(
        [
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
        ]
        .map(Icon::Symbol),
    );
    icons.extend(
        [
            Severity::Error,
            Severity::Warning,
            Severity::Information,
            Severity::Hint,
        ]
        .map(Icon::Severity),
    );
    icons.extend(
        [
            Project,
            Structure,
            Problems,
            Find,
            Search,
            Settings,
            Refresh,
            ExpandAll,
            CollapseAll,
            Previous,
            Next,
            Close,
            Run,
            Stop,
            Branch,
            Tag,
            Stash,
            Package,
            Script,
            Terminal,
            Commit,
            History,
            Plugin,
            Sleeping,
            Disabled,
            Locked,
            Draft,
            Frozen,
            Add,
            Locate,
        ]
        .map(Icon::Action),
    );
    icons
}

/// PL-9, UI-18 (docs/decisions/0216): what the core takes for a picture of shapes and Rune does not draw is said with words
/// when the plugin is registered; the pictures of the examples are drawn.
#[test]
fn s7_pl9_a_picture_that_cannot_be_drawn_says_why() {
    let svg = |attributes: &str, inside: &str| format!("<svg {attributes}>{inside}</svg>");
    let shape = "<path d=\"M1 1H9V9Z\"/>";
    let size = "viewBox=\"0 0 16 16\"";
    let deep = format!("{}{shape}{}", "<g>".repeat(20), "</g>".repeat(20));
    let fine = [
        svg(size, shape),
        include_str!("../../../../plugins/examples/acme.headings/icons/headings.svg").to_owned(),
    ];
    let bad = [
        "<svg/>".to_owned(),
        svg("viewBox=\"0 0 100000 100000\"", shape),
        svg("viewBox=\"0 0 0.5 0.5\"", shape),
        svg(size, &shape.repeat(65)),
        svg(size, &deep),
        svg(
            size,
            "<path d=\"M1 1H9\" stroke=\"#fff\" stroke-width=\"300\"/>",
        ),
        svg(size, "<path d=\"M1 1H9\" d=\"M1 1H9\"/>"),
    ];
    for text in &fine {
        assert_eq!(webcyclone_core::pictures::check_picture(text), Ok(()));
        assert_eq!(can_be_drawn(text), Ok(()), "{text}");
    }
    for text in &bad {
        let of_shapes = webcyclone_core::pictures::check_picture(text);
        assert_eq!(of_shapes, Ok(()), "the core lets it in: {text}");
        let why = can_be_drawn(text).expect_err(text);
        assert!(!why.is_empty() && why.len() < 200, "{why}");
    }
}

/// UI-5, UI-18, RU-3: whatever a plugin names, the interface has a picture for it, among the ones it carries, and Rune
/// reads its square: every picture the product carries is drawn for some icon, and keeps the first line of its file —
/// its owner and its license — the reference has.
#[test]
fn ru3_ui18_every_icon_of_the_contract_has_a_picture_rune_draws() {
    let mut drawn = std::collections::BTreeSet::new();
    let mut pictures: Vec<Picture> = every_icon().iter().map(picture).collect();
    pictures.extend(EVERY_TYPE.iter().map(|name| file_picture(name)));
    pictures.extend([
        chevron(true),
        chevron(false),
        hide(),
        project_arrow(),
        branch(),
        close(),
        bell(),
        step_over(),
        step_into(),
        step_out(),
        resume(),
        pause(),
        mute_breakpoints(),
    ]);
    pictures.extend(
        [
            LineMarkKind::Implemented,
            LineMarkKind::Implements,
            LineMarkKind::Overridden,
            LineMarkKind::Overrides,
        ]
        .map(line_mark),
    );
    for picture in &pictures {
        for path in picture.paths() {
            let icon = loaded(path).unwrap_or_else(|| panic!("{path} is not carried"));
            let view = rune::Icon::svg("probe", "").view_box();
            assert!(view.is_none(), "an empty body has no square");
            assert!(
                icon.body().starts_with("<svg") && icon.body().contains("viewBox"),
                "{path}: Rune reads a body with the square of the picture"
            );
            drawn.insert(path);
        }
    }
    for (path, text) in REFERENCE {
        assert!(drawn.contains(path), "{path} is carried but not drawn");
        assert!(
            text.starts_with("<!-- Copyright 2000-20"),
            "{path} keeps the first line of the reference"
        );
    }
}

/// The light and the dark shade of a tone are not the same: each is made for its background.
#[test]
fn ru3_ui5_a_tone_has_a_shade_for_each_theme() {
    let luminance = |color: rune::Color| 0.2126 * color.r + 0.7152 * color.g + 0.0722 * color.b;
    for tone in Tone::ALL {
        let (light, dark) = (tone.color(false), tone.color(true));
        assert!(luminance(light) < luminance(dark), "{tone:?}");
    }
}

/// UI-18: the name of a file and then its extension decide its picture, as the reference draws the type; a type of a
/// file has its own colors.
#[test]
fn ru3_ui18_the_type_of_a_file_decides_its_picture() {
    for (name, expected) in FILES {
        let picture = file_picture(name);
        assert_eq!(picture.path, file_path(expected), "{name}");
        assert_eq!(picture.tone(), None, "{name}");
    }
    assert_eq!(picture(&Icon::File("a.ts".into())), file_picture("a.ts"));
}

/// UI-18: a picture of its own colors is drawn in the dark theme with the one made for it; only CSS has none.
#[test]
fn ru3_ui18_a_picture_of_its_own_colors_has_the_one_of_the_dark_theme() {
    let mut without = Vec::new();
    for picture in every_icon().iter().map(picture) {
        let Paint::Colors { dark } = &picture.paint else {
            continue;
        };
        let light = picture.path_for(false, ICON_SIZE);
        assert_eq!(light, picture.path);
        match dark {
            Some(dark) => {
                assert_eq!(picture.path_for(true, ICON_SIZE), *dark);
                assert_eq!(*dark, light.replace(".svg", "_dark.svg"));
            }
            None => without.push(light),
        }
    }
    without.dedup();
    let css = format!("{REFERENCE_PREFIX}platform/icons/src/expui/fileTypes/css.svg");
    assert_eq!(without, [css.as_str()]);
}

/// UI-14, UI-18: a button of a stripe draws the picture of its window made for 20 points; a row the one of 16.
#[test]
fn ru3_ui18_a_window_on_a_stripe_has_the_picture_made_for_its_size() {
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
        let large = picture.large.expect("a picture made for 20 points");
        assert!(large.ends_with("@20x20.svg"), "{window:?}: {large}");
        assert_eq!(picture.path, large.replace("@20x20", ""), "{window:?}");
        assert_eq!(picture.tone(), Some(Tone::Plain), "{window:?}: a mask");
        for dark in [false, true] {
            assert_eq!(picture.path_for(dark, STRIPE_ICON), large, "{window:?}");
            assert_eq!(
                picture.path_for(dark, ICON_SIZE),
                picture.path,
                "{window:?}"
            );
        }
    }
}

/// RU-3, UI-11: a mask takes the color it is given — the foreground of the accent on the button with the focus — and
/// its tone otherwise; a picture of its own colors keeps them.
#[test]
fn ru3_ui11_a_mask_is_drawn_in_the_color_it_is_given() {
    let mut rt = rune::Runtime::new(
        (),
        |_: &(), _: &mut rune::Cx<()>| {
            rune::row()
                .child(
                    picture(&Icon::Action(ActionIcon::Project))
                        .element(true, STRIPE_ICON, Some(rune::Color::WHITE))
                        .key("given"),
                )
                .child(
                    picture(&Icon::Action(ActionIcon::Project))
                        .element(false, ICON_SIZE, None)
                        .key("tone"),
                )
                .child(element(&Icon::Directory, false, ICON_SIZE).key("own"))
        },
        (200., 100.),
        rune::Env::new(false, 2.),
    );
    rt.frame(0.);
    let elements = rt.elements();
    let color = |key: &str| {
        let element = elements
            .iter()
            .find(|element| element.key.as_deref() == Some(key))
            .unwrap_or_else(|| panic!("no {key}"));
        (element.text_color, element.rect[2])
    };
    assert_eq!(color("given"), (Some(rune::Color::WHITE), STRIPE_ICON));
    assert_eq!(color("tone"), (Some(Tone::Plain.color(false)), ICON_SIZE));
    assert_ne!(color("own").0, Some(Tone::Plain.color(false)));
}

/// RN-12: several runs that start together are told from the folders that runs lie in.
#[test]
fn r3_rn12_a_compound_has_a_picture_of_its_own() {
    let compound = picture(&Icon::File(OF_A_COMPOUND.into()));
    assert_eq!(compound.path_for(true, 16.), COMPOUND);
    assert_eq!(compound.path_for(false, 16.), COMPOUND);
    assert_ne!(compound, picture(&Icon::Directory));
}

/// U12: the bell is a drawing of our own for both sizes, and Rune draws it.
#[test]
fn u12_the_bell_has_a_picture_for_the_stripe() {
    let bell = bell();
    assert_eq!(bell.path_for(false, ICON_SIZE), BELL);
    assert_eq!(bell.path_for(false, STRIPE_ICON), BELL_BIG);
    assert!(
        OWN.iter()
            .filter(|(path, _)| [BELL, BELL_BIG].contains(path))
            .count()
            == 2
    );
}

/// R27, R31: the files of requests and of images have drawings of our own, each for both themes, and Rune draws them.
#[test]
fn r27_r31_requests_and_images_have_pictures_of_their_own() {
    for (names, light, dark) in [
        (["api.http", "src/API.REST"], HTTP, HTTP_DARK),
        (
            ["Dockerfile", "a/Containerfile"],
            DOCKERFILE,
            DOCKERFILE_DARK,
        ),
        (
            ["Dockerfile.dev", "web.dockerfile"],
            DOCKERFILE,
            DOCKERFILE_DARK,
        ),
    ] {
        for name in names {
            let picture = file_picture(name);
            assert_eq!(picture.path_for(false, ICON_SIZE), light, "{name}");
            assert_eq!(picture.path_for(true, ICON_SIZE), dark, "{name}");
        }
        assert!([light, dark].iter().all(|path| loaded(path).is_some()));
    }
    assert_eq!(file_picture("dockerfiles.md"), file_picture("a.md"));
}

/// UI-18, PL-9: a picture of a plugin is found by the plugin and its path, is made for Rune once, and is another one when
/// the plugin was loaded again with another file.
#[test]
fn s7_ui18_a_picture_belongs_to_its_plugin_and_is_made_once() {
    let registry = Registry::new();
    let bring = |plugin: &str, shape: &str| {
        let text = format!("<svg viewBox=\"0 0 16 16\"><path d=\"{shape}\"/></svg>");
        let files = [("icons/a.svg".to_owned(), text.into_bytes().into())];
        registry.set_pictures(plugin, files.into());
    };
    bring("acme.one", "M1 1H9V9Z");
    bring("acme.other", "M2 2H8V8Z");
    let icon = Icon::Picture("icons/a.svg".into());
    let drawn = |plugin: &str| match of_plugin(&registry, plugin, &icon) {
        Shown::Picture(drawn) => drawn,
        Shown::Icon(icon) => panic!("{plugin}: {icon:?}"),
    };
    let (one, other) = (drawn("acme.one"), drawn("acme.other"));
    assert!(one.body().contains("M1") && other.body().contains("M2"));
    // Rune keeps what it has drawn by this id: a new one in each frame would draw it each time.
    assert_eq!(drawn("acme.one").id(), one.id());

    bring("acme.one", "M3 3H7V7Z");
    assert!(drawn("acme.one").body().contains("M3"));
    assert_eq!(drawn("acme.other").id(), other.id());

    // Nobody else has it: neither a plugin without pictures nor the program.
    assert_eq!(
        of_plugin(&registry, "acme.none", &icon),
        Shown::Icon(icon.clone())
    );
    assert_eq!(picture(&icon), action_picture(ActionIcon::Plugin));
    let folder = of_plugin(&registry, "acme.one", &Icon::Directory);
    assert_eq!(folder, Shown::Icon(Icon::Directory));
}
