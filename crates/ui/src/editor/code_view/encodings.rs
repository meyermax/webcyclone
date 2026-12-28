//! Which files are in an encoding of one byte (U57, UI-171, docs/decisions/0192). Their bytes do not say it, so the person
//! does: for files by masks, or for every file that is not in UTF-8. Whoever reads a file asks the project
//! ([`ProjectPaths::encoding_of`]), so the editor, the plugins and an agent read one text.
//!
//! A file that nobody said anything about is not opened as a page of wrong letters: the plugin `file-encodings` shows the
//! encodings, each with a line of the file in it, the likeliest one first. What is chosen is written into the settings of
//! the project, where the others who work on it have it too.

use std::{collections::BTreeSet, sync::Arc};

use webcyclone_core::{
    ErrorCode, PluginId, ProjectPaths, Registry, SettingsLayer, SettingsStore, TrustLevel,
    api::{
        BoxFuture, Handlers, Host, Plugin, VERSION,
        command_handler::CommandHandler,
        commands::{Argument, Command, Parameter},
        errors::ApiError,
        manifest::{Manifest, StringResource},
        pick_list_handler::PickListHandler,
        pick_lists::{PickAnchor, PickItem, PickList},
        search::CommandTarget,
        settings::Settings as _,
        texts::Label,
        values::{Value, ValueKind},
    },
    documents::{
        disk,
        text_file::{Encoding, NotText, OneByte, Wanted, decode},
    },
};

use super::{settings::choice, wraps};
use crate::{
    editor::{
        bookmarks::plugin::text_of,
        plugin::{OPEN_FILE, PATH},
    },
    window::State,
};

/// `*.txt: windows-1251`, `docs/old/*: KOI8-R`: of the lines that fit a file the last one counts.
pub const OF_FILES: &str = "editor.file-encodings";
/// The encoding of the files that are not in UTF-8 or UTF-16 and that no line is about; empty: the person is asked.
pub const OTHERWISE: &str = "editor.other-encoding";

pub const PLUGIN: &str = "file-encodings";
/// The list of the encodings of a file, which is its context.
const WHICH: &str = "file-encodings.which";
/// Opens a file (`path`) in an encoding (`encoding`), and keeps it.
pub const OPEN_AS: &str = "file-encodings.open-as";
const ENCODING: &str = "encoding";

/// How much of a line the list shows.
const SAMPLE: usize = 80;

/// A line of the setting as its mask and its encoding.
fn parts(line: &str) -> Option<(&str, Encoding)> {
    let (mask, encoding) = line.rsplit_once(':')?;
    let mask = mask.trim();
    let encoding = Encoding::named(encoding)?;
    (!mask.is_empty()).then_some((mask, encoding))
}

fn lines(settings: &SettingsStore) -> Vec<String> {
    match settings.get(OF_FILES.into()) {
        Ok(Value::Texts(lines)) => lines,
        _ => Vec::new(),
    }
}

/// What the settings say about the encoding of the file with this name. `.editorconfig` has a word too, which the editor
/// adds as it opens the file.
fn wanted(settings: &SettingsStore, name: &str) -> Wanted {
    let lines = lines(settings);
    let mut fitting = lines.iter().rev().filter_map(|line| parts(line));
    let of_the_file = fitting.find(|(mask, _)| wraps::is_of_a_file(mask, name));
    Wanted {
        of_the_file: of_the_file.map(|(_, encoding)| encoding),
        otherwise: Encoding::named(&choice(settings, OTHERWISE)),
    }
}

/// The project asks the settings from now on; a line that names no encoding is refused with a word why.
pub fn follow(paths: &ProjectPaths, settings: &SettingsStore) {
    let of = settings.clone();
    paths.set_encodings(Arc::new(move |name| wanted(&of, name)));
    let check = |value: &Value| {
        let Value::Texts(lines) = value else {
            return Ok(());
        };
        match lines.iter().find(|line| parts(line).is_none()) {
            None => Ok(()),
            Some(line) => {
                let names: Vec<&str> = Encoding::all().map(Encoding::name).collect();
                Err(webcyclone_core::ValueRefusal {
                    message: format!("the line {line:?} names no files with an encoding"),
                    expected: format!(
                        "a mask of files, a colon and one of {}: `*.txt: windows-1251`",
                        names.join(", ")
                    ),
                })
            }
        }
    };
    settings.check_values(OF_FILES, Arc::new(check));
}

/// Keeps the encoding of a file, unless the settings say it already: in the ones of the project for a file of it, else in
/// the ones of the person.
pub async fn keep(
    settings: &SettingsStore,
    name: &str,
    encoding: Encoding,
) -> Result<(), ApiError> {
    let now = wanted(settings, name).of_the_file;
    // The bytes say it themselves, unless a line says otherwise.
    let is_told_by_the_file =
        Encoding::OF_UNICODE.contains(&encoding) && !matches!(now, Some(Encoding::OneByte(_)));
    if now == Some(encoding) || is_told_by_the_file {
        return Ok(());
    }
    // What the person has for every project stays in force beside the line of this one.
    let mut lines = lines(settings);
    lines.retain(|line| parts(line).is_none_or(|(mask, _)| mask != name));
    lines.push(format!("{name}: {}", encoding.name()));
    let layer = match name.starts_with('/') {
        true => SettingsLayer::User,
        false => SettingsLayer::Project,
    };
    settings.set(layer, OF_FILES, Value::Texts(lines))?.await
}

