//! `plugin.toml` and `strings/<locale>.toml` of a third-party plugin (PL-2, docs/decisions/0070, 0076): the
//! record `manifest` of the contract, which the registry of the core takes as it is.
//!
//! The rule of the mapping is in the guide ("Сторонний плагин: папка и `plugin.toml`"); the reader is generated
//! from the WIT files by the same generator as the rest of the API (`generated.rs`, AR-2), so a new
//! contribution of the contract is read the day it is added. An error has a code `manifest.*`, the line and the
//! column of the file (`api-error.source`), what was expected and how to fix it; an error of the registry is
//! put at the line of its contribution ([`ReadManifest::locate`]).
//!
//! The files are TOML, not code, but they come from anybody: their size is limited before they are read, and
//! the parser of TOML has no recursion that a file could make deep (test `pl16_…`).

use std::{
    collections::BTreeMap,
    fs, io,
    path::{Path, PathBuf},
    sync::Arc,
};

use toml::de::DeTable;
use webcyclone_core::{
    ErrorCode, Pictures,
    api::{
        errors::{ApiError, SourcePlace},
        icons::Icon,
        manifest::{Contribution, Manifest, StringResource},
        text::Position,
    },
    contribution_place,
    pictures::{MAX_PICTURE, MAX_PICTURES, PICTURES, check_picture, is_picture_path},
};

mod generated;
mod read;

/// The name of the manifest in the folder of a plugin.
pub const MANIFEST: &str = "plugin.toml";
/// The folder of the texts: a TOML file a language, `en.toml` is required.
pub const STRINGS: &str = "strings";
/// Bigger files are refused before they are read: a manifest is a page, not a database.
pub const MAX_FILE: u64 = 1 << 20;

/// The texts of a plugin in all its languages together, in bytes (docs/decisions/0084).
pub const MAX_STRINGS: u64 = 2 << 20;
/// What `main` is when the manifest names code without it.
pub const DEFAULT_MAIN: &str = "src/main.ts";

/// The cases of `contribution`: the arrays of tables a `plugin.toml` may have.
pub fn contributions() -> &'static [&'static str] {
    generated::CONTRIBUTIONS
}

/// A manifest read from a folder.
#[derive(Clone, Debug, PartialEq)]
pub struct ReadManifest {
    pub manifest: Manifest,
    /// Where the table of each contribution starts in `plugin.toml`, in the order of `manifest.contributions`.
    starts: Vec<Position>,
    /// The file from the folder of the plugin: `plugin.toml`, `frozen/plugin.toml` of a frozen plugin.
    file: String,
    /// What is in the folder `icons` of the plugin, checked (docs/decisions/0216, section 5).
    pub pictures: Pictures,
}

/// The files a manifest is read from, by their paths in its folder: `plugin.toml`, `strings/en.toml`, `icons/words.svg`.
pub type ManifestFiles = BTreeMap<String, String>;

impl ReadManifest {
    /// An error of the registry about this manifest at the line of the contribution it names, when it names one
    /// (`plugin acme.todo, command acme.todo.toggle`); else at the start of the file.
    pub fn locate(&self, error: ApiError) -> ApiError {
        if error.source.is_some() {
            return error;
        }
        let id = &self.manifest.id;
        let contributions = self.manifest.contributions.iter();
        let mut places = contributions.map(|contribution| contribution_place(id, contribution));
        let found = places.position(|place| {
            error.place == place || error.place.starts_with(&format!("{place},"))
        });
        let position = found.and_then(|index| self.starts.get(index).copied());
        error.at(SourcePlace::new(
            self.file.clone(),
            position.unwrap_or(Position {
                line: 0,
                character: 0,
            }),
        ))
    }
}

