//! The colors of the roles that the theme of gpui-kit has no place for (stage 3, docs/decisions/0051). They
//! live in `webcyclone-view-api`, so that the native views of the built-in plugins read them without the
//! crates of the core (docs/decisions/0052); the core sets them with the theme (`apply`).

pub use webcyclone_view_api::theme::{TerminalColors, ThemeRoles, VcsColors};
