//! The tab of a picture (E49, ED-141, docs/decisions/0177): a native view of the plugin `editor` itself, so it is a tab
//! as the other ones, in the splits too. The file is read on a thread of the core and decoded by Rune on its own; the
//! numbers are in [`super::picture`].

use std::{
    borrow::Cow,
    cell::{Cell, RefCell},
    path::PathBuf,
    rc::Rc,
    sync::Arc,
};

use async_channel::{Receiver, Sender};
use rune::{
    Color, El, Image, ImageCache, ImageFilter, MagnifyEvent, Pixels, ScrollPos, TextStyle, Tx,
    TxHandler, Waker, WheelEvent, col, el, row, text,
};
use rust_i18n::t;
use webcyclone_core::{
    Runtime,
    api::{commands::Argument, errors::ApiError, themes::ColorRole},
    documents::disk::{self, Stamp},
};
use webcyclone_view_api::{Look, NativeView, not_open};

use super::picture;
use crate::{
    editor::{Editor, bring_to_front, requests::Where, splits, views},
    surface::{self, Face},
    tool_windows::Native,
    window::State,
};

/// The id of the `editor-view`; the key of a tab is the name of the file, as the documents have it.
pub const VIEW: &str = "editor.picture";

pub const ZOOM_IN: &str = "editor.picture-zoom-in";
pub const ZOOM_OUT: &str = "editor.picture-zoom-out";
pub const ACTUAL_SIZE: &str = "editor.picture-actual-size";
pub const FIT: &str = "editor.picture-fit";
pub const GRID: &str = "editor.picture-grid";
pub const CHESSBOARD: &str = "editor.picture-chessboard";
/// The commands of the tab in front, with their texts.
pub const COMMANDS: [(&str, &str); 6] = [
    (ZOOM_IN, "editor.kinds.commands.zoom_in"),
    (ZOOM_OUT, "editor.kinds.commands.zoom_out"),
    (ACTUAL_SIZE, "editor.kinds.commands.actual_size"),
    (FIT, "editor.kinds.commands.fit"),
    (GRID, "editor.kinds.commands.grid"),
    (CHESSBOARD, "editor.kinds.commands.chessboard"),
];

/// Not a command of the person: the file may be another one now.
const READ_AGAIN: &str = "read-again";

pub const SAID_ID: &str = "picture-said";
pub const IMAGE_ID: &str = "picture-image";
pub const GRID_ID: &str = "picture-grid";
pub const CHESSBOARD_ID: &str = "picture-chessboard";
pub const FAILED_ID: &str = "picture-failed";

/// The side of a cell of the chessboard under a picture that one sees through.
const CELL: f32 = 8.;
/// An SVG is drawn at twice its own size at first; a bigger one is drawn again, up to this many pixels at a side.
const DRAWN_AT_FIRST: f32 = 2.;
const MOST_PIXELS: f32 = 4096.;
/// How far a turn of the wheel with ⌘ goes for a factor of two, as Rune takes one with Ctrl.
const WHEEL: f32 = 200.;

/// The bytes of a file and the stamp they belong to.
type Read = (Vec<u8>, Stamp);

/// What the tab of a picture opens with.
pub struct Opened {
    pub name: String,
    pub file: PathBuf,
    /// `None`: the tab reads the file itself.
    pub read: Option<Read>,
}

/// Opens the tab of a picture, or brings the one there is to the front.
pub(in crate::editor) fn open(s: &mut State, opened: Opened, to: Where) {
    let bell = s.bell.clone();
    let editor = &mut s.editor;
    let Some(runtime) = editor.link.as_ref().map(|link| link.runtime.clone()) else {
        return;
    };
    let found = views::find(editor, VIEW, &opened.name);
    let is_new = found.is_none();
    let id = found.unwrap_or_else(|| {
        let name = opened.name.clone();
        let viewer = Viewer::new(opened, runtime);
        viewer.connect(Arc::new(move || bell.ring()));
        views::add(editor, VIEW, &name, Native::View(Box::new(viewer)))
    });
    let id = splits::tabs::place(editor, id, to, is_new);
    bring_to_front(editor, id);
}