/// Reads `plugin.toml` and the texts of the folder of a plugin. Reads the disk: not for the thread that draws
/// (AR-4). `id` is what the plugin is called in errors: the name of its folder.
pub fn read_folder(folder: &Path, id: &str) -> Result<ReadManifest, ApiError> {
    let (read, _) = read_with_files(folder, id, "")?;
    // The module and the queries of a grammar are files of the folder (PL-11, docs/decisions/0080): the registry
    // reads no disk. The snapshot of a frozen plugin has no files of grammars (docs/decisions/0079): only a draft.
    for contribution in &read.manifest.contributions {
        if let Contribution::Language(language) = contribution {
            webcyclone_core::check_grammar_files(folder, id, language)
                .map_err(|error| read.locate(error))?;
        }
    }
    Ok(read)
}

/// [`read_folder`] with the texts it read. `shown` is put before the names of the files in the places of the
/// errors: `frozen/` for the snapshot of a frozen plugin (docs/decisions/0079).
pub fn read_with_files(
    folder: &Path,
    id: &str,
    shown: &str,
) -> Result<(ReadManifest, ManifestFiles), ApiError> {
    let file = format!("{shown}{MANIFEST}");
    let text = read_text(&folder.join(MANIFEST), &file, id)?;
    let (mut manifest, starts) = parse_file(&text, id, &file)?;
    manifest.strings = read_strings(&folder.join(STRINGS), id, shown)?;
    let mut files = ManifestFiles::from([(MANIFEST.to_owned(), text)]);
    for strings in &manifest.strings {
        let name = format!("{STRINGS}/{}.toml", strings.locale);
        files.insert(name, strings.toml.clone());
    }
    // With them the snapshot of a frozen plugin has the pictures, and its fingerprint counts them.
    let mut pictures = Pictures::new();
    for (path, text) in read_pictures(folder, id, shown)? {
        pictures.insert(path.clone(), Arc::from(text.as_bytes()));
        files.insert(path, text);
    }
    let read = ReadManifest {
        manifest,
        starts,
        file,
        pictures,
    };
    named_pictures(&read).map_err(|error| read.locate(error))?;
    Ok((read, files))
}

/// Every picture a contribution names is a file of the folder.
fn named_pictures(read: &ReadManifest) -> Result<(), ApiError> {
    let id = &read.manifest.id;
    for contribution in &read.manifest.contributions {
        let named: Vec<&Icon> = match contribution {
            Contribution::ToolWindow(window) => {
                let buttons = window.actions.iter().map(|action| &action.icon);
                window.icon.iter().chain(buttons).collect()
            }
            Contribution::StatusItem(item) => {
                let initial = item.initial.iter();
                initial.flat_map(|status| &status.icon).collect()
            }
            _ => Vec::new(),
        };
        for icon in named {
            if let Icon::Picture(path) = icon
                && !read.pictures.contains_key(path)
            {
                return Err(ErrorCode::IconsInvalidPicture.error(
                    contribution_place(id, contribution),
                    format!("there is no picture `{}`", path.escape_debug()),
                    "a file `.svg` right in the folder `icons` of the plugin: `icons/words.svg`",
                    "put the file there or correct the name",
                ));
            }
        }
    }
    Ok(())
}

/// The files `icons/*.svg`, in the order of their names; each is a picture of shapes.
fn read_pictures(folder: &Path, id: &str, shown: &str) -> Result<Vec<(String, String)>, ApiError> {
    let directory = folder.join(PICTURES);
    // The folder itself, not a link to another one.
    if !fs::symlink_metadata(&directory).is_ok_and(|it| it.is_dir()) {
        return Ok(Vec::new());
    }
    let Ok(entries) = fs::read_dir(&directory) else {
        return Ok(Vec::new());
    };
    let names = entries
        .flatten()
        .filter_map(|entry| entry.file_name().into_string().ok());
    let mut paths: Vec<String> = names
        .map(|name| format!("{PICTURES}/{name}"))
        .filter(|path| is_picture_path(path))
        .collect();
    paths.sort();
    let invalid = |file: &str, message: String| {
        ErrorCode::IconsInvalidPicture.error(
            place(id, file),
            message,
            format!(
                "an SVG of at most {MAX_PICTURE} bytes made of shapes: no script, link, style, text or picture in it"
            ),
            "save the picture as a plain SVG with paths, or take the file out of `icons`",
        )
    };
    if paths.len() > MAX_PICTURES {
        let message = format!(
            "the plugin has {} pictures, at most {MAX_PICTURES}",
            paths.len()
        );
        return Err(invalid(&format!("{shown}{PICTURES}"), message));
    }
    let mut read = Vec::new();
    for path in paths {
        let name = format!("{shown}{path}");
        let text = read_text(&folder.join(&path), &name, id)?;
        check_picture(&text)
            .map_err(|why| invalid(&name, format!("it is not a picture: {why}")))?;
        read.push((path, text));
    }
    Ok(read)
}

