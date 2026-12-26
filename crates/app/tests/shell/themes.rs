//! The built-in themes the shell is drawn with (UI-5, docs/decisions/0139, 0142): the tests of `main`
//! (`crates/app/tests/builtin/themes.rs` there) whose subject is the colors of the themes, on the registry of a window
//! on Rune. The others of that file are in the report of R1.

use std::{collections::BTreeMap, iter};

use webcyclone_core::{
    ExtensionPoint, Registry,
    api::themes::{Appearance, Color, ColorRole, Theme},
};
use webcyclone_ui::{
    State,
    testing::{headless, wait_until},
};

/// The registry of a window with the built-in plugins of this build.
fn registry() -> Registry {
    let project = crate::shell::support::project();
    let mut rt = headless(State::opening(project.startup(), None), false);
    wait_until(&mut rt, "the project is open", |s| s.project.is_some());
    rt.state.project.as_ref().unwrap().registry.clone()
}

const THEMES: [&str; 5] = [
    "themes.light",
    "themes.dark",
    HIGH_CONTRAST,
    "themes.gray",
    "themes.paper",
];
const HIGH_CONTRAST: &str = "themes.high-contrast";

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

#[test]
fn ru3_ui5_there_is_a_light_and_a_dark_theme() {
    let registry = registry();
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
        (
            THEMES[2],
            Appearance::Dark,
            "WebCyclone High Contrast".to_owned(),
        ),
        (THEMES[3], Appearance::Dark, "WebCyclone Gray".to_owned()),
        (THEMES[4], Appearance::Light, "WebCyclone Paper".to_owned()),
    ];
    assert_eq!(themes, expected);

    let points = registry.contributions("themes").into_iter();
    let points: Vec<_> = points.map(|(_, point)| point).collect();
    use ExtensionPoint::{Commands, Themes};
    let themes = iter::repeat_n(Themes, THEMES.len());
    let expected: Vec<_> = themes.chain([Commands]).collect();
    assert_eq!(points, expected);
}

#[test]
fn ru3_ui5_a_theme_has_one_opaque_color_for_each_role() {
    let registry = registry();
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

#[test]
fn ru3_ui5_the_appearance_is_what_the_colors_are() {
    use ColorRole::*;
    let registry = registry();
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
#[test]
fn ru3_ui5_text_stands_out_from_what_is_behind_it() {
    let registry = registry();
    let mut problems = Vec::new();
    for id in THEMES {
        let theme = theme(&registry, id);
        problems.extend(contrast_problems(id, theme.appearance, &colors(&theme), AA));
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

/// U58, UI-109: the theme of high contrast is the one of the stricter rule, WCAG 2.2 AAA, and its borders are seen.
#[test]
fn u58_ui109_the_theme_of_high_contrast_is_stricter() {
    use ColorRole::*;
    let theme = theme(&registry(), HIGH_CONTRAST);
    let colors = colors(&theme);
    let mut problems = contrast_problems(HIGH_CONTRAST, theme.appearance, &colors, AAA);
    for edge in [Border, InputBorder, Scrollbar] {
        let ratio = contrast(&colors[&edge], &colors[&Background]);
        if ratio < AAA.1 {
            problems.push(format!("{edge:?}: {ratio:.2}"));
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

/// The contrast of a text and of what is not a text.
type Rule = (f64, f64);
const AA: Rule = (4.5, 3.);
const AAA: Rule = (7., 4.5);

/// What [`ru3_ui5_text_stands_out_from_what_is_behind_it`] finds in the colors of a theme.
fn contrast_problems(
    id: &str,
    appearance: Appearance,
    colors: &BTreeMap<ColorRole, Color>,
    (of_a_text, of_no_text): Rule,
) -> Vec<String> {
    use ColorRole::*;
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
        on(&[Foreground], &[&[Background, Selection], &bars], of_a_text),
        on(&[PanelForeground], &[&[PanelBackground], &rows], of_a_text),
        on(&[PopupForeground], &[&[PopupBackground], &rows], of_a_text),
        on(&[TabActiveForeground], &[&[TabActiveBackground]], of_a_text),
        on(&[AccentForeground], &[&[Accent]], of_a_text),
        on(&[MutedForeground], &[&places, &bars, &rows], of_a_text),
        on(&[Link], &[&places], of_a_text),
        on(
            &[Error, Warning, Success, Info],
            &[&places, &bars],
            of_a_text,
        ),
        on(&[Accent, FocusBorder, Caret], &[&places], of_no_text),
        // The folded lines of a difference.
        on(
            &[Foreground, MutedForeground],
            &[&[MutedBackground]],
            of_a_text,
        ),
        // The names of files in the tree and on the tabs (GIT-1).
        on(
            &vcs,
            &[
                &[PanelBackground, TabBarBackground, TabActiveBackground],
                &rows,
            ],
            of_a_text,
        ),
        // The lines of the graph of the log in the window Git (GIT-6).
        on(&graph, &[&[PanelBackground], &rows], of_no_text),
        // The terminal (RUN-1).
        on(
            &[TerminalForeground],
            &[&[TerminalBackground, TerminalSelection]],
            of_a_text,
        ),
        on(&[TerminalCursor], &[&[TerminalBackground]], of_no_text),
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
        let mut pairs = on(&text, &[&[TerminalBackground]], of_a_text);
        pairs.extend(on(&[AnsiBrightBlack], &[&[TerminalBackground]], of_no_text));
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

/// The color `front` at `alpha` over the color `behind`.
#[cfg(feature = "builtin-git")]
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

/// GIT-3, UI-5: the difference of the plugin `git` in the colors of the themes of the product: an added line on `success`
/// over the background of the editor, a removed one on `error`, the words that changed over that, the folded lines on
/// `muted-background`; the code is `foreground`, the numbers of the lines and the words of a fold `muted-foreground`
/// (WCAG 2.2 AA, 4.5).
#[cfg(feature = "builtin-git")]
#[test]
fn rs2_git3_ui5_the_lines_of_a_difference_can_be_read_in_both_themes() {
    use ColorRole::*;
    use webcyclone_builtin_git::views::diff::{LINE_TINT, WORD_TINT};

    let registry = registry();
    let mut problems = Vec::new();
    for id in THEMES {
        let colors = colors(&theme(&registry, id));
        let mut check = |what: String, text: ColorRole, behind: &Color| {
            let ratio = contrast(&colors[&text], behind);
            if ratio < 4.5 {
                problems.push(format!("{id}: {text:?} on {what}: {ratio:.2}"));
            }
        };
        for status in [Success, Error] {
            let line = over(&colors[&status], LINE_TINT.into(), &colors[&Background]);
            let word = over(&colors[&status], WORD_TINT.into(), &line);
            check(format!("a line on {status:?}"), Foreground, &line);
            check(format!("a line on {status:?}"), MutedForeground, &line);
            check(format!("a word on {status:?}"), Foreground, &word);
        }
        check("a fold".into(), MutedForeground, &colors[&MutedBackground]);
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}