/// The files that `is_touched` names changed on the disk: their pictures are read again.
pub(in crate::editor) fn look_again(editor: &Editor, is_touched: impl Fn(&str) -> bool) {
    for tab in &editor.views {
        if let (VIEW, Native::View(view)) = (tab.view.as_str(), &tab.native)
            && is_touched(&tab.key)
        {
            // The viewer has the command.
            let _ = view.run(READ_AGAIN, Vec::new());
        }
    }
}

/// How big the picture is shown.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Zoom {
    /// The whole picture is seen, whatever the size of the tab.
    Fitted,
    To(f32),
}

/// What the last frame showed: how far the picture was scrolled, in how much room.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Seen {
    scroll: [f32; 2],
    room: [f32; 2],
}

struct Picture {
    bytes: Arc<[u8]>,
    stamp: Stamp,
    image: Image,
    /// An SVG drawn for the scale it is shown at, with its bigger side in pixels.
    sharp: Option<(f32, Image)>,
}

impl Picture {
    /// The size of the picture itself; `None` until it is decoded.
    fn size(&self) -> Option<[f32; 2]> {
        let pixels = self.image.size();
        let pixels = pixels.map(|size| size.map(|side| side as f32));
        self.image.intrinsic_size().or(pixels)
    }
}

enum Content {
    Reading,
    Failed(String),
    Picture(Box<Picture>),
}

pub struct Viewer(Rc<Inner>);

struct Inner {
    name: String,
    file: PathBuf,
    runtime: Arc<dyn Runtime>,
    wake: RefCell<Option<Waker>>,
    images: RefCell<Option<ImageCache>>,
    send: Sender<Result<Read, String>>,
    came: Receiver<Result<Read, String>>,
    /// What was read before the viewer has the waker of the window.
    first: RefCell<Option<Read>>,
    content: RefCell<Content>,
    zoom: Cell<Zoom>,
    has_grid: Cell<bool>,
    has_chessboard: Cell<bool>,
    seen: Cell<Seen>,
    /// Where the next frame is scrolled to.
    scroll: Cell<Option<[f32; 2]>>,
    changed: Cell<bool>,
    /// How many of the images were decoded when the window was built last.
    decoded: Cell<usize>,
    /// The cells of the chessboard, and the lines of the grid for a number of pixels between them.
    cells: Pixels,
    lines: RefCell<Option<(u32, Pixels)>>,
}

impl Viewer {
    fn new(opened: Opened, runtime: Arc<dyn Runtime>) -> Self {
        let (send, came) = async_channel::unbounded();
        Self(Rc::new(Inner {
            name: opened.name,
            file: opened.file,
            runtime,
            wake: RefCell::default(),
            images: RefCell::default(),
            send,
            came,
            first: RefCell::new(opened.read),
            content: RefCell::new(Content::Reading),
            zoom: Cell::new(Zoom::Fitted),
            has_grid: Cell::new(false),
            has_chessboard: Cell::new(true),
            seen: Cell::default(),
            scroll: Cell::default(),
            changed: Cell::new(true),
            decoded: Cell::new(0),
            cells: cells(),
            lines: RefCell::default(),
        }))
    }
}

impl Inner {
    /// Reads the file, unless it is the one that is shown.
    fn read(&self) {
        let known = match &*self.content.borrow() {
            Content::Picture(picture) => Some(picture.stamp),
            _ => None,
        };
        let (file, name) = (self.file.clone(), self.name.clone());
        let send = self.send.clone();
        let wake = self.wake.borrow().clone();
        self.runtime.spawn(Box::pin(async move {
            if known.is_some() && disk::stamp(&file).ok() == known {
                return;
            }
            let read = disk::read_bytes(&file, &name).map_err(|error| error.message);
            let _ = send.send(read).await;
            if let Some(wake) = wake {
                wake();
            }
        }));
    }

    fn show(&self, (bytes, stamp): Read) {
        let bytes: Arc<[u8]> = bytes.into();
        let images = self.images.borrow();
        let Some(images) = images.as_ref() else {
            return;
        };
        let picture = Picture {
            image: images.load(bytes.clone()),
            bytes,
            stamp,
            sharp: None,
        };
        self.content.replace(Content::Picture(Box::new(picture)));
        self.change();
    }

