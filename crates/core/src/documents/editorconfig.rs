//! `.editorconfig` (ED-4), by the specification at editorconfig.org, version 0.17: the files of the
//! directory of a file and of every directory above it, up to the one that says `root = true`; sections
//! with globs; the properties of the indentation, of the line breaks, of the encoding and of what a save cleans
//! (`docs/decisions/0183`). `max_line_length` is for the formatters, which read the files themselves.

use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

use super::text_file::{Encoding, LineBreak, OneByte};
use crate::{api::documents::Indentation, lock};

/// The name of the files.
pub const FILE_NAME: &str = ".editorconfig";

/// The properties that say how a file is indented.
const INDENTS: [&str; 3] = ["indent_style", "indent_size", "tab_width"];

/// The indentation when nothing says otherwise.
pub const DEFAULT_INDENTATION: Indentation = Indentation {
    size: 4,
    tabs: false,
};

/// What the `.editorconfig` files say about a file, after the rules of the specification that make one
/// property of another.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Properties {
    pub indent_style: Option<IndentStyle>,
    pub indent_size: Option<IndentSize>,
    pub tab_width: Option<u32>,
    pub end_of_line: Option<LineBreak>,
    pub charset: Option<Encoding>,
    /// Whether a save takes the blanks at the ends of the lines away.
    pub trim_trailing_whitespace: Option<bool>,
    /// Whether a save ends the text with a line break.
    pub insert_final_newline: Option<bool>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IndentStyle {
    Tab,
    Space,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IndentSize {
    Columns(u32),
    /// As wide as a tab.
    Tab,
}

/// How a file is indented and how wide a tab is shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Indent {
    pub indentation: Indentation,
    pub tab_width: u32,
}

impl Properties {
    /// The indentation they say, the rest from `default`.
    pub fn indent(&self, default: Indentation) -> Indent {
        let tabs = match self.indent_style {
            Some(style) => style == IndentStyle::Tab,
            None => default.tabs,
        };
        let size = match self.indent_size {
            Some(IndentSize::Columns(size)) => Some(size),
            Some(IndentSize::Tab) | None => self.tab_width,
        };
        let size = size.unwrap_or(default.size);
        let tab_width = self.tab_width.unwrap_or(size);
        // Indented by tabs, a level is as wide as a tab: so the editor shows it and a server formats it.
        let size = if tabs { tab_width } else { size };
        Indent {
            indentation: Indentation { size, tabs },
            tab_width,
        }
    }
}

/// The `.editorconfig` files that were read, by their paths. Each one is read once, until
/// [`EditorConfigs::forget`]; a file that is not there is remembered too.
#[derive(Default)]
pub struct EditorConfigs {
    files: Mutex<HashMap<PathBuf, Option<Arc<ConfigFile>>>>,
}

impl EditorConfigs {
    pub fn new() -> Self {
        Self::default()
    }

    /// The properties of a file by its absolute path. Reads the files it does not know yet: not for the
    /// thread that draws (AR-4).
    pub fn properties(&self, file: &Path) -> Properties {
        let mut properties = Raw::default();
        // The nearer file is stronger: it is applied last.
        for (directory, config) in self.files_of(file).iter().rev() {
            for section in config.sections_of(directory, file) {
                properties.extend(&section.properties);
            }
        }
        properties.resolve()
    }

    /// The nearest file that says how a file is indented, by the absolute path of that one. Reads the files it does not
    /// know yet: not for the thread that draws (AR-4).
    pub fn file_of_the_indents(&self, file: &Path) -> Option<PathBuf> {
        let files = self.files_of(file);
        let says_it = |(directory, config): &&(PathBuf, Arc<ConfigFile>)| {
            let mut sections = config.sections_of(directory, file);
            sections.any(|section| {
                let mut names = section.properties.iter().map(|(name, _)| name.as_str());
                names.any(|name| INDENTS.contains(&name))
            })
        };
        let (directory, _) = files.iter().find(says_it)?;
        Some(directory.join(FILE_NAME))
    }

    /// The files that a file hears of, the nearest first, each with its directory.
    fn files_of(&self, file: &Path) -> Vec<(PathBuf, Arc<ConfigFile>)> {
        let mut found = Vec::new();
        for directory in file.ancestors().skip(1) {
            let config = self.file(&directory.join(FILE_NAME));
            let is_root = config.as_ref().is_some_and(|config| config.root);
            if let Some(config) = config {
                found.push((directory.to_owned(), config));
            }
            if is_root {
                break;
            }
        }
        found
    }