/// The text of `plugin.toml`: the manifest without its strings, and where each contribution starts.
pub fn parse(text: &str, id: &str) -> Result<(Manifest, Vec<Position>), ApiError> {
    parse_file(text, id, MANIFEST)
}

/// [`parse`] of the file `file` of the folder.
fn parse_file(text: &str, id: &str, file: &str) -> Result<(Manifest, Vec<Position>), ApiError> {
    let table = DeTable::parse(text).map_err(|error| syntax(&error, text, file, id))?;
    let value = toml::Spanned::new(table.span(), toml::de::DeValue::Table(table.into_inner()));
    let (mut manifest, starts) = generated::manifest(&value).map_err(|wrong| {
        let path = wrong.path();
        let message = match path.is_empty() {
            true => wrong.message,
            false => format!("`{path}`: {}", wrong.message),
        };
        wrong
            .code
            .error(place(id, file), message, wrong.expected, wrong.fix)
            .at(SourcePlace::new(file, position(text, wrong.span.start)))
    })?;
    if manifest.implementation.is_some() && manifest.main.is_none() {
        manifest.main = Some(DEFAULT_MAIN.to_owned());
    }
    let starts = starts.into_iter().map(|start| position(text, start));
    Ok((manifest, starts.collect()))
}

fn place(id: &str, file: &str) -> String {
    format!("plugin {id}, {file}")
}

fn syntax(error: &toml::de::Error, text: &str, file: &str, id: &str) -> ApiError {
    let start = error.span().map_or(0, |span| span.start);
    ErrorCode::ManifestSyntax
        .error(
            place(id, file),
            error.message().trim_end().to_owned(),
            "a TOML document",
            "correct the syntax at this place",
        )
        .at(SourcePlace::new(file, position(text, start)))
}

/// The line from zero and the column in UTF-16 units of a byte of the text.
fn position(text: &str, offset: usize) -> Position {
    let mut offset = offset.min(text.len());
    while !text.is_char_boundary(offset) {
        offset -= 1;
    }
    let before = &text[..offset];
    let line_start = before.rfind('\n').map_or(0, |index| index + 1);
    let line = before.matches('\n').count();
    let character: usize = before[line_start..].chars().map(char::len_utf16).sum();
    Position {
        line: u32::try_from(line).unwrap_or(u32::MAX),
        character: u32::try_from(character).unwrap_or(u32::MAX),
    }
}

