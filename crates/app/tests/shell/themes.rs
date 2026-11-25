//! Themes (UI-5): the command `ui.select-theme` and the setting `ui.theme`.

use std::collections::{BTreeMap, BTreeSet};

use gpui_kit::{Hsla, TestAppContext, WindowAppearance, component::Theme as KitTheme};
use webcyclone_core::api::{
    commands::Command,
    settings::Setting,
    themes::{Appearance, Color, ColorRole, Theme, ThemeColor},
    values::Value,
};
use webcyclone_ui::{SELECT_THEME, THEME_SETTING};

use crate::harness::{self, Shell};

const DARK: &str = "sample.dark";
const LIGHT: &str = "sample.light";

const ROLES: [ColorRole; 27] = [
    ColorRole::Background,
    ColorRole::Foreground,
    ColorRole::MutedForeground,
    ColorRole::Border,
    ColorRole::Accent,
    ColorRole::AccentForeground,
    ColorRole::FocusBorder,
    ColorRole::Selection,
    ColorRole::Caret,
    ColorRole::Link,
    ColorRole::PanelBackground,
    ColorRole::PanelForeground,
    ColorRole::TitleBarBackground,
    ColorRole::StatusBarBackground,
    ColorRole::TabBarBackground,
    ColorRole::TabActiveBackground,
    ColorRole::TabActiveForeground,
    ColorRole::RowHoverBackground,
    ColorRole::RowSelectedBackground,
    ColorRole::PopupBackground,
    ColorRole::PopupForeground,
    ColorRole::InputBorder,
    ColorRole::Scrollbar,
    ColorRole::Error,
    ColorRole::Warning,
    ColorRole::Success,
    ColorRole::Info,
];

fn theme(id: &str, appearance: Appearance, colors: &[(ColorRole, Color)]) -> Theme {
    let colors = colors.iter().map(|(role, color)| ThemeColor {
        role: *role,
        color: color.clone(),
    });
    Theme {
        id: id.into(),
        name_key: id.replace("sample.", "themes."),
        appearance,
        colors: colors.collect(),
    }
}

fn dark() -> Theme {
    let colors = [
        (ColorRole::Background, Color::rgb(0x102030)),
        (ColorRole::Selection, Color::rgba(0x3366cc80)),
    ];
    theme(DARK, Appearance::Dark, &colors)
}

fn open(themes: Vec<Theme>, cx: &mut TestAppContext) -> Shell {
    let contributions = themes.into_iter().map(Into::into).collect();
    harness::open(contributions, |_| {}, cx)
}

fn select(shell: &Shell, theme: &str, cx: &mut TestAppContext) -> Result<(), String> {
    let result = shell.run(SELECT_THEME, "theme", theme, cx);
    result.map_err(|error| error.code)
}

/// The system draws the title bar: without this it follows the system and not the theme.
#[gpui_kit::test]
fn ui5_what_the_system_draws_follows_the_theme(cx: &mut TestAppContext) {
    use WindowAppearance::{Dark, Light};

    let light = theme(LIGHT, Appearance::Light, &[]);
    let shell = open(vec![dark(), light], cx);
    let told = |shell: &Shell| std::mem::take(&mut *shell.appearances.borrow_mut());
    assert_eq!(told(&shell), [Light], "the standard look");
    for (theme, expected) in [
        (DARK, vec![Dark]),
        (DARK, vec![]),
        (LIGHT, vec![Light]),
        (DARK, vec![Dark]),
        ("", vec![Light]),
        (DARK, vec![Dark]),
    ] {
        select(&shell, theme, cx).unwrap();
        assert_eq!(told(&shell), expected, "`{theme}`");
    }
    shell.registry.unregister("sample").unwrap();
    shell.settle(cx);
    assert_eq!(told(&shell), [Light], "the theme is gone");
}

fn kit(cx: &mut TestAppContext) -> KitTheme {
    cx.update(|cx| KitTheme::global(cx).clone())
}

fn hex(color: Hsla) -> String {
    let rgba = gpui_kit::Rgba::from(color);
    let channel = |value: f32| (value * 255.).round() as u8;
    let [r, g, b, a] = [rgba.r, rgba.g, rgba.b, rgba.a].map(channel);
    format!("{r:02x}{g:02x}{b:02x}{a:02x}")
}