/// [`keep`] for the window, in the background.
pub(super) fn keep_later(s: &State, name: String, encoding: Encoding) {
    let Some(project) = &s.project else { return };
    let (settings, messages) = (project.settings.clone(), project.messages.clone());
    project.runtime.spawn(Box::pin(async move {
        if let Err(error) = keep(&settings, &name, encoding).await {
            messages.command_failed(error);
        }
    }));
}

/// Whether the file is a text in an encoding that nobody knows: it can be opened once the person says which one.
pub(in crate::editor) fn is_unknown(paths: &ProjectPaths, name: &str) -> bool {
    let read = paths
        .absolute(name)
        .and_then(|file| disk::read_bytes(&file, name));
    read.is_ok_and(|(bytes, _)| decode(&bytes) == Err(NotText::UnknownEncoding))
}

/// Shows the encodings a file may be in.
pub(in crate::editor) fn ask(s: &State, name: &str) -> Result<(), ApiError> {
    let Some(project) = &s.project else {
        return Ok(());
    };
    let lists = &project.host.pick_lists;
    lists.show(WHICH.into(), Some(name.to_owned()), PickAnchor::Center)
}

/// How much the letters outside of ASCII look like words: a word is of an alphabet without Latin letters, or of Latin
/// letters, some of them with signs, and of small letters no other one than the first is a capital.
fn likelihood(text: &str) -> i64 {
    let is_cyrillic = |letter: char| ('\u{400}'..='\u{4ff}').contains(&letter);
    let words = text.split(|letter: char| !letter.is_alphabetic());
    let of_words = words.filter(|word| !word.is_ascii()).map(|word| {
        let count = |is: &dyn Fn(char) -> bool| word.chars().filter(|&it| is(it)).count() as i64;
        let (ascii, cyrillic) = (count(&|it| it.is_ascii()), count(&is_cyrillic));
        let others = count(&|it| !it.is_ascii());
        let reads_well = match cyrillic {
            0 => ascii > 0,
            cyrillic => cyrillic == ascii + others,
        };
        let is_small = word.chars().any(char::is_lowercase);
        let capitals = word.chars().skip(1);
        let capitals = capitals.filter(|it| is_small && !it.is_ascii() && it.is_uppercase());
        let sum = if reads_well { 2 * others } else { -2 * others };
        sum - 2 * capitals.count() as i64
    });
    // A quotation mark or a dash is in many texts, a control sign in none.
    let of_signs = text
        .chars()
        .filter(|it| !it.is_ascii() && !it.is_alphabetic());
    let of_signs = of_signs.map(|it| if it.is_control() { 4_i64 } else { 1 });
    of_words.sum::<i64>() - of_signs.sum::<i64>()
}

/// The first line of a text with a letter outside of ASCII, as long as the list shows.
fn sample(text: &str) -> String {
    let line = text
        .lines()
        .find(|line| !line.is_ascii())
        .unwrap_or_default();
    let line = line.trim();
    // The first such letter is in sight.
    let first = line
        .chars()
        .position(|letter| !letter.is_ascii())
        .unwrap_or(0);
    let shown = line.chars().skip(first.saturating_sub(SAMPLE / 2));
    let shown = shown.take(SAMPLE);
    let shown = shown.map(|letter| if letter.is_control() { ' ' } else { letter });
    shown.collect()
}

/// The encodings with a line of the file in each, the likeliest one first.
fn offered(bytes: &[u8]) -> Vec<(OneByte, String)> {
    let mut all: Vec<(i64, OneByte, String)> = OneByte::ALL
        .into_iter()
        .map(|encoding| {
            let text = encoding.decode(bytes);
            (likelihood(&text), encoding, sample(&text))
        })
        .collect();
    // Stable: of the same ones the order of the list.
    all.sort_by_key(|(likelihood, ..)| std::cmp::Reverse(*likelihood));
    let all = all.into_iter();
    all.map(|(_, encoding, sample)| (encoding, sample))
        .collect()
}

/// What the plugin works with.
struct Parts {
    host: Host,
    paths: Arc<ProjectPaths>,
    settings: SettingsStore,
}

/// The plugin `file-encodings` of a project.
pub fn register(
    registry: &Registry,
    host: &Host,
    paths: &Arc<ProjectPaths>,
    settings: &SettingsStore,
) -> Result<PluginId, ApiError> {
    let parts = Parts {
        host: registry.host_of(host, PLUGIN),
        paths: paths.clone(),
        settings: settings.clone(),
    };
    registry.register(plugin(parts), TrustLevel::BuiltIn)
}