    /// The file changed or is gone: it is read again when it is needed.
    pub fn forget(&self, config: &Path) {
        lock(&self.files).remove(config);
    }

    fn file(&self, path: &Path) -> Option<Arc<ConfigFile>> {
        if let Some(known) = lock(&self.files).get(path) {
            return known.clone();
        }
        // Not under the lock: the disk may take its time.
        let read = fs::read_to_string(path).ok();
        let parsed = read.map(|text| Arc::new(ConfigFile::parse(&text)));
        lock(&self.files).insert(path.to_owned(), parsed.clone());
        parsed
    }
}

/// One `.editorconfig`.
#[derive(Debug, Default)]
struct ConfigFile {
    root: bool,
    sections: Vec<Section>,
}

#[derive(Debug)]
struct Section {
    glob: Glob,
    /// Names in lower case; values of the known properties too.
    properties: Vec<(String, String)>,
}

impl ConfigFile {
    /// The sections about a file; `directory` is the one this file is in.
    fn sections_of<'a>(
        &'a self,
        directory: &Path,
        file: &Path,
    ) -> impl Iterator<Item = &'a Section> + use<'a> {
        let relative = file.strip_prefix(directory).ok();
        let relative = relative.map(|path| path.to_string_lossy().replace('\\', "/"));
        let sections = self.sections.iter();
        sections.filter(move |section| {
            let relative = relative.as_ref();
            relative.is_some_and(|relative| section.glob.matches(relative))
        })
    }

    fn parse(text: &str) -> Self {
        let mut file = Self::default();
        for line in text.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with(['#', ';']) {
                continue;
            }
            if let Some(name) = line
                .strip_prefix('[')
                .and_then(|line| line.strip_suffix(']'))
            {
                file.sections.push(Section {
                    glob: Glob::new(name),
                    properties: Vec::new(),
                });
                continue;
            }
            let Some((key, value)) = line.split_once('=') else {
                continue; // not a line of the format: ignored, as the specification says
            };
            let key = key.trim().to_ascii_lowercase();
            let value = value.trim().to_owned();
            match file.sections.last_mut() {
                Some(section) => section.properties.push((key, value)),
                None if key == "root" => file.root = value.eq_ignore_ascii_case("true"),
                None => {}
            }
        }
        file
    }
}

/// The properties as the files say them, later ones over earlier ones.
#[derive(Default)]
struct Raw(HashMap<String, String>);

impl Raw {
    fn extend(&mut self, properties: &[(String, String)]) {
        for (key, value) in properties {
            self.0.insert(key.clone(), value.to_ascii_lowercase());
        }
    }

    /// `unset` takes back what a weaker file said: like every value that is not one of the property, it
    /// is not used.
    fn get(&self, key: &str) -> Option<&str> {
        self.0.get(key).map(String::as_str)
    }

    fn resolve(&self) -> Properties {
        let columns = |key| self.get(key)?.parse::<u32>().ok().filter(|size| *size > 0);
        let indent_style = match self.get("indent_style") {
            Some("tab") => Some(IndentStyle::Tab),
            Some("space") => Some(IndentStyle::Space),
            _ => None,
        };
        let mut indent_size = match self.get("indent_size") {
            Some("tab") => Some(IndentSize::Tab),
            Some(_) => columns("indent_size").map(IndentSize::Columns),
            None => None,
        };
        let mut tab_width = columns("tab_width");
        // The rules of the specification for the properties that are not given.
        if indent_style == Some(IndentStyle::Tab) && indent_size.is_none() {
            indent_size = Some(IndentSize::Tab);
        }
        if let (Some(IndentSize::Tab), Some(width)) = (indent_size, tab_width) {
            indent_size = Some(IndentSize::Columns(width));
        }
        if let (Some(IndentSize::Columns(size)), None) = (indent_size, tab_width) {
            tab_width = Some(size);
        }
        let end_of_line = match self.get("end_of_line") {
            Some("lf") => Some(LineBreak::Lf),
            Some("crlf") => Some(LineBreak::CrLf),
            Some("cr") => Some(LineBreak::Cr),
            _ => None,
        };
        let charset = match self.get("charset") {
            Some("utf-8") => Some(Encoding::Utf8),
            Some("utf-8-bom") => Some(Encoding::Utf8WithBom),
            Some("utf-16le") => Some(Encoding::Utf16Le),
            Some("utf-16be") => Some(Encoding::Utf16Be),
            Some("latin1") => Some(Encoding::OneByte(OneByte::Iso8859_1)),
            _ => None,
        };
        let is = |key| match self.get(key) {
            Some("true") => Some(true),
            Some("false") => Some(false),
            _ => None,
        };
        Properties {
            indent_style,
            indent_size,
            tab_width,
            end_of_line,
            charset,
            trim_trailing_whitespace: is("trim_trailing_whitespace"),
            insert_final_newline: is("insert_final_newline"),
        }
    }
}

