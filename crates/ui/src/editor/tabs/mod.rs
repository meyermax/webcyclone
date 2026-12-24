//! The tabs of a bar of the editors (the station E1 of stage E, docs/decisions/0176): their order, the pinned ones, the
//! one of the preview, which of them close together and which one comes to the front after that ([`strip`]), and the
//! folders beside the names of files that are called the same ([`titles`]).

pub mod strip;
pub mod titles;
