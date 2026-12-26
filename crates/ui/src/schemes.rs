//! Quick Switch Scheme (UI-108) and the zoom of the whole window (UI-106; U43, docs/decisions/0192): a small list in the
//! middle of the window, first what can be switched, then its choices. The highlighted choice is seen in the window at
//! once; Enter writes it into the settings of the person, Escape leaves everything as it was. The zoom is the one of
//! Rune (`Cx::zoom`): the window is laid out as a smaller or a larger one, so nothing of it is blurred.

use rune::{Cx, El, Key, KeyEvent, PointerPress, ScrollSpec, TextStyle, Tx, col, el, row, text};
use rust_i18n::t;
use webcyclone_core::{
    SettingsLayer,
    api::{
        commands::{Argument, Command},
        manifest::Contribution,
        settings::{Setting, SettingChoice, Settings as _},
        themes::Theme,
        values::{Value, ValueKind},
    },
};
use webcyclone_view_api::{Look, Says as _, UI_TEXT_SIZE, dates};

use crate::{
    color_schemes, fonts, icons, scroll_bars,
    surface::{self, LIST_PADDING, ROW_PADDING},
    theme::{self, THEME_SETTING},
    view_modes::{self, Mode},
    window::{Done, Scene, State},
};

#[cfg(test)]
mod tests;

/// Command that opens the list of the schemes, and closes it.
pub const QUICK_SWITCH: &str = "ui.quick-switch-scheme";
/// Commands that make the whole window bigger, smaller and as it was.
pub const ZOOM_IN: &str = "ui.zoom-in";
pub const ZOOM_OUT: &str = "ui.zoom-out";
pub const ZOOM_RESET: &str = "ui.zoom-reset";
/// The commands, all done by the window.
pub const COMMANDS: [&str; 4] = [QUICK_SWITCH, ZOOM_IN, ZOOM_OUT, ZOOM_RESET];

/// The size of the whole window, in percent.
pub const ZOOM_SETTING: &str = "ui.zoom";
const NO_ZOOM: i64 = 100;
/// The same while the window is in Presentation Mode (U58).
pub const PRESENTATION_SETTING: &str = "ui.presentation-zoom";
const PRESENTATION_ZOOM: i64 = 175;
/// The sizes with the keys of their names.
const ZOOMS: [(i64, &str); 9] = [
    (70, "settings.zoom_70"),
    (80, "settings.zoom_80"),
    (90, "settings.zoom_90"),
    (NO_ZOOM, "settings.zoom_100"),
    (110, "settings.zoom_110"),
    (125, "settings.zoom_125"),
    (150, "settings.zoom_150"),
    (175, "settings.zoom_175"),
    (200, "settings.zoom_200"),
];

/// The names of the formats of a date, in their order.
const DATE_TITLES: [&str; 5] = [
    "settings.date_year_first",
    "settings.date_dots",
    "settings.date_day_first",
    "settings.date_month_first",
    "settings.date_words",
];

/// The size of the window that is the nearest to so many percent.
pub(crate) fn nearest_zoom(percent: f64) -> i64 {
    let far = |zoom: i64| (zoom as f64 - percent).abs();
    let zooms = ZOOMS.iter().map(|(zoom, _)| *zoom);
    zooms
        .min_by(|one, other| far(*one).total_cmp(&far(*other)))
        .unwrap_or(NO_ZOOM)
}

/// The list, and the part of it that scrolls.
pub const LIST_ID: &str = "quick-switch";
pub const ROWS_ID: &str = "quick-switch-rows";

/// The line of the list with this number, from 0.
pub fn line_key(line: usize) -> String {
    format!("quick-switch-line-{line}")
}

const WIDTH: f32 = 280.;
const LINE: f32 = 28.;
/// How much of the lines is in sight at most.
const IN_SIGHT: f32 = 12. * LINE;
const TEXT: TextStyle = TextStyle::new(UI_TEXT_SIZE, 400.);
/// The lines that a digit chooses.
const NUMBERED: usize = 9;

