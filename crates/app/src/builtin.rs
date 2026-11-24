//! The built-in plugins of this build. Each one is behind its own cargo feature, so the
//! application compiles without any of them (AR-1).
//!
//! They are registered through the extension points in step 6 of stage 1, see
//! `docs/plans/stage-1/api-guide.md`.

#[cfg(feature = "builtin-project-tree")]
use webcyclone_builtin_project_tree as _;

#[cfg(feature = "builtin-themes")]
use webcyclone_builtin_themes as _;