fn plugin(parts: Parts) -> Plugin {
    let text = |name: &str| Parameter {
        name: name.into(),
        kind: ValueKind::Text,
        required: true,
    };
    let command = Command {
        id: OPEN_AS.into(),
        title_key: "file_encodings.open_as".into(),
        condition: None,
        parameters: vec![text(PATH), text(ENCODING)],
    };
    let list = PickList {
        id: WHICH.into(),
        title_key: "file_encodings.which".into(),
        placeholder_key: Some("file_encodings.which".into()),
    };
    let handler = Arc::new(Handler(parts));
    Plugin {
        manifest: Manifest {
            id: PLUGIN.into(),
            name_key: "file_encodings.title".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            api_version: VERSION.into(),
            contributions: vec![command.into(), list.into()],
            strings: vec![StringResource {
                locale: "en".into(),
                toml: include_str!("../../../locales/file_encodings.en.toml").into(),
            }],
            author: None,
            implementation: None,
            main: None,
            activation: Vec::new(),
            permissions: None,
        },
        handlers: Handlers {
            command_handler: Some(handler.clone()),
            pick_list_handler: Some(handler),
            ..Handlers::default()
        },
    }
}

struct Handler(Parts);

impl Handler {
    async fn open_as(&self, args: &[Argument]) -> Result<(), ApiError> {
        let path = text_of(args, PATH).unwrap_or_default();
        let name = self.0.paths.name(path)?;
        let encoding = text_of(args, ENCODING).unwrap_or_default();
        let known = Encoding::named(encoding).ok_or_else(|| {
            let names: BTreeSet<&str> = Encoding::all().map(Encoding::name).collect();
            ErrorCode::CommandsInvalidArguments.error(
                format!("command {OPEN_AS}"),
                format!("there is no encoding {encoding:?}"),
                format!("one of {names:?}"),
                "write the name as the status bar shows it",
            )
        })?;
        keep(&self.0.settings, &name, known).await?;
        let path = Argument::new(PATH, name);
        self.0.host.commands.execute(OPEN_FILE.into(), vec![path])
    }

    fn of_a_file(&self, name: &str) -> Result<Vec<PickItem>, ApiError> {
        let file = self.0.paths.absolute(name)?;
        let (bytes, _) = disk::read_bytes(&file, name)?;
        let items = offered(&bytes)
            .into_iter()
            .map(|(encoding, sample)| PickItem {
                label: Label::Data(encoding.name().to_owned()),
                detail: Some(sample),
                icon: None,
                group_key: None,
                pinned: false,
                command: CommandTarget {
                    command: OPEN_AS.into(),
                    arguments: vec![
                        Argument::new(PATH, name),
                        Argument::new(ENCODING, encoding.name()),
                    ],
                },
            });
        Ok(items.collect())
    }
}

impl CommandHandler for Handler {
    fn run(&self, _: String, args: Vec<Argument>) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async move { self.open_as(&args).await })
    }
}

impl PickListHandler for Handler {
    fn items(
        &self,
        _: String,
        context: Option<String>,
    ) -> BoxFuture<'_, Result<Vec<PickItem>, ApiError>> {
        let items = self.of_a_file(&context.unwrap_or_default());
        Box::pin(std::future::ready(items))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// U57: the encoding whose text reads as words is the first one, for an alphabet of its own and for Latin letters with
    /// signs; every row has a line of the file.
    #[test]
    fn u57_the_likeliest_encoding_is_first() {
        let russian = "// a file\nПривет, это старый файл — «с кавычками»";
        let german = "Straße und Größe, für dich: Äpfel";
        let polish = "Zażółć gęślą jaźń";
        for (encoding, text) in [
            (OneByte::Windows1251, russian),
            (OneByte::Windows1252, german),
            (OneByte::Iso8859_2, polish),
            (OneByte::Koi8R, "Съешь ещё этих мягких французских булок"),
            (OneByte::Ibm866, "Съешь ещё этих мягких французских булок"),
        ] {
            let bytes = encoding.encode(text).unwrap();
            let offered = offered(&bytes);
            assert_eq!(offered.len(), OneByte::ALL.len());
            let last = text.lines().last().unwrap();
            // Another encoding may have the same letters in the same places.
            assert_eq!(offered[0].1, last, "{encoding:?}: {offered:?}");
        }
    }

    #[test]
    fn u57_a_line_of_the_setting_is_a_mask_and_an_encoding() {
        let windows = Encoding::OneByte(OneByte::Windows1251);
        assert_eq!(parts("*.txt: windows-1251"), Some(("*.txt", windows)));
        assert_eq!(
            parts(" a: b.txt :WINDOWS-1251"),
            Some(("a: b.txt", windows))
        );
        for wrong in ["*.txt", "*.txt: cp1251", ": windows-1251", ""] {
            assert_eq!(parts(wrong), None, "{wrong}");
        }
    }
}
