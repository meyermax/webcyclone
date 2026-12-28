//! What plugins mark in the text beyond diagnostics (PL-8, `decorations.wit`, docs/decisions/0075, 0213): the store of the
//! core keeps what each decoration source set, the texts in sight show it.
//!
//! - The underlines, the struck out, the faded and the colored words and the grounds behind them are painted with the
//!   text; a ground is its color at [`FILL`], so that the words stay readable in every theme.
//! - An icon stands in a lane of its own after the numbers, one of a line; a press runs its command. The lane is there
//!   while a plugin with a decoration source listens to documents of the language, so the text does not move when the first
//!   icon comes, and a text that no plugin marks has no empty place.
//! - A mark of the ruler is on the stripe at the right edge (`code_view::stripe`).
//!
//! The marks move with the edits until the plugin sets others. Where several meet, the ones of the source registered later
//! lie over the earlier ones, and in one source a later one of its list over an earlier one; an icon of a line is the
//! first one.

use std::{ops::Range, rc::Rc, sync::Arc};

use rune::{Color, Cursor, El, TextDecoration, TextHighlight, Tx, el};
use webcyclone_core::{
    DecorationsStore, Entry, ExtensionPoint, Registry, SourceDecorations,
    api::{
        decorations::{DecorationKind, DecorationSource},
        listeners::DocumentListener,
        search::CommandTarget,
        themes::ColorRole,
    },
};
use webcyclone_view_api::{Look, PRIVATE};

use super::{
    Tab, code_view::rows::Rows, splits::view::enter_tab, text, text::Change, view::PAD_Y, words,
};
use crate::{
    bell::{Inbox, answer_of, forward},
    icons,
    project::Project,
    whose,
    window::State,
};

/// The width of the lane of the icons and the size of a picture in it.
pub const LANE: f32 = 16.;
const PICTURE: f32 = 12.;
/// How much of its color a ground has.
const FILL: f32 = 0.3;

/// The key of the icon of a line.
pub fn icon_key(line: usize) -> String {
    format!("plugin-mark-{}", line + 1)
}

/// An icon on the margin.
#[derive(Clone, Debug, PartialEq)]
pub struct Sign {
    pub icon: icons::Shown,
    /// What it says, with whose it is; a plugin that says nothing about it is named still.
    pub tooltip: String,
    pub command: Option<CommandTarget>,
    /// Its plugin may show what no agent reads (SEC-1).
    is_private: bool,
}

/// How a place of the text looks.
#[derive(Clone, Debug, PartialEq)]
pub enum Paint {
    Underline { is_wavy: bool, color: ColorRole },
    Strikethrough,
    Faded,
    Text(ColorRole),
    Ground(ColorRole),
    Sign(Box<Sign>),
    Ruler(ColorRole),
}

/// A mark: its bytes, which move with the edits, and the line it begins on.
#[derive(Clone, Debug, PartialEq)]
pub struct Mark {
    pub range: Range<usize>,
    pub line: usize,
    pub paint: Paint,
}

/// What came of a look at the store: the marks for a version of the text.
type Answer = (u32, Vec<Mark>);

/// What the part keeps for the window: the news about the marks and about their sources.
#[derive(Default)]
pub struct InWindow {
    news: Option<Inbox<std::collections::BTreeSet<String>>>,
    sources: Option<Inbox<webcyclone_core::Change>>,
    /// Which documents the plugins with a decoration source hear about.
    marked: Vec<Marked>,
}

/// The documents that a plugin with a decoration source may mark.
#[derive(Clone, Debug, PartialEq)]
enum Marked {
    Every,
    Of(Vec<String>),
}

impl Marked {
    /// One that listens to no documents may still mark any.
    fn by(registry: &Registry) -> Vec<Self> {
        let listeners = registry.all::<DocumentListener>();
        let sources = registry.all::<DecorationSource>().into_iter();
        let of_a_source = |source: Arc<Entry<DecorationSource>>| {
            let own = listeners.iter().filter(|it| it.plugin == source.plugin);
            let languages: Vec<&Vec<String>> = own.map(|it| &it.value.languages).collect();
            match languages.is_empty() || languages.iter().any(|it| it.is_empty()) {
                true => Self::Every,
                false => Self::Of(languages.into_iter().flatten().cloned().collect()),
            }
        };
        sources.map(of_a_source).collect()
    }

