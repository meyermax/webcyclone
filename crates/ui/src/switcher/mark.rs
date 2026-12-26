//! How the person marks a project (U24, docs/decisions/0191): a color and a picture in place of the ones its name gives.
//! The program keeps the marks with the set of projects, outside of their directories: a picture is the taste of one
//! person, not of everybody who has the repository. The file of a picture is read on a thread of its own, and until it is
//! there, or when it cannot be shown, the badge has its letters.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::Arc,
};

use async_channel::{Receiver, Sender};
use rune::{Image, ImageCache};

use super::badge::COLORS;
use crate::{bell::Bell, editor::kinds::picture, projects};

/// The names of the colors of the badges, in the order of [`COLORS`]: the file of the set has them.
pub(crate) const NAMES: [&str; COLORS.len()] = [
    "red",
    "orange",
    "ochre",
    "green",
    "sea-green",
    "teal",
    "blue",
    "indigo",
    "purple",
    "magenta",
];

/// A bigger file is no picture for a badge or for the ground of the code (U58): it is not read.
const LARGEST: u64 = 16 << 20;

/// How big a drawing is drawn, in pixels: a badge is smaller on every screen, and is made of it.
const DRAWN: f32 = 64.;

/// How a project is marked.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Mark {
    /// One of [`NAMES`]; `None`: the color of the name of the project.
    pub color: Option<&'static str>,
    /// The file of the picture that stands in place of the letters.
    pub picture: Option<PathBuf>,
    /// What the person calls the project (UI-10); `None`: the name of its directory.
    pub name: Option<String>,
}

impl Mark {
    /// The color with the name, of the ones there are.
    pub fn color_named(name: &str) -> Option<&'static str> {
        NAMES.into_iter().find(|known| *known == name)
    }

    /// The color of the badge of the project with this name.
    pub fn color_of(&self, name: &str) -> u32 {
        let chosen = self
            .color
            .and_then(|color| NAMES.iter().position(|known| *known == color));
        chosen.map_or_else(|| super::badge::color(name), |at| COLORS[at])
    }

    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

/// What a file gave: nothing when it is no picture for a badge.
type Read = (PathBuf, Option<Vec<u8>>);

/// The pictures of the badges the window shows.
pub(crate) struct Pictures {
    images: Option<ImageCache>,
    /// The files that were asked for, and their pictures once they are read.
    known: HashMap<PathBuf, Option<Image>>,
    came: (Sender<Read>, Receiver<Read>),
}

impl Default for Pictures {
    fn default() -> Self {
        Self {
            images: None,
            known: HashMap::new(),
            came: async_channel::unbounded(),
        }
    }
}

impl Pictures {
    /// The picture of a file, once it can be drawn.
    pub fn get(&self, file: &Path) -> Option<&Image> {
        let image = self.known.get(file)?.as_ref()?;
        (image.error().is_none() && image.size().is_some()).then_some(image)
    }

    /// Asks for a file, once.
    pub fn ask(&mut self, file: &Path, bell: &Bell) {
        if self.known.contains_key(file) {
            return;
        }
        self.known.insert(file.to_owned(), None);
        let (send, bell, file) = (self.came.0.clone(), bell.clone(), file.to_owned());
        projects::aside(move || {
            let bytes = read(&file);
            // The window may be gone.
            if send.try_send((file, bytes)).is_ok() {
                bell.ring();
            }
        });
    }

    /// The file is read again when it is asked for: the person chose it anew.
    pub fn forget(&mut self, file: &Path) {
        self.known.remove(file);
    }

    /// What was read since the frame before.
    pub fn poll(&mut self, bell: &Bell) -> bool {
        let mut changed = false;
        while let Ok((file, bytes)) = self.came.1.try_recv() {
            let Some(bytes) = bytes else {
                continue;
            };
            let images = self.images.get_or_insert_with(|| {
                let bell = bell.clone();
                ImageCache::new(Arc::new(move || bell.ring()))
            });
            let image = match picture::is_svg(&file.to_string_lossy()) {
                true => images.svg(bytes, DRAWN, 1.),
                false => images.load(bytes),
            };
            self.known.insert(file, Some(image));
            changed = true;
        }
        changed
    }
}

/// The bytes of a picture for a badge; `None`: the file is something else, too big, or not to be read.
fn read(file: &Path) -> Option<Vec<u8>> {
    if !picture::is_picture(&file.to_string_lossy()) {
        return None;
    }
    // Opening a pipe might never end.
    let metadata = std::fs::metadata(file).ok()?;
    if !metadata.is_file() || metadata.len() > LARGEST {
        return None;
    }
    std::fs::read(file).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// U24: a chosen color stands before the one of the name; a name nobody knows is no color.
    #[test]
    fn u24_the_color_of_a_mark() {
        let none = Mark::default();
        assert_eq!(
            none.color_of("web-cyclone"),
            super::super::badge::color("web-cyclone")
        );
        for (name, color) in NAMES.into_iter().zip(COLORS) {
            let mark = Mark {
                color: Mark::color_named(name),
                ..Mark::default()
            };
            assert_eq!(mark.color_of("web-cyclone"), color, "{name}");
            assert!(!mark.is_empty());
        }
        assert_eq!(Mark::color_named("beige"), None);
        assert!(none.is_empty());
    }

    /// U24: what is no picture, is too big or is not there is not read.
    #[test]
    fn u24_only_a_picture_of_a_sane_size_is_read() {
        let directory = crate::projects::desk::Directory::new("pictures")
            .file("a.svg", "<svg/>")
            .file("a.txt", "text")
            .file("big.png", &"x".repeat(LARGEST as usize + 1));
        let root = directory.root();
        assert_eq!(read(&root.join("a.svg")).as_deref(), Some(&b"<svg/>"[..]));
        assert_eq!(read(&root.join("a.txt")), None);
        assert_eq!(read(&root.join("big.png")), None);
        assert_eq!(read(&root.join("gone.png")), None);
    }
}
