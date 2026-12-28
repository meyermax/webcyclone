//! The types of files a person describes and the files they give to languages (L14, LG-002, UI-170, docs/decisions/0207).
//! The file of the types is read again whenever it changes; a type is a language of a plugin of the core, `file-types`,
//! made again with the file, since the names of its languages are the ones of the person. What it says goes to the registry,
//! where the plugins and the other parts of the program ask for the language of a file.

use std::{fs, io, path::PathBuf, sync::Arc};

use webcyclone_core::{
    Associations, ErrorCode, LANGUAGES, Registry, TrustLevel,
    api::{
        Handlers, Plugin, VERSION,
        errors::ApiError,
        languages::{Delimiters, Language},
        manifest::{Contribution, Manifest, StringResource},
    },
};

use super::types;
use crate::{
    editor::{
        Editor,
        data::{
            self,
            own_type::{self, FILE, NEW_FILE, OwnType, Read},
        },
        own_files::{self, OwnFiles},
    },
    window::State,
};

/// Opens the file of the types; made with an example when there is none.
pub const EDIT: &str = "editor.edit-file-types";
pub const PLUGIN: &str = "file-types";

/// What is kept for the window.
#[derive(Default)]
pub struct InWindow {
    files: OwnFiles<Read>,
    types: Vec<Arc<OwnType>>,
    errors: Vec<ApiError>,
    /// The setting the registry knows of.
    setting: Option<String>,
}

impl InWindow {
    pub fn types(&self) -> &[Arc<OwnType>] {
        &self.types
    }

    #[cfg(test)]
    pub fn errors(&self) -> &[ApiError] {
        &self.errors
    }
}

/// The start of a frame: the file is read as soon as the window has a project, and again when it changes; the setting has
/// its effect in the frame after it changed, on the open files too.
pub fn poll(s: &mut State) -> bool {
    let Some(project) = &s.project else {
        return false;
    };
    let own = &mut s.editor.parts.kinds.own_types;
    if !own.files.is_watched() {
        let user = project.user.as_ref();
        let paths = user.map(|user| user.config_dir().join(FILE));
        let paths = paths.into_iter().collect();
        own.files.watch(paths, read, &project.runtime, &s.bell);
    }
    let news = own.files.news();
    let is_news = news.is_some();
    if let Some(read) = news {
        let messages = &project.messages;
        messages.withdraw(std::mem::take(&mut own.errors));
        let (types, refused) = register(&project.registry, read.types);
        own.types = types;
        own.errors = read.errors.into_iter().chain(refused).collect();
        messages.not_used(own.errors.clone());
    }
    let is_another = Some(types::setting(&s.editor)) != s.editor.parts.kinds.own_types.setting;
    if is_news || is_another {
        apply(&mut s.editor);
    }
    is_news || is_another
}

/// What the person says holds from now on, for the open files too.
pub(super) fn apply(editor: &mut Editor) {
    let setting = types::setting(editor);
    let own = &editor.parts.kinds.own_types;
    let of_the_file = own.types.iter().flat_map(|own| {
        let files = own.files.iter();
        files.map(|file| (file.clone(), own.id.clone()))
    });
    let of_the_setting = types::pairs(&setting);
    let of_the_setting =
        of_the_setting.map(|(pattern, language)| (pattern.to_owned(), language.to_owned()));
    // A choice of a moment comes before the file.
    let names = Associations::new(of_the_file.chain(of_the_setting));
    data::says(names.clone(), own.types.clone());
    if let Some(link) = &editor.link {
        link.calls.registry().set_associations(names);
    }
    editor.parts.kinds.own_types.setting = Some(setting);
    types::show_the_languages(editor, |_| true);
}

fn read(paths: &[PathBuf]) -> Read {
    let mut all = Read::default();
    for path in paths {
        let name = path.display().to_string();
        match fs::read_to_string(path) {
            Ok(text) => all = own_type::parse(&text, &name),
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => all.errors.push(own_files::unreadable(&name, &error)),
        }
    }
    all
}

/// The plugin with these types in the place of the one there was; a type whose name another language has is left out.
fn register(registry: &Registry, types: Vec<OwnType>) -> (Vec<Arc<OwnType>>, Vec<ApiError>) {
    // There is none before the first type.
    let _ = registry.unregister(PLUGIN);
    let is_taken = |own: &OwnType| {
        LANGUAGES.contains(&own.id.as_str()) || registry.find::<Language>(&own.id).is_some()
    };
    let (taken, types): (Vec<_>, Vec<_>) = types.into_iter().partition(is_taken);
    let mut errors: Vec<ApiError> = taken
        .iter()
        .map(|own| {
            ErrorCode::SettingsInvalidFile.error(
                format!("file {FILE}, type {}", own.name),
                format!("there is a language `{}` already", own.id),
                "a name that no other language has",
                "give the type another name: Edit File Types opens the file. The files of a language that is there are \
                 on the page Editor | File Types of the settings",
            )
        })
        .collect();
    if types.is_empty() {
        return (Vec::new(), errors);
    }
    match registry.register(plugin(&types), TrustLevel::BuiltIn) {
        Ok(_) => (types.into_iter().map(Arc::new).collect(), errors),
        Err(error) => {
            errors.push(error);
            (Vec::new(), errors)
        }
    }
}

fn plugin(types: &[OwnType]) -> Plugin {
    let quoted = |text: &str| toml::Value::String(text.to_owned()).to_string();
    let names = types
        .iter()
        .map(|own| format!("{} = {}\n", own.id, quoted(&own.name)));
    let names: String = names.collect();
    let manifest = Manifest {
        id: PLUGIN.into(),
        name_key: "name".into(),
        version: "0.1.0".into(),
        api_version: VERSION.into(),
        contributions: types.iter().map(language).collect(),
        strings: vec![StringResource {
            locale: "en".into(),
            toml: format!("name = \"File Types\"\n\n[types]\n{names}"),
        }],
        author: None,
        implementation: None,
        main: None,
        activation: Vec::new(),
        permissions: None,
    };
    let handlers = Handlers::default();
    Plugin { manifest, handlers }
}

/// The names of its files are patterns, which only the registry knows ([`apply`]).
fn language(own: &OwnType) -> Contribution {
    let pair = |(open, close): (&str, &str)| Delimiters {
        open: open.into(),
        close: close.into(),
    };
    let brackets = [("{", "}"), ("[", "]"), ("(", ")")].map(pair);
    let block = own.block_comment.as_ref();
    Language {
        id: own.id.clone(),
        name_key: format!("types.{}", own.id),
        extensions: Vec::new(),
        file_names: Vec::new(),
        comment: own.line_comment.clone(),
        block_comment: block.map(|(open, close)| pair((open, close))),
        brackets: brackets.to_vec(),
        auto_closing: brackets.into_iter().chain([pair(("\"", "\""))]).collect(),
        grammar: None,
    }
    .into()
}

pub(super) fn edit(s: &mut State) -> Result<(), ApiError> {
    own_files::open_of_the_person(s, FILE, NEW_FILE)
}
