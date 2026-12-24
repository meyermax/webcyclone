//! What goes into the text from the completion list and from a template, and the way of Tab through it (stage E, E21,
//! E43, E46–E48, docs/decisions/0181). Without a window: the part `completion` of the editors connects it.

pub mod call;
pub mod expand_word;
pub mod file;
pub mod live;
pub mod member;
pub mod postfix;
pub mod scan;
pub mod stops;
pub mod template;
pub mod types;
