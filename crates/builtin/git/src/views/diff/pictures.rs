//! A difference of pictures (G48, GT-148, docs/decisions/0198): both beside each other, at one scale, with the size of
//! each. The side that is a revision comes from git; the file of the disk is asked of the window, since a plugin does not
//! read the disk (AR-3).

use std::{
    cell::{Cell, RefCell},
    path::Path,
    rc::Rc,
    sync::Arc,
};

use rune::{El, Image, ImageCache, ImageFilter, Tx, Waker, col, el, row};
use webcyclone_plugin_api::texts::Message;
use webcyclone_view_api::Look;

use super::{Compared, Core, Inner};
use crate::{
    diff::{Content, Revision},
    views::parts::small,
};

/// The files that are drawn as pictures; an SVG is a text, and its difference is one of texts.
const EXTENSIONS: [&str; 7] = ["png", "jpg", "jpeg", "gif", "webp", "bmp", "ico"];
/// The room around a picture, and the one for the words under it.
const MARGIN: f32 = 16.;
const WORDS: f32 = 24.;

/// The key of the picture of a side.
pub fn picture_key(old: bool) -> &'static str {
    match old {
        true => "diff-picture-old",
        false => "diff-picture-new",
    }
}

/// The key of the words under it.
pub fn words_key(old: bool) -> &'static str {
    match old {
        true => "diff-picture-words-old",
        false => "diff-picture-words-new",
    }
}

fn is_picture(path: &str) -> bool {
    let extension = Path::new(path).extension();
    let extension = extension.and_then(std::ffi::OsStr::to_str);
    extension.is_some_and(|extension| {
        let mut known = EXTENSIONS.iter();
        known.any(|known| extension.eq_ignore_ascii_case(known))
    })
}

/// Whether two sides are shown as pictures.
pub(super) fn are_pictures(compared: &Compared) -> bool {
    let sides = [&compared.sides.old, &compared.sides.new];
    compared.difference.is_binary() && sides.iter().any(|side| is_picture(&side.path))
}

#[derive(Default)]
enum Picture {
    /// The side has no file.
    #[default]
    Absent,
    Reading,
    Failed(String),
    Shown(Arc<[u8]>, Image),
}

impl Picture {
    /// The size in pixels, once it is decoded.
    fn size(&self) -> Option<[f32; 2]> {
        match self {
            Self::Shown(_, image) => image.size().map(|size| size.map(|side| side as f32)),
            _ => None,
        }
    }

    fn is_decoded(&self) -> bool {
        matches!(self, Self::Shown(_, image) if image.is_ready() || image.error().is_some())
    }
}

/// The pictures of a tab.
#[derive(Default)]
pub(super) struct Pictures {
    cache: RefCell<Option<ImageCache>>,
    old: RefCell<Picture>,
    new: RefCell<Picture>,
    /// How big the place of a side is.
    room: Cell<[f32; 2]>,
    /// How many were decoded when the tab was drawn last.
    decoded: Cell<usize>,
}

impl Pictures {
    pub(super) fn connect(&self, wake: Waker) {
        *self.cache.borrow_mut() = Some(ImageCache::new(wake));
    }

    fn of(&self, old: bool) -> &RefCell<Picture> {
        if old { &self.old } else { &self.new }
    }

    fn show(&self, old: bool, bytes: Arc<[u8]>) {
        let mut picture = self.of(old).borrow_mut();
        if matches!(&*picture, Picture::Shown(shown, _) if *shown == bytes) {
            return;
        }
        if let Some(cache) = &*self.cache.borrow() {
            *picture = Picture::Shown(bytes.clone(), cache.load(bytes));
        }
    }

    /// What the window read of the disk.
    pub(super) fn came(&self, old: bool, read: Result<Vec<u8>, String>) {
        match read {
            Ok(bytes) => self.show(old, bytes.into()),
            Err(reason) => *self.of(old).borrow_mut() = Picture::Failed(reason),
        }
    }

    /// Whether another picture is decoded since the last look.
    pub(super) fn poll(&self) -> bool {
        let sides = [&self.old, &self.new];
        let decoded = sides.iter().filter(|side| side.borrow().is_decoded());
        let decoded = decoded.count();
        self.decoded.replace(decoded) != decoded
    }

