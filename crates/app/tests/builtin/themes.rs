//! The built-in plugin `themes`.

use std::{collections::BTreeMap, iter, path::Path};

use gpui_kit::TestAppContext;
use webcyclone_app::register_builtin_plugins;
use webcyclone_core::{
    ExtensionPoint, Registry,
    api::{
        commands::Command,
        themes::{Appearance, Color, ColorRole, Theme},
        values::Value,
    },
};

use crate::{
    host::take,
    support::{Application, application, core, run},
};

const THEMES: [&str; 2] = ["themes.light", "themes.dark"];

/// Every role of the API. A new one does not compile until it is here.
fn roles() -> impl Iterator<Item = ColorRole> {
    use ColorRole::*;
    iter::successors(Some(Background), |role| {
        Some(match role {
            Background => Foreground,
            Foreground => MutedForeground,
            MutedForeground => Border,
            Border => Accent,
            Accent => AccentForeground,
            AccentForeground => FocusBorder,
            FocusBorder => Selection,
            Selection => Caret,
            Caret => Link,
            Link => PanelBackground,
            PanelBackground => PanelForeground,
            PanelForeground => TitleBarBackground,
            TitleBarBackground => StatusBarBackground,
            StatusBarBackground => TabBarBackground,
            TabBarBackground => TabActiveBackground,
            TabActiveBackground => TabActiveForeground,
            TabActiveForeground => RowHoverBackground,
            RowHoverBackground => RowSelectedBackground,
            RowSelectedBackground => PopupBackground,
            PopupBackground => PopupForeground,
            PopupForeground => InputBorder,
            InputBorder => Scrollbar,
            Scrollbar => Error,
            Error => Warning,
            Warning => Success,
            Success => Info,
            Info => MutedBackground,
            MutedBackground => VcsAdded,
            VcsAdded => VcsModified,
            VcsModified => VcsDeleted,
            VcsDeleted => VcsRenamed,
            VcsRenamed => VcsUntracked,
            VcsUntracked => VcsIgnored,
            VcsIgnored => VcsConflicted,
            VcsConflicted => Graph1,
            Graph1 => Graph2,
            Graph2 => Graph3,
            Graph3 => Graph4,
            Graph4 => Graph5,
            Graph5 => Graph6,
            Graph6 => Graph7,
            Graph7 => Graph8,
            Graph8 => TerminalForeground,
            TerminalForeground => TerminalBackground,
            TerminalBackground => TerminalCursor,
            TerminalCursor => TerminalSelection,
            TerminalSelection => AnsiBlack,
            AnsiBlack => AnsiRed,
            AnsiRed => AnsiGreen,
            AnsiGreen => AnsiYellow,
            AnsiYellow => AnsiBlue,
            AnsiBlue => AnsiMagenta,
            AnsiMagenta => AnsiCyan,
            AnsiCyan => AnsiWhite,
            AnsiWhite => AnsiBrightBlack,
            AnsiBrightBlack => AnsiBrightRed,
            AnsiBrightRed => AnsiBrightGreen,
            AnsiBrightGreen => AnsiBrightYellow,
            AnsiBrightYellow => AnsiBrightBlue,
            AnsiBrightBlue => AnsiBrightMagenta,
            AnsiBrightMagenta => AnsiBrightCyan,
            AnsiBrightCyan => AnsiBrightWhite,
            AnsiBrightWhite => return None,
        })
    })
}

fn theme(registry: &Registry, id: &str) -> Theme {
    registry.find::<Theme>(id).unwrap().value.clone()
}

fn colors(theme: &Theme) -> BTreeMap<ColorRole, Color> {
    let colors = theme.colors.iter();
    colors.map(|color| (color.role, color.color)).collect()
}