#[gpui_kit::test]
fn ui5_select_theme_applies_the_colors_of_the_theme(cx: &mut TestAppContext) {
    let shell = open(vec![dark()], cx);
    assert!(!kit(cx).is_dark());
    select(&shell, DARK, cx).unwrap();
    let kit = kit(cx);
    assert!(kit.is_dark());
    assert_eq!(hex(kit.background), "102030ff");
    assert_eq!(hex(kit.tokens.background.color), "102030ff");
    assert_eq!(hex(kit.selection), "3366cc80");
    let editor = kit.highlight_theme.style.editor_background;
    assert_eq!(editor.map(hex).as_deref(), Some("102030ff"));
}

#[gpui_kit::test]
fn ui5_a_role_without_a_color_keeps_the_one_of_the_core(cx: &mut TestAppContext) {
    let light = theme(
        LIGHT,
        Appearance::Light,
        &[(ColorRole::Background, Color::rgb(0xfff8e0))],
    );
    let shell = open(vec![dark(), light], cx);
    let colors = |kit: &KitTheme| {
        let mut colors = kit.colors;
        for own in [
            &mut colors.background,
            &mut colors.list,
            &mut colors.table,
            &mut colors.selection,
        ] {
            *own = Hsla::default();
        }
        colors
    };
    select(&shell, DARK, cx).unwrap();
    let applied = kit(cx);
    cx.update(|cx| KitTheme::change(gpui_kit::component::ThemeMode::Dark, None, cx));
    assert_eq!(colors(&applied), colors(&kit(cx)));

    // Nothing of the previous theme stays.
    select(&shell, LIGHT, cx).unwrap();
    let applied = kit(cx);
    assert_eq!(hex(applied.background), "fff8e0ff");
    cx.update(|cx| KitTheme::change(gpui_kit::component::ThemeMode::Light, None, cx));
    let standard = kit(cx);
    assert_eq!(colors(&applied), colors(&standard));
    assert_eq!(applied.selection, standard.selection);
}

#[gpui_kit::test]
fn ui5_an_unknown_theme_is_an_error_and_changes_nothing(cx: &mut TestAppContext) {
    let shell = open(vec![dark()], cx);
    select(&shell, DARK, cx).unwrap();
    let before = kit(cx).colors;
    let error = shell
        .run(SELECT_THEME, "theme", "sample.unknown", cx)
        .unwrap_err();
    assert_eq!(error.code, "ui.unknown-theme");
    assert_eq!(error.place, "command ui.select-theme, argument `theme`");
    assert!(error.message.contains("sample.unknown"), "{error}");
    assert_eq!(kit(cx).colors, before);
    let error = shell
        .calls
        .run_command(SELECT_THEME, Vec::new())
        .err()
        .unwrap();
    assert_eq!(error.code, "commands.invalid-arguments");
}

#[gpui_kit::test]
fn ui5_an_empty_theme_is_the_standard_look(cx: &mut TestAppContext) {
    let shell = open(vec![dark()], cx);
    let standard = kit(cx);
    select(&shell, DARK, cx).unwrap();
    select(&shell, "", cx).unwrap();
    let applied = kit(cx);
    assert_eq!(applied.colors, standard.colors);
    assert_eq!(applied.highlight_theme, standard.highlight_theme);
    assert!(!applied.is_dark());
}

#[gpui_kit::test]
fn ui5_without_the_plugin_of_the_theme_the_look_is_standard(cx: &mut TestAppContext) {
    let shell = open(vec![dark()], cx);
    let standard = kit(cx);
    select(&shell, DARK, cx).unwrap();
    shell.registry.withdraw_all("sample").unwrap();
    shell.settle(cx);
    let applied = kit(cx);
    assert_eq!(applied.colors, standard.colors);
    assert_eq!(applied.highlight_theme, standard.highlight_theme);

    // The setting still names the theme: it is applied when it is back, with its new colors.
    let colors = [(ColorRole::Background, Color::rgb(0x334455))];
    let back = theme(DARK, Appearance::Dark, &colors);
    shell.registry.contribute("sample", back).unwrap();
    shell.settle(cx);
    assert_eq!(hex(kit(cx).background), "334455ff");
}