/// A glob of a section, matched against the path of a file relative to the directory of its
/// `.editorconfig`, with `/` between the names.
#[derive(Debug)]
struct Glob(Vec<Token>);

#[derive(Clone, Debug, PartialEq)]
enum Token {
    Character(char),
    /// `?`
    AnyCharacter,
    /// `*`
    AnyInName,
    /// `**`
    AnyInPath,
    /// `[abc]`, `[a-z]`, `[!abc]`
    Class {
        negated: bool,
        ranges: Vec<(char, char)>,
    },
    /// `{a,b,c}`
    Choice(Vec<Vec<Token>>),
    /// `{-3..10}`
    Number(i64, i64),
}

impl Glob {
    fn new(glob: &str) -> Self {
        let characters: Vec<char> = glob.chars().collect();
        let tokens = parse(&characters);
        // Without a `/` it is the name of a file in any directory; with one it starts at the directory
        // of the `.editorconfig`.
        let has_slash = tokens.iter().any(has_slash);
        let mut tokens = match tokens.first() {
            Some(Token::Character('/')) => tokens[1..].to_vec(),
            _ if has_slash => tokens,
            _ => [vec![Token::AnyInPath, Token::Character('/')], tokens].concat(),
        };
        if tokens.first() == Some(&Token::AnyInPath)
            && tokens.get(1) == Some(&Token::Character('/'))
        {
            // `**/name` matches `name` at the top too.
            tokens = vec![Token::Choice(vec![tokens.clone(), tokens[2..].to_vec()])];
        }
        Self(tokens)
    }

    fn matches(&self, path: &str) -> bool {
        let path: Vec<char> = path.chars().collect();
        matches(&self.0, &path)
    }
}

fn has_slash(token: &Token) -> bool {
    match token {
        Token::Character('/') => true,
        Token::Choice(choices) => choices.iter().flatten().any(has_slash),
        _ => false,
    }
}

/// The tokens of a glob; what is not well formed is taken literally.
fn parse(glob: &[char]) -> Vec<Token> {
    let tokens = tokens(glob);
    // `a/**/b` matches `a/b` too.
    let mut joined = Vec::with_capacity(tokens.len());
    let mut at = 0;
    while at < tokens.len() {
        let slash = Token::Character('/');
        if tokens[at..].starts_with(&[slash.clone(), Token::AnyInPath, slash.clone()]) {
            let deeper = vec![slash.clone(), Token::AnyInPath, slash.clone()];
            joined.push(Token::Choice(vec![vec![slash], deeper]));
            at += 3;
        } else {
            joined.push(tokens[at].clone());
            at += 1;
        }
    }
    joined
}

fn tokens(glob: &[char]) -> Vec<Token> {
    let mut tokens = Vec::new();
    let mut at = 0;
    while at < glob.len() {
        let character = glob[at];
        at += 1;
        match character {
            '\\' if at < glob.len() => {
                tokens.push(Token::Character(glob[at]));
                at += 1;
            }
            '?' => tokens.push(Token::AnyCharacter),
            '*' if glob.get(at) == Some(&'*') => {
                at += 1;
                tokens.push(Token::AnyInPath);
            }
            '*' => tokens.push(Token::AnyInName),
            '[' => match class(&glob[at..]) {
                Some((token, length)) => {
                    tokens.push(token);
                    at += length;
                }
                None => tokens.push(Token::Character('[')),
            },
            '{' => match braces(&glob[at..]) {
                Some((token, length)) => {
                    tokens.push(token);
                    at += length;
                }
                None => tokens.push(Token::Character('{')),
            },
            character => tokens.push(Token::Character(character)),
        }
    }
    tokens
}