    fn has(&self, language: &str) -> bool {
        match self {
            Self::Every => true,
            Self::Of(languages) => languages.iter().any(|own| own == language),
        }
    }
}

/// What the part keeps for a tab.
#[derive(Default)]
pub struct InTab {
    /// In the order they are painted: a later one lies over an earlier one.
    marks: Rc<Vec<Mark>>,
    /// The file they are of: one that has another name now has none of the old ones.
    file: String,
    /// The store was looked at since something changed there.
    is_known: bool,
    asking: Option<Inbox<Answer>>,
    has_a_lane: bool,
}

impl InTab {
    pub(in crate::editor) fn has_a_lane(&self) -> bool {
        self.has_a_lane
    }

    #[cfg(any(test, feature = "testing"))]
    pub fn marks(&self) -> &[Mark] {
        &self.marks
    }

    /// The marks of the ruler: the lines of each and its color.
    pub(in crate::editor) fn of_the_ruler(&self) -> impl Iterator<Item = (usize, ColorRole)> {
        self.marks.iter().filter_map(|mark| match mark.paint {
            Paint::Ruler(color) => Some((mark.line, color)),
            _ => None,
        })
    }
}

/// Follows the store: the texts in sight ask for their marks when a plugin sets others. Whether anything looks another way.
pub fn poll(s: &mut State) -> bool {
    let Some(project) = &s.project else {
        return false;
    };
    let store = &project.services.decorations;
    let own = &mut s.editor.parts.plugin_marks;
    let is_first = own.news.is_none();
    let news = own.news.get_or_insert_with(|| {
        forward(&*project.runtime, &s.bell, store.subscribe(), |news| {
            Box::pin(news.next())
        })
    });
    let changed_files = news.drain();
    let sources = own.sources.get_or_insert_with(|| {
        let changes = project.registry.subscribe();
        forward(&*project.runtime, &s.bell, changes, |changes| {
            Box::pin(changes.next())
        })
    });
    let came_or_went = sources.drain().into_iter().any(|change| {
        matches!(
            change,
            webcyclone_core::Change::Added {
                point: ExtensionPoint::DecorationSources,
                ..
            } | webcyclone_core::Change::Removed {
                point: ExtensionPoint::DecorationSources,
                ..
            }
        )
    });
    if is_first || came_or_went {
        own.marked = Marked::by(&project.registry);
    }
    let marked = std::mem::take(&mut own.marked);
    for tab in &mut s.editor.tabs {
        if came_or_went || changed_files.iter().any(|files| files.contains(&tab.name)) {
            tab.parts.plugin_marks.is_known = false;
        }
    }
    let mut changed = false;
    for id in s.editor.texts_in_sight() {
        let Some(tab) = s.editor.tabs.iter_mut().find(|tab| tab.id == id) else {
            continue;
        };
        let has_a_lane = marked.iter().any(|it| it.has(&tab.language));
        let had_it = std::mem::replace(&mut tab.parts.plugin_marks.has_a_lane, has_a_lane);
        changed |= had_it != has_a_lane;
        changed |= follow(tab, project, &s.bell);
    }
    s.editor.parts.plugin_marks.marked = marked;
    changed
}

/// Takes the marks that were asked for, and asks for others when there are some.
fn follow(tab: &mut Tab, project: &Project, bell: &crate::bell::Bell) -> bool {
    let own = &mut tab.parts.plugin_marks;
    if own.file != tab.name {
        *own = InTab {
            file: tab.name.clone(),
            has_a_lane: own.has_a_lane,
            ..InTab::default()
        };
    }
    let answer = own.asking.as_ref().and_then(|inbox| inbox.drain().pop());
    let mut changed = false;
    if let Some((version, marks)) = answer {
        own.asking = None;
        match version == tab.version {
            true => {
                changed = *own.marks != marks;
                own.marks = Rc::new(marks);
            }
            // The text was edited meanwhile: the store moves them to the text of now.
            false => own.is_known = false,
        }
    }
    if own.is_known || own.asking.is_some() {
        return changed;
    }
    own.is_known = true;
    let store = project.services.decorations.clone();
    let registry = project.registry.clone();
    let (name, version, content): (String, u32, Arc<str>) =
        (tab.name.clone(), tab.version, tab.snapshot.clone());
    // Ten thousand marks take a moment: not on the thread that draws.
    let looked = async move {
        (
            version,
            marks_of(&store, &registry, &name, version, &content),
        )
    };
    own.asking = Some(answer_of(project, bell, looked));
    changed
}