    fn change(&self) {
        self.changed.set(true);
        if let Some(wake) = &*self.wake.borrow() {
            wake();
        }
    }

    fn size(&self) -> Option<[f32; 2]> {
        match &*self.content.borrow() {
            Content::Picture(picture) => picture.size(),
            _ => None,
        }
    }

    fn scale(&self, size: [f32; 2]) -> f32 {
        match self.zoom.get() {
            Zoom::Fitted => picture::fitted(size, self.seen.get().room),
            Zoom::To(scale) => scale,
        }
    }

    /// Shows the picture at a scale; what is under `at`, a point of the viewport, stays there. Without a point: what is in
    /// the middle.
    fn zoom(&self, at: Option<[f32; 2]>, to: impl Fn(f32) -> f32) {
        let Some(size) = self.size() else {
            return;
        };
        let Seen { scroll, room } = self.seen.get();
        let from = self.scale(size);
        let to = to(from);
        let at = at.unwrap_or(room.map(|side| side / 2.));
        self.zoom.set(Zoom::To(to));
        let scroll = picture::scroll_after(
            picture::Zoomed {
                size,
                room,
                from,
                to,
            },
            scroll,
            at,
        );
        self.scroll.set(Some(scroll));
        self.change();
    }

    fn run(&self, command: &str) -> bool {
        match command {
            ZOOM_IN => self.zoom(None, |scale| picture::stepped(scale, true)),
            ZOOM_OUT => self.zoom(None, |scale| picture::stepped(scale, false)),
            ACTUAL_SIZE => self.zoom(None, |_| 1.),
            FIT => {
                self.zoom.set(Zoom::Fitted);
                self.change();
            }
            GRID => {
                self.has_grid.set(!self.has_grid.get());
                self.change();
            }
            CHESSBOARD => {
                self.has_chessboard.set(!self.has_chessboard.get());
                self.change();
            }
            READ_AGAIN => self.read(),
            _ => return false,
        }
        true
    }

    /// Where the frame that is drawn now is scrolled to.
    fn saw(&self, at: ScrollPos) {
        let seen = Seen {
            scroll: at.offset,
            room: at.viewport,
        };
        let before = self.seen.replace(seen);
        // The scale of a fitted picture is of the room.
        if before.room != seen.room && self.zoom.get() == Zoom::Fitted {
            self.change();
        }
    }

    /// The image to draw at a scale: an SVG that is seen bigger than it was drawn is drawn again.
    fn image_at(&self, picture: &mut Picture, size: [f32; 2], scale: f32) -> Image {
        let side = size[0].max(size[1]);
        // Two pixels for a point: more than that no screen has.
        let wanted = (side * scale * 2.).log2().ceil().exp2().min(MOST_PIXELS);
        if picture::is_svg(&self.name) && wanted > side * DRAWN_AT_FIRST {
            let is_drawn = picture.sharp.as_ref().is_some_and(|(px, _)| *px == wanted);
            if !is_drawn && let Some(images) = &*self.images.borrow() {
                let image = images.svg(picture.bytes.clone(), wanted, 1.);
                picture.sharp = Some((wanted, image));
            }
            if let Some((_, sharp)) = &picture.sharp
                && sharp.is_ready()
                && sharp.error().is_none()
            {
                return sharp.clone();
            }
        }
        picture.image.clone()
    }

    /// The lines between the pixels, for the scale they are shown at.
    fn lines_at(&self, scale: f32) -> Pixels {
        // Two dots of the screen for a point.
        let side = (scale * 2.).round().max(2.) as u32;
        let mut lines = self.lines.borrow_mut();
        match &*lines {
            Some((of, pixels)) if *of == side => pixels.clone(),
            _ => {
                let pixels = grid(side);
                *lines = Some((side, pixels.clone()));
                pixels
            }
        }
    }
}