/// `[...]` after the `[`: the token and how many characters it takes with the `]`.
fn class(glob: &[char]) -> Option<(Token, usize)> {
    let negated = glob.first() == Some(&'!');
    let mut at = usize::from(negated);
    let mut ranges = Vec::new();
    while at < glob.len() {
        let character = match glob[at] {
            ']' if !ranges.is_empty() || at > usize::from(negated) => {
                return Some((Token::Class { negated, ranges }, at + 1));
            }
            // A class does not take a `/`: the section is literal then.
            '/' => return None,
            '\\' if at + 1 < glob.len() => {
                at += 1;
                glob[at]
            }
            character => character,
        };
        at += 1;
        if glob.get(at) == Some(&'-') && glob.get(at + 1).is_some_and(|end| *end != ']') {
            ranges.push((character, glob[at + 1]));
            at += 2;
        } else {
            ranges.push((character, character));
        }
    }
    None
}

/// `{...}` after the `{`: choices or a range of numbers, and how many characters it takes with the `}`.
fn braces(glob: &[char]) -> Option<(Token, usize)> {
    let mut depth = 0;
    let mut parts = vec![Vec::new()];
    let mut at = 0;
    while at < glob.len() {
        let character = glob[at];
        match character {
            '\\' if at + 1 < glob.len() => {
                parts.last_mut()?.extend([character, glob[at + 1]]);
                at += 2;
                continue;
            }
            '{' => depth += 1,
            '}' if depth == 0 => {
                return Some((choice(&parts)?, at + 1));
            }
            '}' => depth -= 1,
            ',' if depth == 0 => {
                parts.push(Vec::new());
                at += 1;
                continue;
            }
            _ => {}
        }
        parts.last_mut()?.push(character);
        at += 1;
    }
    None
}

fn choice(parts: &[Vec<char>]) -> Option<Token> {
    if let [single] = parts {
        let text: String = single.iter().collect();
        let (start, end) = text.split_once("..")?;
        let number = |part: &str| {
            let digits = part.strip_prefix('-').unwrap_or(part);
            let is_number = !digits.is_empty() && digits.chars().all(|c| c.is_ascii_digit());
            is_number.then(|| part.parse::<i64>().ok()).flatten()
        };
        // `{single}` is not a choice: the braces are literal.
        return Some(Token::Number(number(start)?, number(end)?));
    }
    Some(Token::Choice(
        parts.iter().map(|part| parse(part)).collect(),
    ))
}