/// The marks of a text, in the order they are painted.
fn marks_of(
    store: &DecorationsStore,
    registry: &Registry,
    name: &str,
    version: u32,
    content: &str,
) -> Vec<Mark> {
    let sets = store.at(name, version).into_iter();
    let of_now = sets.filter(|set| set.version.is_none_or(|of| of == version));
    let locale = rust_i18n::locale();
    let mut marks: Vec<Mark> = Vec::new();
    for set in of_now {
        placed(&set, registry, &locale, content, &mut marks);
    }
    marks
}

fn placed(
    set: &SourceDecorations,
    registry: &Registry,
    locale: &str,
    content: &str,
    marks: &mut Vec<Mark>,
) {
    let is_private = registry.may_show_private(&set.plugin);
    let last_line = content.matches('\n').count();
    // The places of a list are near one another as a rule: each is counted from the one before.
    let mut near = (0, 0);
    for decoration in &*set.decorations {
        let start = text::offset_near(content, decoration.range.start, near);
        let line = decoration.range.start.line as usize;
        near = (start, line);
        let end = text::offset_near(content, decoration.range.end, near).max(start);
        let paint = match &decoration.kind {
            DecorationKind::Underline(it) => Paint::Underline {
                is_wavy: it.wavy,
                color: it.color,
            },
            DecorationKind::Strikethrough => Paint::Strikethrough,
            DecorationKind::Faded => Paint::Faded,
            DecorationKind::TextColor(color) => Paint::Text(*color),
            DecorationKind::Background(color) => Paint::Ground(*color),
            DecorationKind::Ruler(color) => Paint::Ruler(*color),
            DecorationKind::GutterIcon(it) => {
                let said = it.tooltip.as_ref();
                let said = said.map(|said| registry.message(&set.plugin, said, locale));
                let tooltip = match said {
                    Some(said) => whose::said_with(registry, &set.plugin, &said),
                    None => whose::full(registry, &set.plugin).unwrap_or_default(),
                };
                Paint::Sign(Box::new(Sign {
                    icon: icons::of_plugin(registry, &set.plugin, &it.icon),
                    tooltip,
                    command: it.command.clone(),
                    is_private,
                }))
            }
        };
        marks.push(Mark {
            range: start..end,
            line: line.min(last_line),
            paint,
        });
    }
}

/// The text of a tab is another version: its marks go with it. What is typed at either end of a mark does not widen it, what
/// is typed inside does, as the store of the core moves them (`moved_range`).
pub fn edited(tab: &mut Tab, change: &Change) {
    let own = &mut tab.parts.plugin_marks;
    if own.marks.is_empty() {
        return;
    }
    let replaced = &change.replaced;
    let shift = |at: usize| at + change.inserted - replaced.len();
    let is_insertion = replaced.is_empty();
    for mark in Rc::make_mut(&mut own.marks) {
        let Range { start, end } = mark.range;
        let is_before = start < replaced.start || !is_insertion && start == replaced.start;
        let new_start = match start {
            start if is_before => start,
            start if start >= replaced.end => shift(start),
            _ => replaced.start,
        };
        let new_end = match end {
            end if end <= replaced.start => end,
            end if end >= replaced.end => shift(end),
            _ => replaced.start + change.inserted,
        };
        if !is_before {
            mark.line = match start >= replaced.end {
                true => mark.line.saturating_add_signed(change.lines),
                // Its beginning went with the text around it.
                false => change.edit.range.start.line as usize,
            };
        }
        mark.range = new_start..new_end.max(new_start);
    }
}

