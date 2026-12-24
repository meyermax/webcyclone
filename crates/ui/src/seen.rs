//! What the person sees in the window, for an agent of the control API (RS-4, docs/decisions/0165): the elements of the
//! last frame as a screen reader is told of them, and the pixels of a frame.
//!
//! Rune keeps both itself, in every build: nothing is drawn, built or kept while nobody asks. What an agent does not read
//! is taken out here, where the elements are known: what a view marked [`PRIVATE`] — the terminal — and what the person
//! typed into a field. The document of an editor is not typed into a field: an agent reads its text with
//! `documents.text`, so a picture shows it, and the elements name it.

use rune::{Color, ElementInfo, FramePixels, Tx};
use webcyclone_view_api::{CHECKED, PRIVATE, SELECTED, UNCHECKED};

use crate::window::State;

/// The least part of an element the person can see: less is on its way out.
const LEAST_OPACITY: f32 = 0.05;

/// The start of the key of what shows the text of a document: the field of an editor (`editor::view::text_key`), its lines
/// that stay at the top, what a fold hides. An agent reads the text by the methods of the documents, not here.
pub(crate) const DOCUMENT: &str = "editor-text-";

/// A rectangle in points from the corner of the window: left, top, width, height.
pub type Rect = [f32; 4];

/// What the window shows.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Seen {
    /// The width and the height of the window in points.
    pub size: [f32; 2],
    /// Any of the window is on the screen; if not, the elements are the ones of its last frame.
    pub visible: bool,
    pub elements: Vec<Element>,
    /// What an agent does not read, where the person sees it.
    pub withheld: Vec<Rect>,
}

/// An element that says something or that the person acts on.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Element {
    /// How deep it is among the elements given.
    pub depth: u32,
    pub role: &'static str,
    pub id: Option<String>,
    pub name: Option<String>,
    /// The text drawn, when the name does not say it.
    pub text: Option<String>,
    pub description: Option<String>,
    /// The part on the screen.
    pub rect: Rect,
    pub focused: bool,
    pub selected: bool,
    pub disabled: bool,
    pub busy: bool,
    pub expanded: Option<bool>,
    pub checked: Option<bool>,
    /// It shows what an agent does not read.
    pub withheld: bool,
}

/// Reads what the window shows: `done` runs on the main thread, after the job that asks.
pub fn look(tx: &mut Tx, done: impl FnOnce(Seen) + 'static) {
    read(tx, |seen, _| done(seen));
}

fn read(tx: &mut Tx, done: impl FnOnce(Seen, &mut Tx) + 'static) {
    tx.read_elements(move |_: &mut State, elements, tx| {
        done(Seen::of(elements, tx.window_visible()), tx);
    });
}

/// What the elements of a frame are read for: about each one, what the ones it is in say.
#[derive(Clone, Copy, Default)]
struct Around {
    /// In what a view marked private.
    private: bool,
    /// In the text of an editor.
    document: bool,
    /// In a field, or one itself.
    field: bool,
    /// The index of the nearest element given, and the depth of what is in it.
    given: Option<usize>,
    depth: u32,
}

impl Seen {
    pub(crate) fn of(all: &[ElementInfo], visible: bool) -> Self {
        let mut seen = Self {
            size: all
                .first()
                .map_or([0.; 2], |window| [window.rect[2], window.rect[3]]),
            visible,
            ..Self::default()
        };
        let mut around: Vec<Around> = Vec::with_capacity(all.len());
        for element in all {
            // A parent comes before what is in it.
            let outer = element
                .parent
                .and_then(|parent| around.get(parent).copied())
                .unwrap_or_default();
            let mut here = outer;
            here.document |= element
                .key
                .as_deref()
                .is_some_and(|key| key.starts_with(DOCUMENT));
            here.private |= element.test_id.as_deref() == Some(PRIVATE);
            let is_field = is_field(element);
            here.field |= is_field;
            let rect = in_the_window(element.visible, seen.size);
            let on_screen = rect[2] > 0.
                && rect[3] > 0.
                && element.opacity * element.layer_opacity >= LEAST_OPACITY;
            // Rune tells a place of a text on a ground of its own as an element with its words: of a field too.
            // What shows the text and is no field — a popup — is named by its words.
            let is_of_the_text = here.document && !is_field || outer.field && element.role == MARK;
            if on_screen && !outer.private && !is_of_the_text {
                let typed = is_field && !here.document;
                if here.private || typed {
                    seen.withheld.push(rect);
                }
                let above = here.given.map(|at| &seen.elements[at]);
                if let Some(mut given) = given(element, above, here.private) {
                    given.depth = here.depth;
                    given.rect = rect;
                    given.withheld = here.private || typed;
                    here.given = Some(seen.elements.len());
                    here.depth += 1;
                    seen.elements.push(given);
                }
            }
            around.push(here);
        }
        seen
    }

