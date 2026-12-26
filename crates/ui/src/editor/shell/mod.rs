//! The scripts of the shell (L25, docs/decisions/0208): ShellCheck, shfmt and the page that explains a command. The language
//! itself is one of the files beside the code (`editor::data`); a script runs as every file does (`editor::runs`).

pub mod plugin;
pub mod program;
pub mod rules;
#[cfg(test)]
mod tests;