fn matches(tokens: &[Token], path: &[char]) -> bool {
    let Some((token, rest)) = tokens.split_first() else {
        return path.is_empty();
    };
    match token {
        Token::Character(character) => path.first() == Some(character) && matches(rest, &path[1..]),
        Token::AnyCharacter => path.first().is_some_and(|c| *c != '/') && matches(rest, &path[1..]),
        Token::AnyInName => {
            let name = path.iter().take_while(|c| **c != '/').count();
            (0..=name).any(|taken| matches(rest, &path[taken..]))
        }
        Token::AnyInPath => (0..=path.len()).any(|taken| matches(rest, &path[taken..])),
        Token::Class { negated, ranges } => {
            let Some(first) = path.first() else {
                return false;
            };
            let within = ranges
                .iter()
                .any(|(start, end)| (start..=end).contains(&first));
            *first != '/' && within != *negated && matches(rest, &path[1..])
        }
        Token::Choice(choices) => choices.iter().any(|choice| {
            let joined = [choice.as_slice(), rest].concat();
            matches(&joined, path)
        }),
        Token::Number(start, end) => {
            let sign = usize::from(path.first() == Some(&'-'));
            let digits = path[sign..]
                .iter()
                .take_while(|c| c.is_ascii_digit())
                .count();
            (1..=digits).any(|taken| {
                let text: String = path[..sign + taken].iter().collect();
                let is_canonical = !(taken > 1 && path[sign] == '0');
                let within = text
                    .parse::<i64>()
                    .is_ok_and(|number| (*start.min(end)..=*start.max(end)).contains(&number));
                is_canonical && within && matches(rest, &path[sign + taken..])
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn glob(glob: &str, path: &str) -> bool {
        Glob::new(glob).matches(path)
    }

    #[test]
    fn ed4_globs_of_sections_match_by_the_rules_of_the_format() {
        for (pattern, path) in [
            ("*", "main.ts"),
            ("*", "src/deep/main.ts"),
            ("*.ts", "src/main.ts"),
            ("*.{ts,tsx}", "src/App.tsx"),
            ("*.{ts,{js,jsx}}", "a/b.jsx"),
            ("{package.json,.travis.yml}", "package.json"),
            ("lib/**.js", "lib/a/b/c.js"),
            ("/lib/*.js", "lib/c.js"),
            ("src/**/*.ts", "src/main.ts"),
            ("src/**/*.ts", "src/a/b/main.ts"),
            ("**/главная.ts", "главная.ts"),
            ("файл?.ts", "файл1.ts"),
            ("[abc].ts", "b.ts"),
            ("[a-c].ts", "c.ts"),
            ("[!abc].ts", "d.ts"),
            ("file{1..3}.txt", "file2.txt"),
            ("file{-5..5}.txt", "file-3.txt"),
            ("Makefile", "build/Makefile"),
            ("\\*.ts", "*.ts"),
            ("{single}.ts", "{single}.ts"),
            ("{unclosed", "{unclosed"),
            ("[unclosed", "[unclosed"),
            ("👋*.md", "docs/👋readme.md"),
        ] {
            assert!(glob(pattern, path), "{pattern} should match {path}");
        }
        for (pattern, path) in [
            ("*.ts", "main.tsx"),
            ("lib/*.js", "lib/a/c.js"),
            ("/lib/*.js", "src/lib/c.js"),
            ("lib/*.js", "src/lib/c.js"),
            ("файл?.ts", "файл.ts"),
            ("/?", "a/b"),
            ("?", "ab"),
            ("[abc].ts", "d.ts"),
            ("[!abc].ts", "a.ts"),
            ("file{1..3}.txt", "file4.txt"),
            ("file{1..3}.txt", "file02.txt"),
            ("{single}.ts", "single.ts"),
            ("Makefile", "Makefile.am"),
        ] {
            assert!(!glob(pattern, path), "{pattern} should not match {path}");
        }
    }

    /// N23: what a save cleans and the encoding; a value that is none of the property and `unset` say nothing.
    #[test]
    fn n23_the_properties_of_a_save_are_read() {
        let resolve = |text: &str| {
            let config = ConfigFile::parse(&format!("[*]\n{text}"));
            let mut raw = Raw::default();
            raw.extend(&config.sections[0].properties);
            raw.resolve()
        };
        let all =
            "charset = utf-8-bom\nTrim_Trailing_Whitespace = TRUE\ninsert_final_newline=false";
        let expected = Properties {
            charset: Some(Encoding::Utf8WithBom),
            trim_trailing_whitespace: Some(true),
            insert_final_newline: Some(false),
            ..Properties::default()
        };
        assert_eq!(resolve(all), expected);
        for (name, encoding) in [
            ("utf-8", Some(Encoding::Utf8)),
            ("utf-16le", Some(Encoding::Utf16Le)),
            ("utf-16be", Some(Encoding::Utf16Be)),
            ("latin1", Some(Encoding::OneByte(OneByte::Iso8859_1))),
            ("unset", None),
        ] {
            let charset = resolve(&format!("charset = {name}")).charset;
            assert_eq!(charset, encoding, "{name}");
        }
        let unset = "trim_trailing_whitespace = unset\ninsert_final_newline = yes";
        assert_eq!(resolve(unset), Properties::default());
    }

    #[test]
    fn ed4_the_properties_follow_the_rules_of_the_specification() {
        let resolve = |pairs: &[(&str, &str)]| {
            let mut raw = Raw::default();
            let pairs = pairs
                .iter()
                .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()));
            raw.extend(&pairs.collect::<Vec<_>>());
            raw.resolve().indent(DEFAULT_INDENTATION)
        };
        let indent = |size, tabs, tab_width| Indent {
            indentation: Indentation { size, tabs },
            tab_width,
        };
        assert_eq!(resolve(&[]), indent(4, false, 4));
        assert_eq!(resolve(&[("indent_size", "2")]), indent(2, false, 2));
        assert_eq!(resolve(&[("indent_style", "tab")]), indent(4, true, 4));
        assert_eq!(
            resolve(&[("indent_style", "tab"), ("tab_width", "8")]),
            indent(8, true, 8)
        );
        assert_eq!(
            resolve(&[("indent_size", "tab"), ("tab_width", "3")]),
            indent(3, false, 3)
        );
        let mut raw = Raw::default();
        raw.extend(&[
            ("indent_size".into(), "tab".into()),
            ("tab_width".into(), "3".into()),
        ]);
        assert_eq!(raw.resolve().indent_size, Some(IndentSize::Columns(3)));
        assert_eq!(
            resolve(&[("indent_size", "2"), ("tab_width", "8")]),
            indent(2, false, 8)
        );
        assert_eq!(
            resolve(&[
                ("indent_style", "tab"),
                ("indent_size", "2"),
                ("tab_width", "8")
            ]),
            indent(8, true, 8),
            "a level of tabs is as wide as a tab"
        );
        assert_eq!(
            resolve(&[("INDENT_STYLE", "Space"), ("indent_size", "unset")]),
            indent(4, false, 4)
        );
        assert_eq!(resolve(&[("indent_size", "zero")]), indent(4, false, 4));
        assert_eq!(resolve(&[("indent_size", "0")]), indent(4, false, 4));
    }

    #[test]
    fn ed4_nested_files_are_read_up_to_the_root_one() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let write = |path: &str, text: &str| {
            let path = root.join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        };
        // Above the root: never read.
        write(
            ".editorconfig",
            "[*]\nindent_size = 7\nend_of_line = cr\ntab_width = 9\n",
        );
        write(
            "project/.editorconfig",
            "# comment\nroot = true\n\n[*]\nindent_style = space\nindent_size = 4\n\
             end_of_line = lf\n\n[*.json]\nindent_size = 2\n\n[Makefile]\nindent_style = tab\n",
        );
        write(
            "project/web/.editorconfig",
            "; nested\n[*.ts]\nindent_size = 3\n[legacy/**]\nindent_size = unset\n",
        );
        let configs = EditorConfigs::new();
        let at = |path: &str| configs.properties(&root.join(path));
        let size = |path: &str| at(path).indent(DEFAULT_INDENTATION).indentation;
        assert_eq!(size("project/main.ts").size, 4);
        assert_eq!(size("project/package.json").size, 2);
        assert_eq!(size("project/web/main.ts").size, 3, "the nearer file wins");
        assert_eq!(size("project/web/a/b.ts").size, 3);
        assert_eq!(size("project/web/style.css").size, 4);
        assert_eq!(size("project/web/legacy/old.ts").size, 4, "unset");
        assert_eq!(
            size("project/tools/Makefile"),
            Indentation {
                size: 4,
                tabs: true
            }
        );
        assert_eq!(at("project/main.ts").end_of_line, Some(LineBreak::Lf));
        assert_eq!(
            at("project/main.ts").tab_width,
            Some(4),
            "not the one above the root"
        );
        assert_eq!(at("elsewhere.ts").indent_size, Some(IndentSize::Columns(7)));

        // U39: the nearest file with a word about the indentation of this very file.
        let says_it = |path: &str| {
            let file = configs.file_of_the_indents(&root.join(path))?;
            Some(file.strip_prefix(root).unwrap().to_owned())
        };
        let outer = Some(PathBuf::from("project/.editorconfig"));
        let nested = Some(PathBuf::from("project/web/.editorconfig"));
        assert_eq!(says_it("project/main.ts"), outer);
        assert_eq!(says_it("project/web/main.ts"), nested);
        assert_eq!(says_it("project/web/style.css"), outer, "only *.ts there");
        write("mute/.editorconfig", "root = true\n[*]\nend_of_line = lf\n");
        assert_eq!(says_it("mute/a.ts"), None);

        // What was read is kept until it is forgotten.
        write("project/web/.editorconfig", "[*.ts]\nindent_size = 8\n");
        assert_eq!(size("project/web/main.ts").size, 3);
        configs.forget(&root.join("project/web/.editorconfig"));
        assert_eq!(size("project/web/main.ts").size, 8);
        fs::remove_file(root.join("project/web/.editorconfig")).unwrap();
        configs.forget(&root.join("project/web/.editorconfig"));
        assert_eq!(size("project/web/main.ts").size, 4);
    }
}
