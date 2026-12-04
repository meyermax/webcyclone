//! The errors of a conversion, each with its place in the folder of the plugin (AG-6).
//!
//! [`Problem`] keeps the place as a structure — a file from the folder of the plugin and a range in UTF-16 —
//! and [`Problem::api_error`] makes the text of `api-error.place` the same way for every error and fills the
//! structured place of the contract 0.4.0, `api-error.source`, from [`Place`] (docs/decisions/0070, 0072).

use std::fmt;

use webcyclone_plugin_api::{
    errors::{ApiError, SourcePlace},
    text::{Position, Range},
};

/// The stable codes of the errors of a conversion, `<area>.<reason>`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Code {
    /// The parser did not understand the source.
    TypescriptSyntax,
    /// More than types that can be erased: an enum, a decorator, …
    UnsupportedSyntax,
    /// An import of a package of npm, of a module of Node.js or of a URL.
    NpmImport,
    /// An import or the entry names no file of the plugin.
    MissingFile,
    /// A path that leads outside of the folder of the plugin, also through a symbolic link.
    Outside,
    /// A file that is not UTF-8 text, or that holds the character NUL.
    NotText,
    /// A file, the plugin or the number of its files is past a limit, or the conversion of a file needs
    /// more memory than an instance has.
    TooBig,
    /// The source is nested deeper than the stack of the converter allows.
    TooDeep,
    /// The conversion took longer than its limit.
    TooSlow,
    /// A file or a folder of the plugin could not be read.
    UnreadableFile,
    /// The converter itself failed: a trap that is none of the limits, or an answer it could not have
    /// given. A defect of the converter, not of the plugin.
    ConverterFailed,
}

impl Code {
    pub const ALL: [Self; 11] = [
        Self::TypescriptSyntax,
        Self::UnsupportedSyntax,
        Self::NpmImport,
        Self::MissingFile,
        Self::Outside,
        Self::NotText,
        Self::TooBig,
        Self::TooDeep,
        Self::TooSlow,
        Self::UnreadableFile,
        Self::ConverterFailed,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::TypescriptSyntax => "typescript.syntax",
            Self::UnsupportedSyntax => "plugin.unsupported-syntax",
            Self::NpmImport => "plugin.npm-import",
            Self::MissingFile => "plugin.missing-file",
            Self::Outside => "plugin.outside",
            Self::NotText => "plugin.not-text",
            Self::TooBig => "plugin.too-big",
            Self::TooDeep => "plugin.too-deep",
            Self::TooSlow => "plugin.too-slow",
            Self::UnreadableFile => "plugin.unreadable-file",
            Self::ConverterFailed => "plugin.converter-failed",
        }
    }

    /// The code the guest wrote, if it is one it may write.
    pub(crate) fn from_guest(code: &str) -> Option<Self> {
        match code {
            "typescript.syntax" => Some(Self::TypescriptSyntax),
            "plugin.unsupported-syntax" => Some(Self::UnsupportedSyntax),
            "plugin.not-text" => Some(Self::NotText),
            _ => None,
        }
    }
}

impl fmt::Display for Code {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Where a problem is: a file of the plugin, by its path from the folder of the plugin with `/`, and the
/// range in it — lines and UTF-16 code units from zero, the unit of the API (`text.position`). No range: the
/// whole file, or the plugin when the file is empty.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    pub file: String,
    pub range: Option<Range>,
}

impl Place {
    pub fn file(file: impl Into<String>) -> Self {
        Self {
            file: file.into(),
            range: None,
        }
    }

    pub fn at(file: impl Into<String>, range: Range) -> Self {
        Self {
            file: file.into(),
            range: Some(range),
        }
    }
}

impl fmt::Display for Place {
    /// As people read it: `src/main.ts:5:40`, line and column from one.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.file)?;
        if let Some(range) = &self.range {
            write!(f, ":{}:{}", range.start.line + 1, range.start.character + 1)?;
        }
        Ok(())
    }
}

/// An error of a conversion: what an `api-error` carries, with the place as a structure.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Problem {
    pub code: Code,
    /// No place: the plugin as a whole, such as the number of its files.
    pub place: Option<Place>,
    /// What happened.
    pub message: String,
    /// What should have been there.
    pub expected: String,
    /// What to write instead.
    pub fix: String,
}

