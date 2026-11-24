//! The built-in plugins of this build. Each one is behind its own cargo feature, so the
//! application compiles without any of them (AR-1).
//!
//! The registration through the extension points comes with the registry (stage 1, step 2).

#[cfg(feature = "builtin-project-tree")]
use webcyclone_builtin_project_tree as _;

#[cfg(feature = "builtin-themes")]
use webcyclone_builtin_themes as _;
