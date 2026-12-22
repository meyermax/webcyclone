//! Checks of the repository itself: architecture rules, string resources, licenses, the copy of Rune, no GPUI (RU-1).

mod architecture;
mod disk;
mod error_codes;
// The script runs the tools of macOS and installs the build for Apple Silicon.
#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
mod get_macos;
mod licenses;
mod says;
mod strings;
mod third_party;
mod workspace;
mod writes;