/// A file of the folder as text: at most [`MAX_FILE`] bytes, UTF-8. `name` is its path in the folder.
fn read_text(file: &Path, name: &str, id: &str) -> Result<String, ApiError> {
    let unreadable = |error: io::Error| {
        let (message, fix) = match error.kind() {
            io::ErrorKind::NotFound => (
                "the folder of the plugin has no such file".to_owned(),
                format!("create {name}"),
            ),
            _ => (
                format!("the file cannot be read: {error}"),
                "check the permissions of the file".to_owned(),
            ),
        };
        ErrorCode::PluginMissingFile.error(
            place(id, name),
            message,
            "a file the user can read",
            fix,
        )
    };
    // Not through a link and not a device or a pipe: `/dev/zero` has no end, a pipe may never answer (REL-1,
    // PL-16, docs/decisions/0084).
    let metadata = fs::symlink_metadata(file).map_err(unreadable)?;
    if !metadata.file_type().is_file() {
        return Err(ErrorCode::ManifestNotAFile.error(
            place(id, name),
            "it is a symbolic link, a directory, a device or a pipe",
            "a plain file in the folder of the plugin",
            format!("put {name} itself into the folder of the plugin"),
        ));
    }
    let size = metadata.len();
    if size > MAX_FILE {
        return Err(ErrorCode::ManifestTooBig.error(
            place(id, name),
            format!("the file has {size} bytes"),
            format!("at most {MAX_FILE} bytes"),
            "keep only the manifest or the texts in the file",
        ));
    }
    let mut bytes = Vec::new();
    fs::File::open(file)
        .and_then(|opened| {
            io::Read::read_to_end(&mut io::Read::take(opened, MAX_FILE + 1), &mut bytes)
        })
        .map_err(unreadable)?;
    // It may have grown meanwhile.
    if bytes.len() as u64 > MAX_FILE {
        return Err(ErrorCode::ManifestTooBig.error(
            place(id, name),
            format!("the file has more than {MAX_FILE} bytes"),
            format!("at most {MAX_FILE} bytes"),
            "keep only the manifest or the texts in the file",
        ));
    }
    String::from_utf8(bytes).map_err(|error| {
        let valid = error.utf8_error().valid_up_to();
        let text = String::from_utf8_lossy(&error.into_bytes()[..valid]).into_owned();
        ErrorCode::ManifestNotUtf8
            .error(
                place(id, name),
                "the file is not UTF-8",
                "a text in UTF-8",
                "save the file as UTF-8",
            )
            .at(SourcePlace::new(name, position(&text, valid)))
    })
}

/// `strings/en.toml`, `strings/pt-BR.toml`: the name of a file is its language. Their syntax is checked here,
/// with its place; what they say, by the registry.
fn read_strings(folder: &Path, id: &str, shown: &str) -> Result<Vec<StringResource>, ApiError> {
    let Ok(entries) = fs::read_dir(folder) else {
        // Without texts the registry says which one is missing.
        return Ok(Vec::new());
    };
    let mut files: Vec<PathBuf> = entries.flatten().map(|entry| entry.path()).collect();
    files.sort();
    let mut strings = Vec::new();
    let mut total: u64 = 0;
    for file in files.iter().take(MAX_LOCALES) {
        let (Some(stem), Some("toml")) = (
            file.file_stem().and_then(|stem| stem.to_str()),
            file.extension().and_then(|extension| extension.to_str()),
        ) else {
            continue;
        };
        let name = format!("{shown}{STRINGS}/{stem}.toml");
        if !is_locale(stem) {
            return Err(ErrorCode::ManifestInvalidLocale.error(
                place(id, &name),
                format!("`{stem}` is not a language"),
                "a language tag such as `en`, `ru` or `pt-BR`",
                "name the file after the language of its texts",
            ));
        }
        let text = read_text(file, &name, id)?;
        // All the texts together: 200 languages of 1 MiB each would be read and parsed at every change.
        total += text.len() as u64;
        if total > MAX_STRINGS {
            return Err(ErrorCode::ManifestTooBig.error(
                place(id, &name),
                format!("the texts of the plugin have more than {MAX_STRINGS} bytes"),
                format!("at most {MAX_STRINGS} bytes of texts in all the languages"),
                "keep only the texts the plugin shows",
            ));
        }
        DeTable::parse(&text).map_err(|error| syntax(&error, &text, &name, id))?;
        strings.push(StringResource {
            locale: stem.to_owned(),
            toml: text,
        });
    }
    Ok(strings)
}

/// More languages than this are not read: the folder is not a dictionary.
const MAX_LOCALES: usize = 200;

/// `en`, `pt-BR`, `zh-Hant-TW`.
fn is_locale(text: &str) -> bool {
    let mut parts = text.split('-');
    let language = parts.next().unwrap_or_default();
    let is_language =
        (2..=3).contains(&language.len()) && language.bytes().all(|byte| byte.is_ascii_lowercase());
    is_language
        && parts.all(|part| {
            (2..=8).contains(&part.len()) && part.bytes().all(|byte| byte.is_ascii_alphanumeric())
        })
}

#[cfg(test)]
mod tests;