/// The settings, with the font of the interface beside its size and the format of the dates, and the commands, for the
/// plugin `ui`.
pub fn contributions() -> impl Iterator<Item = Contribution> {
    let zoom = |key: &str, default, description: &str| {
        let choices = ZOOMS.iter().map(|(percent, title)| SettingChoice {
            value: Value::Integer(*percent),
            title_key: (*title).into(),
        });
        Setting {
            key: key.into(),
            kind: ValueKind::Integer,
            default: Value::Integer(default),
            description_key: description.into(),
            choices: choices.collect(),
            program: false,
        }
        .into()
    };
    let font = Setting {
        key: fonts::UI_FONT_SETTING.into(),
        kind: ValueKind::Text,
        default: Value::Text(String::new()),
        description_key: "settings.font_family".into(),
        choices: Vec::new(),
        program: false,
    };
    let formats = dates::FORMATS.iter().zip(DATE_TITLES);
    let formats = formats.map(|((format, _), title)| SettingChoice {
        value: Value::Text((*format).into()),
        title_key: title.into(),
    });
    let standard = SettingChoice {
        value: Value::Text(String::new()),
        title_key: "settings.date_format_standard".into(),
    };
    let of_the_dates = Setting {
        key: dates::SETTING.into(),
        kind: ValueKind::Text,
        default: Value::Text(String::new()),
        description_key: "settings.date_format".into(),
        choices: [standard].into_iter().chain(formats).collect(),
        program: false,
    };
    let zooms = [
        zoom(ZOOM_SETTING, NO_ZOOM, "settings.zoom"),
        zoom(
            PRESENTATION_SETTING,
            PRESENTATION_ZOOM,
            "settings.presentation_zoom",
        ),
        font.into(),
        of_the_dates.into(),
    ];
    let commands = [
        (QUICK_SWITCH, "commands.quick_switch_scheme"),
        (ZOOM_IN, "commands.zoom_in"),
        (ZOOM_OUT, "commands.zoom_out"),
        (ZOOM_RESET, "commands.zoom_reset"),
    ];
    let commands = commands.into_iter().map(|(id, title)| {
        Command {
            id: id.into(),
            title_key: title.into(),
            condition: None,
            parameters: Vec::new(),
        }
        .into()
    });
    zooms.into_iter().chain(commands)
}

/// What the window keeps of the schemes.
#[derive(Default)]
pub struct Schemes {
    open: Option<Open>,
    /// How big the window is now, in percent; `None` before the first poll.
    zoom: Option<i64>,
}

struct Open {
    /// Whose choices are shown; `None`: what can be switched.
    group: Option<Group>,
    lines: Vec<Line>,
    selected: usize,
    /// What had the focus before.
    return_to: Option<String>,
}

/// What can be switched.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Group {
    Theme,
    Colors,
    Zoom,
    View,
}

struct Line {
    title: String,
    choice: Choice,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Choice {
    Group(Group),
    /// The id of a theme; empty: the one of the appearance of the system.
    Theme(String),
    /// The name of a color scheme; empty: the colors of the theme.
    Colors(String),
    Zoom(i64),
    View(Mode),
}

impl Schemes {
    pub fn is_open(&self) -> bool {
        self.open.is_some()
    }

    /// The lines of the open list: for the tests.
    pub fn titles(&self) -> Vec<&str> {
        let lines = self.open.iter().flat_map(|open| &open.lines);
        lines.map(|line| line.title.as_str()).collect()
    }

    /// The highlighted line: for the tests.
    pub fn highlighted(&self) -> Option<&str> {
        let open = self.open.as_ref()?;
        Some(open.lines.get(open.selected)?.title.as_str())
    }