/// Four cells of the chessboard. The colors are the same in every theme: they are of the picture, not of the window.
fn cells() -> Pixels {
    const WHITE: [u8; 4] = [255, 255, 255, 255];
    const GRAY: [u8; 4] = [204, 204, 204, 255];
    Pixels::from_rgba(2, 2, [WHITE, GRAY, GRAY, WHITE].concat())
}

/// A pixel of a picture, `side` dots big, with a line at the left and at the top of it.
fn grid(side: u32) -> Pixels {
    const LINE: [u8; 4] = [128, 128, 128, 160];
    const NOTHING: [u8; 4] = [0; 4];
    let dots = (0..side).flat_map(|y| {
        (0..side).flat_map(move |x| match x == 0 || y == 0 {
            true => LINE,
            false => NOTHING,
        })
    });
    Pixels::from_rgba(side, side, dots.collect())
}

impl NativeView for Viewer {
    fn title(&self) -> String {
        let name = &self.0.name;
        name.rsplit('/').next().unwrap_or(name).to_owned()
    }

    fn view(&self, look: &Look) -> El {
        let inner = &self.0;
        let message = |words: String| {
            text(words.clone())
                .key(FAILED_ID)
                .role("alert")
                .label(words)
                .font(TextStyle::new(crate::theme::TEXT_SIZE, 400.))
                .color(look.color(ColorRole::Error))
                .padding(12.)
        };
        let why = |reason: &str| t!("editor.kinds.picture.failed", reason = reason).into_owned();
        let mut content = inner.content.borrow_mut();
        let picture = match &mut *content {
            Content::Reading => return col(),
            Content::Failed(reason) => return message(why(reason)),
            Content::Picture(picture) => picture,
        };
        if let Some(error) = picture.image.error() {
            return message(why(&error.to_string()));
        }
        // The first frame says how much room there is.
        let room = inner.seen.get().room;
        let shown = picture.size().filter(|_| room[0] > 0.);
        let scale = shown.map(|size| inner.scale(size)).unwrap_or(1.);
        let drawn = shown.map(|size| {
            let image = inner.image_at(picture, size, scale);
            self.picture(&image, size, scale)
        });
        let said = shown.map(|size| {
            let bytes = picture.bytes.len().try_into().unwrap_or(u64::MAX);
            picture::said(&inner.name, size, bytes, scale)
        });
        drop(content);
        col()
            .w_full()
            .h_full()
            .min_h(0.)
            .child(self.toolbar(look, said.unwrap_or_default()))
            .child(self.viewport(drawn))
    }

    fn poll(&self, _now: f64) -> bool {
        let inner = &self.0;
        while let Ok(read) = inner.came.try_recv() {
            match read {
                Ok(read) => inner.show(read),
                Err(reason) => {
                    inner.content.replace(Content::Failed(reason));
                    inner.change();
                }
            }
        }
        let decoded = match &*inner.content.borrow() {
            Content::Picture(picture) => {
                let sharp = picture.sharp.as_ref().map(|(_, image)| image);
                let images = [Some(&picture.image), sharp];
                let images = images.into_iter().flatten();
                images
                    .filter(|image| image.is_ready() || image.error().is_some())
                    .count()
            }
            _ => 0,
        };
        let has_decoded = inner.decoded.replace(decoded) != decoded;
        inner.changed.take() || has_decoded
    }

    fn run(&self, command: &str, _args: Vec<Argument>) -> Result<(), ApiError> {
        match self.0.run(command) {
            true => Ok(()),
            false => Err(not_open(command)),
        }
    }

    fn connect(&self, wake: Waker) {
        let inner = &self.0;
        inner.images.replace(Some(ImageCache::new(wake.clone())));
        inner.wake.replace(Some(wake));
        match inner.first.take() {
            Some(read) => inner.show(read),
            None => inner.read(),
        }
    }

    fn settle(&self, tx: &mut Tx) {
        if let Some([x, y]) = self.0.scroll.take() {
            tx.scroll_to_instant(self.viewport_key(), x, y);
        }
    }

    fn focus_key(&self) -> Option<String> {
        Some(self.viewport_key())
    }
}