    /// The element `id` with what is in it, its depth counted from it; `None`: it is not on the screen.
    pub fn under(&self, id: &str) -> Option<&[Element]> {
        let first = self
            .elements
            .iter()
            .position(|element| element.id.as_deref() == Some(id))?;
        let depth = self.elements[first].depth;
        let inside = self.elements[first + 1..]
            .iter()
            .take_while(|element| element.depth > depth)
            .count();
        Some(&self.elements[first..=first + inside])
    }
}

/// The part of `visible` in a window of this size: Rune cuts an element by what scrolls and clips, not by the window.
fn in_the_window([x, y, w, h]: Rect, [width, height]: [f32; 2]) -> Rect {
    let (left, top) = (x.clamp(0., width), y.clamp(0., height));
    let (right, bottom) = ((x + w).clamp(0., width), (y + h).clamp(0., height));
    [left, top, right - left, bottom - top]
}

/// The role of a place of a text on a ground of its own.
const MARK: &str = "mark";

/// Whether the person types into the element: what it has is theirs. A place of a field says the caret and the selection
/// of the field, and is none.
fn is_field(element: &ElementInfo) -> bool {
    if element.role == MARK {
        return false;
    }
    let role = matches!(
        element.role,
        "textbox" | "searchbox" | "combobox" | "spinbutton"
    );
    role || element.edit_range.is_some() || element.caret.is_some()
}

/// The text without what the view of Markdown of rune-kit puts into it for its own sake: the marks that keep the order of
/// the letters of a `code`, the two narrow spaces on each side that are the room of its ground, the place where a line may
/// break before it. An agent that looks for `name` in "the `name` of it" finds it, and reads no invisible characters.
pub(crate) fn said(text: &str) -> String {
    const ROOM: &str = "\u{202f}\u{202f}";
    let is_mark = |letter: char| matches!(letter, '\u{2066}'..='\u{2069}' | '\u{200b}');
    if !text.contains(is_mark) {
        return text.to_owned();
    }
    text.replace(ROOM, "").replace(is_mark, "")
}

/// The element as an agent reads it; `None`: it only holds other ones. `above`: the nearest one given that it is in.
fn given(element: &ElementInfo, above: Option<&Element>, private: bool) -> Option<Element> {
    let words = |text: &Option<String>| {
        let text = text.as_deref().map(said);
        text.filter(|text| !text.trim().is_empty())
    };
    let mut name = words(&element.accessible_name);
    let mut text = words(&element.text);
    let field = is_field(element);
    if field || private {
        text = None;
    }
    if private {
        name = None;
    }
    // Rune names a text by itself: it is said once.
    if !field && text.is_some() && name == text {
        name = None;
    }
    let holds = matches!(element.role, "group" | "generic" | "none" | "presentation");
    let silent = matches!(element.role, "text" | "icon" | "image");
    let speaks = name.is_some() || text.is_some();
    if !private && !speaks && (holds || silent) {
        return None;
    }
    // The text of a button whose name is the same text.
    let said_above = above.is_some_and(|above| text.is_some() && above.name == text);
    if element.role == "text" && element.key.is_none() && said_above {
        return None;
    }
    Some(Element {
        depth: 0,
        role: element.role,
        id: element.key.clone(),
        name,
        text,
        description: words(&element.description).filter(|_| !private),
        rect: [0.; 4],
        focused: element.focused,
        selected: element.item_selected || element.test_id.as_deref() == Some(SELECTED),
        disabled: element.disabled,
        busy: element.busy,
        expanded: element.expanded,
        checked: match element.test_id.as_deref() {
            Some(CHECKED) => Some(true),
            Some(UNCHECKED) => Some(false),
            _ => None,
        },
        withheld: false,
    })
}

/// Why there is no picture.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NoPicture {
    /// The system draws no frames of the window: minimized, hidden or covered whole.
    NotSeen,
    /// No element with the id is on the screen; the ids that are.
    NoElement(Vec<String>),
    /// The system does not give the pixels.
    Failed(String),
}

/// A frame of the window, with what an agent does not read still in it: [`Picture::png`] takes it out.
#[derive(Clone, Debug)]
pub struct Picture {
    frame: FramePixels,
    /// The part of the window the picture is of.
    part: Option<Rect>,
    withheld: Vec<Rect>,
    /// The color of the theme under everything, red, green, blue.
    underlay: [u8; 3],
}

/// Takes the next frame of the window, the part of it that the element `under` takes; `done` runs on the main thread.
/// The elements are read before the frame and after it, so that what an agent does not read is known wherever the frame
/// may have it.
pub fn picture(
    under: Option<String>,
    tx: &mut Tx,
    done: impl FnOnce(Result<Picture, NoPicture>) + 'static,
) {
    if !tx.window_visible() {
        return done(Err(NoPicture::NotSeen));
    }
    read(tx, move |before, tx| {
        let part = match under {
            None => None,
            Some(id) => match before.under(&id) {
                Some(found) => Some(found[0].rect),
                None => {
                    let ids = before.elements.into_iter().filter_map(|element| element.id);
                    return done(Err(NoPicture::NoElement(ids.collect())));
                }
            },
        };
        let mut withheld = before.withheld;
        tx.capture_frame(move |s: &mut State, frame, tx| {
            let underlay = bytes(s.look.underlay());
            let frame = match frame {
                Ok(frame) => frame,
                Err(error) => return done(Err(NoPicture::Failed(error.to_string()))),
            };
            read(tx, move |after, _| {
                for rect in after.withheld {
                    if !withheld.contains(&rect) {
                        withheld.push(rect);
                    }
                }
                done(Ok(Picture {
                    frame,
                    part,
                    withheld,
                    underlay,
                }));
            });
        });
    });
}

