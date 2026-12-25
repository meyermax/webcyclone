//! The menus that open over the window (U8, UI-55, docs/decisions/0189): the one of the right button in a tool window, on
//! a tab and in the text, and the one a native view opens. What is in a menu and what a key does there is plain data
//! ([`model`]); [`view`] draws it with its submenus. Each menu says where it is kept and what choosing in it does
//! ([`view::Whose`]).

pub mod model;
pub mod view;

pub use model::{Item, Line, Place};