    /// The choice the window shows while it is highlighted.
    fn tried(&self) -> Option<&Choice> {
        let open = self.open.as_ref()?;
        Some(&open.lines.get(open.selected)?.choice)
    }
}

/// Gives the window its size. Where the window draws the title row over the frame of the system, the buttons of the system
/// are as high as the row.
pub fn put_zoom(s: &State, cx: &mut Cx<State>) {
    let zoom = zoom(s);
    cx.zoom(zoom);
    if cfg!(not(target_os = "macos")) {
        cx.titlebar_height(crate::look::TITLE_BAR_HEIGHT * zoom.max(1.));
    }
}

/// How many times bigger the window is than its points.
pub fn zoom(s: &State) -> f32 {
    s.schemes.zoom.unwrap_or(NO_ZOOM) as f32 / 100.
}

/// The setting that says how big the window is now, and what it is without a word of the person.
fn zoom_setting(s: &State) -> (&'static str, i64) {
    match s.view_modes.is_for_others() {
        true => (PRESENTATION_SETTING, PRESENTATION_ZOOM),
        false => (ZOOM_SETTING, NO_ZOOM),
    }
}

/// The zoom of the settings: of the project, or of the person in a window without one.
fn chosen_zoom(s: &State) -> i64 {
    let settings = match &s.project {
        Some(project) => Some(&project.settings),
        None => s.projects.of_the_person().map(|(_, settings)| settings),
    };
    let (setting, standard) = zoom_setting(s);
    match settings.map(|settings| settings.get(setting.into())) {
        Some(Ok(Value::Integer(percent))) => percent,
        _ => standard,
    }
}

/// The window follows the settings, and the highlighted choice while the list is open.
pub fn poll(s: &mut State) -> bool {
    let zoom = match s.schemes.tried() {
        Some(Choice::Zoom(percent)) => *percent,
        _ => chosen_zoom(s),
    };
    let mut changed = s.schemes.zoom.replace(zoom) != Some(zoom);
    if let Some(Choice::Theme(id)) = s.schemes.tried()
        && let Some(project) = &s.project
    {
        let system_dark = s.system_dark.get().unwrap_or_default();
        let look = theme::named(&project.registry, id, system_dark);
        let look = color_schemes::put_on(s, look, &color_schemes::chosen(s));
        changed |= put(s, look);
    }
    if let Some(Choice::Colors(name)) = s.schemes.tried() {
        let look = color_schemes::put_on(s, theme::without_scheme(s), name);
        changed |= put(s, look);
    }
    changed
}

/// Puts the colors of a theme into the window; the font of the code and the measures stay.
pub(crate) fn put(s: &mut State, mut look: Look) -> bool {
    look.code_family.clone_from(&s.look.code_family);
    look.code_size = s.look.code_size;
    look.code_line = s.look.code_line;
    look.is_compact = s.look.is_compact;
    if look == s.look {
        return false;
    }
    s.look = look;
    // The next poll tells the system the appearance of the theme.
    s.bell.ring();
    true
}

/// Does a command of the schemes.
pub fn run(s: &mut State, command: &str, args: Vec<Argument>, tx: &mut Tx) -> Done {
    match command {
        QUICK_SWITCH if s.schemes.is_open() => close(s, tx),
        QUICK_SWITCH => open(s, tx),
        ZOOM_IN => write_zoom(s, stepped(chosen_zoom(s), true)),
        ZOOM_OUT => write_zoom(s, stepped(chosen_zoom(s), false)),
        ZOOM_RESET => write_zoom(s, zoom_setting(s).1),
        _ => return Done::NotMine(args),
    }
    Done::Did(Ok(()))
}

fn write_zoom(s: &State, percent: i64) {
    write(s, zoom_setting(s).0, Value::Integer(percent));
}

/// The next size; the last one stays.
fn stepped(now: i64, is_bigger: bool) -> i64 {
    let mut sizes = ZOOMS.iter().map(|(percent, _)| *percent);
    let next = match is_bigger {
        true => sizes.find(|percent| *percent > now),
        false => sizes.rfind(|percent| *percent < now),
    };
    next.unwrap_or(now)
}

/// Writes a value into the settings of the person, as a choice of the theme always did: the file of a project changes only
/// in the settings window, where it is seen.
fn write(s: &State, key: &str, value: Value) {
    let Some(project) = &s.project else {
        return;
    };
    let messages = project.messages.clone();
    match project.settings.set(SettingsLayer::User, key, value) {
        Ok(call) => project.runtime.spawn(Box::pin(async move {
            if let Err(error) = call.await {
                messages.command_failed(error);
            }
        })),
        Err(error) => messages.command_failed(error),
    }
}

fn open(s: &mut State, tx: &mut Tx) {
    s.schemes.open = Some(Open {
        group: None,
        lines: Vec::new(),
        selected: 0,
        return_to: tx.focused().map(str::to_owned),
    });
    show(s, None, tx);
    tx.focus(LIST_ID, false);
    tx.animated();
}

/// Closes the list; the window has what the settings say.
fn close(s: &mut State, tx: &mut Tx) {
    let Some(open) = s.schemes.open.take() else {
        return;
    };
    leave_the_tried(s);
    if let Some(before) = open.return_to {
        tx.focus(before, false);
    }
    tx.animated();
}

/// The colors of the settings again; the zoom follows at the next poll.
fn leave_the_tried(s: &mut State) {
    if s.project.is_some() {
        let look = theme::of_window(s);
        put(s, look);
    }
}

/// Shows the choices of a group, or the groups, with the one that counts now highlighted.
fn show(s: &mut State, group: Option<Group>, tx: &mut Tx) {
    let lines = match group {
        None => vec![
            Line {
                title: t!("quick_switch.theme").into_owned(),
                choice: Choice::Group(Group::Theme),
            },
            Line {
                title: t!("quick_switch.color_scheme").into_owned(),
                choice: Choice::Group(Group::Colors),
            },
            Line {
                title: t!("quick_switch.zoom").into_owned(),
                choice: Choice::Group(Group::Zoom),
            },
            Line {
                title: t!("quick_switch.view_mode").into_owned(),
                choice: Choice::Group(Group::View),
            },
        ],
        Some(Group::Theme) => themes(s),
        Some(Group::Colors) => colors(s),
        Some(Group::Zoom) => {
            let line = |(percent, _): &(i64, &str)| Line {
                title: format!("{percent}%"),
                choice: Choice::Zoom(*percent),
            };
            ZOOMS.iter().map(line).collect()
        }
        Some(Group::View) => modes(),
    };
    let Some(open) = &s.schemes.open else {
        return;
    };
    // Back among the groups, the one that was left is highlighted.
    let now = match (group, open.group) {
        (None, Some(left)) => Some(Choice::Group(left)),
        (None, None) => None,
        (Some(Group::Theme), _) => Some(Choice::Theme(chosen_theme(s))),
        (Some(Group::Colors), _) => Some(Choice::Colors(color_schemes::chosen(s))),
        (Some(Group::Zoom), _) => Some(Choice::Zoom(chosen_zoom(s))),
        (Some(Group::View), _) => Some(Choice::View(s.view_modes.mode())),
    };
    let selected = lines
        .iter()
        .position(|line| Some(&line.choice) == now.as_ref());
    if let Some(open) = &mut s.schemes.open {
        open.group = group;
        open.lines = lines;
        open.selected = selected.unwrap_or(0);
        tx.scroll_into_view(line_key(open.selected));
    }
}

fn chosen_theme(s: &State) -> String {
    let project = s.project.as_ref();
    let value = project.map(|project| project.settings.get(THEME_SETTING.into()));
    match value {
        Some(Ok(Value::Text(id))) => id,
        _ => String::new(),
    }
}

/// The themes of the plugins by their names, after the one that follows the system.
fn themes(s: &State) -> Vec<Line> {
    let as_the_system = Line {
        title: t!("quick_switch.as_the_system").into_owned(),
        choice: Choice::Theme(String::new()),
    };
    let mut lines = vec![as_the_system];
    if let Some(project) = &s.project {
        let registry = &project.registry;
        lines.extend(registry.all::<Theme>().into_iter().map(|entry| Line {
            title: registry.text(entry.plugin.as_str(), &entry.value.name_key, "en"),
            choice: Choice::Theme(entry.value.id.clone()),
        }));
    }
    lines
}

/// The color schemes of the person by their names, after the colors of the theme.
fn colors(s: &State) -> Vec<Line> {
    let of_the_theme = Line {
        title: t!("quick_switch.as_the_theme").into_owned(),
        choice: Choice::Colors(String::new()),
    };
    let own = s.color_schemes.names().into_iter().map(|name| Line {
        title: name.clone(),
        choice: Choice::Colors(name),
    });
    std::iter::once(of_the_theme).chain(own).collect()
}

/// The view modes. They are not tried by the highlight: the full screen comes and goes with a movement of the system.
fn modes() -> Vec<Line> {
    let line = |mode: Mode| Line {
        title: match mode {
            Mode::Normal => t!("quick_switch.normal"),
            Mode::DistractionFree => t!("quick_switch.distraction_free"),
            Mode::Zen => t!("quick_switch.zen"),
            Mode::Presentation => t!("quick_switch.presentation"),
        }
        .into_owned(),
        choice: Choice::View(mode),
    };
    Mode::ALL.map(line).into()
}

/// Moves the highlight; around the ends.
fn step(s: &mut State, by: isize, tx: &mut Tx) {
    if let Some(open) = &mut s.schemes.open {
        let count = open.lines.len().max(1) as isize;
        open.selected = (open.selected as isize + by).rem_euclid(count) as usize;
        tx.scroll_into_view(line_key(open.selected));
    }
    s.bell.ring();
}

/// Goes into a group, or writes the choice into the settings and closes the list.
fn choose(s: &mut State, line: usize, tx: &mut Tx) {
    let open = s.schemes.open.as_ref();
    let Some(line) = open.and_then(|open| open.lines.get(line)) else {
        return;
    };
    match line.choice.clone() {
        Choice::Group(group) => return show(s, Some(group), tx),
        Choice::Theme(id) => write(s, THEME_SETTING, Value::Text(id)),
        Choice::Colors(name) => write(s, color_schemes::SETTING, Value::Text(name)),
        Choice::Zoom(percent) => write_zoom(s, percent),
        Choice::View(mode) => {
            close(s, tx);
            return view_modes::enter(s, mode, tx);
        }
    }
    close(s, tx);
}

fn on_key(s: &mut State, event: &KeyEvent, tx: &mut Tx) -> bool {
    let Some(open) = &s.schemes.open else {
        return false;
    };
    let (selected, is_inside) = (open.selected, open.group.is_some());
    match event.key {
        Key::Down => step(s, 1, tx),
        Key::Up => step(s, -1, tx),
        Key::Enter => choose(s, selected, tx),
        // Into a group and out of it, as in a menu.
        Key::Right if !is_inside => choose(s, selected, tx),
        Key::Left if is_inside => {
            leave_the_tried(s);
            show(s, None, tx);
        }
        // The number of a line.
        Key::Text(ref typed) => match typed.parse::<usize>() {
            Ok(number @ 1..=NUMBERED) => choose(s, number - 1, tx),
            _ => return false,
        },
        _ => return false,
    }
    true
}

fn pointed_at(s: &mut State, line: usize) {
    if let Some(open) = &mut s.schemes.open
        && open.selected != line
    {
        open.selected = line;
        s.bell.ring();
    }
}

/// The list, over a window that stays as bright as it is: a person looks at the theme they try.
pub fn overlay(s: &State, _cx: &mut Cx<State>) -> Option<El> {
    let open = s.schemes.open.as_ref()?;
    let look = &s.look;
    let title = match open.group {
        None => t!("quick_switch.title"),
        Some(Group::Theme) => t!("quick_switch.theme"),
        Some(Group::Colors) => t!("quick_switch.color_scheme"),
        Some(Group::Zoom) => t!("quick_switch.zoom"),
        Some(Group::View) => t!("quick_switch.view_mode"),
    };
    let lines = open.lines.iter().enumerate();
    let lines = lines.map(|(at, line)| line_view(line, at, open.selected == at, look));
    let height = open.lines.len() as f32 * LINE + 2. * LIST_PADDING;
    let rows = col()
        .key(ROWS_ID)
        .role("listbox")
        .label(title.clone().into_owned())
        .h(height.min(IN_SIGHT))
        .scroll(ScrollSpec::default())
        .child(col().padding(LIST_PADDING).children(lines));
    let card = surface::card(look.popup(), look)
        .key(LIST_ID)
        .role("dialog")
        .label(title.clone().into_owned())
        .w(WIDTH)
        .instant_changes()
        .focusable(true)
        .no_focus_ring()
        .modal_tx(true, |s: &mut State, tx: &mut Tx| close(s, tx))
        .on_key(on_key)
        .child(surface::heading(&title, look).justify_center())
        .child(scroll_bars::down(rows, look));
    let layer = col()
        .key("quick-switch-layer")
        .pin(Some(0.), Some(0.), Some(0.), Some(0.))
        .items_center()
        .child(el().h_frac(0.25).shrink_by(1000.))
        .child(card);
    Some(layer)
}

fn line_view(line: &Line, at: usize, is_on: bool, look: &Look) -> El {
    let number = match at < NUMBERED {
        true => (at + 1).to_string(),
        false => String::new(),
    };
    let leads_on = matches!(line.choice, Choice::Group(_));
    let arrow = leads_on.then(|| {
        icons::chevron(false)
            .element(look.dark, 14., Some(look.muted()))
            .a11y_hidden()
    });
    row()
        .key(line_key(at))
        .role("option")
        .label(line.title.clone())
        .says_selected(is_on)
        .h(LINE)
        .px(ROW_PADDING)
        .gap(8.)
        .center_y()
        .radius(surface::ROW_RADIUS)
        .fill(surface::row_ground(is_on, look))
        .on_pointer_move(move |s: &mut State, _: PointerPress| pointed_at(s, at))
        .on_press(move |s: &mut State, tx: &mut Tx| choose(s, at, tx))
        .child(
            text(number)
                .w(12.)
                .font(TEXT)
                .color(look.muted())
                .a11y_hidden(),
        )
        .child(
            text(line.title.as_str())
                .truncate()
                .shrink()
                .font(TEXT)
                .color(look.popup_text())
                .a11y_hidden(),
        )
        .child(el().grow(1.))
        .children(arrow)
}

/// The scenes of the list for the pictures.
pub const SCENES: &[Scene] = &[("u5-quick-switch", |s| {
    let line = |title: std::borrow::Cow<str>, group| Line {
        title: title.into_owned(),
        choice: Choice::Group(group),
    };
    s.schemes.open = Some(Open {
        group: None,
        lines: vec![
            line(t!("quick_switch.theme"), Group::Theme),
            line(t!("quick_switch.color_scheme"), Group::Colors),
            line(t!("quick_switch.zoom"), Group::Zoom),
            line(t!("quick_switch.view_mode"), Group::View),
        ],
        selected: 0,
        return_to: None,
    });
})];