/// The marks whose text is in sight, for what is painted with the text.
fn in_sight<'a>(s: &State, tab: &'a Tab) -> impl Iterator<Item = &'a Mark> {
    let own = &tab.parts.plugin_marks;
    // Between a key and the next frame the text is newer than its snapshot.
    let is_of_now = tab.edit.text.len() == tab.snapshot.len();
    let marks: &[Mark] = match is_of_now {
        true => &own.marks,
        false => &[],
    };
    let parts = match marks.is_empty() {
        true => Vec::new(),
        false => {
            let line = s.code_font.style().line_px();
            words::in_sight(tab, &tab.rows(), line, s.editor.height.points_of(tab.id))
        }
    };
    marks.iter().filter(move |mark| {
        let mut parts = parts.iter();
        parts.any(|part| mark.range.start < part.end && part.start < mark.range.end)
    })
}

/// Colors and grounds.
pub fn highlights(s: &State, tab: &Tab) -> Vec<TextHighlight> {
    let look = &s.look;
    let painted = in_sight(s, tab).filter_map(|mark| {
        let (ground, color) = match mark.paint {
            Paint::Faded => (Color::TRANSPARENT, Some(look.muted())),
            Paint::Text(color) => (Color::TRANSPARENT, Some(look.color(color))),
            Paint::Ground(color) => (look.color(color).alpha(FILL), None),
            _ => return None,
        };
        let highlight = TextHighlight::new(mark.range.clone(), ground);
        let highlight = highlight.pad(0.).vpad(0.);
        Some(match color {
            Some(color) => highlight.color(color),
            None => highlight,
        })
    });
    painted.collect()
}

/// Lines under and through the words.
pub fn decorations(s: &State, tab: &Tab) -> Vec<TextDecoration> {
    let look = &s.look;
    let drawn = in_sight(s, tab).filter_map(|mark| {
        let range = mark.range.clone();
        Some(match mark.paint {
            Paint::Underline { is_wavy, color } => {
                let line = TextDecoration::underline(range).color(look.color(color));
                match is_wavy {
                    true => line.wavy(),
                    false => line,
                }
            }
            Paint::Strikethrough => TextDecoration::strikethrough(range).color(look.text()),
            _ => return None,
        })
    });
    drawn.collect()
}

/// The icons of the lines in sight; their lane begins at `left`.
pub(in crate::editor) fn icons_of(
    tab: &Tab,
    rows: &Rows,
    look: &Look,
    left: f32,
    line: f32,
    height: f32,
) -> Vec<El> {
    let marks = &tab.parts.plugin_marks.marks;
    if marks.is_empty() {
        return Vec::new();
    }
    let in_sight = words::rows_in_sight(tab, rows, line, height);
    let mut taken = std::collections::BTreeSet::new();
    let id = tab.id;
    let signs = marks.iter().filter_map(|mark| match &mark.paint {
        // One of a line, and none of a line that a fold hides.
        Paint::Sign(sign) if !rows.is_hidden(mark.line) => {
            let row = rows.of(mark.line);
            (in_sight.contains(&row) && taken.insert(mark.line)).then_some((mark.line, row, sign))
        }
        _ => None,
    });
    let drawn = signs.map(|(at, row, sign)| {
        let icon = el()
            .key(icon_key(at))
            .pin(Some(left), Some(PAD_Y + row as f32 * line), None, None)
            .w(LANE)
            .h(line)
            .center()
            .label(sign.tooltip.clone())
            .help(sign.tooltip.clone())
            .child(sign.icon.element(look.dark, PICTURE, None).a11y_hidden());
        let icon = match sign.is_private {
            true => icon.test_id(PRIVATE),
            false => icon,
        };
        let Some(command) = sign.command.clone() else {
            return icon.role("img");
        };
        icon.role("button")
            .cursor(Cursor::Pointer)
            .preserve_focus_on_press(true)
            .on_press(move |s: &mut State, _: &mut Tx| press(s, id, &command))
    });
    drawn.collect()
}

/// An icon was pressed: its command runs as one of the person.
fn press(s: &mut State, id: u64, target: &CommandTarget) {
    enter_tab(&mut s.editor, id);
    let Some(project) = &s.project else {
        return;
    };
    let (command, args) = (target.command.clone(), target.arguments.clone());
    if let Err(error) = project.runner.execute_by_person(command, args) {
        project.messages.command_refused(error);
    }
}

#[cfg(test)]
mod tests;