/// An opaque color as the pixels of a frame have it.
fn bytes(color: Color) -> [u8; 3] {
    let [red, green, blue, _] = color.premul_srgb(1.);
    [red, green, blue].map(|part| (part * 255.).round() as u8)
}

/// A picture an agent may see.
#[derive(Clone, Debug, PartialEq)]
pub struct Png {
    pub bytes: Vec<u8>,
    /// In pixels.
    pub width: u32,
    pub height: u32,
    /// Pixels a point.
    pub scale: f32,
    /// The left and the top of the picture in the window, in points.
    pub origin: [f32; 2],
    /// What is painted over, as it is in the window.
    pub withheld: Vec<Rect>,
}

/// What stands in the place of what an agent does not read: a gray no theme has.
const WITHHELD: [u8; 4] = [128, 128, 128, 255];

/// A part of a frame in pixels: from the left and the top, to the right and the bottom.
type Pixels = [usize; 4];

/// A picture without what an agent does not read, before it is a PNG.
struct Cut {
    frame: FramePixels,
    /// The left and the top of the picture in the window, in points.
    origin: [f32; 2],
    withheld: Vec<Rect>,
}

impl Picture {
    /// The PNG without what an agent does not read. Goes over every pixel: not on the main thread (AR-4). `None`: the
    /// part has no pixels.
    pub fn png(self) -> Option<Png> {
        let Cut {
            frame,
            origin,
            withheld,
        } = self.cut()?;
        Some(Png {
            bytes: frame.to_png()?,
            width: frame.width,
            height: frame.height,
            scale: frame.scale,
            origin,
            withheld,
        })
    }

    /// The part of the frame, with what an agent does not read painted over. Where the frame lets
    /// something through, the color of the theme is put under it, or the light texts of a dark theme would be unreadable
    /// wherever the picture is shown on white.
    fn cut(self) -> Option<Cut> {
        let Self {
            frame,
            part,
            mut withheld,
            underlay,
        } = self;
        let (width, height) = (frame.width as usize, frame.height as usize);
        let scale = frame.scale;
        // Rounded out to whole pixels: nothing of what is withheld is left at an edge.
        let pixels = |[x, y, w, h]: Rect| -> Pixels {
            let to = |edge: f32, most: usize| (edge.max(0.) as usize).min(most);
            [
                to((x * scale).floor(), width),
                to((y * scale).floor(), height),
                to(((x + w) * scale).ceil(), width),
                to(((y + h) * scale).ceil(), height),
            ]
        };
        let [left, top, right, bottom] = match part {
            Some(part) => pixels(part),
            None => [0, 0, width, height],
        };
        if left >= right || top >= bottom || frame.rgba.len() != width * height * 4 {
            return None;
        }
        let mut rgba = Vec::with_capacity((right - left) * (bottom - top) * 4);
        for y in top..bottom {
            rgba.extend_from_slice(&frame.rgba[(y * width + left) * 4..(y * width + right) * 4]);
        }
        for pixel in rgba.as_chunks_mut::<4>().0 {
            let alpha = u32::from(pixel[3]);
            for (part, under) in pixel.iter_mut().zip(underlay) {
                let mixed = u32::from(*part) * alpha + u32::from(under) * (255 - alpha);
                *part = ((mixed + 127) / 255) as u8;
            }
            pixel[3] = 255;
        }
        withheld.retain(|rect| {
            let [from_x, from_y, to_x, to_y] = pixels(*rect);
            let (from_x, to_x) = (from_x.max(left), to_x.min(right));
            let (from_y, to_y) = (from_y.max(top), to_y.min(bottom));
            if from_x >= to_x || from_y >= to_y {
                return false;
            }
            for y in from_y..to_y {
                let line = (y - top) * (right - left);
                let (from, to) = (line + from_x - left, line + to_x - left);
                for pixel in rgba[from * 4..to * 4].as_chunks_mut::<4>().0 {
                    *pixel = WITHHELD;
                }
            }
            true
        });
        Some(Cut {
            frame: FramePixels {
                width: (right - left) as u32,
                height: (bottom - top) as u32,
                scale,
                rgba: rgba.into(),
            },
            origin: [left as f32 / scale, top as f32 / scale],
            withheld,
        })
    }
}

#[cfg(test)]
mod plugin_tests;
#[cfg(test)]
mod tests;
