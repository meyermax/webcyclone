//! The documents without a window: the service `documents` of the host (PL-6, PL-7), the text files on the
//! disk (ED-5) and `.editorconfig` (ED-4). The editors themselves are in `crates/editor`
//! (`docs/decisions/0024`).

pub mod disk;
pub mod editorconfig;
mod one_byte;
mod service;
mod store;
pub mod text_file;

pub use disk::{FileId, Now, ReadFile, Stamp, Unreadable};
pub use service::{
    DiskChange, DocumentService, EditorEdits, Editors, busy, changed_meanwhile, not_saved,
};
pub use store::{DocumentStore, OpenDocument, TextSnapshot};