impl Viewer {
    /// One for every tab: a scroll goes to it by its key.
    fn viewport_key(&self) -> String {
        format!("picture-viewport-{}", self.0.name)
    }

    fn toolbar(&self, look: &Look, said: String) -> El {
        let button = |command: &'static str, title: Cow<str>, is_on: bool| {
            let inner = self.0.clone();
            let pressed = TxHandler::any(move |_: &mut Tx| {
                inner.run(command);
            });
            let face = if is_on { Face::Plain } else { Face::Ghost };
            surface::small(surface::button(
                command,
                title.into_owned(),
                face,
                look,
                pressed,
            ))
        };
        let inner = &self.0;
        let is_fitted = inner.zoom.get() == Zoom::Fitted;
        row()
            .w_full()
            .px(8.)
            .py(4.)
            .gap(4.)
            .center_y()
            .children([
                button(
                    CHESSBOARD,
                    t!("editor.kinds.picture.chessboard"),
                    inner.has_chessboard.get(),
                ),
                button(GRID, t!("editor.kinds.picture.grid"), inner.has_grid.get()),
                button(ZOOM_IN, t!("editor.kinds.picture.zoom_in"), false),
                button(ZOOM_OUT, t!("editor.kinds.picture.zoom_out"), false),
                button(ACTUAL_SIZE, t!("editor.kinds.picture.actual_size"), false),
                button(FIT, t!("editor.kinds.picture.fit"), is_fitted),
            ])
            .child(el().grow(1.))
            .child(
                text(said.clone())
                    .key(SAID_ID)
                    .label(said)
                    .font(TextStyle::new(crate::theme::TEXT_SIZE, 400.))
                    .color(look.muted()),
            )
    }

    fn picture(&self, image: &Image, size: [f32; 2], scale: f32) -> El {
        let inner = &self.0;
        let [width, height] = size.map(|side| side * scale);
        let layer = |key: &str| el().key(key.to_owned()).absolute(0., 0.).w(width).h(height);
        let chessboard = inner.has_chessboard.get().then(|| {
            layer(CHESSBOARD_ID)
                .pixels_tile(&inner.cells, [2. * CELL; 2])
                .image_filter(ImageFilter::Nearest)
        });
        // The pixels are seen as they are when they are bigger than the ones of the screen.
        let filter = match scale > 1. && !picture::is_svg(&inner.name) {
            true => ImageFilter::Nearest,
            false => ImageFilter::Linear,
        };
        let lines = (inner.has_grid.get() && scale >= picture::GRID_FROM).then(|| {
            layer(GRID_ID)
                .pixels_tile(&inner.lines_at(scale), [scale; 2])
                .image_filter(ImageFilter::Nearest)
        });
        el().w(width)
            .h(height)
            .children(chessboard)
            .child(
                layer(IMAGE_ID)
                    .role("img")
                    .label(inner.name.clone())
                    .pixels(image.pixels())
                    .image_filter(filter),
            )
            .children(lines)
    }

    fn viewport(&self, picture: Option<El>) -> El {
        let (saw, wheel, pinch) = (self.0.clone(), self.0.clone(), self.0.clone());
        col()
            .key(self.viewport_key())
            .focusable(true)
            .no_focus_ring()
            .w_full()
            .grow(1.)
            .min_h(0.)
            .fill(Color::TRANSPARENT)
            .scroll_xy()
            .on_scroll_offset(move |at: ScrollPos| saw.saw(at))
            .on_wheel_any(move |event: WheelEvent, _: &mut Tx| {
                if event.mods.cmd {
                    let factor = (event.dy / WHEEL).exp2();
                    let at = Some([event.x, event.y]);
                    wheel.zoom(at, |scale| picture::scaled(scale, factor));
                }
                event.mods.cmd
            })
            .on_magnify_any(move |event: MagnifyEvent, _: &mut Tx| {
                let at = Some([event.x, event.y]);
                pinch.zoom(at, |scale| picture::scaled(scale, 1. + event.delta));
                true
            })
            .child(
                col()
                    .min_w_frac(1.)
                    .min_h_frac(1.)
                    .padding(picture::MARGIN)
                    .center()
                    .children(picture),
            )
    }
}