/// WCAG 2.2, relative luminance.
fn luminance(color: &Color) -> f64 {
    let channel = |value: u8| {
        let value = f64::from(value) / 255.;
        if value <= 0.04045 {
            value / 12.92
        } else {
            ((value + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * channel(color.red) + 0.7152 * channel(color.green) + 0.0722 * channel(color.blue)
}

/// WCAG 2.2, contrast ratio.
fn contrast(a: &Color, b: &Color) -> f64 {
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

#[gpui_kit::test]
fn ui5_there_is_a_light_and_a_dark_theme(cx: &mut TestAppContext) {
    let registry = application(Path::new("/work"), cx).registry;
    let themes = registry.all::<Theme>();
    let themes: Vec<_> = themes
        .iter()
        .map(|entry| {
            let name = registry.text("themes", &entry.value.name_key, "en");
            (entry.value.id.as_str(), entry.value.appearance, name)
        })
        .collect();
    let expected = [
        (THEMES[0], Appearance::Light, "WebCyclone Light".to_owned()),
        (THEMES[1], Appearance::Dark, "WebCyclone Dark".to_owned()),
    ];
    assert_eq!(themes, expected);

    let points = registry.contributions("themes").into_iter();
    let points: Vec<_> = points.map(|(_, point)| point).collect();
    use ExtensionPoint::{Commands, KeyBindings, Themes};
    assert_eq!(points, [Themes, Themes, Commands, KeyBindings]);
}

#[gpui_kit::test]
fn ui5_a_theme_has_one_opaque_color_for_each_role(cx: &mut TestAppContext) {
    let registry = application(Path::new("/work"), cx).registry;
    let roles: Vec<_> = roles().collect();
    assert_eq!(roles.len(), 63);
    for id in THEMES {
        let theme = theme(&registry, id);
        let mut set: Vec<_> = theme.colors.iter().map(|color| color.role).collect();
        set.sort();
        assert_eq!(set, roles, "{id}");
        for color in &theme.colors {
            assert_eq!(color.color.alpha, 0xff, "{id} {:?}", color.role);
        }
    }
}

#[gpui_kit::test]
fn ui5_the_appearance_is_what_the_colors_are(cx: &mut TestAppContext) {
    use ColorRole::*;
    let registry = application(Path::new("/work"), cx).registry;
    for id in THEMES {
        let theme = theme(&registry, id);
        let colors = colors(&theme);
        for (text, background) in [
            (Foreground, Background),
            (PanelForeground, PanelBackground),
            (PopupForeground, PopupBackground),
        ] {
            let dark = luminance(&colors[&text]) > luminance(&colors[&background]);
            assert_eq!(dark, theme.appearance == Appearance::Dark, "{id} {text:?}");
        }
    }
}

/// Text can be read: WCAG 2.2 AA, 4.5 for text and 3 for what is not text.
#[gpui_kit::test]
fn ui5_text_stands_out_from_what_is_behind_it(cx: &mut TestAppContext) {
    let registry = application(Path::new("/work"), cx).registry;
    let mut problems = Vec::new();
    for id in THEMES {
        let theme = theme(&registry, id);
        problems.extend(contrast_problems(id, theme.appearance, &colors(&theme)));
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

/// What [`ui5_text_stands_out_from_what_is_behind_it`] finds in the colors of a theme.
fn contrast_problems(
    id: &str,
    appearance: Appearance,
    colors: &BTreeMap<ColorRole, Color>,
) -> Vec<String> {
    use ColorRole::*;
    const TEXT: f64 = 4.5;
    const NOT_TEXT: f64 = 3.;
    let places = [Background, PanelBackground, PopupBackground];
    let bars = [TitleBarBackground, StatusBarBackground, TabBarBackground];
    let rows = [RowHoverBackground, RowSelectedBackground];
    let vcs = [
        VcsAdded,
        VcsModified,
        VcsDeleted,
        VcsRenamed,
        VcsUntracked,
        VcsIgnored,
        VcsConflicted,
    ];
    let graph = [
        Graph1, Graph2, Graph3, Graph4, Graph5, Graph6, Graph7, Graph8,
    ];
    let on = |roles: &[ColorRole], behind: &[&[ColorRole]], ratio: f64| {
        let behind = behind.concat();
        let pairs = roles.iter().flat_map(|role| {
            let pairs = behind.iter().map(|behind| (*role, *behind, ratio));
            pairs.collect::<Vec<_>>()
        });
        pairs.collect::<Vec<_>>()
    };
    let pairs = [
        on(&[Foreground], &[&[Background, Selection], &bars], TEXT),
        on(&[PanelForeground], &[&[PanelBackground], &rows], TEXT),
        on(&[PopupForeground], &[&[PopupBackground], &rows], TEXT),
        on(&[TabActiveForeground], &[&[TabActiveBackground]], TEXT),
        on(&[AccentForeground], &[&[Accent]], TEXT),
        on(&[MutedForeground], &[&places, &bars, &rows], TEXT),
        on(&[Link], &[&places], TEXT),
        on(&[Error, Warning, Success, Info], &[&places, &bars], TEXT),
        on(&[Accent, FocusBorder, Caret], &[&places], NOT_TEXT),
        // The folded lines of a difference.
        on(&[Foreground, MutedForeground], &[&[MutedBackground]], TEXT),
        // The names of files in the tree and on the tabs (GIT-1).
        on(
            &vcs,
            &[
                &[PanelBackground, TabBarBackground, TabActiveBackground],
                &rows,
            ],
            TEXT,
        ),
        // The lines of the graph of the log in the window Git (GIT-6).
        on(&graph, &[&[PanelBackground], &rows], NOT_TEXT),
        // The terminal (RUN-1).
        on(
            &[TerminalForeground],
            &[&[TerminalBackground, TerminalSelection]],
            TEXT,
        ),
        on(&[TerminalCursor], &[&[TerminalBackground]], NOT_TEXT),
    ];
    // Text of programs in the terminal. In a light theme white stands for the background, in a dark one
    // black: a program that prints in them is unreadable in every terminal of the kind. Bright black is
    // what programs dim.
    let ansi_text = |appearance| {
        let mut text = vec![
            AnsiRed,
            AnsiGreen,
            AnsiYellow,
            AnsiBlue,
            AnsiMagenta,
            AnsiCyan,
            AnsiBrightRed,
            AnsiBrightGreen,
            AnsiBrightYellow,
            AnsiBrightBlue,
            AnsiBrightMagenta,
            AnsiBrightCyan,
        ];
        text.extend(match appearance {
            Appearance::Light => [AnsiBlack],
            Appearance::Dark => [AnsiWhite],
        });
        if appearance == Appearance::Dark {
            text.push(AnsiBrightWhite);
        }
        let mut pairs = on(&text, &[&[TerminalBackground]], TEXT);
        pairs.extend(on(&[AnsiBrightBlack], &[&[TerminalBackground]], NOT_TEXT));
        pairs
    };

    let mut problems = Vec::new();
    let mut pairs = pairs.concat();
    pairs.extend(ansi_text(appearance));
    for (front, behind, required) in pairs {
        let ratio = contrast(&colors[&front], &colors[&behind]);
        if ratio < required {
            problems.push(format!(
                "{id}: {front:?} on {behind:?}: {ratio:.2} instead of {required}"
            ));
        }
    }
    problems
}

/// `front` with `alpha` over the opaque `behind`, as a color of gpui-kit with an opacity is drawn.
fn over(front: &Color, alpha: f64, behind: &Color) -> Color {
    let mix = |front: u8, behind: u8| {
        let mixed = alpha * f64::from(front) + (1. - alpha) * f64::from(behind);
        mixed.round().clamp(0., 255.) as u8
    };
    Color {
        red: mix(front.red, behind.red),
        green: mix(front.green, behind.green),
        blue: mix(front.blue, behind.blue),
        alpha: 0xff,
    }
}

/// GIT-3, UI-5: the difference of gpui-kit (`third_party/gpui-component/src/diff`) in the colors of the
/// themes of the product: an added line on `success` at 0.12 over the background, a removed one on `error`,
/// the words that changed at 0.3 over that, the folded lines on `muted-background` at 0.35; the code is
/// `foreground`, the numbers of the lines and the folds `muted-foreground` (WCAG 2.2 AA, 4.5).
#[gpui_kit::test]
fn git3_ui5_the_lines_of_a_difference_can_be_read_in_both_themes(cx: &mut TestAppContext) {
    let registry = application(Path::new("/work"), cx).registry;
    let mut problems = Vec::new();
    for id in THEMES {
        problems.extend(difference_problems(id, &colors(&theme(&registry, id))));
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

/// What [`git3_ui5_the_lines_of_a_difference_can_be_read_in_both_themes`] finds in the colors of a theme.
fn difference_problems(id: &str, colors: &BTreeMap<ColorRole, Color>) -> Vec<String> {
    use ColorRole::*;
    let mut problems = Vec::new();
    let background = &colors[&Background];
    let mut behind = Vec::new();
    for status in [Success, Error] {
        let line = over(&colors[&status], 0.12, background);
        let word = over(&colors[&status], 0.3, &line);
        behind.push((
            format!("a line on {status:?}"),
            line,
            [Foreground, MutedForeground],
        ));
        behind.push((
            format!("a word on {status:?}"),
            word,
            [Foreground, Foreground],
        ));
    }
    let fold = over(&colors[&MutedBackground], 0.35, background);
    behind.push(("a fold".to_owned(), fold, [Foreground, MutedForeground]));
    for (what, behind, texts) in behind {
        for text in texts {
            let ratio = contrast(&colors[&text], &behind);
            if ratio < 4.5 {
                problems.push(format!("{id}: {text:?} on {what}: {ratio:.2}"));
            }
        }
    }
    problems
}

/// UI-11: the button of the tool window with the focus has the accent of the theme on the column of buttons, whose
/// background is the one of the bars of tabs, and its icon the foreground of the accent: in both themes the button
/// stands out of the column and the icon of the button, 3 to 1 as what is not text (WCAG 2.2, 1.4.11).
#[gpui_kit::test]
fn ui11_the_button_with_the_focus_stands_out_in_both_themes(cx: &mut TestAppContext) {
    use ColorRole::*;
    const NOT_TEXT: f64 = 3.;
    let registry = application(Path::new("/work"), cx).registry;
    for id in THEMES {
        let colors = colors(&theme(&registry, id));
        for (front, behind) in [(Accent, TabBarBackground), (AccentForeground, Accent)] {
            let ratio = contrast(&colors[&front], &colors[&behind]);
            assert!(
                ratio >= NOT_TEXT,
                "{id}: {front:?} on {behind:?}: {ratio:.2}"
            );
        }
    }
}

/// UI-14, in both themes: the button of a window shown without the focus — the color of a selected row — stands out
/// of the column of buttons and differs from the one with the focus; a selected row stands out of the window; a
/// selected row of a window without the focus — that color at `look::WITHOUT_FOCUS` over the window — differs from
/// the row under the pointer and keeps its text readable.
#[gpui_kit::test]
fn ui14_the_shown_button_and_the_selected_rows_stand_out_in_both_themes(cx: &mut TestAppContext) {
    use ColorRole::*;
    const STANDS_OUT: f64 = 1.2;
    let registry = application(Path::new("/work"), cx).registry;
    for id in THEMES {
        let colors = colors(&theme(&registry, id));
        let selected = colors[&RowSelectedBackground];
        let panel = colors[&PanelBackground];
        let muted = over(
            &selected,
            f64::from(webcyclone_ui::look::WITHOUT_FOCUS),
            &panel,
        );
        let checks = [
            (
                "the shown button on the column",
                contrast(&selected, &colors[&TabBarBackground]),
                STANDS_OUT,
            ),
            (
                "the button with the focus and a shown one",
                contrast(&colors[&Accent], &selected),
                2.,
            ),
            (
                "a selected row in the window",
                contrast(&selected, &panel),
                STANDS_OUT,
            ),
            (
                "the text on a selected row without the focus",
                contrast(&colors[&PanelForeground], &muted),
                4.5,
            ),
        ];
        for (what, ratio, required) in checks {
            assert!(
                ratio >= required,
                "{id}: {what}: {ratio:.2} instead of {required}"
            );
        }
        assert_ne!(
            muted, colors[&RowHoverBackground],
            "{id}: without the focus, under the pointer"
        );
    }
}

/// The color of the API as gpui-kit has it.
fn hsla(color: &Color) -> gpui_kit::Hsla {
    let rgb = u32::from(color.red) << 16 | u32::from(color.green) << 8 | u32::from(color.blue);
    gpui_kit::rgb(rgb).into()
}

/// The color in CIE L*a*b* (D65), from sRGB.
fn lab(color: &Color) -> [f64; 3] {
    let channel = |value: u8| {
        let value = f64::from(value) / 255.;
        if value <= 0.04045 {
            value / 12.92
        } else {
            ((value + 0.055) / 1.055).powf(2.4)
        }
    };
    let (r, g, b) = (
        channel(color.red),
        channel(color.green),
        channel(color.blue),
    );
    let x = (0.4124 * r + 0.3576 * g + 0.1805 * b) / 0.950_47;
    let y = 0.2126 * r + 0.7152 * g + 0.0722 * b;
    let z = (0.0193 * r + 0.1192 * g + 0.9505 * b) / 1.088_83;
    let f = |t: f64| {
        if t > 0.008_856 {
            t.cbrt()
        } else {
            7.787 * t + 16. / 116.
        }
    };
    let (x, y, z) = (f(x), f(y), f(z));
    [116. * y - 16., 500. * (x - y), 200. * (y - z)]
}

/// How far apart two colors are seen, hue too: ΔE of CIE 1976 (2.3 is the least difference that is seen).
fn delta_e(a: &Color, b: &Color) -> f64 {
    let (a, b) = (lab(a), lab(b));
    a.iter()
        .zip(b)
        .map(|(a, b)| (a - b).powi(2))
        .sum::<f64>()
        .sqrt()
}

/// UI-18, UI-19, in both themes: every picture of the interface is seen on every background a row and a button have —
/// the window, a tool window, the bars, the plate of a selected row with the focus and without, the plate of the row
/// under the pointer and the background of a row outside of the project (`webcyclone_ui::icons::seen`); that
/// background is seen apart from the tool window and from the three plates that are drawn over it — by its hue, as the
/// one of the reference, so ΔE of CIE 1976 —, and the text of a row, an ignored one too, stays readable on it.
#[gpui_kit::test]
fn ui18_ui19_the_icons_and_the_rows_outside_of_the_project_are_seen_in_both_themes(
    cx: &mut TestAppContext,
) {
    use ColorRole::*;
    let registry = application(Path::new("/work"), cx).registry;
    for (id, is_dark) in [("themes.light", false), ("themes.dark", true)] {
        let colors = colors(&theme(&registry, id));
        let panel = colors[&PanelBackground];
        let selected = colors[&RowSelectedBackground];
        let muted = over(
            &selected,
            f64::from(webcyclone_ui::look::WITHOUT_FOCUS),
            &panel,
        );
        let hover = colors[&RowHoverBackground];
        let outside = over(
            &colors[&webcyclone_ui::OUTSIDE_ROLE],
            f64::from(webcyclone_ui::OUTSIDE_OPACITY),
            &panel,
        );
        let apart = [
            ("the tool window", panel, 5.),
            ("the row under the pointer", hover, 4.),
            ("a selected row", selected, 10.),
            ("a selected row without the focus", muted, 6.),
        ];
        for (what, color, required) in apart {
            let distance = delta_e(&outside, &color);
            assert!(
                distance >= required,
                "{id}: a row outside of the project and {what}: ΔE {distance:.1} instead of {required}"
            );
        }
        for front in [PanelForeground, VcsIgnored] {
            let ratio = contrast(&colors[&front], &outside);
            assert!(ratio >= 4.5, "{id}: {front:?} on a row outside: {ratio:.2}");
        }
        let backgrounds = [
            ("the window", colors[&Background]),
            ("a tool window", panel),
            ("a bar of tabs", colors[&TabBarBackground]),
            ("an active tab", colors[&TabActiveBackground]),
            ("the status bar", colors[&StatusBarBackground]),
            ("a selected row", selected),
            ("a selected row without the focus", muted),
            ("the row under the pointer", hover),
            ("a row outside of the project", outside),
        ];
        let backgrounds = backgrounds.map(|(name, color)| (name, hsla(&color)));
        let problems = webcyclone_ui::icons::seen::problems(&backgrounds, is_dark);
        assert!(problems.is_empty(), "{id}: {problems:#?}");
    }
}

/// NAV-8, UI-18, in both themes: the marks of inheritance before the line numbers — the pictures of the reference made
/// for the theme — are seen where the editor draws them, on its background and on the line of the caret
/// (`webcyclone_ui::CARET_LINE_OPACITY` of the foreground over it): a tenth of each picture at 3:1, as every picture
/// of its own colors (`webcyclone_ui::icons::seen`).
#[gpui_kit::test]
fn ui18_nav8_the_marks_of_inheritance_are_seen_on_the_editor_in_both_themes(
    cx: &mut TestAppContext,
) {
    use ColorRole::*;
    use webcyclone_ui::icons::{line_mark, seen};
    let registry = application(Path::new("/work"), cx).registry;
    let marks = seen::MARKS.map(line_mark);
    for mark in &marks {
        assert!(mark.tone().is_none(), "{}: of its own colors", mark.path);
    }
    for (id, is_dark) in [("themes.light", false), ("themes.dark", true)] {
        let colors = colors(&theme(&registry, id));
        let editor = colors[&Background];
        let opacity = f64::from(webcyclone_ui::CARET_LINE_OPACITY);
        let caret_line = over(&colors[&Foreground], opacity, &editor);
        let backgrounds = [
            ("the editor", editor),
            ("the line of the caret", caret_line),
        ];
        let backgrounds = backgrounds.map(|(name, color)| (name, hsla(&color)));
        let problems = seen::problems_of(&marks, &backgrounds, is_dark);
        assert!(problems.is_empty(), "{id}: {problems:#?}");
    }
}

#[test]
fn ui5_the_contrast_is_the_one_of_wcag() {
    let black = Color::rgb(0x000000);
    let white = Color::rgb(0xffffff);
    assert_eq!(contrast(&black, &white), 21.);
    assert_eq!(contrast(&white, &white), 1.);
    // The lightest grey that text on white may have.
    let grey = contrast(&Color::rgb(0x767676), &white);
    assert!((4.54..4.55).contains(&grey), "{grey}");
}

/// Where a color of the dark theme comes from (UI-12, docs/decisions/0139): the editor scheme of the reference
/// ("scheme"), the scheme it inherits from ("parent"), the theme of the interface of the reference ("theme",
/// with the steps of its scales such as `gray-130`), commit 6d897c3622f6f81ebe38609652c94453d115b8fa of the
/// repository NOTICE names. The names are the ones of the source.
enum Source {
    Is(u32),
    /// A color of the source with an opacity over an opaque one, as it is seen.
    Over {
        front: u32,
        alpha: u8,
        behind: u32,
    },
}

impl Source {
    fn color(&self) -> Color {
        match *self {
            Source::Is(color) => Color::rgb(color),
            Source::Over {
                front,
                alpha,
                behind,
            } => over(
                &Color::rgb(front),
                f64::from(alpha) / 255.,
                &Color::rgb(behind),
            ),
        }
    }
}

const SCHEME: [(ColorRole, &str, Source); 63] = {
    use ColorRole::*;
    use Source::{Is, Over};
    [
        (Background, "scheme TEXT, background", Is(0x1e1f22)),
        (Foreground, "scheme TEXT, foreground", Is(0xbcbec4)),
        (MutedForeground, "theme text-muted = gray-100", Is(0x9fa2a8)),
        (
            Border,
            "theme Borders.color = dialog-border = gray-30",
            Is(0x26282c),
        ),
        (Accent, "theme accent-brand-bg = blue-80", Is(0x3871e1)),
        (
            AccentForeground,
            "theme text-over-accent = white",
            Is(0xffffff),
        ),
        (
            FocusBorder,
            "theme focusColor = control-brand-border = blue-80",
            Is(0x3871e1),
        ),
        (Selection, "parent SELECTION_BACKGROUND", Is(0x214283)),
        (Caret, "scheme CARET_COLOR", Is(0xced0d6)),
        (Link, "theme text-link = blue-100", Is(0x71a1fe)),
        (
            PanelBackground,
            "theme ToolWindow.background = tool-window-bg = gray-10",
            Is(0x191a1c),
        ),
        (
            PanelForeground,
            "theme foreground = text-default = gray-130",
            Is(0xd1d3d9),
        ),
        (
            TitleBarBackground,
            "theme MainToolbar.background = main-window-bg = gray-30",
            Is(0x26282c),
        ),
        (
            StatusBarBackground,
            "theme StatusBar.background = main-window-bg = gray-30",
            Is(0x26282c),
        ),
        (
            TabBarBackground,
            "theme EditorTabs.background = editor-bg = gray-10",
            Is(0x191a1c),
        ),
        (
            TabActiveBackground,
            "theme EditorTabs.underlinedTabBackground = tab-selected-bg-active = blue-40",
            Is(0x233558),
        ),
        (
            TabActiveForeground,
            "theme foreground = text-default = gray-130",
            Is(0xd1d3d9),
        ),
        (
            RowHoverBackground,
            "theme List.hoverBackground = selection-bg-hovered = transparent-white-10 over tool-window-bg",
            Over {
                front: 0xffffff,
                alpha: 0x10,
                behind: 0x191a1c,
            },
        ),
        (
            RowSelectedBackground,
            "theme selectionBackground = selection-bg-active = blue-50",
            Is(0x2a4371),
        ),
        (
            PopupBackground,
            "theme Popup.background = popup-bg = gray-30",
            Is(0x26282c),
        ),
        (
            PopupForeground,
            "theme foreground = text-default = gray-130",
            Is(0xd1d3d9),
        ),
        (
            InputBorder,
            "theme Component.borderColor = control-border = gray-50",
            Is(0x40434a),
        ),
        (
            Scrollbar,
            "scheme ScrollBar.Mac.thumbColor over TEXT, background",
            Over {
                front: 0xffffff,
                alpha: 0x26,
                behind: 0x1e1f22,
            },
        ),
        (Error, "theme text-error = red-100", Is(0xf57e84)),
        (Warning, "theme text-warning = yellow-100", Is(0xd59637)),
        (Success, "theme text-success = green-100", Is(0x6db083)),
        (
            Info,
            "theme blue-100, the step of text-link, text-error, text-warning, text-success",
            Is(0x71a1fe),
        ),
        (
            MutedBackground,
            "scheme DIFF_SEPARATORS_BACKGROUND",
            Is(0x2b2d30),
        ),
        (VcsAdded, "scheme FILESTATUS_ADDED", Is(0x73bd79)),
        (VcsModified, "scheme FILESTATUS_MODIFIED", Is(0x70aeff)),
        (VcsDeleted, "scheme FILESTATUS_DELETED", Is(0x6f737a)),
        (VcsRenamed, "scheme FILESTATUS_RENAMED", Is(0x70aeff)),
        (VcsUntracked, "scheme FILESTATUS_UNKNOWN", Is(0xe88f89)),
        (
            VcsIgnored,
            "scheme FILESTATUS_IDEA_FILESTATUS_IGNORED",
            Is(0xd69a6b),
        ),
        (
            VcsConflicted,
            "scheme FILESTATUS_IDEA_FILESTATUS_MERGED_WITH_CONFLICTS",
            Is(0xde6a66),
        ),
        // The reference computes the colors of the graph from an id (saturation and brightness 0.6 of the
        // theme); the ones it gives do not stand out from the panel. Eight scales of the theme at the step
        // of its text colors instead (docs/decisions/0139).
        (Graph1, "theme blue-100", Is(0x71a1fe)),
        (Graph2, "theme green-100", Is(0x6db083)),
        (Graph3, "theme orange-100", Is(0xe18c71)),
        (Graph4, "theme purple-100", Is(0xa894f6)),
        (Graph5, "theme teal-100", Is(0x6aaea6)),
        (Graph6, "theme red-100", Is(0xf57e84)),
        (Graph7, "theme yellow-100", Is(0xd59637)),
        (Graph8, "theme gray-100", Is(0x9fa2a8)),
        (
            TerminalForeground,
            "scheme CONSOLE_NORMAL_OUTPUT",
            Is(0xbcbec4),
        ),
        (
            TerminalBackground,
            "scheme CONSOLE_BACKGROUND_KEY",
            Is(0x1e1f22),
        ),
        (TerminalCursor, "scheme CARET_COLOR", Is(0xced0d6)),
        (
            TerminalSelection,
            "parent SELECTION_BACKGROUND",
            Is(0x214283),
        ),
        (AnsiBlack, "parent BLOCK_TERMINAL_BLACK", Is(0x000000)),
        (AnsiRed, "parent BLOCK_TERMINAL_RED", Is(0xf27481)),
        (AnsiGreen, "parent BLOCK_TERMINAL_GREEN", Is(0x6bcc62)),
        (AnsiYellow, "parent BLOCK_TERMINAL_YELLOW", Is(0xe0ce70)),
        (AnsiBlue, "parent BLOCK_TERMINAL_BLUE", Is(0x5594fa)),
        (AnsiMagenta, "parent BLOCK_TERMINAL_MAGENTA", Is(0xc092fa)),
        (AnsiCyan, "parent BLOCK_TERMINAL_CYAN", Is(0x47ccbd)),
        (AnsiWhite, "parent BLOCK_TERMINAL_WHITE", Is(0xced0d6)),
        (
            AnsiBrightBlack,
            "parent BLOCK_TERMINAL_BLACK_BRIGHT",
            Is(0x4e5157),
        ),
        (
            AnsiBrightRed,
            "parent BLOCK_TERMINAL_RED_BRIGHT",
            Is(0xff6b7a),
        ),
        (
            AnsiBrightGreen,
            "parent BLOCK_TERMINAL_GREEN_BRIGHT",
            Is(0x67ff59),
        ),
        (
            AnsiBrightYellow,
            "parent BLOCK_TERMINAL_YELLOW_BRIGHT",
            Is(0xffec1a),
        ),
        (
            AnsiBrightBlue,
            "parent BLOCK_TERMINAL_BLUE_BRIGHT",
            Is(0x3399ff),
        ),
        (
            AnsiBrightMagenta,
            "parent BLOCK_TERMINAL_MAGENTA_BRIGHT",
            Is(0xd970ff),
        ),
        (
            AnsiBrightCyan,
            "parent BLOCK_TERMINAL_CYAN_BRIGHT",
            Is(0x40ffe9),
        ),
        (
            AnsiBrightWhite,
            "parent BLOCK_TERMINAL_WHITE_BRIGHT",
            Is(0xffffff),
        ),
    ]
};

/// The steps of the scales of the theme of the reference that the deviations take.
const STEPS: [(&str, u32); 5] = [
    ("gray-80", 0x73767c),
    ("gray-100", 0x9fa2a8),
    ("gray-120", 0xc3c5cb),
    ("blue-40", 0x233558),
    ("red-100", 0xf57e84),
];

/// Where the dark theme does not take the color of the source: the requirement of contrast it does not pass,
/// and the nearest step of the scale of the theme that does.
const DEVIATIONS: [(ColorRole, &str, &str); 5] = {
    use ColorRole::*;
    [
        (
            Foreground,
            "gray-120",
            "the words that changed in a difference (GIT-3)",
        ),
        (
            RowSelectedBackground,
            "blue-40",
            "muted text and the states of files on the selected row",
        ),
        (
            VcsDeleted,
            "gray-100",
            "a deleted file on the panel, the tabs and the rows",
        ),
        (
            VcsConflicted,
            "red-100",
            "a file with conflicts on the active tab and the rows",
        ),
        (
            AnsiBrightBlack,
            "gray-80",
            "what programs dim, 3 to 1 on the terminal",
        ),
    ]
};

/// UI-12: the dark theme has the colors of the scheme of the reference, role by role, except the deviations
/// listed; each of them is needed: with the color of the source a requirement of contrast fails.
#[gpui_kit::test]
fn ui12_the_dark_theme_has_the_colors_of_the_scheme(cx: &mut TestAppContext) {
    let registry = application(Path::new("/work"), cx).registry;
    let dark = theme(&registry, THEMES[1]);
    let colors = colors(&dark);
    let mut sorted: Vec<_> = SCHEME.iter().map(|(role, _, _)| *role).collect();
    sorted.sort();
    assert_eq!(sorted, roles().collect::<Vec<_>>(), "every role once");
    let mut problems = Vec::new();
    for (role, name, source) in &SCHEME {
        let deviation = DEVIATIONS.iter().find(|(deviated, _, _)| deviated == role);
        let expected = match deviation {
            Some((_, step, why)) => {
                let (_, step_color) = STEPS.iter().find(|(name, _)| name == step).unwrap();
                let step_color = Color::rgb(*step_color);
                assert_ne!(
                    step_color,
                    source.color(),
                    "{role:?}: the deviation is the color of the source"
                );
                // The color of the source fails a requirement for this role.
                let mut with_source = colors.clone();
                with_source.insert(*role, source.color());
                let mut failed = contrast_problems("source", Appearance::Dark, &with_source);
                failed.extend(difference_problems("source", &with_source));
                let failed = failed
                    .iter()
                    .any(|problem| problem.contains(&format!("{role:?}")));
                assert!(
                    failed,
                    "{role:?}: {name} passes, the deviation ({why}) is not needed"
                );
                step_color
            }
            None => source.color(),
        };
        if colors[role] != expected {
            problems.push(format!(
                "{role:?}: {:?} instead of {expected:?} ({name})",
                colors[role]
            ));
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

fn set_current(app: &Application, theme: &str) {
    let mut values = app.settings.values.lock().unwrap();
    values.insert("ui.theme".into(), theme.into());
}

#[gpui_kit::test]
fn ui5_the_command_selects_the_other_theme(cx: &mut TestAppContext) {
    let app = application(Path::new("/work"), cx);
    let command = app.registry.find::<Command>("themes.toggle").unwrap();
    assert!(command.value.parameters.is_empty(), "for Find Action");
    let title = app.registry.text("themes", &command.value.title_key, "en");
    assert_eq!(title, "Toggle Light and Dark Theme");

    // The setting is empty at first: the look of the core, which is light.
    for selected in ["themes.dark", "themes.light", "themes.dark"] {
        assert_eq!(run(&app, "themes.toggle", cx), Ok(()));
        assert_eq!(take(&app.log), [format!("ui.select-theme {selected}")]);
    }
    // Both ids are ids of registered themes.
    for id in THEMES {
        assert!(app.registry.find::<Theme>(id).is_some());
    }
}

/// A theme of another plugin, or one that is not there any more.
#[gpui_kit::test]
fn ui5_the_command_leaves_a_foreign_theme(cx: &mut TestAppContext) {
    let app = application(Path::new("/work"), cx);
    for current in ["acme.night", "themes", "themes.darker", ""] {
        set_current(&app, current);
        assert_eq!(run(&app, "themes.toggle", cx), Ok(()));
        assert_eq!(take(&app.log), ["ui.select-theme themes.dark"], "{current}");
    }
}

/// AG-6: a build without the command of the core says so.
#[gpui_kit::test]
fn ag6_the_command_fails_without_the_command_of_the_core(cx: &mut TestAppContext) {
    let app = core(Path::new("/work"), cx);
    assert_eq!(register_builtin_plugins(&app.registry, &app.host), []);
    set_current(&app, "");
    let error = run(&app, "themes.toggle", cx).unwrap_err();
    assert_eq!(error.code, "commands.unknown");
    let values = app.settings.values.lock().unwrap();
    assert_eq!(values["ui.theme"], Value::Text(String::new()));
}