    /// One scale for both, at which each has room; a small picture is not made bigger.
    fn scale(&self) -> f32 {
        let [width, height] = self.room.get();
        let sizes = [&self.old, &self.new].map(|side| side.borrow().size());
        let fits = sizes.into_iter().flatten().map(|size| {
            let along = |room: f32, side: f32| (room - 2. * MARGIN).max(1.) / side.max(1.);
            along(width, size[0]).min(along(height - WORDS, size[1]))
        });
        fits.fold(1., f32::min)
    }
}

impl Core {
    /// Gets the pictures of the sides that were read.
    pub(super) fn load_pictures(&self, compared: &Compared) {
        if !are_pictures(compared) {
            return;
        }
        let inner = self.inner.borrow();
        let key = &inner.key;
        let sides = [
            (true, &compared.sides.old, &key.old, key.old_path()),
            (false, &compared.sides.new, &key.new, key.path.as_str()),
        ];
        for (old, side, revision, path) in sides {
            let is_of_the_disk = matches!(revision, Revision::WorkingTree | Revision::File);
            match (&side.content, &inner.given.host) {
                (Content::Absent, _) => *self.pictures.of(old).borrow_mut() = Picture::Absent,
                (Content::Bytes(bytes), _) => self.pictures.show(old, bytes.clone()),
                (Content::Binary, Some(host)) if is_of_the_disk => {
                    let mut picture = self.pictures.of(old).borrow_mut();
                    // The one of before stays until the new one is there.
                    if !matches!(&*picture, Picture::Shown(..)) {
                        *picture = Picture::Reading;
                    }
                    let (shared, epoch) = (self.shared.clone(), self.shared.data().epoch);
                    let done = move |read| {
                        shared.change(|data| {
                            if data.epoch == epoch {
                                data.pictures.push((old, read));
                            }
                        });
                    };
                    host.read_file(path, Box::new(done));
                }
                (Content::Binary, _) => {
                    *self.pictures.of(old).borrow_mut() = Picture::Failed(String::new());
                }
            }
        }
    }
}

/// The two pictures.
pub(super) fn view(core: &Rc<Core>, inner: &Inner, look: &Look) -> El {
    let scale = core.pictures.scale();
    let side = |old: bool| {
        let given = &inner.given;
        let picture = core.pictures.of(old).borrow();
        let said = match &*picture {
            Picture::Absent => Message::new("diff.picture.absent"),
            Picture::Reading => Message::new("diff.loading"),
            Picture::Failed(reason) => {
                Message::new("diff.picture.failed").with("reason", reason.as_str())
            }
            Picture::Shown(bytes, image) => match (image.error(), picture.size()) {
                (Some(error), _) => {
                    Message::new("diff.picture.failed").with("reason", error.to_string())
                }
                (None, None) => Message::new("diff.loading"),
                (None, Some([width, height])) => Message::new("diff.picture.size")
                    .with("width", width.to_string())
                    .with("height", height.to_string())
                    .with("size", format!("{:.1}", bytes.len() as f64 / 1000.)),
            },
        };
        let drawn = match (&*picture, picture.size()) {
            (Picture::Shown(_, image), Some(size)) => {
                let filter = ImageFilter::Linear;
                let [width, height] = size.map(|side| side * scale);
                let drawn = el()
                    .key(picture_key(old))
                    .role("img")
                    .label(given.message(&said))
                    .w(width)
                    .h(height)
                    .shrink_by(0.);
                Some(drawn.pixels(image.pixels()).image_filter(filter))
            }
            _ => None,
        };
        let words = small(given.message(&said), look.muted()).key(words_key(old));
        let core = core.clone();
        col()
            .grow(1.)
            .flex_basis(0.)
            .min_w(0.)
            .h_full()
            .center()
            .gap(8.)
            .clip_x()
            .on_layout_any(move |[_, _, width, height], tx: &mut Tx| {
                if core.pictures.room.replace([width, height]) == [width, height] {
                    tx.live_only();
                }
            })
            .children(drawn)
            .child(words)
    };
    row()
        .w_full()
        .child(side(true))
        .child(side(false).border_sides([0., 0., 0., 1.], look.border()))
}
