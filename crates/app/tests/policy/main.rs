//! Checks of the repository itself: architecture rules, string resources, licenses, third-party copies.

mod architecture;
mod disk;
mod error_codes;
// The script runs the tools of macOS and installs the build for Apple Silicon.
#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
mod get_macos;
mod gpui_fence;
mod licenses;
mod strings;
mod third_party;
mod view_listeners;
mod views;
mod workspace;
mod writes;
