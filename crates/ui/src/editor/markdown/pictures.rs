//! The pictures of a preview (L5): files of the project beside the text, read on a thread of the core and decoded by Rune
//! on its own. A picture of the network is not loaded: its address would tell somebody that the text was opened
//! (docs/decisions/0208). Its words are shown.

use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    path::{Path, PathBuf},
    rc::Rc,
    sync::Arc,
};

use async_channel::{Receiver, Sender};
use rune::{Image, ImageCache};
use webcyclone_core::{Runtime, documents::disk};

use super::addresses::{self, Address};
use crate::{bell::Bell, editor::kinds::picture::is_picture};

/// How many pictures one text has at most.
const MOST: usize = 500;

/// What came of a file: `None`, when it cannot be read.
type Came = (PathBuf, Option<Vec<u8>>);

/// The pictures of a text, by the addresses it has.
#[derive(Clone)]
pub struct Pictures(Rc<Inner>);

struct Inner {
    /// The text, and the root of the project.
    file: PathBuf,
    root: PathBuf,
    runtime: Arc<dyn Runtime>,
    bell: Bell,
    images: ImageCache,
    /// `None`: it is read now, or it cannot be shown.
    known: RefCell<HashMap<PathBuf, Option<Image>>>,
    send: Sender<Came>,
    came: Receiver<Came>,
    /// How many of them were decoded when the window was built last.
    decoded: Cell<usize>,
}

impl Pictures {
    pub fn new(file: &Path, root: &Path, runtime: Arc<dyn Runtime>, bell: &Bell) -> Self {
        let (send, came) = async_channel::unbounded();
        let ring = bell.clone();
        Self(Rc::new(Inner {
            file: file.to_owned(),
            root: root.to_owned(),
            runtime,
            bell: bell.clone(),
            images: ImageCache::new(Arc::new(move || ring.ring())),
            known: RefCell::default(),
            send,
            came,
            decoded: Cell::new(0),
        }))
    }

    /// Whether they are the ones of a text in `file`: it may have got another name.
    pub fn are_of(&self, file: &Path) -> bool {
        self.0.file == file
    }

    /// The picture at an address of the text; the first time it is asked for, it is read.
    pub fn of(&self, address: &str) -> Option<Image> {
        let inner = &self.0;
        let Some(Address::File { file, .. }) = addresses::of(address, &inner.file, &inner.root)
        else {
            return None;
        };
        if !is_picture(&file.to_string_lossy()) {
            return None;
        }
        let mut known = inner.known.borrow_mut();
        if let Some(image) = known.get(&file) {
            return image.clone();
        }
        if known.len() < MOST {
            known.insert(file.clone(), None);
            self.read(file);
        }
        None
    }

    fn read(&self, file: PathBuf) {
        let (send, bell) = (self.0.send.clone(), self.0.bell.clone());
        self.0.runtime.spawn(Box::pin(async move {
            // Not a device and not a file without an end: it says so then.
            let read = disk::read_bytes(&file, &file.to_string_lossy());
            let bytes = read.ok().map(|(bytes, _)| bytes);
            let _ = send.send((file, bytes)).await;
            bell.ring();
        }));
    }

    /// The files that `is_touched` names changed on the disk: their pictures are read again.
    pub fn look_again(&self, is_touched: impl Fn(&Path) -> bool) {
        let known = self.0.known.borrow();
        for file in known.keys().filter(|file| is_touched(file)) {
            self.read(file.clone());
        }
    }

    /// Takes what was read; whether another picture can be drawn.
    pub fn poll(&self) -> bool {
        let inner = &self.0;
        let mut is_new = false;
        while let Ok((file, bytes)) = inner.came.try_recv() {
            is_new = true;
            let image = bytes.map(|bytes| inner.images.load(bytes));
            inner.known.borrow_mut().insert(file, image);
        }
        let known = inner.known.borrow();
        let images = known.values().flatten();
        let decoded = images.filter(|image| image.is_ready() || image.error().is_some());
        let decoded = decoded.count();
        is_new | (inner.decoded.replace(decoded) != decoded)
    }
}
