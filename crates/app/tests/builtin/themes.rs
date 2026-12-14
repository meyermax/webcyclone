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

    let registry = application(Path::new("/work"), cx).registry;
    let mut problems = Vec::new();
    for id in THEMES {
        let theme = theme(&registry, id);
        let colors = colors(&theme);
        let mut pairs = pairs.concat();
        pairs.extend(ansi_text(theme.appearance));
        for (front, behind, required) in pairs {
            let ratio = contrast(&colors[&front], &colors[&behind]);
            if ratio < required {
                problems.push(format!(
                    "{id}: {front:?} on {behind:?}: {ratio:.2} instead of {required}"
                ));
            }
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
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
    use ColorRole::*;
    let registry = application(Path::new("/work"), cx).registry;
    let mut problems = Vec::new();
    for id in THEMES {
        let colors = colors(&theme(&registry, id));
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
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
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