impl Problem {
    pub fn new(
        code: Code,
        place: Option<Place>,
        message: impl Into<String>,
        expected: impl Into<String>,
        fix: impl Into<String>,
    ) -> Self {
        Self {
            code,
            place,
            message: message.into(),
            expected: expected.into(),
            fix: fix.into(),
        }
    }

    /// The text of `api-error.place`: `plugin acme.todo, file src/main.ts:5:40`, as the core writes
    /// `plugin themes, command themes.toggle`.
    pub fn place_text(&self, plugin: &str) -> String {
        match &self.place {
            Some(place) => format!("plugin {plugin}, file {place}"),
            None => format!("plugin {plugin}"),
        }
    }

    /// The error of the contract (AG-6).
    pub fn api_error(&self, plugin: &str) -> ApiError {
        ApiError {
            code: self.code.as_str().to_owned(),
            place: self.place_text(plugin),
            message: self.message.clone(),
            expected: self.expected.clone(),
            fix: self.fix.clone(),
            // A whole file is its start; the plugin as a whole has no place in a file.
            source: self
                .place
                .as_ref()
                .filter(|place| !place.file.is_empty())
                .map(|place| {
                    let at = place.range.map_or(Position::new(0, 0), |range| range.start);
                    SourcePlace::new(place.file.clone(), at)
                }),
        }
    }
}

impl fmt::Display for Problem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Some(place) = &self.place {
            write!(f, "{place}: ")?;
        }
        write!(f, "[{}] {}", self.code, self.message)?;
        if !self.fix.is_empty() {
            write!(f, "; fix: {}", self.fix)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use webcyclone_plugin_api::text::{Position, Range};

    use super::*;

    #[test]
    fn ag6_codes_are_unique_and_look_like_area_and_reason() {
        let codes: BTreeSet<_> = Code::ALL.iter().map(|code| code.as_str()).collect();
        assert_eq!(codes.len(), Code::ALL.len());
        for code in codes {
            let parts: Vec<_> = code.split('.').collect();
            assert_eq!(parts.len(), 2, "{code}");
            for part in parts {
                let valid = !part.is_empty()
                    && part.starts_with(|c: char| c.is_ascii_lowercase())
                    && part.chars().all(|c| c.is_ascii_lowercase() || c == '-');
                assert!(valid, "{code}");
            }
        }
    }

    #[test]
    fn ag6_the_place_is_a_file_of_the_plugin_with_a_line_and_a_column_from_one() {
        let problem = Problem::new(
            Code::TypescriptSyntax,
            Some(Place::at(
                "src/parse.ts",
                Range {
                    start: Position::new(4, 39),
                    end: Position::new(4, 40),
                },
            )),
            "Expected `,` but found `;`",
            "TypeScript that parses",
            "correct the TypeScript at this place",
        );
        let error = problem.api_error("acme.sample");
        assert_eq!(error.code, "typescript.syntax");
        assert_eq!(error.place, "plugin acme.sample, file src/parse.ts:5:40");
        // The place of the contract 0.4.0, as a structure (docs/decisions/0070).
        let source = SourcePlace::new("src/parse.ts", Position::new(4, 39));
        assert_eq!(error.source, Some(source));
        let file = Problem::new(
            Code::NotText,
            Some(Place::file("a.ts")),
            "NUL",
            "text",
            "fix",
        );
        let at_start = SourcePlace::new("a.ts", Position::new(0, 0));
        assert_eq!(file.api_error("acme.sample").source, Some(at_start));
        assert_eq!(error.expected, "TypeScript that parses");
        assert_eq!(
            problem.to_string(),
            "src/parse.ts:5:40: [typescript.syntax] Expected `,` but found `;`; fix: correct the TypeScript at this place"
        );
        let whole = Problem::new(
            Code::TooBig,
            None,
            "too many files",
            "at most 1000",
            "split it",
        );
        assert_eq!(whole.api_error("acme.sample").place, "plugin acme.sample");
        assert_eq!(whole.api_error("acme.sample").source, None);
    }
}
