//! Command line of the prototype: which project to open and, optionally, which file.

use std::path::PathBuf;

pub const USAGE: &str = "\
Usage: webcyclone-stage0 [PROJECT_DIR] [FILE]

  PROJECT_DIR  directory shown in the Project panel (default: current directory)
  FILE         file to open at startup, absolute or relative to PROJECT_DIR

Options:
  -h, --help   print this help";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Options {
    pub project: PathBuf,
    pub file: Option<PathBuf>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Parsed {
    Run(Options),
    Help,
}

/// Parses the arguments after the program name.
pub fn parse(args: impl IntoIterator<Item = String>) -> Result<Parsed, String> {
    let mut positional = Vec::new();
    for arg in args {
        match arg.as_str() {
            "-h" | "--help" => return Ok(Parsed::Help),
            flag if flag.starts_with('-') => return Err(format!("unknown option `{flag}`")),
            _ => positional.push(PathBuf::from(arg)),
        }
    }
    if positional.len() > 2 {
        return Err(format!(
            "expected at most 2 arguments, got {}",
            positional.len()
        ));
    }

    let mut positional = positional.into_iter();
    let project = positional.next().unwrap_or_else(|| PathBuf::from("."));
    let file = positional.next().map(|file| {
        if file.is_absolute() {
            file
        } else {
            project.join(file)
        }
    });
    Ok(Parsed::Run(Options { project, file }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse_strs(args: &[&str]) -> Result<Parsed, String> {
        parse(args.iter().map(|arg| arg.to_string()))
    }

    #[test]
    fn cli_defaults_to_the_current_directory() {
        assert_eq!(
            parse_strs(&[]),
            Ok(Parsed::Run(Options {
                project: PathBuf::from("."),
                file: None,
            }))
        );
    }

    #[test]
    fn cli_resolves_a_relative_file_against_the_project() {
        assert_eq!(
            parse_strs(&["/work/app", "src/main.ts"]),
            Ok(Parsed::Run(Options {
                project: PathBuf::from("/work/app"),
                file: Some(PathBuf::from("/work/app/src/main.ts")),
            }))
        );
    }

    #[test]
    fn cli_keeps_an_absolute_file_as_given() {
        assert_eq!(
            parse_strs(&["/work/app", "/tmp/big.ts"]),
            Ok(Parsed::Run(Options {
                project: PathBuf::from("/work/app"),
                file: Some(PathBuf::from("/tmp/big.ts")),
            }))
        );
    }

    #[test]
    fn cli_prints_help_and_rejects_unknown_options_and_extra_arguments() {
        assert_eq!(parse_strs(&["--help"]), Ok(Parsed::Help));
        assert!(parse_strs(&["--bogus"]).is_err());
        assert!(parse_strs(&["a", "b", "c"]).is_err());
    }
}
