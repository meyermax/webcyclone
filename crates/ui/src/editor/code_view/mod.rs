//! How the code looks beside its text (stage E, station E5, docs/decisions/0180): what folds, the arrows and the marks before
//! the lines, the usages of the name at the caret, the stripe of the problems, the bars of the scroll, the sticky lines,
//! the path to the caret, the blanks, the wrap of long lines and the size of the font.

pub mod breadcrumbs;
pub mod centered;
pub mod contributions;
pub mod corner;
pub mod definition;
pub mod encoding;
pub mod encodings;
pub mod folding;
pub mod found;
pub mod hints;
pub mod lines;
pub mod margin;
pub mod marks;
pub mod menu;
pub(crate) mod place;
pub mod reading;
pub mod rows;
pub mod settings;
pub mod sticky;
pub mod stripe;
pub mod todo;
pub mod usages;
pub mod vision;
pub mod whitespaces;
pub mod wraps;
pub mod zoom;

#[cfg(test)]
mod tests;