#[gpui_kit::test]
fn ui5_another_theme_does_not_touch_the_current_one(cx: &mut TestAppContext) {
    let shell = open(vec![dark()], cx);
    select(&shell, DARK, cx).unwrap();
    // Whoever changes a color later is not undone.
    let red = gpui_kit::red();
    cx.update(|cx| KitTheme::update(cx, |theme| theme.caret = red));
    let other = theme(LIGHT, Appearance::Light, &[]);
    let other = shell.registry.contribute("sample", other).unwrap();
    shell.registry.withdraw(other).unwrap();
    shell.settle(cx);
    assert_eq!(kit(cx).caret, red);
    assert_eq!(hex(kit(cx).background), "102030ff");
}

/// Every role is seen somewhere, and no two roles write the same color: their order does not matter.
#[gpui_kit::test]
fn ui5_every_role_has_colors_of_its_own(cx: &mut TestAppContext) {
    let color = Color::rgb(0xa1b2c3);
    let shell = open(vec![theme(DARK, Appearance::Dark, &[])], cx);
    select(&shell, DARK, cx).unwrap();
    let fields = |cx: &mut TestAppContext| -> BTreeMap<String, serde_json::Value> {
        let colors = serde_json::to_value(kit(cx).colors).unwrap();
        let colors = colors.as_object().unwrap().clone();
        colors.into_iter().collect()
    };
    let core = fields(cx);
    let mut owners = BTreeMap::new();
    for role in ROLES {
        shell.registry.withdraw_all("sample").unwrap();
        let one = theme(DARK, Appearance::Dark, &[(role, color.clone())]);
        shell.registry.contribute("sample", one).unwrap();
        shell.settle(cx);
        let changed: BTreeSet<_> = fields(cx)
            .into_iter()
            .filter(|(field, color)| core[field] != *color)
            .map(|(field, _)| field)
            .collect();
        assert!(!changed.is_empty(), "{role:?} is not seen anywhere");
        for field in changed {
            let owner = owners.insert(field.clone(), role);
            assert_eq!(owner, None, "{field} belongs to {role:?} too");
        }
    }
    // Where the interface of this stage draws them.
    for (field, role) in [
        ("background", ColorRole::Background),
        ("foreground", ColorRole::Foreground),
        ("muted_foreground", ColorRole::MutedForeground),
        ("border", ColorRole::Border),
        ("primary", ColorRole::Accent),
        ("primary_foreground", ColorRole::AccentForeground),
        ("ring", ColorRole::FocusBorder),
        ("selection", ColorRole::Selection),
        ("caret", ColorRole::Caret),
        ("link", ColorRole::Link),
        ("sidebar", ColorRole::PanelBackground),
        ("sidebar_foreground", ColorRole::PanelForeground),
        ("title_bar", ColorRole::TitleBarBackground),
        ("status_bar", ColorRole::StatusBarBackground),
        ("tab_bar", ColorRole::TabBarBackground),
        ("tab_active", ColorRole::TabActiveBackground),
        ("tab_active_foreground", ColorRole::TabActiveForeground),
        ("list_hover", ColorRole::RowHoverBackground),
        ("list_active", ColorRole::RowSelectedBackground),
        ("accent", ColorRole::RowSelectedBackground),
        ("accent_foreground", ColorRole::PopupForeground),
        ("popover", ColorRole::PopupBackground),
        ("popover_foreground", ColorRole::PopupForeground),
        ("input", ColorRole::InputBorder),
        ("scrollbar_thumb", ColorRole::Scrollbar),
        ("danger", ColorRole::Error),
        ("warning", ColorRole::Warning),
        ("success", ColorRole::Success),
        ("info", ColorRole::Info),
    ] {
        assert_eq!(owners.get(field), Some(&role), "{field}");
    }
}

#[gpui_kit::test]
fn ui5_the_plugin_of_the_interface_registers_the_setting_and_the_command(cx: &mut TestAppContext) {
    let shell = open(Vec::new(), cx);
    let setting = shell.registry.find::<Setting>(THEME_SETTING).unwrap();
    assert_eq!(setting.plugin.as_str(), "ui");
    assert_eq!(setting.value.default, Value::from(""));
    let description = &setting.value.description_key;
    let description = shell.registry.text("ui", description, "en");
    assert!(description.starts_with("The color theme"), "{description}");
    let command = shell.registry.find::<Command>(SELECT_THEME).unwrap();
    assert!(command.value.parameters[0].required);
    let title = shell.registry.text("ui", &command.value.title_key, "en");
    assert_eq!(title, "Select Theme");
}
