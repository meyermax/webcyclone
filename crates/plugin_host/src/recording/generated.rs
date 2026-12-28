//! Generated from `crates/plugin_api/wit` and `crates/plugin_api/recording-classes.txt` (AR-2) by
//! `crates/plugin_api/bindgen/tests/bindings/recording.rs`. Do not edit: change them and run
//! `sh scripts/update-plugin-api.sh`.
//!
//! The values of the contract as a recording keeps them, both ways, and every function with what a recording keeps
//! of it (AG-9, AG-10).

use serde_json::{Map, Value as Json};
use webcyclone_plugin_api as api;

use super::{
    functions::{Class, Function, Kind},
    json::{FromJson, ToJson, field, object, put, tagged, variant},
};
impl ToJson for api::text::Position {
    fn to_json(&self) -> Json {
        let mut map = Map::new();
        put(&mut map, "line", self.line.to_json());
        put(&mut map, "character", self.character.to_json());
        Json::Object(map)
    }
}

impl FromJson for api::text::Position {
    fn from_json(value: &Json, at: &str) -> Result<Self, String> {
        let map = object(value, at)?;
        Ok(Self {
            line: field(map, "line", at)?,
            character: field(map, "character", at)?,
        })
    }
}

impl super::json::Zero for api::text::Position {
    fn zero() -> Self {
        Self {
            line: super::json::Zero::zero(),
            character: super::json::Zero::zero(),
        }
    }
}

impl ToJson for api::text::Range {
    fn to_json(&self) -> Json {
        let mut map = Map::new();
        put(&mut map, "start", self.start.to_json());
        put(&mut map, "end", self.end.to_json());
        Json::Object(map)
    }
}

impl FromJson for api::text::Range {
    fn from_json(value: &Json, at: &str) -> Result<Self, String> {
        let map = object(value, at)?;
        Ok(Self {
            start: field(map, "start", at)?,
            end: field(map, "end", at)?,
        })
    }
}

impl super::json::Zero for api::text::Range {
    fn zero() -> Self {
        Self {
            start: super::json::Zero::zero(),
            end: super::json::Zero::zero(),
        }
    }
}

impl ToJson for api::text::TextEdit {
    fn to_json(&self) -> Json {
        let mut map = Map::new();
        put(&mut map, "range", self.range.to_json());
        put(&mut map, "newText", self.new_text.to_json());
        Json::Object(map)
    }
}

impl FromJson for api::text::TextEdit {
    fn from_json(value: &Json, at: &str) -> Result<Self, String> {
        let map = object(value, at)?;
        Ok(Self {
            range: field(map, "range", at)?,
            new_text: field(map, "newText", at)?,
        })
    }
}

impl super::json::Zero for api::text::TextEdit {
    fn zero() -> Self {
        Self {
            range: super::json::Zero::zero(),
            new_text: super::json::Zero::zero(),
        }
    }
}

impl ToJson for api::text::Span {
    fn to_json(&self) -> Json {
        let mut map = Map::new();
        put(&mut map, "start", self.start.to_json());
        put(&mut map, "end", self.end.to_json());
        Json::Object(map)
    }
}

impl FromJson for api::text::Span {
    fn from_json(value: &Json, at: &str) -> Result<Self, String> {
        let map = object(value, at)?;
        Ok(Self {
            start: field(map, "start", at)?,
            end: field(map, "end", at)?,
        })
    }
}

impl super::json::Zero for api::text::Span {
    fn zero() -> Self {
        Self {
            start: super::json::Zero::zero(),
            end: super::json::Zero::zero(),
        }
    }
}

impl ToJson for api::errors::SourcePlace {
    fn to_json(&self) -> Json {
        let mut map = Map::new();
        put(&mut map, "path", self.path.to_json());
        put(&mut map, "position", self.position.to_json());
        Json::Object(map)
    }
}

impl FromJson for api::errors::SourcePlace {
    fn from_json(value: &Json, at: &str) -> Result<Self, String> {
        let map = object(value, at)?;
        Ok(Self {
            path: field(map, "path", at)?,
            position: field(map, "position", at)?,
        })
    }
}

impl super::json::Zero for api::errors::SourcePlace {
    fn zero() -> Self {
        Self {
            path: super::json::Zero::zero(),
            position: super::json::Zero::zero(),
        }
    }
}

impl ToJson for api::errors::ApiError {
    fn to_json(&self) -> Json {
        let mut map = Map::new();
        put(&mut map, "code", self.code.to_json());
        put(&mut map, "place", self.place.to_json());
        put(&mut map, "message", self.message.to_json());
        put(&mut map, "expected", self.expected.to_json());
        put(&mut map, "fix", self.fix.to_json());
        put(&mut map, "source", self.source.to_json());
        Json::Object(map)
    }
}

impl FromJson for api::errors::ApiError {
    fn from_json(value: &Json, at: &str) -> Result<Self, String> {
        let map = object(value, at)?;
        Ok(Self {
            code: field(map, "code", at)?,
            place: field(map, "place", at)?,
            message: field(map, "message", at)?,
            expected: field(map, "expected", at)?,
            fix: field(map, "fix", at)?,
            source: field(map, "source", at)?,
        })
    }
}

impl super::json::Zero for api::errors::ApiError {
    fn zero() -> Self {
        Self {
            code: super::json::Zero::zero(),
            place: super::json::Zero::zero(),
            message: super::json::Zero::zero(),
            expected: super::json::Zero::zero(),
            fix: super::json::Zero::zero(),
            source: super::json::Zero::zero(),
        }
    }
}

impl ToJson for api::values::ValueKind {
    fn to_json(&self) -> Json {
        Json::String(
            match self {
                Self::Boolean => "boolean",
                Self::Integer => "integer",
                Self::Number => "number",
                Self::Text => "text",
                Self::Texts => "texts",
            }
            .to_owned(),
        )
    }
}

impl FromJson for api::values::ValueKind {
    fn from_json(value: &Json, at: &str) -> Result<Self, String> {
        match value.as_str() {
            Some("boolean") => Ok(Self::Boolean),
            Some("integer") => Ok(Self::Integer),
            Some("number") => Ok(Self::Number),
            Some("text") => Ok(Self::Text),
            Some("texts") => Ok(Self::Texts),
            _ => Err(format!(
                "{at}: expected one of boolean, integer, number, text, texts"
            )),
        }
    }
}

impl super::json::Zero for api::values::ValueKind {
    fn zero() -> Self {
        Self::Boolean
    }
}

impl ToJson for api::values::Value {
    fn to_json(&self) -> Json {
        match self {
            Self::Boolean(value) => tagged("boolean", Some(value.to_json())),
            Self::Integer(value) => tagged("integer", Some(value.to_json())),
            Self::Number(value) => tagged("number", Some(value.to_json())),
            Self::Text(value) => tagged("text", Some(value.to_json())),
            Self::Texts(value) => tagged("texts", Some(value.to_json())),
        }
    }
}

impl FromJson for api::values::Value {
    fn from_json(value: &Json, at: &str) -> Result<Self, String> {
        let (tag, val) = variant(value, at)?;
        match tag {
            "boolean" => Ok(Self::Boolean(FromJson::from_json(
                val,
                &format!("{at}.val"),
            )?)),
            "integer" => Ok(Self::Integer(FromJson::from_json(
                val,
                &format!("{at}.val"),
            )?)),
            "number" => Ok(Self::Number(FromJson::from_json(
                val,
                &format!("{at}.val"),
            )?)),
            "text" => Ok(Self::Text(FromJson::from_json(val, &format!("{at}.val"))?)),
            "texts" => Ok(Self::Texts(FromJson::from_json(val, &format!("{at}.val"))?)),
            other => Err(format!("{at}.tag: value has no case `{other}`")),
        }
    }
}

impl super::json::Zero for api::values::Value {
    fn zero() -> Self {
        Self::Boolean(super::json::Zero::zero())
    }
}

impl ToJson for api::texts::MessageArgument {
    fn to_json(&self) -> Json {
        let mut map = Map::new();
        put(&mut map, "name", self.name.to_json());
        put(&mut map, "value", self.value.to_json());
        Json::Object(map)
    }
}

impl FromJson for api::texts::MessageArgument {
    fn from_json(value: &Json, at: &str) -> Result<Self, String> {
        let map = object(value, at)?;
        Ok(Self {
            name: field(map, "name", at)?,
            value: field(map, "value", at)?,
        })
    }
}

impl super::json::Zero for api::texts::MessageArgument {
    fn zero() -> Self {
        Self {
            name: super::json::Zero::zero(),
            value: super::json::Zero::zero(),
        }
    }
}

impl ToJson for api::texts::Message {
    fn to_json(&self) -> Json {
        let mut map = Map::new();
        put(&mut map, "key", self.key.to_json());
        put(&mut map, "arguments", self.arguments.to_json());
        Json::Object(map)
    }
}

impl FromJson for api::texts::Message {
    fn from_json(value: &Json, at: &str) -> Result<Self, String> {
        let map = object(value, at)?;
        Ok(Self {
            key: field(map, "key", at)?,
            arguments: field(map, "arguments", at)?,
        })
    }
}

impl super::json::Zero for api::texts::Message {
    fn zero() -> Self {
        Self {
            key: super::json::Zero::zero(),
            arguments: super::json::Zero::zero(),
        }
    }
}

impl ToJson for api::texts::Label {
    fn to_json(&self) -> Json {
        match self {
            Self::Message(value) => tagged("message", Some(value.to_json())),
            Self::Data(value) => tagged("data", Some(value.to_json())),
        }
    }
}

impl FromJson for api::texts::Label {
    fn from_json(value: &Json, at: &str) -> Result<Self, String> {
        let (tag, val) = variant(value, at)?;
        match tag {
            "message" => Ok(Self::Message(FromJson::from_json(
                val,
                &format!("{at}.val"),
            )?)),
            "data" => Ok(Self::Data(FromJson::from_json(val, &format!("{at}.val"))?)),
            other => Err(format!("{at}.tag: label has no case `{other}`")),
        }
    }
}

impl super::json::Zero for api::texts::Label {
    fn zero() -> Self {
        Self::Message(super::json::Zero::zero())
    }
}

impl ToJson for api::documents::Indentation {
    fn to_json(&self) -> Json {
        let mut map = Map::new();
        put(&mut map, "size", self.size.to_json());
        put(&mut map, "tabs", self.tabs.to_json());
        Json::Object(map)
    }
}

impl FromJson for api::documents::Indentation {
    fn from_json(value: &Json, at: &str) -> Result<Self, String> {
        let map = object(value, at)?;
        Ok(Self {
            size: field(map, "size", at)?,
            tabs: field(map, "tabs", at)?,
        })
    }
}

impl super::json::Zero for api::documents::Indentation {
    fn zero() -> Self {
        Self {
            size: super::json::Zero::zero(),
            tabs: super::json::Zero::zero(),
        }
    }
}

impl ToJson for api::documents::Document {
    fn to_json(&self) -> Json {
        let mut map = Map::new();
        put(&mut map, "path", self.path.to_json());
        put(&mut map, "language", self.language.to_json());
        put(&mut map, "version", self.version.to_json());
        put(&mut map, "indentation", self.indentation.to_json());
        Json::Object(map)
    }
}

impl FromJson for api::documents::Document {
    fn from_json(value: &Json, at: &str) -> Result<Self, String> {
        let map = object(value, at)?;
        Ok(Self {
            path: field(map, "path", at)?,
            language: field(map, "language", at)?,
            version: field(map, "version", at)?,
            indentation: field(map, "indentation", at)?,
        })
    }
}

impl super::json::Zero for api::documents::Document {
    fn zero() -> Self {
        Self {
            path: super::json::Zero::zero(),
            language: super::json::Zero::zero(),
            version: super::json::Zero::zero(),
            indentation: super::json::Zero::zero(),
        }
    }
}

impl ToJson for api::documents::DocumentText {
    fn to_json(&self) -> Json {
        let mut map = Map::new();
        put(&mut map, "version", self.version.to_json());
        put(&mut map, "text", self.text.to_json());
        Json::Object(map)
    }
}

impl FromJson for api::documents::DocumentText {
    fn from_json(value: &Json, at: &str) -> Result<Self, String> {
        let map = object(value, at)?;
        Ok(Self {
            version: field(map, "version", at)?,
            text: field(map, "text", at)?,
        })
    }
}

impl super::json::Zero for api::documents::DocumentText {
    fn zero() -> Self {
        Self {
            version: super::json::Zero::zero(),
            text: super::json::Zero::zero(),
        }
    }
}

impl ToJson for api::documents::DocumentChange {
    fn to_json(&self) -> Json {
        let mut map = Map::new();
        put(&mut map, "path", self.path.to_json());
        put(&mut map, "previousVersion", self.previous_version.to_json());
        put(&mut map, "version", self.version.to_json());
        put(&mut map, "edits", self.edits.to_json());
        Json::Object(map)
    }
}

impl FromJson for api::documents::DocumentChange {
    fn from_json(value: &Json, at: &str) -> Result<Self, String> {
        let map = object(value, at)?;
        Ok(Self {
            path: field(map, "path", at)?,
            previous_version: field(map, "previousVersion", at)?,
            version: field(map, "version", at)?,
            edits: field(map, "edits", at)?,
        })
    }
}

impl super::json::Zero for api::documents::DocumentChange {
    fn zero() -> Self {
        Self {
            path: super::json::Zero::zero(),
            previous_version: super::json::Zero::zero(),
            version: super::json::Zero::zero(),
            edits: super::json::Zero::zero(),
        }
    }
}

impl ToJson for api::documents::DocumentEdits {
    fn to_json(&self) -> Json {
        let mut map = Map::new();
        put(&mut map, "path", self.path.to_json());
        put(&mut map, "version", self.version.to_json());
        put(&mut map, "edits", self.edits.to_json());
        Json::Object(map)
    }
}

impl FromJson for api::documents::DocumentEdits {
    fn from_json(value: &Json, at: &str) -> Result<Self, String> {
        let map = object(value, at)?;
        Ok(Self {
            path: field(map, "path", at)?,
            version: field(map, "version", at)?,
            edits: field(map, "edits", at)?,
        })
    }
}

impl super::json::Zero for api::documents::DocumentEdits {
    fn zero() -> Self {
        Self {
            path: super::json::Zero::zero(),
            version: super::json::Zero::zero(),
            edits: super::json::Zero::zero(),
        }
    }
}

impl ToJson for api::documents::ActiveEditor {
    fn to_json(&self) -> Json {
        let mut map = Map::new();
        put(&mut map, "path", self.path.to_json());
        put(&mut map, "version", self.version.to_json());
        put(&mut map, "selection", self.selection.to_json());
        put(&mut map, "caret", self.caret.to_json());
        Json::Object(map)
    }
}

impl FromJson for api::documents::ActiveEditor {
    fn from_json(value: &Json, at: &str) -> Result<Self, String> {
        let map = object(value, at)?;
        Ok(Self {
            path: field(map, "path", at)?,
            version: field(map, "version", at)?,
            selection: field(map, "selection", at)?,
            caret: field(map, "caret", at)?,
        })
    }
}

impl super::json::Zero for api::documents::ActiveEditor {
    fn zero() -> Self {
        Self {
            path: super::json::Zero::zero(),
            version: super::json::Zero::zero(),
            selection: super::json::Zero::zero(),
            caret: super::json::Zero::zero(),
        }
    }
}

impl ToJson for api::documents::DocumentEvent {
    fn to_json(&self) -> Json {
        match self {
            Self::Opened(value) => tagged("opened", Some(value.to_json())),
            Self::Changed(value) => tagged("changed", Some(value.to_json())),
            Self::IndentationChanged(value) => tagged("indentation-changed", Some(value.to_json())),
            Self::Saved(value) => tagged("saved", Some(value.to_json())),
            Self::Closed(value) => tagged("closed", Some(value.to_json())),
            Self::Lost => tagged("lost", None),
            Self::SelectionChanged(value) => tagged("selection-changed", Some(value.to_json())),
        }
    }
}

impl FromJson for api::documents::DocumentEvent {
    fn from_json(value: &Json, at: &str) -> Result<Self, String> {
        let (tag, val) = variant(value, at)?;
        match tag {
            "opened" => Ok(Self::Opened(FromJson::from_json(
                val,
                &format!("{at}.val"),
            )?)),
            "changed" => Ok(Self::Changed(FromJson::from_json(
                val,
                &format!("{at}.val"),
            )?)),
            "indentation-changed" => Ok(Self::IndentationChanged(FromJson::from_json(
                val,
                &format!("{at}.val"),
            )?)),
            "saved" => Ok(Self::Saved(FromJson::from_json(val, &format!("{at}.val"))?)),
            "closed" => Ok(Self::Closed(FromJson::from_json(
                val,
                &format!("{at}.val"),
            )?)),
            "lost" => Ok(Self::Lost),
            "selection-changed" => Ok(Self::SelectionChanged(FromJson::from_json(
                val,
                &format!("{at}.val"),
            )?)),
            other => Err(format!("{at}.tag: document-event has no case `{other}`")),
        }
    }
}

impl super::json::Zero for api::documents::DocumentEvent {
    fn zero() -> Self {
        Self::Opened(super::json::Zero::zero())
    }
}

impl ToJson for api::languages::Delimiters {
    fn to_json(&self) -> Json {
        let mut map = Map::new();
        put(&mut map, "open", self.open.to_json());
        put(&mut map, "close", self.close.to_json());
        Json::Object(map)
    }
}

impl FromJson for api::languages::Delimiters {
    fn from_json(value: &Json, at: &str) -> Result<Self, String> {
        let map = object(value, at)?;
        Ok(Self {
            open: field(map, "open", at)?,
            close: field(map, "close", at)?,
        })
    }
}

impl super::json::Zero for api::languages::Delimiters {
    fn zero() -> Self {
        Self {
            open: super::json::Zero::zero(),
            close: super::json::Zero::zero(),
        }
    }
}

impl ToJson for api::languages::Grammar {
    fn to_json(&self) -> Json {
        let mut map = Map::new();
        put(&mut map, "module", self.module.to_json());
        put(&mut map, "highlights", self.highlights.to_json());
        put(&mut map, "folds", self.folds.to_json());
        put(&mut map, "structure", self.structure.to_json());
        put(&mut map, "injections", self.injections.to_json());
        Json::Object(map)
    }
}

impl FromJson for api::languages::Grammar {
    fn from_json(value: &Json, at: &str) -> Result<Self, String> {
        let map = object(value, at)?;
        Ok(Self {
            module: field(map, "module", at)?,
            highlights: field(map, "highlights", at)?,
            folds: field(map, "folds", at)?,
            structure: field(map, "structure", at)?,
            injections: field(map, "injections", at)?,
        })
    }
}

impl super::json::Zero for api::languages::Grammar {
    fn zero() -> Self {
        Self {
            module: super::json::Zero::zero(),
            highlights: super::json::Zero::zero(),
            folds: super::json::Zero::zero(),
            structure: super::json::Zero::zero(),
            injections: super::json::Zero::zero(),
        }
    }
}

impl ToJson for api::languages::Language {
    fn to_json(&self) -> Json {
        let mut map = Map::new();
        put(&mut map, "id", self.id.to_json());
        put(&mut map, "nameKey", self.name_key.to_json());
        put(&mut map, "extensions", self.extensions.to_json());
        put(&mut map, "fileNames", self.file_names.to_json());
        put(&mut map, "comment", self.comment.to_json());
        put(&mut map, "blockComment", self.block_comment.to_json());
        put(&mut map, "brackets", self.brackets.to_json());
        put(&mut map, "autoClosing", self.auto_closing.to_json());
        put(&mut map, "grammar", self.grammar.to_json());
        Json::Object(map)
    }
}

impl FromJson for api::languages::Language {
    fn from_json(value: &Json, at: &str) -> Result<Self, String> {
        let map = object(value, at)?;
        Ok(Self {
            id: field(map, "id", at)?,
            name_key: field(map, "nameKey", at)?,
            extensions: field(map, "extensions", at)?,
            file_names: field(map, "fileNames", at)?,
            comment: field(map, "comment", at)?,
            block_comment: field(map, "blockComment", at)?,
            brackets: field(map, "brackets", at)?,
            auto_closing: field(map, "autoClosing", at)?,
            grammar: field(map, "grammar", at)?,
        })
    }
}

impl super::json::Zero for api::languages::Language {
    fn zero() -> Self {
        Self {
            id: super::json::Zero::zero(),
            name_key: super::json::Zero::zero(),
            extensions: super::json::Zero::zero(),
            file_names: super::json::Zero::zero(),
            comment: super::json::Zero::zero(),
            block_comment: super::json::Zero::zero(),
            brackets: super::json::Zero::zero(),
            auto_closing: super::json::Zero::zero(),
            grammar: super::json::Zero::zero(),
        }
    }
}

impl ToJson for api::languages::Feature {
    fn to_json(&self) -> Json {
        Json::String(
            match self {
                Self::Completion => "completion",
                Self::Hover => "hover",
                Self::Signatures => "signatures",
                Self::Declaration => "declaration",
                Self::Implementation => "implementation",
                Self::TypeDefinition => "type-definition",
                Self::Usages => "usages",
                Self::Rename => "rename",
                Self::CodeActions => "code-actions",
                Self::Formatting => "formatting",
                Self::DocumentSymbols => "document-symbols",
                Self::LineMarks => "line-marks",
                Self::DocumentHighlights => "document-highlights",
                Self::CompletionStops => "completion-stops",
                Self::InlayHints => "inlay-hints",
                Self::CallHierarchy => "call-hierarchy",
                Self::TypeHierarchy => "type-hierarchy",
                Self::CodeActionPreviews => "code-action-previews",
                Self::Members => "members",
                Self::SourceDefinitions => "source-definitions",
            }
            .to_owned(),
        )
    }
}

impl FromJson for api::languages::Feature {
    fn from_json(value: &Json, at: &str) -> Result<Self, String> {
        match value.as_str() {
            Some("completion") => Ok(Self::Completion),
            Some("hover") => Ok(Self::Hover),
            Some("signatures") => Ok(Self::Signatures),
            Some("declaration") => Ok(Self::Declaration),
            Some("implementation") => Ok(Self::Implementation),
            Some("type-definition") => Ok(Self::TypeDefinition),
            Some("usages") => Ok(Self::Usages),
            Some("rename") => Ok(Self::Rename),
            Some("code-actions") => Ok(Self::CodeActions),
            Some("formatting") => Ok(Self::Formatting),
            Some("document-symbols") => Ok(Self::DocumentSymbols),
            Some("line-marks") => Ok(Self::LineMarks),
            Some("document-highlights") => Ok(Self::DocumentHighlights),
            Some("completion-stops") => Ok(Self::CompletionStops),
            Some("inlay-hints") => Ok(Self::InlayHints),
            Some("call-hierarchy") => Ok(Self::CallHierarchy),
            Some("type-hierarchy") => Ok(Self::TypeHierarchy),
            Some("code-action-previews") => Ok(Self::CodeActionPreviews),
            Some("members") => Ok(Self::Members),
            Some("source-definitions") => Ok(Self::SourceDefinitions),
            _ => Err(format!(
                "{at}: expected one of completion, hover, signatures, declaration, implementation, type-definition, usages, rename, code-actions, formatting, document-symbols, line-marks, document-highlights, completion-stops, inlay-hints, call-hierarchy, type-hierarchy, code-action-previews, members, source-definitions"
            )),
        }
    }
}

impl super::json::Zero for api::languages::Feature {
    fn zero() -> Self {
        Self::Completion
    }
}

impl ToJson for api::languages::LanguageProvider {
    fn to_json(&self) -> Json {
        let mut map = Map::new();
        put(&mut map, "id", self.id.to_json());
        put(&mut map, "languages", self.languages.to_json());
        put(&mut map, "features", self.features.to_json());
        put(
            &mut map,
            "completionTriggers",
            self.completion_triggers.to_json(),
        );
        put(
            &mut map,
            "signatureTriggers",
            self.signature_triggers.to_json(),
        );
        Json::Object(map)
    }
}

impl FromJson for api::languages::LanguageProvider {
    fn from_json(value: &Json, at: &str) -> Result<Self, String> {
        let map = object(value, at)?;
        Ok(Self {
            id: field(map, "id", at)?,
            languages: field(map, "languages", at)?,
            features: field(map, "features", at)?,
            completion_triggers: field(map, "completionTriggers", at)?,
            signature_triggers: field(map, "signatureTriggers", at)?,
        })
    }
}

impl super::json::Zero for api::languages::LanguageProvider {
    fn zero() -> Self {
        Self {
            id: super::json::Zero::zero(),
            languages: super::json::Zero::zero(),
            features: super::json::Zero::zero(),
            completion_triggers: super::json::Zero::zero(),
            signature_triggers: super::json::Zero::zero(),
        }
    }
}

impl ToJson for api::languages::Place {
    fn to_json(&self) -> Json {
        let mut map = Map::new();
        put(&mut map, "document", self.document.to_json());
        put(&mut map, "position", self.position.to_json());
        Json::Object(map)
    }
}

impl FromJson for api::languages::Place {
    fn from_json(value: &Json, at: &str) -> Result<Self, String> {
        let map = object(value, at)?;
        Ok(Self {
            document: field(map, "document", at)?,
            position: field(map, "position", at)?,
        })
    }
}

impl super::json::Zero for api::languages::Place {
    fn zero() -> Self {
        Self {
            document: super::json::Zero::zero(),
            position: super::json::Zero::zero(),
        }
    }
}

impl ToJson for api::languages::Location {
    fn to_json(&self) -> Json {
        let mut map = Map::new();
        put(&mut map, "path", self.path.to_json());
        put(&mut map, "range", self.range.to_json());
        Json::Object(map)
    }
}

impl FromJson for api::languages::Location {
    fn from_json(value: &Json, at: &str) -> Result<Self, String> {
        let map = object(value, at)?;
        Ok(Self {
            path: field(map, "path", at)?,
            range: field(map, "range", at)?,
        })
    }
}

impl super::json::Zero for api::languages::Location {
    fn zero() -> Self {
        Self {
            path: super::json::Zero::zero(),
            range: super::json::Zero::zero(),
        }
    }
}

impl ToJson for api::languages::CompletionEdit {
    fn to_json(&self) -> Json {
        let mut map = Map::new();
        put(&mut map, "newText", self.new_text.to_json());
        put(&mut map, "insert", self.insert.to_json());
        put(&mut map, "replace", self.replace.to_json());
        Json::Object(map)
    }
}

impl FromJson for api::languages::CompletionEdit {
    fn from_json(value: &Json, at: &str) -> Result<Self, String> {
        let map = object(value, at)?;
        Ok(Self {
            new_text: field(map, "newText", at)?,
            insert: field(map, "insert", at)?,
            replace: field(map, "replace", at)?,
        })
    }
}

impl super::json::Zero for api::languages::CompletionEdit {
    fn zero() -> Self {
        Self {
            new_text: super::json::Zero::zero(),
            insert: super::json::Zero::zero(),
            replace: super::json::Zero::zero(),
        }
    }
}

impl ToJson for api::languages::CompletionDetails {
    fn to_json(&self) -> Json {
        let mut map = Map::new();
        put(&mut map, "detail", self.detail.to_json());
        put(&mut map, "documentation", self.documentation.to_json());
        put(&mut map, "additionalEdits", self.additional_edits.to_json());
        Json::Object(map)
    }
}

impl FromJson for api::languages::CompletionDetails {
    fn from_json(value: &Json, at: &str) -> Result<Self, String> {
        let map = object(value, at)?;
        Ok(Self {
            detail: field(map, "detail", at)?,
            documentation: field(map, "documentation", at)?,
            additional_edits: field(map, "additionalEdits", at)?,
        })
    }
}

impl super::json::Zero for api::languages::CompletionDetails {
    fn zero() -> Self {
        Self {
            detail: super::json::Zero::zero(),
            documentation: super::json::Zero::zero(),
            additional_edits: super::json::Zero::zero(),
        }
    }
}

impl ToJson for api::languages::HoverText {
    fn to_json(&self) -> Json {
        let mut map = Map::new();
        put(&mut map, "contents", self.contents.to_json());
        put(&mut map, "range", self.range.to_json());
        Json::Object(map)
    }
}

impl FromJson for api::languages::HoverText {
    fn from_json(value: &Json, at: &str) -> Result<Self, String> {
        let map = object(value, at)?;
        Ok(Self {
            contents: field(map, "contents", at)?,
            range: field(map, "range", at)?,
        })
    }
}

impl super::json::Zero for api::languages::HoverText {
    fn zero() -> Self {
        Self {
            contents: super::json::Zero::zero(),
            range: super::json::Zero::zero(),
        }
    }
}

impl ToJson for api::languages::SignatureParameter {
    fn to_json(&self) -> Json {
        let mut map = Map::new();
        put(&mut map, "label", self.label.to_json());
        put(&mut map, "documentation", self.documentation.to_json());
        Json::Object(map)
    }
}

impl FromJson for api::languages::SignatureParameter {
    fn from_json(value: &Json, at: &str) -> Result<Self, String> {
        let map = object(value, at)?;
        Ok(Self {
            label: field(map, "label", at)?,
            documentation: field(map, "documentation", at)?,
        })
    }
}

impl super::json::Zero for api::languages::SignatureParameter {
    fn zero() -> Self {
        Self {
            label: super::json::Zero::zero(),
            documentation: super::json::Zero::zero(),
        }
    }
}

impl ToJson for api::languages::Signature {
    fn to_json(&self) -> Json {
        let mut map = Map::new();
        put(&mut map, "label", self.label.to_json());
        put(&mut map, "documentation", self.documentation.to_json());
        put(&mut map, "parameters", self.parameters.to_json());
        Json::Object(map)
    }
}

impl FromJson for api::languages::Signature {
    fn from_json(value: &Json, at: &str) -> Result<Self, String> {
        let map = object(value, at)?;
        Ok(Self {
            label: field(map, "label", at)?,
            documentation: field(map, "documentation", at)?,
            parameters: field(map, "parameters", at)?,
        })
    }
}

impl super::json::Zero for api::languages::Signature {
    fn zero() -> Self {
        Self {
            label: super::json::Zero::zero(),
            documentation: super::json::Zero::zero(),
            parameters: super::json::Zero::zero(),
        }
    }
}

impl ToJson for api::languages::SignatureHelp {
    fn to_json(&self) -> Json {
        let mut map = Map::new();
        put(&mut map, "signatures", self.signatures.to_json());
        put(&mut map, "activeSignature", self.active_signature.to_json());
        put(&mut map, "activeParameter", self.active_parameter.to_json());
        Json::Object(map)
    }
}

impl FromJson for api::languages::SignatureHelp {
    fn from_json(value: &Json, at: &str) -> Result<Self, String> {
        let map = object(value, at)?;
        Ok(Self {
            signatures: field(map, "signatures", at)?,
            active_signature: field(map, "activeSignature", at)?,
            active_parameter: field(map, "activeParameter", at)?,
        })
    }
}

impl super::json::Zero for api::languages::SignatureHelp {
    fn zero() -> Self {
        Self {
            signatures: super::json::Zero::zero(),
            active_signature: super::json::Zero::zero(),
            active_parameter: super::json::Zero::zero(),
        }
    }
}

impl ToJson for api::languages::SignatureReason {
    fn to_json(&self) -> Json {
        match self {
            Self::Asked => tagged("asked", None),
            Self::Typed(value) => tagged("typed", Some(value.to_json())),
            Self::Moved => tagged("moved", None),
        }
    }
}

impl FromJson for api::languages::SignatureReason {
    fn from_json(value: &Json, at: &str) -> Result<Self, String> {
        let (tag, val) = variant(value, at)?;
        match tag {
            "asked" => Ok(Self::Asked),
            "typed" => Ok(Self::Typed(FromJson::from_json(val, &format!("{at}.val"))?)),
            "moved" => Ok(Self::Moved),
            other => Err(format!("{at}.tag: signature-reason has no case `{other}`")),
        }
    }
}

impl super::json::Zero for api::languages::SignatureReason {
    fn zero() -> Self {
        Self::Asked
    }
}

impl ToJson for api::languages::Target {
    fn to_json(&self) -> Json {
        Json::String(
            match self {
                Self::Declaration => "declaration",
                Self::Implementation => "implementation",
                Self::TypeDefinition => "type-definition",
                Self::Usages => "usages",
            }
            .to_owned(),
        )
    }
}

impl FromJson for api::languages::Target {
    fn from_json(value: &Json, at: &str) -> Result<Self, String> {
        match value.as_str() {
            Some("declaration") => Ok(Self::Declaration),
            Some("implementation") => Ok(Self::Implementation),
            Some("type-definition") => Ok(Self::TypeDefinition),
            Some("usages") => Ok(Self::Usages),
            _ => Err(format!(
                "{at}: expected one of declaration, implementation, type-definition, usages"
            )),
        }
    }
}

impl super::json::Zero for api::languages::Target {
    fn zero() -> Self {
        Self::Declaration
    }
}

impl ToJson for api::languages::RenameTarget {
    fn to_json(&self) -> Json {
        let mut map = Map::new();
        put(&mut map, "range", self.range.to_json());
        put(&mut map, "placeholder", self.placeholder.to_json());
        Json::Object(map)
    }
}

impl FromJson for api::languages::RenameTarget {
    fn from_json(value: &Json, at: &str) -> Result<Self, String> {
        let map = object(value, at)?;
        Ok(Self {
            range: field(map, "range", at)?,
            placeholder: field(map, "placeholder", at)?,
        })
    }
}

impl super::json::Zero for api::languages::RenameTarget {
    fn zero() -> Self {
        Self {
            range: super::json::Zero::zero(),
            placeholder: super::json::Zero::zero(),
        }
    }
}

impl ToJson for api::languages::RenameCheck {
    fn to_json(&self) -> Json {
        match self {
            Self::Possible(value) => tagged("possible", Some(value.to_json())),
            Self::Refused(value) => tagged("refused", Some(value.to_json())),
        }
    }
}

impl FromJson for api::languages::RenameCheck {
    fn from_json(value: &Json, at: &str) -> Result<Self, String> {
        let (tag, val) = variant(value, at)?;
        match tag {
            "possible" => Ok(Self::Possible(FromJson::from_json(
                val,
                &format!("{at}.val"),
            )?)),
            "refused" => Ok(Self::Refused(FromJson::from_json(
                val,
                &format!("{at}.val"),
            )?)),
            other => Err(format!("{at}.tag: rename-check has no case `{other}`")),
        }
    }
}

impl super::json::Zero for api::languages::RenameCheck {
    fn zero() -> Self {
        Self::Possible(super::json::Zero::zero())
    }
}

impl ToJson for api::languages::RenameAnswer {
    fn to_json(&self) -> Json {
        match self {
            Self::Edits(value) => tagged("edits", Some(value.to_json())),
            Self::Refused(value) => tagged("refused", Some(value.to_json())),
        }
    }
}

impl FromJson for api::languages::RenameAnswer {
    fn from_json(value: &Json, at: &str) -> Result<Self, String> {
        let (tag, val) = variant(value, at)?;
        match tag {
            "edits" => Ok(Self::Edits(FromJson::from_json(val, &format!("{at}.val"))?)),
            "refused" => Ok(Self::Refused(FromJson::from_json(
                val,
                &format!("{at}.val"),
            )?)),
            other => Err(format!("{at}.tag: rename-answer has no case `{other}`")),
        }
    }
}

impl super::json::Zero for api::languages::RenameAnswer {
    fn zero() -> Self {
        Self::Edits(super::json::Zero::zero())
    }
}

impl ToJson for api::languages::CodeActionKind {
    fn to_json(&self) -> Json {
        Json::String(
            match self {
                Self::QuickFix => "quick-fix",
                Self::Refactoring => "refactoring",
                Self::OrganizeImports => "organize-imports",
                Self::Source => "source",
            }
            .to_owned(),
        )
    }
}

impl FromJson for api::languages::CodeActionKind {
    fn from_json(value: &Json, at: &str) -> Result<Self, String> {
        match value.as_str() {
            Some("quick-fix") => Ok(Self::QuickFix),
            Some("refactoring") => Ok(Self::Refactoring),
            Some("organize-imports") => Ok(Self::OrganizeImports),
            Some("source") => Ok(Self::Source),
            _ => Err(format!(
                "{at}: expected one of quick-fix, refactoring, organize-imports, source"
            )),
        }
    }
}

impl super::json::Zero for api::languages::CodeActionKind {
    fn zero() -> Self {
        Self::QuickFix
    }
}

impl ToJson for api::languages::CodeAction {
    fn to_json(&self) -> Json {
        let mut map = Map::new();
        put(&mut map, "title", self.title.to_json());
        put(&mut map, "kind", self.kind.to_json());
        put(&mut map, "preferred", self.preferred.to_json());
        put(&mut map, "data", self.data.to_json());
        Json::Object(map)
    }
}

impl FromJson for api::languages::CodeAction {
    fn from_json(value: &Json, at: &str) -> Result<Self, String> {
        let map = object(value, at)?;
        Ok(Self {
            title: field(map, "title", at)?,
            kind: field(map, "kind", at)?,
            preferred: field(map, "preferred", at)?,
            data: field(map, "data", at)?,
        })
    }
}

impl super::json::Zero for api::languages::CodeAction {
    fn zero() -> Self {
        Self {
            title: super::json::Zero::zero(),
            kind: super::json::Zero::zero(),
            preferred: super::json::Zero::zero(),
            data: super::json::Zero::zero(),
        }
    }
}

impl ToJson for api::languages::LineMarkKind {
    fn to_json(&self) -> Json {
        Json::String(
            match self {
                Self::Implemented => "implemented",
                Self::Overridden => "overridden",
                Self::Implements => "implements",
                Self::Overrides => "overrides",
            }
            .to_owned(),
        )
    }
}

impl FromJson for api::languages::LineMarkKind {
    fn from_json(value: &Json, at: &str) -> Result<Self, String> {
        match value.as_str() {
            Some("implemented") => Ok(Self::Implemented),
            Some("overridden") => Ok(Self::Overridden),
            Some("implements") => Ok(Self::Implements),
            Some("overrides") => Ok(Self::Overrides),
            _ => Err(format!(
                "{at}: expected one of implemented, overridden, implements, overrides"
            )),
        }
    }
}

impl super::json::Zero for api::languages::LineMarkKind {
    fn zero() -> Self {
        Self::Implemented
    }
}

impl ToJson for api::languages::LineMark {
    fn to_json(&self) -> Json {
        let mut map = Map::new();
        put(&mut map, "name", self.name.to_json());
        put(&mut map, "kind", self.kind.to_json());
        put(&mut map, "tooltip", self.tooltip.to_json());
        put(&mut map, "targets", self.targets.to_json());
        Json::Object(map)
    }
}

impl FromJson for api::languages::LineMark {
    fn from_json(value: &Json, at: &str) -> Result<Self, String> {
        let map = object(value, at)?;
        Ok(Self {
            name: field(map, "name", at)?,
            kind: field(map, "kind", at)?,
            tooltip: field(map, "tooltip", at)?,
            targets: field(map, "targets", at)?,
        })
    }
}

impl super::json::Zero for api::languages::LineMark {
    fn zero() -> Self {
        Self {
            name: super::json::Zero::zero(),
            kind: super::json::Zero::zero(),
            tooltip: super::json::Zero::zero(),
            targets: super::json::Zero::zero(),
        }
    }
}

impl ToJson for api::languages::SymbolKind {
    fn to_json(&self) -> Json {
        Json::String(
            match self {
                Self::File => "file",
                Self::Directory => "directory",
                Self::Module => "module",
                Self::Class => "class",
                Self::Interface => "interface",
                Self::TypeAlias => "type-alias",
                Self::Enum => "enum",
                Self::EnumMember => "enum-member",
                Self::Function => "function",
                Self::Method => "method",
                Self::Constructor => "constructor",
                Self::Property => "property",
                Self::Variable => "variable",
                Self::Constant => "constant",
                Self::TypeParameter => "type-parameter",
                Self::Keyword => "keyword",
                Self::Text => "text",
            }
            .to_owned(),
        )
    }
}

impl FromJson for api::languages::SymbolKind {
    fn from_json(value: &Json, at: &str) -> Result<Self, String> {
        match value.as_str() {
            Some("file") => Ok(Self::File),
            Some("directory") => Ok(Self::Directory),
            Some("module") => Ok(Self::Module),
            Some("class") => Ok(Self::Class),
            Some("interface") => Ok(Self::Interface),
            Some("type-alias") => Ok(Self::TypeAlias),
            Some("enum") => Ok(Self::Enum),
            Some("enum-member") => Ok(Self::EnumMember),
            Some("function") => Ok(Self::Function),
            Some("method") => Ok(Self::Method),
            Some("constructor") => Ok(Self::Constructor),
            Some("property") => Ok(Self::Property),
            Some("variable") => Ok(Self::Variable),
            Some("constant") => Ok(Self::Constant),
            Some("type-parameter") => Ok(Self::TypeParameter),
            Some("keyword") => Ok(Self::Keyword),
            Some("text") => Ok(Self::Text),
            _ => Err(format!(
                "{at}: expected one of file, directory, module, class, interface, type-alias, enum, enum-member, function, method, constructor, property, variable, constant, type-parameter, keyword, text"
            )),
        }
    }
}

impl super::json::Zero for api::languages::SymbolKind {
    fn zero() -> Self {
        Self::File
    }
}

impl ToJson for api::languages::CompletionItem {
    fn to_json(&self) -> Json {
        let mut map = Map::new();
        put(&mut map, "label", self.label.to_json());
        put(&mut map, "kind", self.kind.to_json());
        put(&mut map, "detail", self.detail.to_json());
        put(&mut map, "origin", self.origin.to_json());
        put(&mut map, "filterText", self.filter_text.to_json());
        put(&mut map, "sortText", self.sort_text.to_json());
        put(&mut map, "edit", self.edit.to_json());
        put(&mut map, "preselected", self.preselected.to_json());
        put(&mut map, "deprecated", self.deprecated.to_json());
        put(&mut map, "data", self.data.to_json());
        Json::Object(map)
    }
}

impl FromJson for api::languages::CompletionItem {
    fn from_json(value: &Json, at: &str) -> Result<Self, String> {
        let map = object(value, at)?;
        Ok(Self {
            label: field(map, "label", at)?,
            kind: field(map, "kind", at)?,
            detail: field(map, "detail", at)?,
            origin: field(map, "origin", at)?,
            filter_text: field(map, "filterText", at)?,
            sort_text: field(map, "sortText", at)?,
            edit: field(map, "edit", at)?,
            preselected: field(map, "preselected", at)?,
            deprecated: field(map, "deprecated", at)?,
            data: field(map, "data", at)?,
        })
    }
}

impl super::json::Zero for api::languages::CompletionItem {
    fn zero() -> Self {
        Self {
            label: super::json::Zero::zero(),
            kind: super::json::Zero::zero(),
            detail: super::json::Zero::zero(),
            origin: super::json::Zero::zero(),
            filter_text: super::json::Zero::zero(),
            sort_text: super::json::Zero::zero(),
            edit: super::json::Zero::zero(),
            preselected: super::json::Zero::zero(),
            deprecated: super::json::Zero::zero(),
            data: super::json::Zero::zero(),
        }
    }
}

impl ToJson for api::languages::CompletionList {
    fn to_json(&self) -> Json {
        let mut map = Map::new();
        put(&mut map, "items", self.items.to_json());
        put(&mut map, "incomplete", self.incomplete.to_json());
        Json::Object(map)
    }
}

impl FromJson for api::languages::CompletionList {
    fn from_json(value: &Json, at: &str) -> Result<Self, String> {
        let map = object(value, at)?;
        Ok(Self {
            items: field(map, "items", at)?,
            incomplete: field(map, "incomplete", at)?,
        })
    }
}

impl super::json::Zero for api::languages::CompletionList {
    fn zero() -> Self {
        Self {
            items: super::json::Zero::zero(),
            incomplete: super::json::Zero::zero(),
        }
    }
}

impl ToJson for api::languages::DocumentSymbol {
    fn to_json(&self) -> Json {
        let mut map = Map::new();
        put(&mut map, "name", self.name.to_json());
        put(&mut map, "detail", self.detail.to_json());
        put(&mut map, "kind", self.kind.to_json());
        put(&mut map, "depth", self.depth.to_json());
        put(&mut map, "range", self.range.to_json());
        put(&mut map, "selection", self.selection.to_json());
        Json::Object(map)
    }
}

impl FromJson for api::languages::DocumentSymbol {
    fn from_json(value: &Json, at: &str) -> Result<Self, String> {
        let map = object(value, at)?;
        Ok(Self {
            name: field(map, "name", at)?,
            detail: field(map, "detail", at)?,
            kind: field(map, "kind", at)?,
            depth: field(map, "depth", at)?,
            range: field(map, "range", at)?,
            selection: field(map, "selection", at)?,
        })
    }
}

impl super::json::Zero for api::languages::DocumentSymbol {
    fn zero() -> Self {
        Self {
            name: super::json::Zero::zero(),
            detail: super::json::Zero::zero(),
            kind: super::json::Zero::zero(),
            depth: super::json::Zero::zero(),
            range: super::json::Zero::zero(),
            selection: super::json::Zero::zero(),
        }
    }
}

impl ToJson for api::diagnostics::RelatedPlace {
    fn to_json(&self) -> Json {
        let mut map = Map::new();
        put(&mut map, "location", self.location.to_json());
        put(&mut map, "message", self.message.to_json());
        Json::Object(map)
    }
}

impl FromJson for api::diagnostics::RelatedPlace {
    fn from_json(value: &Json, at: &str) -> Result<Self, String> {
        let map = object(value, at)?;
        Ok(Self {
            location: field(map, "location", at)?,
            message: field(map, "message", at)?,
        })
    }
}

impl super::json::Zero for api::diagnostics::RelatedPlace {
    fn zero() -> Self {
        Self {
            location: super::json::Zero::zero(),
            message: super::json::Zero::zero(),
        }
    }
}

impl ToJson for api::diagnostics::Severity {
    fn to_json(&self) -> Json {
        Json::String(
            match self {
                Self::Error => "error",
                Self::Warning => "warning",
                Self::Information => "information",
                Self::Hint => "hint",
            }
            .to_owned(),
        )
    }
}

impl FromJson for api::diagnostics::Severity {
    fn from_json(value: &Json, at: &str) -> Result<Self, String> {
        match value.as_str() {
            Some("error") => Ok(Self::Error),
            Some("warning") => Ok(Self::Warning),
            Some("information") => Ok(Self::Information),
            Some("hint") => Ok(Self::Hint),
            _ => Err(format!(
                "{at}: expected one of error, warning, information, hint"
            )),
        }
    }
}

impl super::json::Zero for api::diagnostics::Severity {
    fn zero() -> Self {
        Self::Error
    }
}

impl ToJson for api::diagnostics::DiagnosticTag {
    fn to_json(&self) -> Json {
        Json::String(
            match self {
                Self::Unnecessary => "unnecessary",
                Self::Deprecated => "deprecated",
            }
            .to_owned(),
        )
    }
}

impl FromJson for api::diagnostics::DiagnosticTag {
    fn from_json(value: &Json, at: &str) -> Result<Self, String> {
        match value.as_str() {
            Some("unnecessary") => Ok(Self::Unnecessary),
            Some("deprecated") => Ok(Self::Deprecated),
            _ => Err(format!("{at}: expected one of unnecessary, deprecated")),
        }
    }
}

impl super::json::Zero for api::diagnostics::DiagnosticTag {
    fn zero() -> Self {
        Self::Unnecessary
    }
}

impl ToJson for api::diagnostics::Diagnostic {
    fn to_json(&self) -> Json {
        let mut map = Map::new();
        put(&mut map, "range", self.range.to_json());
        put(&mut map, "severity", self.severity.to_json());
        put(&mut map, "message", self.message.to_json());
        put(&mut map, "code", self.code.to_json());
        put(&mut map, "source", self.source.to_json());
        put(&mut map, "tags", self.tags.to_json());
        put(&mut map, "related", self.related.to_json());
        Json::Object(map)
    }
}

impl FromJson for api::diagnostics::Diagnostic {
    fn from_json(value: &Json, at: &str) -> Result<Self, String> {
        let map = object(value, at)?;
        Ok(Self {
            range: field(map, "range", at)?,
            severity: field(map, "severity", at)?,
            message: field(map, "message", at)?,
            code: field(map, "code", at)?,
            source: field(map, "source", at)?,
            tags: field(map, "tags", at)?,
            related: field(map, "related", at)?,
        })
    }
}

impl super::json::Zero for api::diagnostics::Diagnostic {
    fn zero() -> Self {
        Self {
            range: super::json::Zero::zero(),
            severity: super::json::Zero::zero(),
            message: super::json::Zero::zero(),
            code: super::json::Zero::zero(),
            source: super::json::Zero::zero(),
            tags: super::json::Zero::zero(),
            related: super::json::Zero::zero(),
        }
    }
}

impl ToJson for api::icons::ActionIcon {
    fn to_json(&self) -> Json {
        Json::String(
            match self {
                Self::Project => "project",
                Self::Structure => "structure",
                Self::Problems => "problems",
                Self::Find => "find",
                Self::Search => "search",
                Self::Settings => "settings",
                Self::Refresh => "refresh",
                Self::ExpandAll => "expand-all",
                Self::CollapseAll => "collapse-all",
                Self::Previous => "previous",
                Self::Next => "next",
                Self::Close => "close",
                Self::Run => "run",
                Self::Stop => "stop",
                Self::Branch => "branch",
                Self::Tag => "tag",
                Self::Stash => "stash",
                Self::Package => "package",
                Self::Script => "script",
                Self::Terminal => "terminal",
                Self::Commit => "commit",
                Self::History => "history",
                Self::Plugin => "plugin",
                Self::Sleeping => "sleeping",
                Self::Disabled => "disabled",
                Self::Locked => "locked",
                Self::Draft => "draft",
                Self::Frozen => "frozen",
                Self::Add => "add",
                Self::Locate => "locate",
            }
            .to_owned(),
        )
    }
}

impl FromJson for api::icons::ActionIcon {
    fn from_json(value: &Json, at: &str) -> Result<Self, String> {
        match value.as_str() {
            Some("project") => Ok(Self::Project),
            Some("structure") => Ok(Self::Structure),
            Some("problems") => Ok(Self::Problems),
            Some("find") => Ok(Self::Find),
            Some("search") => Ok(Self::Search),
            Some("settings") => Ok(Self::Settings),
            Some("refresh") => Ok(Self::Refresh),
            Some("expand-all") => Ok(Self::ExpandAll),
            Some("collapse-all") => Ok(Self::CollapseAll),
            Some("previous") => Ok(Self::Previous),
            Some("next") => Ok(Self::Next),
            Some("close") => Ok(Self::Close),
            Some("run") => Ok(Self::Run),
            Some("stop") => Ok(Self::Stop),
            Some("branch") => Ok(Self::Branch),
            Some("tag") => Ok(Self::Tag),
            Some("stash") => Ok(Self::Stash),
            Some("package") => Ok(Self::Package),
            Some("script") => Ok(Self::Script),
            Some("terminal") => Ok(Self::Terminal),
            Some("commit") => Ok(Self::Commit),
            Some("history") => Ok(Self::History),
            Some("plugin") => Ok(Self::Plugin),
            Some("sleeping") => Ok(Self::Sleeping),
            Some("disabled") => Ok(Self::Disabled),
            Some("locked") => Ok(Self::Locked),
            Some("draft") => Ok(Self::Draft),
            Some("frozen") => Ok(Self::Frozen),
            Some("add") => Ok(Self::Add),
            Some("locate") => Ok(Self::Locate),
            _ => Err(format!(
                "{at}: expected one of project, structure, problems, find, search, settings, refresh, expand-all, collapse-all, previous, next, close, run, stop, branch, tag, stash, package, script, terminal, commit, history, plugin, sleeping, disabled, locked, draft, frozen, add, locate"
            )),
        }
    }
}

impl super::json::Zero for api::icons::ActionIcon {
    fn zero() -> Self {
        Self::Project
    }
}

impl ToJson for api::icons::Icon {
    fn to_json(&self) -> Json {
        match self {
            Self::File(value) => tagged("file", Some(value.to_json())),
            Self::Directory => tagged("directory", None),
            Self::Symbol(value) => tagged("symbol", Some(value.to_json())),
            Self::Severity(value) => tagged("severity", Some(value.to_json())),
            Self::Action(value) => tagged("action", Some(value.to_json())),
            Self::Picture(value) => tagged("picture", Some(value.to_json())),
        }
    }
}

impl FromJson for api::icons::Icon {
    fn from_json(value: &Json, at: &str) -> Result<Self, String> {
        let (tag, val) = variant(value, at)?;
        match tag {
            "file" => Ok(Self::File(FromJson::from_json(val, &format!("{at}.val"))?)),
            "directory" => Ok(Self::Directory),
            "symbol" => Ok(Self::Symbol(FromJson::from_json(
                val,
                &format!("{at}.val"),
            )?)),
            "severity" => Ok(Self::Severity(FromJson::from_json(
                val,
                &format!("{at}.val"),
            )?)),
            "action" => Ok(Self::Action(FromJson::from_json(
                val,
                &format!("{at}.val"),
            )?)),
            "picture" => Ok(Self::Picture(FromJson::from_json(
                val,
                &format!("{at}.val"),
            )?)),
            other => Err(format!("{at}.tag: icon has no case `{other}`")),
        }
    }
}

impl super::json::Zero for api::icons::Icon {
    fn zero() -> Self {
        Self::File(super::json::Zero::zero())
    }
}

impl ToJson for api::commands::Parameter {
    fn to_json(&self) -> Json {
        let mut map = Map::new();
        put(&mut map, "name", self.name.to_json());
        put(&mut map, "kind", self.kind.to_json());
        put(&mut map, "required", self.required.to_json());
        Json::Object(map)
    }
}

impl FromJson for api::commands::Parameter {
    fn from_json(value: &Json, at: &str) -> Result<Self, String> {
        let map = object(value, at)?;
        Ok(Self {
            name: field(map, "name", at)?,
            kind: field(map, "kind", at)?,
            required: field(map, "required", at)?,
        })
    }
}

impl super::json::Zero for api::commands::Parameter {
    fn zero() -> Self {
        Self {
            name: super::json::Zero::zero(),
            kind: super::json::Zero::zero(),
            required: super::json::Zero::zero(),
        }
    }
}

impl ToJson for api::commands::Command {
    fn to_json(&self) -> Json {
        let mut map = Map::new();
        put(&mut map, "id", self.id.to_json());
        put(&mut map, "titleKey", self.title_key.to_json());
        put(&mut map, "condition", self.condition.to_json());
        put(&mut map, "parameters", self.parameters.to_json());
        Json::Object(map)
    }
}

impl FromJson for api::commands::Command {
    fn from_json(value: &Json, at: &str) -> Result<Self, String> {
        let map = object(value, at)?;
        Ok(Self {
            id: field(map, "id", at)?,
            title_key: field(map, "titleKey", at)?,
            condition: field(map, "condition", at)?,
            parameters: field(map, "parameters", at)?,
        })
    }
}

impl super::json::Zero for api::commands::Command {
    fn zero() -> Self {
        Self {
            id: super::json::Zero::zero(),
            title_key: super::json::Zero::zero(),
            condition: super::json::Zero::zero(),
            parameters: super::json::Zero::zero(),
        }
    }
}

impl ToJson for api::commands::Argument {
    fn to_json(&self) -> Json {
        let mut map = Map::new();
        put(&mut map, "name", self.name.to_json());
        put(&mut map, "value", self.value.to_json());
        Json::Object(map)
    }
}

impl FromJson for api::commands::Argument {
    fn from_json(value: &Json, at: &str) -> Result<Self, String> {
        let map = object(value, at)?;
        Ok(Self {
            name: field(map, "name", at)?,
            value: field(map, "value", at)?,
        })
    }
}

impl super::json::Zero for api::commands::Argument {
    fn zero() -> Self {
        Self {
            name: super::json::Zero::zero(),
            value: super::json::Zero::zero(),
        }
    }
}

impl ToJson for api::settings::SettingChoice {
    fn to_json(&self) -> Json {
        let mut map = Map::new();
        put(&mut map, "value", self.value.to_json());
        put(&mut map, "titleKey", self.title_key.to_json());
        Json::Object(map)
    }
}

impl FromJson for api::settings::SettingChoice {
    fn from_json(value: &Json, at: &str) -> Result<Self, String> {
        let map = object(value, at)?;
        Ok(Self {
            value: field(map, "value", at)?,
            title_key: field(map, "titleKey", at)?,
        })
    }
}

impl super::json::Zero for api::settings::SettingChoice {
    fn zero() -> Self {
        Self {
            value: super::json::Zero::zero(),
            title_key: super::json::Zero::zero(),
        }
    }
}

impl ToJson for api::settings::Setting {
    fn to_json(&self) -> Json {
        let mut map = Map::new();
        put(&mut map, "key", self.key.to_json());
        put(&mut map, "kind", self.kind.to_json());
        put(&mut map, "default", self.default.to_json());
        put(&mut map, "descriptionKey", self.description_key.to_json());
        put(&mut map, "choices", self.choices.to_json());
        put(&mut map, "program", self.program.to_json());
        Json::Object(map)
    }
}

impl FromJson for api::settings::Setting {
    fn from_json(value: &Json, at: &str) -> Result<Self, String> {
        let map = object(value, at)?;
        Ok(Self {
            key: field(map, "key", at)?,
            kind: field(map, "kind", at)?,
            default: field(map, "default", at)?,
            description_key: field(map, "descriptionKey", at)?,
            choices: field(map, "choices", at)?,
            program: field(map, "program", at)?,
        })
    }
}

impl super::json::Zero for api::settings::Setting {
    fn zero() -> Self {
        Self {
            key: super::json::Zero::zero(),
            kind: super::json::Zero::zero(),
            default: super::json::Zero::zero(),
            description_key: super::json::Zero::zero(),
            choices: super::json::Zero::zero(),
            program: super::json::Zero::zero(),
        }
    }
}

impl ToJson for api::tool_windows::WindowAction {
    fn to_json(&self) -> Json {
        let mut map = Map::new();
        put(&mut map, "command", self.command.to_json());
        put(&mut map, "icon", self.icon.to_json());
        Json::Object(map)
    }
}

impl FromJson for api::tool_windows::WindowAction {
    fn from_json(value: &Json, at: &str) -> Result<Self, String> {
        let map = object(value, at)?;
        Ok(Self {
            command: field(map, "command", at)?,
            icon: field(map, "icon", at)?,
        })
    }
}

impl super::json::Zero for api::tool_windows::WindowAction {
    fn zero() -> Self {
        Self {
            command: super::json::Zero::zero(),
            icon: super::json::Zero::zero(),
        }
    }
}

impl ToJson for api::tool_windows::Dock {
    fn to_json(&self) -> Json {
        Json::String(
            match self {
                Self::Left => "left",
                Self::Right => "right",
                Self::Bottom => "bottom",
            }
            .to_owned(),
        )
    }
}

impl FromJson for api::tool_windows::Dock {
    fn from_json(value: &Json, at: &str) -> Result<Self, String> {
        match value.as_str() {
            Some("left") => Ok(Self::Left),
            Some("right") => Ok(Self::Right),
            Some("bottom") => Ok(Self::Bottom),
            _ => Err(format!("{at}: expected one of left, right, bottom")),
        }
    }
}

impl super::json::Zero for api::tool_windows::Dock {
    fn zero() -> Self {
        Self::Left
    }
}

impl ToJson for api::tool_windows::NativeContent {
    fn to_json(&self) -> Json {
        let mut map = Map::new();
        put(&mut map, "keyContext", self.key_context.to_json());
        Json::Object(map)
    }
}

impl FromJson for api::tool_windows::NativeContent {
    fn from_json(value: &Json, at: &str) -> Result<Self, String> {
        let map = object(value, at)?;
        Ok(Self {
            key_context: field(map, "keyContext", at)?,
        })
    }
}

impl super::json::Zero for api::tool_windows::NativeContent {
    fn zero() -> Self {
        Self {
            key_context: super::json::Zero::zero(),
        }
    }
}

impl ToJson for api::tool_windows::TreeNode {
    fn to_json(&self) -> Json {
        let mut map = Map::new();
        put(&mut map, "id", self.id.to_json());
        put(&mut map, "label", self.label.to_json());
        put(&mut map, "matches", self.matches.to_json());
        put(&mut map, "detail", self.detail.to_json());
        put(&mut map, "icon", self.icon.to_json());
        put(&mut map, "expandable", self.expandable.to_json());
        put(&mut map, "expanded", self.expanded.to_json());
        put(&mut map, "busy", self.busy.to_json());
        put(&mut map, "path", self.path.to_json());
        put(&mut map, "check", self.check.to_json());
        Json::Object(map)
    }
}

impl FromJson for api::tool_windows::TreeNode {
    fn from_json(value: &Json, at: &str) -> Result<Self, String> {
        let map = object(value, at)?;
        Ok(Self {
            id: field(map, "id", at)?,
            label: field(map, "label", at)?,
            matches: field(map, "matches", at)?,
            detail: field(map, "detail", at)?,
            icon: field(map, "icon", at)?,
            expandable: field(map, "expandable", at)?,
            expanded: field(map, "expanded", at)?,
            busy: field(map, "busy", at)?,
            path: field(map, "path", at)?,
            check: field(map, "check", at)?,
        })
    }
}

impl super::json::Zero for api::tool_windows::TreeNode {
    fn zero() -> Self {
        Self {
            id: super::json::Zero::zero(),
            label: super::json::Zero::zero(),
            matches: super::json::Zero::zero(),
            detail: super::json::Zero::zero(),
            icon: super::json::Zero::zero(),
            expandable: super::json::Zero::zero(),
            expanded: super::json::Zero::zero(),
            busy: super::json::Zero::zero(),
            path: super::json::Zero::zero(),
            check: super::json::Zero::zero(),
        }
    }
}

impl ToJson for api::tool_windows::ListItem {
    fn to_json(&self) -> Json {
        let mut map = Map::new();
        put(&mut map, "id", self.id.to_json());
        put(&mut map, "label", self.label.to_json());
        put(&mut map, "matches", self.matches.to_json());
        put(&mut map, "detail", self.detail.to_json());
        put(&mut map, "icon", self.icon.to_json());
        put(&mut map, "check", self.check.to_json());
        Json::Object(map)
    }
}

impl FromJson for api::tool_windows::ListItem {
    fn from_json(value: &Json, at: &str) -> Result<Self, String> {
        let map = object(value, at)?;
        Ok(Self {
            id: field(map, "id", at)?,
            label: field(map, "label", at)?,
            matches: field(map, "matches", at)?,
            detail: field(map, "detail", at)?,
            icon: field(map, "icon", at)?,
            check: field(map, "check", at)?,
        })
    }
}

impl super::json::Zero for api::tool_windows::ListItem {
    fn zero() -> Self {
        Self {
            id: super::json::Zero::zero(),
            label: super::json::Zero::zero(),
            matches: super::json::Zero::zero(),
            detail: super::json::Zero::zero(),
            icon: super::json::Zero::zero(),
            check: super::json::Zero::zero(),
        }
    }
}

impl ToJson for api::tool_windows::CellKind {
    fn to_json(&self) -> Json {
        Json::String(
            match self {
                Self::Text => "text",
                Self::Number => "number",
                Self::Check => "check",
                Self::Icon => "icon",
            }
            .to_owned(),
        )
    }
}

impl FromJson for api::tool_windows::CellKind {
    fn from_json(value: &Json, at: &str) -> Result<Self, String> {
        match value.as_str() {
            Some("text") => Ok(Self::Text),
            Some("number") => Ok(Self::Number),
            Some("check") => Ok(Self::Check),
            Some("icon") => Ok(Self::Icon),
            _ => Err(format!("{at}: expected one of text, number, check, icon")),
        }
    }
}

impl super::json::Zero for api::tool_windows::CellKind {
    fn zero() -> Self {
        Self::Text
    }
}

impl ToJson for api::tool_windows::TableColumn {
    fn to_json(&self) -> Json {
        let mut map = Map::new();
        put(&mut map, "id", self.id.to_json());
        put(&mut map, "titleKey", self.title_key.to_json());
        put(&mut map, "kind", self.kind.to_json());
        put(&mut map, "width", self.width.to_json());
        put(&mut map, "sortable", self.sortable.to_json());
        Json::Object(map)
    }
}

impl FromJson for api::tool_windows::TableColumn {
    fn from_json(value: &Json, at: &str) -> Result<Self, String> {
        let map = object(value, at)?;
        Ok(Self {
            id: field(map, "id", at)?,
            title_key: field(map, "titleKey", at)?,
            kind: field(map, "kind", at)?,
            width: field(map, "width", at)?,
            sortable: field(map, "sortable", at)?,
        })
    }
}

impl super::json::Zero for api::tool_windows::TableColumn {
    fn zero() -> Self {
        Self {
            id: super::json::Zero::zero(),
            title_key: super::json::Zero::zero(),
            kind: super::json::Zero::zero(),
            width: super::json::Zero::zero(),
            sortable: super::json::Zero::zero(),
        }
    }
}

impl ToJson for api::tool_windows::TableContent {
    fn to_json(&self) -> Json {
        let mut map = Map::new();
        put(&mut map, "columns", self.columns.to_json());
        Json::Object(map)
    }
}

impl FromJson for api::tool_windows::TableContent {
    fn from_json(value: &Json, at: &str) -> Result<Self, String> {
        let map = object(value, at)?;
        Ok(Self {
            columns: field(map, "columns", at)?,
        })
    }
}

impl super::json::Zero for api::tool_windows::TableContent {
    fn zero() -> Self {
        Self {
            columns: super::json::Zero::zero(),
        }
    }
}

impl ToJson for api::tool_windows::ContentKind {
    fn to_json(&self) -> Json {
        match self {
            Self::Tree => tagged("tree", None),
            Self::List => tagged("list", None),
            Self::Text => tagged("text", None),
            Self::Table(value) => tagged("table", Some(value.to_json())),
            Self::Form => tagged("form", None),
            Self::Native(value) => tagged("native", Some(value.to_json())),
        }
    }
}

impl FromJson for api::tool_windows::ContentKind {
    fn from_json(value: &Json, at: &str) -> Result<Self, String> {
        let (tag, val) = variant(value, at)?;
        match tag {
            "tree" => Ok(Self::Tree),
            "list" => Ok(Self::List),
            "text" => Ok(Self::Text),
            "table" => Ok(Self::Table(FromJson::from_json(val, &format!("{at}.val"))?)),
            "form" => Ok(Self::Form),
            "native" => Ok(Self::Native(FromJson::from_json(
                val,
                &format!("{at}.val"),
            )?)),
            other => Err(format!("{at}.tag: content-kind has no case `{other}`")),
        }
    }
}

impl super::json::Zero for api::tool_windows::ContentKind {
    fn zero() -> Self {
        Self::Tree
    }
}

impl ToJson for api::tool_windows::ToolWindow {
    fn to_json(&self) -> Json {
        let mut map = Map::new();
        put(&mut map, "id", self.id.to_json());
        put(&mut map, "titleKey", self.title_key.to_json());
        put(&mut map, "location", self.location.to_json());
        put(&mut map, "icon", self.icon.to_json());
        put(&mut map, "toggleCommand", self.toggle_command.to_json());
        put(&mut map, "content", self.content.to_json());
        put(&mut map, "openAtStart", self.open_at_start.to_json());
        put(&mut map, "actions", self.actions.to_json());
        Json::Object(map)
    }
}

impl FromJson for api::tool_windows::ToolWindow {
    fn from_json(value: &Json, at: &str) -> Result<Self, String> {
        let map = object(value, at)?;
        Ok(Self {
            id: field(map, "id", at)?,
            title_key: field(map, "titleKey", at)?,
            location: field(map, "location", at)?,
            icon: field(map, "icon", at)?,
            toggle_command: field(map, "toggleCommand", at)?,
            content: field(map, "content", at)?,
            open_at_start: field(map, "openAtStart", at)?,
            actions: field(map, "actions", at)?,
        })
    }
}

impl super::json::Zero for api::tool_windows::ToolWindow {
    fn zero() -> Self {
        Self {
            id: super::json::Zero::zero(),
            title_key: super::json::Zero::zero(),
            location: super::json::Zero::zero(),
            icon: super::json::Zero::zero(),
            toggle_command: super::json::Zero::zero(),
            content: super::json::Zero::zero(),
            open_at_start: super::json::Zero::zero(),
            actions: super::json::Zero::zero(),
        }
    }
}

impl ToJson for api::tool_windows::CellIcon {
    fn to_json(&self) -> Json {
        let mut map = Map::new();
        put(&mut map, "icon", self.icon.to_json());
        put(&mut map, "label", self.label.to_json());
        Json::Object(map)
    }
}

impl FromJson for api::tool_windows::CellIcon {
    fn from_json(value: &Json, at: &str) -> Result<Self, String> {
        let map = object(value, at)?;
        Ok(Self {
            icon: field(map, "icon", at)?,
            label: field(map, "label", at)?,
        })
    }
}

impl super::json::Zero for api::tool_windows::CellIcon {
    fn zero() -> Self {
        Self {
            icon: super::json::Zero::zero(),
            label: super::json::Zero::zero(),
        }
    }
}

impl ToJson for api::tool_windows::TableCell {
    fn to_json(&self) -> Json {
        match self {
            Self::Label(value) => tagged("label", Some(value.to_json())),
            Self::Number(value) => tagged("number", Some(value.to_json())),
            Self::Check(value) => tagged("check", Some(value.to_json())),
            Self::Icon(value) => tagged("icon", Some(value.to_json())),
        }
    }
}

impl FromJson for api::tool_windows::TableCell {
    fn from_json(value: &Json, at: &str) -> Result<Self, String> {
        let (tag, val) = variant(value, at)?;
        match tag {
            "label" => Ok(Self::Label(FromJson::from_json(val, &format!("{at}.val"))?)),
            "number" => Ok(Self::Number(FromJson::from_json(
                val,
                &format!("{at}.val"),
            )?)),
            "check" => Ok(Self::Check(FromJson::from_json(val, &format!("{at}.val"))?)),
            "icon" => Ok(Self::Icon(FromJson::from_json(val, &format!("{at}.val"))?)),
            other => Err(format!("{at}.tag: table-cell has no case `{other}`")),
        }
    }
}

impl super::json::Zero for api::tool_windows::TableCell {
    fn zero() -> Self {
        Self::Label(super::json::Zero::zero())
    }
}

impl ToJson for api::tool_windows::TableRow {
    fn to_json(&self) -> Json {
        let mut map = Map::new();
        put(&mut map, "id", self.id.to_json());
        put(&mut map, "cells", self.cells.to_json());
        Json::Object(map)
    }
}

impl FromJson for api::tool_windows::TableRow {
    fn from_json(value: &Json, at: &str) -> Result<Self, String> {
        let map = object(value, at)?;
        Ok(Self {
            id: field(map, "id", at)?,
            cells: field(map, "cells", at)?,
        })
    }
}

impl super::json::Zero for api::tool_windows::TableRow {
    fn zero() -> Self {
        Self {
            id: super::json::Zero::zero(),
            cells: super::json::Zero::zero(),
        }
    }
}

impl ToJson for api::tool_windows::TableSort {
    fn to_json(&self) -> Json {
        let mut map = Map::new();
        put(&mut map, "by", self.by.to_json());
        put(&mut map, "descending", self.descending.to_json());
        Json::Object(map)
    }
}

impl FromJson for api::tool_windows::TableSort {
    fn from_json(value: &Json, at: &str) -> Result<Self, String> {
        let map = object(value, at)?;
        Ok(Self {
            by: field(map, "by", at)?,
            descending: field(map, "descending", at)?,
        })
    }
}

impl super::json::Zero for api::tool_windows::TableSort {
    fn zero() -> Self {
        Self {
            by: super::json::Zero::zero(),
            descending: super::json::Zero::zero(),
        }
    }
}

impl ToJson for api::tool_windows::TablePage {
    fn to_json(&self) -> Json {
        let mut map = Map::new();
        put(&mut map, "total", self.total.to_json());
        put(&mut map, "first", self.first.to_json());
        put(&mut map, "rows", self.rows.to_json());
        Json::Object(map)
    }
}

impl FromJson for api::tool_windows::TablePage {
    fn from_json(value: &Json, at: &str) -> Result<Self, String> {
        let map = object(value, at)?;
        Ok(Self {
            total: field(map, "total", at)?,
            first: field(map, "first", at)?,
            rows: field(map, "rows", at)?,
        })
    }
}

impl super::json::Zero for api::tool_windows::TablePage {
    fn zero() -> Self {
        Self {
            total: super::json::Zero::zero(),
            first: super::json::Zero::zero(),
            rows: super::json::Zero::zero(),
        }
    }
}

impl ToJson for api::tool_windows::TextField {
    fn to_json(&self) -> Json {
        let mut map = Map::new();
        put(&mut map, "value", self.value.to_json());
        put(&mut map, "placeholderKey", self.placeholder_key.to_json());
        Json::Object(map)
    }
}

impl FromJson for api::tool_windows::TextField {
    fn from_json(value: &Json, at: &str) -> Result<Self, String> {
        let map = object(value, at)?;
        Ok(Self {
            value: field(map, "value", at)?,
            placeholder_key: field(map, "placeholderKey", at)?,
        })
    }
}

impl super::json::Zero for api::tool_windows::TextField {
    fn zero() -> Self {
        Self {
            value: super::json::Zero::zero(),
            placeholder_key: super::json::Zero::zero(),
        }
    }
}

impl ToJson for api::tool_windows::NumberField {
    fn to_json(&self) -> Json {
        let mut map = Map::new();
        put(&mut map, "value", self.value.to_json());
        put(&mut map, "min", self.min.to_json());
        put(&mut map, "max", self.max.to_json());
        put(&mut map, "integer", self.integer.to_json());
        Json::Object(map)
    }
}

impl FromJson for api::tool_windows::NumberField {
    fn from_json(value: &Json, at: &str) -> Result<Self, String> {
        let map = object(value, at)?;
        Ok(Self {
            value: field(map, "value", at)?,
            min: field(map, "min", at)?,
            max: field(map, "max", at)?,
            integer: field(map, "integer", at)?,
        })
    }
}

impl super::json::Zero for api::tool_windows::NumberField {
    fn zero() -> Self {
        Self {
            value: super::json::Zero::zero(),
            min: super::json::Zero::zero(),
            max: super::json::Zero::zero(),
            integer: super::json::Zero::zero(),
        }
    }
}

impl ToJson for api::tool_windows::FieldChoice {
    fn to_json(&self) -> Json {
        let mut map = Map::new();
        put(&mut map, "value", self.value.to_json());
        put(&mut map, "label", self.label.to_json());
        Json::Object(map)
    }
}

impl FromJson for api::tool_windows::FieldChoice {
    fn from_json(value: &Json, at: &str) -> Result<Self, String> {
        let map = object(value, at)?;
        Ok(Self {
            value: field(map, "value", at)?,
            label: field(map, "label", at)?,
        })
    }
}

impl super::json::Zero for api::tool_windows::FieldChoice {
    fn zero() -> Self {
        Self {
            value: super::json::Zero::zero(),
            label: super::json::Zero::zero(),
        }
    }
}

impl ToJson for api::tool_windows::ChoiceField {
    fn to_json(&self) -> Json {
        let mut map = Map::new();
        put(&mut map, "value", self.value.to_json());
        put(&mut map, "choices", self.choices.to_json());
        Json::Object(map)
    }
}

impl FromJson for api::tool_windows::ChoiceField {
    fn from_json(value: &Json, at: &str) -> Result<Self, String> {
        let map = object(value, at)?;
        Ok(Self {
            value: field(map, "value", at)?,
            choices: field(map, "choices", at)?,
        })
    }
}

impl super::json::Zero for api::tool_windows::ChoiceField {
    fn zero() -> Self {
        Self {
            value: super::json::Zero::zero(),
            choices: super::json::Zero::zero(),
        }
    }
}

impl ToJson for api::tool_windows::FieldKind {
    fn to_json(&self) -> Json {
        match self {
            Self::Text(value) => tagged("text", Some(value.to_json())),
            Self::Number(value) => tagged("number", Some(value.to_json())),
            Self::Check(value) => tagged("check", Some(value.to_json())),
            Self::Choice(value) => tagged("choice", Some(value.to_json())),
        }
    }
}

impl FromJson for api::tool_windows::FieldKind {
    fn from_json(value: &Json, at: &str) -> Result<Self, String> {
        let (tag, val) = variant(value, at)?;
        match tag {
            "text" => Ok(Self::Text(FromJson::from_json(val, &format!("{at}.val"))?)),
            "number" => Ok(Self::Number(FromJson::from_json(
                val,
                &format!("{at}.val"),
            )?)),
            "check" => Ok(Self::Check(FromJson::from_json(val, &format!("{at}.val"))?)),
            "choice" => Ok(Self::Choice(FromJson::from_json(
                val,
                &format!("{at}.val"),
            )?)),
            other => Err(format!("{at}.tag: field-kind has no case `{other}`")),
        }
    }
}

impl super::json::Zero for api::tool_windows::FieldKind {
    fn zero() -> Self {
        Self::Text(super::json::Zero::zero())
    }
}

impl ToJson for api::tool_windows::FormField {
    fn to_json(&self) -> Json {
        let mut map = Map::new();
        put(&mut map, "id", self.id.to_json());
        put(&mut map, "labelKey", self.label_key.to_json());
        put(&mut map, "descriptionKey", self.description_key.to_json());
        put(&mut map, "required", self.required.to_json());
        put(&mut map, "kind", self.kind.to_json());
        put(&mut map, "error", self.error.to_json());
        Json::Object(map)
    }
}

impl FromJson for api::tool_windows::FormField {
    fn from_json(value: &Json, at: &str) -> Result<Self, String> {
        let map = object(value, at)?;
        Ok(Self {
            id: field(map, "id", at)?,
            label_key: field(map, "labelKey", at)?,
            description_key: field(map, "descriptionKey", at)?,
            required: field(map, "required", at)?,
            kind: field(map, "kind", at)?,
            error: field(map, "error", at)?,
        })
    }
}

impl super::json::Zero for api::tool_windows::FormField {
    fn zero() -> Self {
        Self {
            id: super::json::Zero::zero(),
            label_key: super::json::Zero::zero(),
            description_key: super::json::Zero::zero(),
            required: super::json::Zero::zero(),
            kind: super::json::Zero::zero(),
            error: super::json::Zero::zero(),
        }
    }
}

impl ToJson for api::tool_windows::FormSubmit {
    fn to_json(&self) -> Json {
        let mut map = Map::new();
        put(&mut map, "titleKey", self.title_key.to_json());
        put(&mut map, "command", self.command.to_json());
        Json::Object(map)
    }
}

impl FromJson for api::tool_windows::FormSubmit {
    fn from_json(value: &Json, at: &str) -> Result<Self, String> {
        let map = object(value, at)?;
        Ok(Self {
            title_key: field(map, "titleKey", at)?,
            command: field(map, "command", at)?,
        })
    }
}

impl super::json::Zero for api::tool_windows::FormSubmit {
    fn zero() -> Self {
        Self {
            title_key: super::json::Zero::zero(),
            command: super::json::Zero::zero(),
        }
    }
}

impl ToJson for api::tool_windows::FormContent {
    fn to_json(&self) -> Json {
        let mut map = Map::new();
        put(&mut map, "fields", self.fields.to_json());
        put(&mut map, "submit", self.submit.to_json());
        Json::Object(map)
    }
}

impl FromJson for api::tool_windows::FormContent {
    fn from_json(value: &Json, at: &str) -> Result<Self, String> {
        let map = object(value, at)?;
        Ok(Self {
            fields: field(map, "fields", at)?,
            submit: field(map, "submit", at)?,
        })
    }
}

impl super::json::Zero for api::tool_windows::FormContent {
    fn zero() -> Self {
        Self {
            fields: super::json::Zero::zero(),
            submit: super::json::Zero::zero(),
        }
    }
}

impl ToJson for api::tool_windows::CheckChange {
    fn to_json(&self) -> Json {
        let mut map = Map::new();
        put(&mut map, "element", self.element.to_json());
        put(&mut map, "cell", self.cell.to_json());
        put(&mut map, "checked", self.checked.to_json());
        Json::Object(map)
    }
}

impl FromJson for api::tool_windows::CheckChange {
    fn from_json(value: &Json, at: &str) -> Result<Self, String> {
        let map = object(value, at)?;
        Ok(Self {
            element: field(map, "element", at)?,
            cell: field(map, "cell", at)?,
            checked: field(map, "checked", at)?,
        })
    }
}

impl super::json::Zero for api::tool_windows::CheckChange {
    fn zero() -> Self {
        Self {
            element: super::json::Zero::zero(),
            cell: super::json::Zero::zero(),
            checked: super::json::Zero::zero(),
        }
    }
}

impl ToJson for api::tool_windows::ToolWindowEvent {
    fn to_json(&self) -> Json {
        match self {
            Self::Expanded(value) => tagged("expanded", Some(value.to_json())),
            Self::Selected(value) => tagged("selected", Some(value.to_json())),
            Self::Activated(value) => tagged("activated", Some(value.to_json())),
            Self::Checked(value) => tagged("checked", Some(value.to_json())),
        }
    }
}

impl FromJson for api::tool_windows::ToolWindowEvent {
    fn from_json(value: &Json, at: &str) -> Result<Self, String> {
        let (tag, val) = variant(value, at)?;
        match tag {
            "expanded" => Ok(Self::Expanded(FromJson::from_json(
                val,
                &format!("{at}.val"),
            )?)),
            "selected" => Ok(Self::Selected(FromJson::from_json(
                val,
                &format!("{at}.val"),
            )?)),
            "activated" => Ok(Self::Activated(FromJson::from_json(
                val,
                &format!("{at}.val"),
            )?)),
            "checked" => Ok(Self::Checked(FromJson::from_json(
                val,
                &format!("{at}.val"),
            )?)),
            other => Err(format!("{at}.tag: tool-window-event has no case `{other}`")),
        }
    }
}

impl super::json::Zero for api::tool_windows::ToolWindowEvent {
    fn zero() -> Self {
        Self::Expanded(super::json::Zero::zero())
    }
}

impl ToJson for api::project::EntryKind {
    fn to_json(&self) -> Json {
        Json::String(
            match self {
                Self::File => "file",
                Self::Directory => "directory",
                Self::Other => "other",
            }
            .to_owned(),
        )
    }
}

impl FromJson for api::project::EntryKind {
    fn from_json(value: &Json, at: &str) -> Result<Self, String> {
        match value.as_str() {
            Some("file") => Ok(Self::File),
            Some("directory") => Ok(Self::Directory),
            Some("other") => Ok(Self::Other),
            _ => Err(format!("{at}: expected one of file, directory, other")),
        }
    }
}

impl super::json::Zero for api::project::EntryKind {
    fn zero() -> Self {
        Self::File
    }
}

impl ToJson for api::project::DirectoryEntry {
    fn to_json(&self) -> Json {
        let mut map = Map::new();
        put(&mut map, "name", self.name.to_json());
        put(&mut map, "kind", self.kind.to_json());
        put(&mut map, "symbolicLink", self.symbolic_link.to_json());
        Json::Object(map)
    }
}

impl FromJson for api::project::DirectoryEntry {
    fn from_json(value: &Json, at: &str) -> Result<Self, String> {
        let map = object(value, at)?;
        Ok(Self {
            name: field(map, "name", at)?,
            kind: field(map, "kind", at)?,
            symbolic_link: field(map, "symbolicLink", at)?,
        })
    }
}

impl super::json::Zero for api::project::DirectoryEntry {
    fn zero() -> Self {
        Self {
            name: super::json::Zero::zero(),
            kind: super::json::Zero::zero(),
            symbolic_link: super::json::Zero::zero(),
        }
    }
}

impl ToJson for api::project::EntryTime {
    fn to_json(&self) -> Json {
        let mut map = Map::new();
        put(&mut map, "name", self.name.to_json());
        put(&mut map, "modified", self.modified.to_json());
        Json::Object(map)
    }
}

impl FromJson for api::project::EntryTime {
    fn from_json(value: &Json, at: &str) -> Result<Self, String> {
        let map = object(value, at)?;
        Ok(Self {
            name: field(map, "name", at)?,
            modified: field(map, "modified", at)?,
        })
    }
}

impl super::json::Zero for api::project::EntryTime {
    fn zero() -> Self {
        Self {
            name: super::json::Zero::zero(),
            modified: super::json::Zero::zero(),
        }
    }
}

impl ToJson for api::project::EndedProgram {
    fn to_json(&self) -> Json {
        match self {
            Self::Process(value) => tagged("process", Some(value.to_json())),
            Self::Run(value) => tagged("run", Some(value.to_json())),
        }
    }
}

impl FromJson for api::project::EndedProgram {
    fn from_json(value: &Json, at: &str) -> Result<Self, String> {
        let (tag, val) = variant(value, at)?;
        match tag {
            "process" => Ok(Self::Process(FromJson::from_json(
                val,
                &format!("{at}.val"),
            )?)),
            "run" => Ok(Self::Run(FromJson::from_json(val, &format!("{at}.val"))?)),
            other => Err(format!("{at}.tag: ended-program has no case `{other}`")),
        }
    }
}

impl super::json::Zero for api::project::EndedProgram {
    fn zero() -> Self {
        Self::Process(super::json::Zero::zero())
    }
}

impl ToJson for api::project::ProgramEnd {
    fn to_json(&self) -> Json {
        let mut map = Map::new();
        put(&mut map, "program", self.program.to_json());
        put(&mut map, "code", self.code.to_json());
        Json::Object(map)
    }
}

impl FromJson for api::project::ProgramEnd {
    fn from_json(value: &Json, at: &str) -> Result<Self, String> {
        let map = object(value, at)?;
        Ok(Self {
            program: field(map, "program", at)?,
            code: field(map, "code", at)?,
        })
    }
}

impl super::json::Zero for api::project::ProgramEnd {
    fn zero() -> Self {
        Self {
            program: super::json::Zero::zero(),
            code: super::json::Zero::zero(),
        }
    }
}

impl ToJson for api::project::ChangeKind {
    fn to_json(&self) -> Json {
        Json::String(
            match self {
                Self::Created => "created",
                Self::Changed => "changed",
                Self::Deleted => "deleted",
            }
            .to_owned(),
        )
    }
}

impl FromJson for api::project::ChangeKind {
    fn from_json(value: &Json, at: &str) -> Result<Self, String> {
        match value.as_str() {
            Some("created") => Ok(Self::Created),
            Some("changed") => Ok(Self::Changed),
            Some("deleted") => Ok(Self::Deleted),
            _ => Err(format!("{at}: expected one of created, changed, deleted")),
        }
    }
}

impl super::json::Zero for api::project::ChangeKind {
    fn zero() -> Self {
        Self::Created
    }
}

impl ToJson for api::project::FileChange {
    fn to_json(&self) -> Json {
        let mut map = Map::new();
        put(&mut map, "path", self.path.to_json());
        put(&mut map, "kind", self.kind.to_json());
        Json::Object(map)
    }
}

impl FromJson for api::project::FileChange {
    fn from_json(value: &Json, at: &str) -> Result<Self, String> {
        let map = object(value, at)?;
        Ok(Self {
            path: field(map, "path", at)?,
            kind: field(map, "kind", at)?,
        })
    }
}

impl super::json::Zero for api::project::FileChange {
    fn zero() -> Self {
        Self {
            path: super::json::Zero::zero(),
            kind: super::json::Zero::zero(),
        }
    }
}

impl ToJson for api::project::ProjectEvent {
    fn to_json(&self) -> Json {
        match self {
            Self::TrustChanged(value) => tagged("trust-changed", Some(value.to_json())),
            Self::FilesChanged(value) => tagged("files-changed", Some(value.to_json())),
            Self::Rescan(value) => tagged("rescan", Some(value.to_json())),
            Self::ProgramEnded(value) => tagged("program-ended", Some(value.to_json())),
        }
    }
}

impl FromJson for api::project::ProjectEvent {
    fn from_json(value: &Json, at: &str) -> Result<Self, String> {
        let (tag, val) = variant(value, at)?;
        match tag {
            "trust-changed" => Ok(Self::TrustChanged(FromJson::from_json(
                val,
                &format!("{at}.val"),
            )?)),
            "files-changed" => Ok(Self::FilesChanged(FromJson::from_json(
                val,
                &format!("{at}.val"),
            )?)),
            "rescan" => Ok(Self::Rescan(FromJson::from_json(
                val,
                &format!("{at}.val"),
            )?)),
            "program-ended" => Ok(Self::ProgramEnded(FromJson::from_json(
                val,
                &format!("{at}.val"),
            )?)),
            other => Err(format!("{at}.tag: project-event has no case `{other}`")),
        }
    }
}

impl super::json::Zero for api::project::ProjectEvent {
    fn zero() -> Self {
        Self::TrustChanged(super::json::Zero::zero())
    }
}

impl ToJson for api::search::SearchKind {
    fn to_json(&self) -> Json {
        Json::String(
            match self {
                Self::Files => "files",
                Self::Symbols => "symbols",
                Self::Actions => "actions",
                Self::Text => "text",
            }
            .to_owned(),
        )
    }
}

impl FromJson for api::search::SearchKind {
    fn from_json(value: &Json, at: &str) -> Result<Self, String> {
        match value.as_str() {
            Some("files") => Ok(Self::Files),
            Some("symbols") => Ok(Self::Symbols),
            Some("actions") => Ok(Self::Actions),
            Some("text") => Ok(Self::Text),
            _ => Err(format!(
                "{at}: expected one of files, symbols, actions, text"
            )),
        }
    }
}

impl super::json::Zero for api::search::SearchKind {
    fn zero() -> Self {
        Self::Files
    }
}

impl ToJson for api::search::SearchSource {
    fn to_json(&self) -> Json {
        let mut map = Map::new();
        put(&mut map, "id", self.id.to_json());
        put(&mut map, "kind", self.kind.to_json());
        Json::Object(map)
    }
}

impl FromJson for api::search::SearchSource {
    fn from_json(value: &Json, at: &str) -> Result<Self, String> {
        let map = object(value, at)?;
        Ok(Self {
            id: field(map, "id", at)?,
            kind: field(map, "kind", at)?,
        })
    }
}

impl super::json::Zero for api::search::SearchSource {
    fn zero() -> Self {
        Self {
            id: super::json::Zero::zero(),
            kind: super::json::Zero::zero(),
        }
    }
}

impl ToJson for api::search::SearchOptions {
    fn to_json(&self) -> Json {
        let mut map = Map::new();
        put(&mut map, "directory", self.directory.to_json());
        put(&mut map, "matchCase", self.match_case.to_json());
        put(&mut map, "wholeWord", self.whole_word.to_json());
        put(
            &mut map,
            "regularExpression",
            self.regular_expression.to_json(),
        );
        put(&mut map, "files", self.files.to_json());
        Json::Object(map)
    }
}

impl FromJson for api::search::SearchOptions {
    fn from_json(value: &Json, at: &str) -> Result<Self, String> {
        let map = object(value, at)?;
        Ok(Self {
            directory: field(map, "directory", at)?,
            match_case: field(map, "matchCase", at)?,
            whole_word: field(map, "wholeWord", at)?,
            regular_expression: field(map, "regularExpression", at)?,
            files: field(map, "files", at)?,
        })
    }
}

impl super::json::Zero for api::search::SearchOptions {
    fn zero() -> Self {
        Self {
            directory: super::json::Zero::zero(),
            match_case: super::json::Zero::zero(),
            whole_word: super::json::Zero::zero(),
            regular_expression: super::json::Zero::zero(),
            files: super::json::Zero::zero(),
        }
    }
}

impl ToJson for api::search::SearchQuery {
    fn to_json(&self) -> Json {
        let mut map = Map::new();
        put(&mut map, "run", self.run.to_json());
        put(&mut map, "text", self.text.to_json());
        put(&mut map, "limit", self.limit.to_json());
        put(&mut map, "options", self.options.to_json());
        Json::Object(map)
    }
}

impl FromJson for api::search::SearchQuery {
    fn from_json(value: &Json, at: &str) -> Result<Self, String> {
        let map = object(value, at)?;
        Ok(Self {
            run: field(map, "run", at)?,
            text: field(map, "text", at)?,
            limit: field(map, "limit", at)?,
            options: field(map, "options", at)?,
        })
    }
}

impl super::json::Zero for api::search::SearchQuery {
    fn zero() -> Self {
        Self {
            run: super::json::Zero::zero(),
            text: super::json::Zero::zero(),
            limit: super::json::Zero::zero(),
            options: super::json::Zero::zero(),
        }
    }
}

impl ToJson for api::search::CommandTarget {
    fn to_json(&self) -> Json {
        let mut map = Map::new();
        put(&mut map, "command", self.command.to_json());
        put(&mut map, "arguments", self.arguments.to_json());
        Json::Object(map)
    }
}

impl FromJson for api::search::CommandTarget {
    fn from_json(value: &Json, at: &str) -> Result<Self, String> {
        let map = object(value, at)?;
        Ok(Self {
            command: field(map, "command", at)?,
            arguments: field(map, "arguments", at)?,
        })
    }
}

impl super::json::Zero for api::search::CommandTarget {
    fn zero() -> Self {
        Self {
            command: super::json::Zero::zero(),
            arguments: super::json::Zero::zero(),
        }
    }
}

impl ToJson for api::search::SearchTarget {
    fn to_json(&self) -> Json {
        match self {
            Self::File(value) => tagged("file", Some(value.to_json())),
            Self::Location(value) => tagged("location", Some(value.to_json())),
            Self::Command(value) => tagged("command", Some(value.to_json())),
        }
    }
}

impl FromJson for api::search::SearchTarget {
    fn from_json(value: &Json, at: &str) -> Result<Self, String> {
        let (tag, val) = variant(value, at)?;
        match tag {
            "file" => Ok(Self::File(FromJson::from_json(val, &format!("{at}.val"))?)),
            "location" => Ok(Self::Location(FromJson::from_json(
                val,
                &format!("{at}.val"),
            )?)),
            "command" => Ok(Self::Command(FromJson::from_json(
                val,
                &format!("{at}.val"),
            )?)),
            other => Err(format!("{at}.tag: search-target has no case `{other}`")),
        }
    }
}

impl super::json::Zero for api::search::SearchTarget {
    fn zero() -> Self {
        Self::File(super::json::Zero::zero())
    }
}

impl ToJson for api::search::SearchResult {
    fn to_json(&self) -> Json {
        let mut map = Map::new();
        put(&mut map, "label", self.label.to_json());
        put(&mut map, "matches", self.matches.to_json());
        put(&mut map, "detail", self.detail.to_json());
        put(&mut map, "icon", self.icon.to_json());
        put(&mut map, "rank", self.rank.to_json());
        put(&mut map, "target", self.target.to_json());
        Json::Object(map)
    }
}

impl FromJson for api::search::SearchResult {
    fn from_json(value: &Json, at: &str) -> Result<Self, String> {
        let map = object(value, at)?;
        Ok(Self {
            label: field(map, "label", at)?,
            matches: field(map, "matches", at)?,
            detail: field(map, "detail", at)?,
            icon: field(map, "icon", at)?,
            rank: field(map, "rank", at)?,
            target: field(map, "target", at)?,
        })
    }
}

impl super::json::Zero for api::search::SearchResult {
    fn zero() -> Self {
        Self {
            label: super::json::Zero::zero(),
            matches: super::json::Zero::zero(),
            detail: super::json::Zero::zero(),
            icon: super::json::Zero::zero(),
            rank: super::json::Zero::zero(),
            target: super::json::Zero::zero(),
        }
    }
}

impl ToJson for api::status_bar::Side {
    fn to_json(&self) -> Json {
        Json::String(
            match self {
                Self::Left => "left",
                Self::Right => "right",
            }
            .to_owned(),
        )
    }
}

impl FromJson for api::status_bar::Side {
    fn from_json(value: &Json, at: &str) -> Result<Self, String> {
        match value.as_str() {
            Some("left") => Ok(Self::Left),
            Some("right") => Ok(Self::Right),
            _ => Err(format!("{at}: expected one of left, right")),
        }
    }
}

impl super::json::Zero for api::status_bar::Side {
    fn zero() -> Self {
        Self::Left
    }
}

impl ToJson for api::status_bar::StatusLevel {
    fn to_json(&self) -> Json {
        Json::String(
            match self {
                Self::Normal => "normal",
                Self::Busy => "busy",
                Self::Warning => "warning",
                Self::Error => "error",
            }
            .to_owned(),
        )
    }
}

impl FromJson for api::status_bar::StatusLevel {
    fn from_json(value: &Json, at: &str) -> Result<Self, String> {
        match value.as_str() {
            Some("normal") => Ok(Self::Normal),
            Some("busy") => Ok(Self::Busy),
            Some("warning") => Ok(Self::Warning),
            Some("error") => Ok(Self::Error),
            _ => Err(format!(
                "{at}: expected one of normal, busy, warning, error"
            )),
        }
    }
}

impl super::json::Zero for api::status_bar::StatusLevel {
    fn zero() -> Self {
        Self::Normal
    }
}

impl ToJson for api::status_bar::Status {
    fn to_json(&self) -> Json {
        let mut map = Map::new();
        put(&mut map, "text", self.text.to_json());
        put(&mut map, "tooltip", self.tooltip.to_json());
        put(&mut map, "level", self.level.to_json());
        put(&mut map, "command", self.command.to_json());
        put(&mut map, "icon", self.icon.to_json());
        Json::Object(map)
    }
}

impl FromJson for api::status_bar::Status {
    fn from_json(value: &Json, at: &str) -> Result<Self, String> {
        let map = object(value, at)?;
        Ok(Self {
            text: field(map, "text", at)?,
            tooltip: field(map, "tooltip", at)?,
            level: field(map, "level", at)?,
            command: field(map, "command", at)?,
            icon: field(map, "icon", at)?,
        })
    }
}

impl super::json::Zero for api::status_bar::Status {
    fn zero() -> Self {
        Self {
            text: super::json::Zero::zero(),
            tooltip: super::json::Zero::zero(),
            level: super::json::Zero::zero(),
            command: super::json::Zero::zero(),
            icon: super::json::Zero::zero(),
        }
    }
}

impl ToJson for api::status_bar::StatusItem {
    fn to_json(&self) -> Json {
        let mut map = Map::new();
        put(&mut map, "id", self.id.to_json());
        put(&mut map, "side", self.side.to_json());
        put(&mut map, "order", self.order.to_json());
        put(&mut map, "initial", self.initial.to_json());
        Json::Object(map)
    }
}

impl FromJson for api::status_bar::StatusItem {
    fn from_json(value: &Json, at: &str) -> Result<Self, String> {
        let map = object(value, at)?;
        Ok(Self {
            id: field(map, "id", at)?,
            side: field(map, "side", at)?,
            order: field(map, "order", at)?,
            initial: field(map, "initial", at)?,
        })
    }
}

impl super::json::Zero for api::status_bar::StatusItem {
    fn zero() -> Self {
        Self {
            id: super::json::Zero::zero(),
            side: super::json::Zero::zero(),
            order: super::json::Zero::zero(),
            initial: super::json::Zero::zero(),
        }
    }
}

impl ToJson for api::status_bar::ProgressReport {
    fn to_json(&self) -> Json {
        let mut map = Map::new();
        put(&mut map, "title", self.title.to_json());
        put(&mut map, "detail", self.detail.to_json());
        put(&mut map, "fraction", self.fraction.to_json());
        put(&mut map, "stoppable", self.stoppable.to_json());
        Json::Object(map)
    }
}

impl FromJson for api::status_bar::ProgressReport {
    fn from_json(value: &Json, at: &str) -> Result<Self, String> {
        let map = object(value, at)?;
        Ok(Self {
            title: field(map, "title", at)?,
            detail: field(map, "detail", at)?,
            fraction: field(map, "fraction", at)?,
            stoppable: field(map, "stoppable", at)?,
        })
    }
}

impl super::json::Zero for api::status_bar::ProgressReport {
    fn zero() -> Self {
        Self {
            title: super::json::Zero::zero(),
            detail: super::json::Zero::zero(),
            fraction: super::json::Zero::zero(),
            stoppable: super::json::Zero::zero(),
        }
    }
}

impl ToJson for api::notifications::NotificationAction {
    fn to_json(&self) -> Json {
        let mut map = Map::new();
        put(&mut map, "titleKey", self.title_key.to_json());
        put(&mut map, "command", self.command.to_json());
        Json::Object(map)
    }
}

impl FromJson for api::notifications::NotificationAction {
    fn from_json(value: &Json, at: &str) -> Result<Self, String> {
        let map = object(value, at)?;
        Ok(Self {
            title_key: field(map, "titleKey", at)?,
            command: field(map, "command", at)?,
        })
    }
}

impl super::json::Zero for api::notifications::NotificationAction {
    fn zero() -> Self {
        Self {
            title_key: super::json::Zero::zero(),
            command: super::json::Zero::zero(),
        }
    }
}

impl ToJson for api::notifications::Notification {
    fn to_json(&self) -> Json {
        let mut map = Map::new();
        put(&mut map, "id", self.id.to_json());
        put(&mut map, "severity", self.severity.to_json());
        put(&mut map, "textKey", self.text_key.to_json());
        put(&mut map, "actions", self.actions.to_json());
        Json::Object(map)
    }
}

impl FromJson for api::notifications::Notification {
    fn from_json(value: &Json, at: &str) -> Result<Self, String> {
        let map = object(value, at)?;
        Ok(Self {
            id: field(map, "id", at)?,
            severity: field(map, "severity", at)?,
            text_key: field(map, "textKey", at)?,
            actions: field(map, "actions", at)?,
        })
    }
}

impl super::json::Zero for api::notifications::Notification {
    fn zero() -> Self {
        Self {
            id: super::json::Zero::zero(),
            severity: super::json::Zero::zero(),
            text_key: super::json::Zero::zero(),
            actions: super::json::Zero::zero(),
        }
    }
}

impl ToJson for api::background::BackgroundTask {
    fn to_json(&self) -> Json {
        let mut map = Map::new();
        put(&mut map, "id", self.id.to_json());
        put(&mut map, "atStart", self.at_start.to_json());
        Json::Object(map)
    }
}

impl FromJson for api::background::BackgroundTask {
    fn from_json(value: &Json, at: &str) -> Result<Self, String> {
        let map = object(value, at)?;
        Ok(Self {
            id: field(map, "id", at)?,
            at_start: field(map, "atStart", at)?,
        })
    }
}

impl super::json::Zero for api::background::BackgroundTask {
    fn zero() -> Self {
        Self {
            id: super::json::Zero::zero(),
            at_start: super::json::Zero::zero(),
        }
    }
}

impl ToJson for api::processes::Process {
    fn to_json(&self) -> Json {
        let mut map = Map::new();
        put(&mut map, "id", self.id.to_json());
        Json::Object(map)
    }
}

impl FromJson for api::processes::Process {
    fn from_json(value: &Json, at: &str) -> Result<Self, String> {
        let map = object(value, at)?;
        Ok(Self {
            id: field(map, "id", at)?,
        })
    }
}

impl super::json::Zero for api::processes::Process {
    fn zero() -> Self {
        Self {
            id: super::json::Zero::zero(),
        }
    }
}

impl ToJson for api::processes::EnvironmentVariable {
    fn to_json(&self) -> Json {
        let mut map = Map::new();
        put(&mut map, "name", self.name.to_json());
        put(&mut map, "value", self.value.to_json());
        Json::Object(map)
    }
}

impl FromJson for api::processes::EnvironmentVariable {
    fn from_json(value: &Json, at: &str) -> Result<Self, String> {
        let map = object(value, at)?;
        Ok(Self {
            name: field(map, "name", at)?,
            value: field(map, "value", at)?,
        })
    }
}

impl super::json::Zero for api::processes::EnvironmentVariable {
    fn zero() -> Self {
        Self {
            name: super::json::Zero::zero(),
            value: super::json::Zero::zero(),
        }
    }
}

impl ToJson for api::processes::TerminalSize {
    fn to_json(&self) -> Json {
        let mut map = Map::new();
        put(&mut map, "columns", self.columns.to_json());
        put(&mut map, "rows", self.rows.to_json());
        Json::Object(map)
    }
}

impl FromJson for api::processes::TerminalSize {
    fn from_json(value: &Json, at: &str) -> Result<Self, String> {
        let map = object(value, at)?;
        Ok(Self {
            columns: field(map, "columns", at)?,
            rows: field(map, "rows", at)?,
        })
    }
}

impl super::json::Zero for api::processes::TerminalSize {
    fn zero() -> Self {
        Self {
            columns: super::json::Zero::zero(),
            rows: super::json::Zero::zero(),
        }
    }
}

impl ToJson for api::processes::ProcessCommand {
    fn to_json(&self) -> Json {
        let mut map = Map::new();
        put(&mut map, "program", self.program.to_json());
        put(&mut map, "arguments", self.arguments.to_json());
        put(&mut map, "directory", self.directory.to_json());
        put(&mut map, "environment", self.environment.to_json());
        put(&mut map, "argv0", self.argv0.to_json());
        put(&mut map, "terminal", self.terminal.to_json());
        Json::Object(map)
    }
}

impl FromJson for api::processes::ProcessCommand {
    fn from_json(value: &Json, at: &str) -> Result<Self, String> {
        let map = object(value, at)?;
        Ok(Self {
            program: field(map, "program", at)?,
            arguments: field(map, "arguments", at)?,
            directory: field(map, "directory", at)?,
            environment: field(map, "environment", at)?,
            argv0: field(map, "argv0", at)?,
            terminal: field(map, "terminal", at)?,
        })
    }
}

impl super::json::Zero for api::processes::ProcessCommand {
    fn zero() -> Self {
        Self {
            program: super::json::Zero::zero(),
            arguments: super::json::Zero::zero(),
            directory: super::json::Zero::zero(),
            environment: super::json::Zero::zero(),
            argv0: super::json::Zero::zero(),
            terminal: super::json::Zero::zero(),
        }
    }
}

impl ToJson for api::processes::ForegroundGroup {
    fn to_json(&self) -> Json {
        let mut map = Map::new();
        put(&mut map, "program", self.program.to_json());
        put(&mut map, "directory", self.directory.to_json());
        put(&mut map, "leader", self.leader.to_json());
        Json::Object(map)
    }
}

impl FromJson for api::processes::ForegroundGroup {
    fn from_json(value: &Json, at: &str) -> Result<Self, String> {
        let map = object(value, at)?;
        Ok(Self {
            program: field(map, "program", at)?,
            directory: field(map, "directory", at)?,
            leader: field(map, "leader", at)?,
        })
    }
}

impl super::json::Zero for api::processes::ForegroundGroup {
    fn zero() -> Self {
        Self {
            program: super::json::Zero::zero(),
            directory: super::json::Zero::zero(),
            leader: super::json::Zero::zero(),
        }
    }
}

impl ToJson for api::processes::ProcessOutput {
    fn to_json(&self) -> Json {
        match self {
            Self::Standard(value) => tagged("standard", Some(value.to_json())),
            Self::Error(value) => tagged("error", Some(value.to_json())),
            Self::Exited(value) => tagged("exited", Some(value.to_json())),
        }
    }
}

impl FromJson for api::processes::ProcessOutput {
    fn from_json(value: &Json, at: &str) -> Result<Self, String> {
        let (tag, val) = variant(value, at)?;
        match tag {
            "standard" => Ok(Self::Standard(FromJson::from_json(
                val,
                &format!("{at}.val"),
            )?)),
            "error" => Ok(Self::Error(FromJson::from_json(val, &format!("{at}.val"))?)),
            "exited" => Ok(Self::Exited(FromJson::from_json(
                val,
                &format!("{at}.val"),
            )?)),
            other => Err(format!("{at}.tag: process-output has no case `{other}`")),
        }
    }
}

impl super::json::Zero for api::processes::ProcessOutput {
    fn zero() -> Self {
        Self::Standard(super::json::Zero::zero())
    }
}

impl ToJson for api::downloads::DownloadContent {
    fn to_json(&self) -> Json {
        Json::String(
            match self {
                Self::File => "file",
                Self::TarGz => "tar-gz",
            }
            .to_owned(),
        )
    }
}

impl FromJson for api::downloads::DownloadContent {
    fn from_json(value: &Json, at: &str) -> Result<Self, String> {
        match value.as_str() {
            Some("file") => Ok(Self::File),
            Some("tar-gz") => Ok(Self::TarGz),
            _ => Err(format!("{at}: expected one of file, tar-gz")),
        }
    }
}

impl super::json::Zero for api::downloads::DownloadContent {
    fn zero() -> Self {
        Self::File
    }
}

impl ToJson for api::downloads::Download {
    fn to_json(&self) -> Json {
        let mut map = Map::new();
        put(&mut map, "id", self.id.to_json());
        put(&mut map, "url", self.url.to_json());
        put(&mut map, "sha512", self.sha512.to_json());
        put(&mut map, "content", self.content.to_json());
        Json::Object(map)
    }
}

impl FromJson for api::downloads::Download {
    fn from_json(value: &Json, at: &str) -> Result<Self, String> {
        let map = object(value, at)?;
        Ok(Self {
            id: field(map, "id", at)?,
            url: field(map, "url", at)?,
            sha512: field(map, "sha512", at)?,
            content: field(map, "content", at)?,
        })
    }
}

impl super::json::Zero for api::downloads::Download {
    fn zero() -> Self {
        Self {
            id: super::json::Zero::zero(),
            url: super::json::Zero::zero(),
            sha512: super::json::Zero::zero(),
            content: super::json::Zero::zero(),
        }
    }
}

impl ToJson for api::native_views::EditorView {
    fn to_json(&self) -> Json {
        let mut map = Map::new();
        put(&mut map, "id", self.id.to_json());
        Json::Object(map)
    }
}

impl FromJson for api::native_views::EditorView {
    fn from_json(value: &Json, at: &str) -> Result<Self, String> {
        let map = object(value, at)?;
        Ok(Self {
            id: field(map, "id", at)?,
        })
    }
}

impl super::json::Zero for api::native_views::EditorView {
    fn zero() -> Self {
        Self {
            id: super::json::Zero::zero(),
        }
    }
}

impl ToJson for api::vcs::VcsProvider {
    fn to_json(&self) -> Json {
        let mut map = Map::new();
        put(&mut map, "id", self.id.to_json());
        put(
            &mut map,
            "annotationCommand",
            self.annotation_command.to_json(),
        );
        put(&mut map, "diffCommand", self.diff_command.to_json());
        put(&mut map, "ignored", self.ignored.to_json());
        Json::Object(map)
    }
}

impl FromJson for api::vcs::VcsProvider {
    fn from_json(value: &Json, at: &str) -> Result<Self, String> {
        let map = object(value, at)?;
        Ok(Self {
            id: field(map, "id", at)?,
            annotation_command: field(map, "annotationCommand", at)?,
            diff_command: field(map, "diffCommand", at)?,
            ignored: field(map, "ignored", at)?,
        })
    }
}

impl super::json::Zero for api::vcs::VcsProvider {
    fn zero() -> Self {
        Self {
            id: super::json::Zero::zero(),
            annotation_command: super::json::Zero::zero(),
            diff_command: super::json::Zero::zero(),
            ignored: super::json::Zero::zero(),
        }
    }
}

impl ToJson for api::vcs::FileState {
    fn to_json(&self) -> Json {
        Json::String(
            match self {
                Self::Added => "added",
                Self::Modified => "modified",
                Self::Deleted => "deleted",
                Self::Renamed => "renamed",
                Self::Untracked => "untracked",
                Self::Ignored => "ignored",
                Self::Conflicted => "conflicted",
            }
            .to_owned(),
        )
    }
}

impl FromJson for api::vcs::FileState {
    fn from_json(value: &Json, at: &str) -> Result<Self, String> {
        match value.as_str() {
            Some("added") => Ok(Self::Added),
            Some("modified") => Ok(Self::Modified),
            Some("deleted") => Ok(Self::Deleted),
            Some("renamed") => Ok(Self::Renamed),
            Some("untracked") => Ok(Self::Untracked),
            Some("ignored") => Ok(Self::Ignored),
            Some("conflicted") => Ok(Self::Conflicted),
            _ => Err(format!(
                "{at}: expected one of added, modified, deleted, renamed, untracked, ignored, conflicted"
            )),
        }
    }
}

impl super::json::Zero for api::vcs::FileState {
    fn zero() -> Self {
        Self::Added
    }
}

impl ToJson for api::vcs::FileStatus {
    fn to_json(&self) -> Json {
        let mut map = Map::new();
        put(&mut map, "path", self.path.to_json());
        put(&mut map, "state", self.state.to_json());
        Json::Object(map)
    }
}

impl FromJson for api::vcs::FileStatus {
    fn from_json(value: &Json, at: &str) -> Result<Self, String> {
        let map = object(value, at)?;
        Ok(Self {
            path: field(map, "path", at)?,
            state: field(map, "state", at)?,
        })
    }
}

impl super::json::Zero for api::vcs::FileStatus {
    fn zero() -> Self {
        Self {
            path: super::json::Zero::zero(),
            state: super::json::Zero::zero(),
        }
    }
}

impl ToJson for api::vcs::FileBase {
    fn to_json(&self) -> Json {
        let mut map = Map::new();
        put(&mut map, "content", self.content.to_json());
        put(&mut map, "revision", self.revision.to_json());
        Json::Object(map)
    }
}

impl FromJson for api::vcs::FileBase {
    fn from_json(value: &Json, at: &str) -> Result<Self, String> {
        let map = object(value, at)?;
        Ok(Self {
            content: field(map, "content", at)?,
            revision: field(map, "revision", at)?,
        })
    }
}

impl super::json::Zero for api::vcs::FileBase {
    fn zero() -> Self {
        Self {
            content: super::json::Zero::zero(),
            revision: super::json::Zero::zero(),
        }
    }
}

impl ToJson for api::vcs::Annotation {
    fn to_json(&self) -> Json {
        let mut map = Map::new();
        put(&mut map, "lines", self.lines.to_json());
        put(&mut map, "revision", self.revision.to_json());
        put(&mut map, "author", self.author.to_json());
        put(&mut map, "time", self.time.to_json());
        put(&mut map, "summary", self.summary.to_json());
        Json::Object(map)
    }
}

impl FromJson for api::vcs::Annotation {
    fn from_json(value: &Json, at: &str) -> Result<Self, String> {
        let map = object(value, at)?;
        Ok(Self {
            lines: field(map, "lines", at)?,
            revision: field(map, "revision", at)?,
            author: field(map, "author", at)?,
            time: field(map, "time", at)?,
            summary: field(map, "summary", at)?,
        })
    }
}

impl super::json::Zero for api::vcs::Annotation {
    fn zero() -> Self {
        Self {
            lines: super::json::Zero::zero(),
            revision: super::json::Zero::zero(),
            author: super::json::Zero::zero(),
            time: super::json::Zero::zero(),
            summary: super::json::Zero::zero(),
        }
    }
}

impl ToJson for api::vcs::DirectoryChange {
    fn to_json(&self) -> Json {
        let mut map = Map::new();
        put(&mut map, "directory", self.directory.to_json());
        put(&mut map, "paths", self.paths.to_json());
        Json::Object(map)
    }
}

impl FromJson for api::vcs::DirectoryChange {
    fn from_json(value: &Json, at: &str) -> Result<Self, String> {
        let map = object(value, at)?;
        Ok(Self {
            directory: field(map, "directory", at)?,
            paths: field(map, "paths", at)?,
        })
    }
}

impl super::json::Zero for api::vcs::DirectoryChange {
    fn zero() -> Self {
        Self {
            directory: super::json::Zero::zero(),
            paths: super::json::Zero::zero(),
        }
    }
}

impl ToJson for api::vcs::VcsEvent {
    fn to_json(&self) -> Json {
        match self {
            Self::Changed(value) => tagged("changed", Some(value.to_json())),
            Self::Rescan(value) => tagged("rescan", Some(value.to_json())),
        }
    }
}

impl FromJson for api::vcs::VcsEvent {
    fn from_json(value: &Json, at: &str) -> Result<Self, String> {
        let (tag, val) = variant(value, at)?;
        match tag {
            "changed" => Ok(Self::Changed(FromJson::from_json(
                val,
                &format!("{at}.val"),
            )?)),
            "rescan" => Ok(Self::Rescan(FromJson::from_json(
                val,
                &format!("{at}.val"),
            )?)),
            other => Err(format!("{at}.tag: vcs-event has no case `{other}`")),
        }
    }
}

impl super::json::Zero for api::vcs::VcsEvent {
    fn zero() -> Self {
        Self::Changed(super::json::Zero::zero())
    }
}

impl ToJson for api::pick_lists::PickList {
    fn to_json(&self) -> Json {
        let mut map = Map::new();
        put(&mut map, "id", self.id.to_json());
        put(&mut map, "titleKey", self.title_key.to_json());
        put(&mut map, "placeholderKey", self.placeholder_key.to_json());
        Json::Object(map)
    }
}

impl FromJson for api::pick_lists::PickList {
    fn from_json(value: &Json, at: &str) -> Result<Self, String> {
        let map = object(value, at)?;
        Ok(Self {
            id: field(map, "id", at)?,
            title_key: field(map, "titleKey", at)?,
            placeholder_key: field(map, "placeholderKey", at)?,
        })
    }
}

impl super::json::Zero for api::pick_lists::PickList {
    fn zero() -> Self {
        Self {
            id: super::json::Zero::zero(),
            title_key: super::json::Zero::zero(),
            placeholder_key: super::json::Zero::zero(),
        }
    }
}

impl ToJson for api::pick_lists::PickItem {
    fn to_json(&self) -> Json {
        let mut map = Map::new();
        put(&mut map, "label", self.label.to_json());
        put(&mut map, "detail", self.detail.to_json());
        put(&mut map, "icon", self.icon.to_json());
        put(&mut map, "groupKey", self.group_key.to_json());
        put(&mut map, "pinned", self.pinned.to_json());
        put(&mut map, "command", self.command.to_json());
        Json::Object(map)
    }
}

impl FromJson for api::pick_lists::PickItem {
    fn from_json(value: &Json, at: &str) -> Result<Self, String> {
        let map = object(value, at)?;
        Ok(Self {
            label: field(map, "label", at)?,
            detail: field(map, "detail", at)?,
            icon: field(map, "icon", at)?,
            group_key: field(map, "groupKey", at)?,
            pinned: field(map, "pinned", at)?,
            command: field(map, "command", at)?,
        })
    }
}

impl super::json::Zero for api::pick_lists::PickItem {
    fn zero() -> Self {
        Self {
            label: super::json::Zero::zero(),
            detail: super::json::Zero::zero(),
            icon: super::json::Zero::zero(),
            group_key: super::json::Zero::zero(),
            pinned: super::json::Zero::zero(),
            command: super::json::Zero::zero(),
        }
    }
}

impl ToJson for api::pick_lists::PickAnchor {
    fn to_json(&self) -> Json {
        match self {
            Self::Center => tagged("center", None),
            Self::StatusItem(value) => tagged("status-item", Some(value.to_json())),
        }
    }
}

impl FromJson for api::pick_lists::PickAnchor {
    fn from_json(value: &Json, at: &str) -> Result<Self, String> {
        let (tag, val) = variant(value, at)?;
        match tag {
            "center" => Ok(Self::Center),
            "status-item" => Ok(Self::StatusItem(FromJson::from_json(
                val,
                &format!("{at}.val"),
            )?)),
            other => Err(format!("{at}.tag: pick-anchor has no case `{other}`")),
        }
    }
}

impl super::json::Zero for api::pick_lists::PickAnchor {
    fn zero() -> Self {
        Self::Center
    }
}

impl ToJson for api::dialogs::TextPrompt {
    fn to_json(&self) -> Json {
        let mut map = Map::new();
        put(&mut map, "id", self.id.to_json());
        put(&mut map, "titleKey", self.title_key.to_json());
        put(&mut map, "placeholderKey", self.placeholder_key.to_json());
        put(&mut map, "command", self.command.to_json());
        Json::Object(map)
    }
}

impl FromJson for api::dialogs::TextPrompt {
    fn from_json(value: &Json, at: &str) -> Result<Self, String> {
        let map = object(value, at)?;
        Ok(Self {
            id: field(map, "id", at)?,
            title_key: field(map, "titleKey", at)?,
            placeholder_key: field(map, "placeholderKey", at)?,
            command: field(map, "command", at)?,
        })
    }
}

impl super::json::Zero for api::dialogs::TextPrompt {
    fn zero() -> Self {
        Self {
            id: super::json::Zero::zero(),
            title_key: super::json::Zero::zero(),
            placeholder_key: super::json::Zero::zero(),
            command: super::json::Zero::zero(),
        }
    }
}

impl ToJson for api::dialogs::Confirmation {
    fn to_json(&self) -> Json {
        let mut map = Map::new();
        put(&mut map, "id", self.id.to_json());
        put(&mut map, "titleKey", self.title_key.to_json());
        put(&mut map, "textKey", self.text_key.to_json());
        put(&mut map, "confirmKey", self.confirm_key.to_json());
        put(&mut map, "command", self.command.to_json());
        Json::Object(map)
    }
}

impl FromJson for api::dialogs::Confirmation {
    fn from_json(value: &Json, at: &str) -> Result<Self, String> {
        let map = object(value, at)?;
        Ok(Self {
            id: field(map, "id", at)?,
            title_key: field(map, "titleKey", at)?,
            text_key: field(map, "textKey", at)?,
            confirm_key: field(map, "confirmKey", at)?,
            command: field(map, "command", at)?,
        })
    }
}

impl super::json::Zero for api::dialogs::Confirmation {
    fn zero() -> Self {
        Self {
            id: super::json::Zero::zero(),
            title_key: super::json::Zero::zero(),
            text_key: super::json::Zero::zero(),
            confirm_key: super::json::Zero::zero(),
            command: super::json::Zero::zero(),
        }
    }
}

impl ToJson for api::terminals::TerminalProvider {
    fn to_json(&self) -> Json {
        let mut map = Map::new();
        put(&mut map, "id", self.id.to_json());
        Json::Object(map)
    }
}

impl FromJson for api::terminals::TerminalProvider {
    fn from_json(value: &Json, at: &str) -> Result<Self, String> {
        let map = object(value, at)?;
        Ok(Self {
            id: field(map, "id", at)?,
        })
    }
}

impl super::json::Zero for api::terminals::TerminalProvider {
    fn zero() -> Self {
        Self {
            id: super::json::Zero::zero(),
        }
    }
}

impl ToJson for api::storage::Store {
    fn to_json(&self) -> Json {
        Json::String(
            match self {
                Self::Global => "global",
                Self::Project => "project",
            }
            .to_owned(),
        )
    }
}

impl FromJson for api::storage::Store {
    fn from_json(value: &Json, at: &str) -> Result<Self, String> {
        match value.as_str() {
            Some("global") => Ok(Self::Global),
            Some("project") => Ok(Self::Project),
            _ => Err(format!("{at}: expected one of global, project")),
        }
    }
}

impl super::json::Zero for api::storage::Store {
    fn zero() -> Self {
        Self::Global
    }
}

impl ToJson for api::themes::Appearance {
    fn to_json(&self) -> Json {
        Json::String(
            match self {
                Self::Light => "light",
                Self::Dark => "dark",
            }
            .to_owned(),
        )
    }
}

impl FromJson for api::themes::Appearance {
    fn from_json(value: &Json, at: &str) -> Result<Self, String> {
        match value.as_str() {
            Some("light") => Ok(Self::Light),
            Some("dark") => Ok(Self::Dark),
            _ => Err(format!("{at}: expected one of light, dark")),
        }
    }
}

impl super::json::Zero for api::themes::Appearance {
    fn zero() -> Self {
        Self::Light
    }
}

impl ToJson for api::themes::Color {
    fn to_json(&self) -> Json {
        let mut map = Map::new();
        put(&mut map, "red", self.red.to_json());
        put(&mut map, "green", self.green.to_json());
        put(&mut map, "blue", self.blue.to_json());
        put(&mut map, "alpha", self.alpha.to_json());
        Json::Object(map)
    }
}

impl FromJson for api::themes::Color {
    fn from_json(value: &Json, at: &str) -> Result<Self, String> {
        let map = object(value, at)?;
        Ok(Self {
            red: field(map, "red", at)?,
            green: field(map, "green", at)?,
            blue: field(map, "blue", at)?,
            alpha: field(map, "alpha", at)?,
        })
    }
}

impl super::json::Zero for api::themes::Color {
    fn zero() -> Self {
        Self {
            red: super::json::Zero::zero(),
            green: super::json::Zero::zero(),
            blue: super::json::Zero::zero(),
            alpha: super::json::Zero::zero(),
        }
    }
}

impl ToJson for api::themes::ColorRole {
    fn to_json(&self) -> Json {
        Json::String(
            match self {
                Self::Background => "background",
                Self::Foreground => "foreground",
                Self::MutedForeground => "muted-foreground",
                Self::Border => "border",
                Self::Accent => "accent",
                Self::AccentForeground => "accent-foreground",
                Self::FocusBorder => "focus-border",
                Self::Selection => "selection",
                Self::Caret => "caret",
                Self::Link => "link",
                Self::PanelBackground => "panel-background",
                Self::PanelForeground => "panel-foreground",
                Self::TitleBarBackground => "title-bar-background",
                Self::StatusBarBackground => "status-bar-background",
                Self::TabBarBackground => "tab-bar-background",
                Self::TabActiveBackground => "tab-active-background",
                Self::TabActiveForeground => "tab-active-foreground",
                Self::RowHoverBackground => "row-hover-background",
                Self::RowSelectedBackground => "row-selected-background",
                Self::PopupBackground => "popup-background",
                Self::PopupForeground => "popup-foreground",
                Self::InputBorder => "input-border",
                Self::Scrollbar => "scrollbar",
                Self::Error => "error",
                Self::Warning => "warning",
                Self::Success => "success",
                Self::Info => "info",
                Self::MutedBackground => "muted-background",
                Self::VcsAdded => "vcs-added",
                Self::VcsModified => "vcs-modified",
                Self::VcsDeleted => "vcs-deleted",
                Self::VcsRenamed => "vcs-renamed",
                Self::VcsUntracked => "vcs-untracked",
                Self::VcsIgnored => "vcs-ignored",
                Self::VcsConflicted => "vcs-conflicted",
                Self::Graph1 => "graph1",
                Self::Graph2 => "graph2",
                Self::Graph3 => "graph3",
                Self::Graph4 => "graph4",
                Self::Graph5 => "graph5",
                Self::Graph6 => "graph6",
                Self::Graph7 => "graph7",
                Self::Graph8 => "graph8",
                Self::TerminalForeground => "terminal-foreground",
                Self::TerminalBackground => "terminal-background",
                Self::TerminalCursor => "terminal-cursor",
                Self::TerminalSelection => "terminal-selection",
                Self::AnsiBlack => "ansi-black",
                Self::AnsiRed => "ansi-red",
                Self::AnsiGreen => "ansi-green",
                Self::AnsiYellow => "ansi-yellow",
                Self::AnsiBlue => "ansi-blue",
                Self::AnsiMagenta => "ansi-magenta",
                Self::AnsiCyan => "ansi-cyan",
                Self::AnsiWhite => "ansi-white",
                Self::AnsiBrightBlack => "ansi-bright-black",
                Self::AnsiBrightRed => "ansi-bright-red",
                Self::AnsiBrightGreen => "ansi-bright-green",
                Self::AnsiBrightYellow => "ansi-bright-yellow",
                Self::AnsiBrightBlue => "ansi-bright-blue",
                Self::AnsiBrightMagenta => "ansi-bright-magenta",
                Self::AnsiBrightCyan => "ansi-bright-cyan",
                Self::AnsiBrightWhite => "ansi-bright-white",
            }
            .to_owned(),
        )
    }
}

impl FromJson for api::themes::ColorRole {
    fn from_json(value: &Json, at: &str) -> Result<Self, String> {
        match value.as_str() {
            Some("background") => Ok(Self::Background),
            Some("foreground") => Ok(Self::Foreground),
            Some("muted-foreground") => Ok(Self::MutedForeground),
            Some("border") => Ok(Self::Border),
            Some("accent") => Ok(Self::Accent),
            Some("accent-foreground") => Ok(Self::AccentForeground),
            Some("focus-border") => Ok(Self::FocusBorder),
            Some("selection") => Ok(Self::Selection),
            Some("caret") => Ok(Self::Caret),
            Some("link") => Ok(Self::Link),
            Some("panel-background") => Ok(Self::PanelBackground),
            Some("panel-foreground") => Ok(Self::PanelForeground),
            Some("title-bar-background") => Ok(Self::TitleBarBackground),
            Some("status-bar-background") => Ok(Self::StatusBarBackground),
            Some("tab-bar-background") => Ok(Self::TabBarBackground),
            Some("tab-active-background") => Ok(Self::TabActiveBackground),
            Some("tab-active-foreground") => Ok(Self::TabActiveForeground),
            Some("row-hover-background") => Ok(Self::RowHoverBackground),
            Some("row-selected-background") => Ok(Self::RowSelectedBackground),
            Some("popup-background") => Ok(Self::PopupBackground),
            Some("popup-foreground") => Ok(Self::PopupForeground),
            Some("input-border") => Ok(Self::InputBorder),
            Some("scrollbar") => Ok(Self::Scrollbar),
            Some("error") => Ok(Self::Error),
            Some("warning") => Ok(Self::Warning),
            Some("success") => Ok(Self::Success),
            Some("info") => Ok(Self::Info),
            Some("muted-background") => Ok(Self::MutedBackground),
            Some("vcs-added") => Ok(Self::VcsAdded),
            Some("vcs-modified") => Ok(Self::VcsModified),
            Some("vcs-deleted") => Ok(Self::VcsDeleted),
            Some("vcs-renamed") => Ok(Self::VcsRenamed),
            Some("vcs-untracked") => Ok(Self::VcsUntracked),
            Some("vcs-ignored") => Ok(Self::VcsIgnored),
            Some("vcs-conflicted") => Ok(Self::VcsConflicted),
            Some("graph1") => Ok(Self::Graph1),
            Some("graph2") => Ok(Self::Graph2),
            Some("graph3") => Ok(Self::Graph3),
            Some("graph4") => Ok(Self::Graph4),
            Some("graph5") => Ok(Self::Graph5),
            Some("graph6") => Ok(Self::Graph6),
            Some("graph7") => Ok(Self::Graph7),
            Some("graph8") => Ok(Self::Graph8),
            Some("terminal-foreground") => Ok(Self::TerminalForeground),
            Some("terminal-background") => Ok(Self::TerminalBackground),
            Some("terminal-cursor") => Ok(Self::TerminalCursor),
            Some("terminal-selection") => Ok(Self::TerminalSelection),
            Some("ansi-black") => Ok(Self::AnsiBlack),
            Some("ansi-red") => Ok(Self::AnsiRed),
            Some("ansi-green") => Ok(Self::AnsiGreen),
            Some("ansi-yellow") => Ok(Self::AnsiYellow),
            Some("ansi-blue") => Ok(Self::AnsiBlue),
            Some("ansi-magenta") => Ok(Self::AnsiMagenta),
            Some("ansi-cyan") => Ok(Self::AnsiCyan),
            Some("ansi-white") => Ok(Self::AnsiWhite),
            Some("ansi-bright-black") => Ok(Self::AnsiBrightBlack),
            Some("ansi-bright-red") => Ok(Self::AnsiBrightRed),
            Some("ansi-bright-green") => Ok(Self::AnsiBrightGreen),
            Some("ansi-bright-yellow") => Ok(Self::AnsiBrightYellow),
            Some("ansi-bright-blue") => Ok(Self::AnsiBrightBlue),
            Some("ansi-bright-magenta") => Ok(Self::AnsiBrightMagenta),
            Some("ansi-bright-cyan") => Ok(Self::AnsiBrightCyan),
            Some("ansi-bright-white") => Ok(Self::AnsiBrightWhite),
            _ => Err(format!(
                "{at}: expected one of background, foreground, muted-foreground, border, accent, accent-foreground, focus-border, selection, caret, link, panel-background, panel-foreground, title-bar-background, status-bar-background, tab-bar-background, tab-active-background, tab-active-foreground, row-hover-background, row-selected-background, popup-background, popup-foreground, input-border, scrollbar, error, warning, success, info, muted-background, vcs-added, vcs-modified, vcs-deleted, vcs-renamed, vcs-untracked, vcs-ignored, vcs-conflicted, graph1, graph2, graph3, graph4, graph5, graph6, graph7, graph8, terminal-foreground, terminal-background, terminal-cursor, terminal-selection, ansi-black, ansi-red, ansi-green, ansi-yellow, ansi-blue, ansi-magenta, ansi-cyan, ansi-white, ansi-bright-black, ansi-bright-red, ansi-bright-green, ansi-bright-yellow, ansi-bright-blue, ansi-bright-magenta, ansi-bright-cyan, ansi-bright-white"
            )),
        }
    }
}

impl super::json::Zero for api::themes::ColorRole {
    fn zero() -> Self {
        Self::Background
    }
}

impl ToJson for api::themes::ThemeColor {
    fn to_json(&self) -> Json {
        let mut map = Map::new();
        put(&mut map, "role", self.role.to_json());
        put(&mut map, "color", self.color.to_json());
        Json::Object(map)
    }
}

impl FromJson for api::themes::ThemeColor {
    fn from_json(value: &Json, at: &str) -> Result<Self, String> {
        let map = object(value, at)?;
        Ok(Self {
            role: field(map, "role", at)?,
            color: field(map, "color", at)?,
        })
    }
}

impl super::json::Zero for api::themes::ThemeColor {
    fn zero() -> Self {
        Self {
            role: super::json::Zero::zero(),
            color: super::json::Zero::zero(),
        }
    }
}

impl ToJson for api::themes::Theme {
    fn to_json(&self) -> Json {
        let mut map = Map::new();
        put(&mut map, "id", self.id.to_json());
        put(&mut map, "nameKey", self.name_key.to_json());
        put(&mut map, "appearance", self.appearance.to_json());
        put(&mut map, "colors", self.colors.to_json());
        Json::Object(map)
    }
}

impl FromJson for api::themes::Theme {
    fn from_json(value: &Json, at: &str) -> Result<Self, String> {
        let map = object(value, at)?;
        Ok(Self {
            id: field(map, "id", at)?,
            name_key: field(map, "nameKey", at)?,
            appearance: field(map, "appearance", at)?,
            colors: field(map, "colors", at)?,
        })
    }
}

impl super::json::Zero for api::themes::Theme {
    fn zero() -> Self {
        Self {
            id: super::json::Zero::zero(),
            name_key: super::json::Zero::zero(),
            appearance: super::json::Zero::zero(),
            colors: super::json::Zero::zero(),
        }
    }
}

impl ToJson for api::decorations::DecorationSource {
    fn to_json(&self) -> Json {
        let mut map = Map::new();
        put(&mut map, "id", self.id.to_json());
        Json::Object(map)
    }
}

impl FromJson for api::decorations::DecorationSource {
    fn from_json(value: &Json, at: &str) -> Result<Self, String> {
        let map = object(value, at)?;
        Ok(Self {
            id: field(map, "id", at)?,
        })
    }
}

impl super::json::Zero for api::decorations::DecorationSource {
    fn zero() -> Self {
        Self {
            id: super::json::Zero::zero(),
        }
    }
}

impl ToJson for api::decorations::Underline {
    fn to_json(&self) -> Json {
        let mut map = Map::new();
        put(&mut map, "wavy", self.wavy.to_json());
        put(&mut map, "color", self.color.to_json());
        Json::Object(map)
    }
}

impl FromJson for api::decorations::Underline {
    fn from_json(value: &Json, at: &str) -> Result<Self, String> {
        let map = object(value, at)?;
        Ok(Self {
            wavy: field(map, "wavy", at)?,
            color: field(map, "color", at)?,
        })
    }
}

impl super::json::Zero for api::decorations::Underline {
    fn zero() -> Self {
        Self {
            wavy: super::json::Zero::zero(),
            color: super::json::Zero::zero(),
        }
    }
}

impl ToJson for api::decorations::GutterIcon {
    fn to_json(&self) -> Json {
        let mut map = Map::new();
        put(&mut map, "icon", self.icon.to_json());
        put(&mut map, "tooltip", self.tooltip.to_json());
        put(&mut map, "command", self.command.to_json());
        Json::Object(map)
    }
}

impl FromJson for api::decorations::GutterIcon {
    fn from_json(value: &Json, at: &str) -> Result<Self, String> {
        let map = object(value, at)?;
        Ok(Self {
            icon: field(map, "icon", at)?,
            tooltip: field(map, "tooltip", at)?,
            command: field(map, "command", at)?,
        })
    }
}

impl super::json::Zero for api::decorations::GutterIcon {
    fn zero() -> Self {
        Self {
            icon: super::json::Zero::zero(),
            tooltip: super::json::Zero::zero(),
            command: super::json::Zero::zero(),
        }
    }
}

impl ToJson for api::decorations::DecorationKind {
    fn to_json(&self) -> Json {
        match self {
            Self::Underline(value) => tagged("underline", Some(value.to_json())),
            Self::Strikethrough => tagged("strikethrough", None),
            Self::Faded => tagged("faded", None),
            Self::TextColor(value) => tagged("text-color", Some(value.to_json())),
            Self::Background(value) => tagged("background", Some(value.to_json())),
            Self::GutterIcon(value) => tagged("gutter-icon", Some(value.to_json())),
            Self::Ruler(value) => tagged("ruler", Some(value.to_json())),
        }
    }
}

impl FromJson for api::decorations::DecorationKind {
    fn from_json(value: &Json, at: &str) -> Result<Self, String> {
        let (tag, val) = variant(value, at)?;
        match tag {
            "underline" => Ok(Self::Underline(FromJson::from_json(
                val,
                &format!("{at}.val"),
            )?)),
            "strikethrough" => Ok(Self::Strikethrough),
            "faded" => Ok(Self::Faded),
            "text-color" => Ok(Self::TextColor(FromJson::from_json(
                val,
                &format!("{at}.val"),
            )?)),
            "background" => Ok(Self::Background(FromJson::from_json(
                val,
                &format!("{at}.val"),
            )?)),
            "gutter-icon" => Ok(Self::GutterIcon(FromJson::from_json(
                val,
                &format!("{at}.val"),
            )?)),
            "ruler" => Ok(Self::Ruler(FromJson::from_json(val, &format!("{at}.val"))?)),
            other => Err(format!("{at}.tag: decoration-kind has no case `{other}`")),
        }
    }
}

impl super::json::Zero for api::decorations::DecorationKind {
    fn zero() -> Self {
        Self::Underline(super::json::Zero::zero())
    }
}

impl ToJson for api::decorations::Decoration {
    fn to_json(&self) -> Json {
        let mut map = Map::new();
        put(&mut map, "range", self.range.to_json());
        put(&mut map, "kind", self.kind.to_json());
        Json::Object(map)
    }
}

impl FromJson for api::decorations::Decoration {
    fn from_json(value: &Json, at: &str) -> Result<Self, String> {
        let map = object(value, at)?;
        Ok(Self {
            range: field(map, "range", at)?,
            kind: field(map, "kind", at)?,
        })
    }
}

impl super::json::Zero for api::decorations::Decoration {
    fn zero() -> Self {
        Self {
            range: super::json::Zero::zero(),
            kind: super::json::Zero::zero(),
        }
    }
}

impl ToJson for api::plugins::PluginOrigin {
    fn to_json(&self) -> Json {
        Json::String(
            match self {
                Self::BuiltIn => "built-in",
                Self::Global => "global",
                Self::Project => "project",
            }
            .to_owned(),
        )
    }
}

impl FromJson for api::plugins::PluginOrigin {
    fn from_json(value: &Json, at: &str) -> Result<Self, String> {
        match value.as_str() {
            Some("built-in") => Ok(Self::BuiltIn),
            Some("global") => Ok(Self::Global),
            Some("project") => Ok(Self::Project),
            _ => Err(format!("{at}: expected one of built-in, global, project")),
        }
    }
}

impl super::json::Zero for api::plugins::PluginOrigin {
    fn zero() -> Self {
        Self::BuiltIn
    }
}

impl ToJson for api::plugins::PluginState {
    fn to_json(&self) -> Json {
        match self {
            Self::Found => tagged("found", None),
            Self::Sleeping => tagged("sleeping", None),
            Self::WaitsForWindow => tagged("waits-for-window", None),
            Self::Running => tagged("running", None),
            Self::WaitsForPermissions => tagged("waits-for-permissions", None),
            Self::Failed(value) => tagged("failed", Some(value.to_json())),
            Self::Disabled => tagged("disabled", None),
            Self::SafeMode => tagged("safe-mode", None),
            Self::UntrustedProject => tagged("untrusted-project", None),
        }
    }
}

impl FromJson for api::plugins::PluginState {
    fn from_json(value: &Json, at: &str) -> Result<Self, String> {
        let (tag, val) = variant(value, at)?;
        match tag {
            "found" => Ok(Self::Found),
            "sleeping" => Ok(Self::Sleeping),
            "waits-for-window" => Ok(Self::WaitsForWindow),
            "running" => Ok(Self::Running),
            "waits-for-permissions" => Ok(Self::WaitsForPermissions),
            "failed" => Ok(Self::Failed(FromJson::from_json(
                val,
                &format!("{at}.val"),
            )?)),
            "disabled" => Ok(Self::Disabled),
            "safe-mode" => Ok(Self::SafeMode),
            "untrusted-project" => Ok(Self::UntrustedProject),
            other => Err(format!("{at}.tag: plugin-state has no case `{other}`")),
        }
    }
}

impl super::json::Zero for api::plugins::PluginState {
    fn zero() -> Self {
        Self::Found
    }
}

impl ToJson for api::plugins::PluginAccount {
    fn to_json(&self) -> Json {
        let mut map = Map::new();
        put(&mut map, "calls", self.calls.to_json());
        put(&mut map, "errors", self.errors.to_json());
        put(
            &mut map,
            "totalMicroseconds",
            self.total_microseconds.to_json(),
        );
        put(
            &mut map,
            "worstMicroseconds",
            self.worst_microseconds.to_json(),
        );
        put(&mut map, "memoryBytes", self.memory_bytes.to_json());
        put(&mut map, "reloads", self.reloads.to_json());
        put(&mut map, "lastError", self.last_error.to_json());
        put(
            &mut map,
            "codeMicroseconds",
            self.code_microseconds.to_json(),
        );
        put(
            &mut map,
            "busiestCodeMicroseconds",
            self.busiest_code_microseconds.to_json(),
        );
        Json::Object(map)
    }
}

impl FromJson for api::plugins::PluginAccount {
    fn from_json(value: &Json, at: &str) -> Result<Self, String> {
        let map = object(value, at)?;
        Ok(Self {
            calls: field(map, "calls", at)?,
            errors: field(map, "errors", at)?,
            total_microseconds: field(map, "totalMicroseconds", at)?,
            worst_microseconds: field(map, "worstMicroseconds", at)?,
            memory_bytes: field(map, "memoryBytes", at)?,
            reloads: field(map, "reloads", at)?,
            last_error: field(map, "lastError", at)?,
            code_microseconds: field(map, "codeMicroseconds", at)?,
            busiest_code_microseconds: field(map, "busiestCodeMicroseconds", at)?,
        })
    }
}

impl super::json::Zero for api::plugins::PluginAccount {
    fn zero() -> Self {
        Self {
            calls: super::json::Zero::zero(),
            errors: super::json::Zero::zero(),
            total_microseconds: super::json::Zero::zero(),
            worst_microseconds: super::json::Zero::zero(),
            memory_bytes: super::json::Zero::zero(),
            reloads: super::json::Zero::zero(),
            last_error: super::json::Zero::zero(),
            code_microseconds: super::json::Zero::zero(),
            busiest_code_microseconds: super::json::Zero::zero(),
        }
    }
}

impl ToJson for api::plugins::PortState {
    fn to_json(&self) -> Json {
        match self {
            Self::None => tagged("none", None),
            Self::Suggested => tagged("suggested", None),
            Self::Project => tagged("project", None),
            Self::Active => tagged("active", None),
            Self::Stale(value) => tagged("stale", Some(value.to_json())),
            Self::FellBack(value) => tagged("fell-back", Some(value.to_json())),
        }
    }
}

impl FromJson for api::plugins::PortState {
    fn from_json(value: &Json, at: &str) -> Result<Self, String> {
        let (tag, val) = variant(value, at)?;
        match tag {
            "none" => Ok(Self::None),
            "suggested" => Ok(Self::Suggested),
            "project" => Ok(Self::Project),
            "active" => Ok(Self::Active),
            "stale" => Ok(Self::Stale(FromJson::from_json(val, &format!("{at}.val"))?)),
            "fell-back" => Ok(Self::FellBack(FromJson::from_json(
                val,
                &format!("{at}.val"),
            )?)),
            other => Err(format!("{at}.tag: port-state has no case `{other}`")),
        }
    }
}

impl super::json::Zero for api::plugins::PortState {
    fn zero() -> Self {
        Self::None
    }
}

impl ToJson for api::plugins::PermissionLine {
    fn to_json(&self) -> Json {
        let mut map = Map::new();
        put(&mut map, "text", self.text.to_json());
        put(&mut map, "granted", self.granted.to_json());
        put(&mut map, "new", self.new.to_json());
        put(&mut map, "dangerous", self.dangerous.to_json());
        Json::Object(map)
    }
}

impl FromJson for api::plugins::PermissionLine {
    fn from_json(value: &Json, at: &str) -> Result<Self, String> {
        let map = object(value, at)?;
        Ok(Self {
            text: field(map, "text", at)?,
            granted: field(map, "granted", at)?,
            new: field(map, "new", at)?,
            dangerous: field(map, "dangerous", at)?,
        })
    }
}

impl super::json::Zero for api::plugins::PermissionLine {
    fn zero() -> Self {
        Self {
            text: super::json::Zero::zero(),
            granted: super::json::Zero::zero(),
            new: super::json::Zero::zero(),
            dangerous: super::json::Zero::zero(),
        }
    }
}

impl ToJson for api::plugins::PluginSummary {
    fn to_json(&self) -> Json {
        let mut map = Map::new();
        put(&mut map, "id", self.id.to_json());
        put(&mut map, "name", self.name.to_json());
        put(&mut map, "author", self.author.to_json());
        put(&mut map, "version", self.version.to_json());
        put(&mut map, "origin", self.origin.to_json());
        put(&mut map, "state", self.state.to_json());
        put(&mut map, "frozen", self.frozen.to_json());
        put(&mut map, "draftDiffers", self.draft_differs.to_json());
        put(&mut map, "folder", self.folder.to_json());
        put(&mut map, "owner", self.owner.to_json());
        put(&mut map, "problems", self.problems.to_json());
        put(&mut map, "permissions", self.permissions.to_json());
        put(&mut map, "asking", self.asking.to_json());
        put(&mut map, "account", self.account.to_json());
        put(&mut map, "recording", self.recording.to_json());
        put(&mut map, "port", self.port.to_json());
        Json::Object(map)
    }
}

impl FromJson for api::plugins::PluginSummary {
    fn from_json(value: &Json, at: &str) -> Result<Self, String> {
        let map = object(value, at)?;
        Ok(Self {
            id: field(map, "id", at)?,
            name: field(map, "name", at)?,
            author: field(map, "author", at)?,
            version: field(map, "version", at)?,
            origin: field(map, "origin", at)?,
            state: field(map, "state", at)?,
            frozen: field(map, "frozen", at)?,
            draft_differs: field(map, "draftDiffers", at)?,
            folder: field(map, "folder", at)?,
            owner: field(map, "owner", at)?,
            problems: field(map, "problems", at)?,
            permissions: field(map, "permissions", at)?,
            asking: field(map, "asking", at)?,
            account: field(map, "account", at)?,
            recording: field(map, "recording", at)?,
            port: field(map, "port", at)?,
        })
    }
}

impl super::json::Zero for api::plugins::PluginSummary {
    fn zero() -> Self {
        Self {
            id: super::json::Zero::zero(),
            name: super::json::Zero::zero(),
            author: super::json::Zero::zero(),
            version: super::json::Zero::zero(),
            origin: super::json::Zero::zero(),
            state: super::json::Zero::zero(),
            frozen: super::json::Zero::zero(),
            draft_differs: super::json::Zero::zero(),
            folder: super::json::Zero::zero(),
            owner: super::json::Zero::zero(),
            problems: super::json::Zero::zero(),
            permissions: super::json::Zero::zero(),
            asking: super::json::Zero::zero(),
            account: super::json::Zero::zero(),
            recording: super::json::Zero::zero(),
            port: super::json::Zero::zero(),
        }
    }
}

impl ToJson for api::plugins::ConsoleLevel {
    fn to_json(&self) -> Json {
        Json::String(
            match self {
                Self::Debug => "debug",
                Self::Info => "info",
                Self::Warn => "warn",
                Self::Error => "error",
            }
            .to_owned(),
        )
    }
}

impl FromJson for api::plugins::ConsoleLevel {
    fn from_json(value: &Json, at: &str) -> Result<Self, String> {
        match value.as_str() {
            Some("debug") => Ok(Self::Debug),
            Some("info") => Ok(Self::Info),
            Some("warn") => Ok(Self::Warn),
            Some("error") => Ok(Self::Error),
            _ => Err(format!("{at}: expected one of debug, info, warn, error")),
        }
    }
}

impl super::json::Zero for api::plugins::ConsoleLevel {
    fn zero() -> Self {
        Self::Debug
    }
}

impl ToJson for api::plugins::ConsoleEntry {
    fn to_json(&self) -> Json {
        let mut map = Map::new();
        put(&mut map, "level", self.level.to_json());
        put(&mut map, "text", self.text.to_json());
        Json::Object(map)
    }
}

impl FromJson for api::plugins::ConsoleEntry {
    fn from_json(value: &Json, at: &str) -> Result<Self, String> {
        let map = object(value, at)?;
        Ok(Self {
            level: field(map, "level", at)?,
            text: field(map, "text", at)?,
        })
    }
}

impl super::json::Zero for api::plugins::ConsoleEntry {
    fn zero() -> Self {
        Self {
            level: super::json::Zero::zero(),
            text: super::json::Zero::zero(),
        }
    }
}

/// Every function of the world, the services first, with what a recording keeps of it (`crates/plugin_api/recording-classes.txt`).
pub(crate) const FUNCTIONS: &[Function] = &[
    Function {
        name: "documents.open-documents",
        handler: false,
        is_async: false,
        params: &[],
        class: Class::Whole,
        kind: None,
        parts: &[],
    },
    Function {
        name: "documents.active",
        handler: false,
        is_async: false,
        params: &[],
        class: Class::Whole,
        kind: None,
        parts: &[],
    },
    Function {
        name: "documents.language-of",
        handler: false,
        is_async: false,
        params: &["path"],
        class: Class::Whole,
        kind: None,
        parts: &[],
    },
    Function {
        name: "documents.text",
        handler: false,
        is_async: false,
        params: &["path"],
        class: Class::Marked,
        kind: Some(Kind::Outside),
        parts: &["answer.text"],
    },
    Function {
        name: "documents.read",
        handler: false,
        is_async: true,
        params: &["path"],
        class: Class::Marked,
        kind: Some(Kind::Outside),
        parts: &["answer.ok"],
    },
    Function {
        name: "documents.apply",
        handler: false,
        is_async: true,
        params: &["edits"],
        class: Class::Marked,
        kind: Some(Kind::Outside),
        parts: &["args.edits.*.edits.*.newText"],
    },
    Function {
        name: "documents.save",
        handler: false,
        is_async: true,
        params: &["paths"],
        class: Class::Whole,
        kind: None,
        parts: &[],
    },
    Function {
        name: "diagnostics.publish",
        handler: false,
        is_async: false,
        params: &["provider", "path", "version", "diagnostics"],
        class: Class::Whole,
        kind: None,
        parts: &[],
    },
    Function {
        name: "commands.execute",
        handler: false,
        is_async: false,
        params: &["command", "args"],
        class: Class::Whole,
        kind: None,
        parts: &[],
    },
    Function {
        name: "settings.get",
        handler: false,
        is_async: false,
        params: &["key"],
        class: Class::Whole,
        kind: None,
        parts: &[],
    },
    Function {
        name: "tool-windows.refresh",
        handler: false,
        is_async: false,
        params: &["window", "parent"],
        class: Class::Whole,
        kind: None,
        parts: &[],
    },
    Function {
        name: "tool-windows.show",
        handler: false,
        is_async: false,
        params: &["window", "focus"],
        class: Class::Whole,
        kind: None,
        parts: &[],
    },
    Function {
        name: "tool-windows.toggle",
        handler: false,
        is_async: false,
        params: &["window"],
        class: Class::Whole,
        kind: None,
        parts: &[],
    },
    Function {
        name: "tool-windows.select",
        handler: false,
        is_async: false,
        params: &["window", "node"],
        class: Class::Whole,
        kind: None,
        parts: &[],
    },
    Function {
        name: "project.root",
        handler: false,
        is_async: true,
        params: &[],
        class: Class::Whole,
        kind: None,
        parts: &[],
    },
    Function {
        name: "project.read-directory",
        handler: false,
        is_async: true,
        params: &["path"],
        class: Class::Whole,
        kind: None,
        parts: &[],
    },
    Function {
        name: "project.read-times",
        handler: false,
        is_async: true,
        params: &["path"],
        class: Class::Whole,
        kind: None,
        parts: &[],
    },
    Function {
        name: "project.absolute-path",
        handler: false,
        is_async: false,
        params: &["path"],
        class: Class::Whole,
        kind: None,
        parts: &[],
    },
    Function {
        name: "project.is-trusted",
        handler: false,
        is_async: false,
        params: &[],
        class: Class::Whole,
        kind: None,
        parts: &[],
    },
    Function {
        name: "search.add",
        handler: false,
        is_async: false,
        params: &["run", "results"],
        class: Class::Whole,
        kind: None,
        parts: &[],
    },
    Function {
        name: "status-bar.update",
        handler: false,
        is_async: false,
        params: &["item", "status"],
        class: Class::Whole,
        kind: None,
        parts: &[],
    },
    Function {
        name: "status-bar.progress",
        handler: false,
        is_async: false,
        params: &["report"],
        class: Class::Whole,
        kind: None,
        parts: &[],
    },
    Function {
        name: "notifications.show",
        handler: false,
        is_async: false,
        params: &["notification", "arguments"],
        class: Class::Whole,
        kind: None,
        parts: &[],
    },
    Function {
        name: "notifications.hide",
        handler: false,
        is_async: false,
        params: &["notification"],
        class: Class::Whole,
        kind: None,
        parts: &[],
    },
    Function {
        name: "background.start",
        handler: false,
        is_async: false,
        params: &["task"],
        class: Class::Whole,
        kind: None,
        parts: &[],
    },
    Function {
        name: "background.sleep",
        handler: false,
        is_async: true,
        params: &["milliseconds"],
        class: Class::Whole,
        kind: None,
        parts: &[],
    },
    Function {
        name: "background.finish-before-leaving",
        handler: false,
        is_async: false,
        params: &["task", "doing"],
        class: Class::Whole,
        kind: None,
        parts: &[],
    },
    Function {
        name: "background.take-turn",
        handler: false,
        is_async: true,
        params: &["task"],
        class: Class::Whole,
        kind: None,
        parts: &[],
    },
    Function {
        name: "background.end-turn",
        handler: false,
        is_async: false,
        params: &["task"],
        class: Class::Whole,
        kind: None,
        parts: &[],
    },
    Function {
        name: "background.want-turn",
        handler: false,
        is_async: false,
        params: &["task"],
        class: Class::Whole,
        kind: None,
        parts: &[],
    },
    Function {
        name: "processes.start",
        handler: false,
        is_async: true,
        params: &["process", "command"],
        class: Class::Whole,
        kind: None,
        parts: &[],
    },
    Function {
        name: "processes.write",
        handler: false,
        is_async: false,
        params: &["process", "data"],
        class: Class::Whole,
        kind: None,
        parts: &[],
    },
    Function {
        name: "processes.close-input",
        handler: false,
        is_async: false,
        params: &["process"],
        class: Class::Whole,
        kind: None,
        parts: &[],
    },
    Function {
        name: "processes.read",
        handler: false,
        is_async: true,
        params: &["process"],
        class: Class::Whole,
        kind: None,
        parts: &[],
    },
    Function {
        name: "processes.kill",
        handler: false,
        is_async: false,
        params: &["process"],
        class: Class::Whole,
        kind: None,
        parts: &[],
    },
    Function {
        name: "processes.finish-before-leaving",
        handler: false,
        is_async: false,
        params: &["process", "doing"],
        class: Class::Whole,
        kind: None,
        parts: &[],
    },
    Function {
        name: "processes.resize",
        handler: false,
        is_async: false,
        params: &["process", "size"],
        class: Class::Whole,
        kind: None,
        parts: &[],
    },
    Function {
        name: "processes.foreground",
        handler: false,
        is_async: false,
        params: &["process"],
        class: Class::Whole,
        kind: None,
        parts: &[],
    },
    Function {
        name: "downloads.fetch",
        handler: false,
        is_async: true,
        params: &["download"],
        class: Class::Whole,
        kind: None,
        parts: &[],
    },
    Function {
        name: "downloads.find",
        handler: false,
        is_async: true,
        params: &["download"],
        class: Class::Whole,
        kind: None,
        parts: &[],
    },
    Function {
        name: "native-views.open",
        handler: false,
        is_async: false,
        params: &["view", "key", "focus"],
        class: Class::Whole,
        kind: None,
        parts: &[],
    },
    Function {
        name: "native-views.close",
        handler: false,
        is_async: false,
        params: &["view", "key"],
        class: Class::Whole,
        kind: None,
        parts: &[],
    },
    Function {
        name: "vcs.set-statuses",
        handler: false,
        is_async: false,
        params: &["provider", "statuses"],
        class: Class::Whole,
        kind: None,
        parts: &[],
    },
    Function {
        name: "vcs.bases-changed",
        handler: false,
        is_async: false,
        params: &["provider", "paths"],
        class: Class::Whole,
        kind: None,
        parts: &[],
    },
    Function {
        name: "vcs.watch",
        handler: false,
        is_async: false,
        params: &["provider", "directories"],
        class: Class::Whole,
        kind: None,
        parts: &[],
    },
    Function {
        name: "pick-lists.show",
        handler: false,
        is_async: false,
        params: &["list", "context", "anchor"],
        class: Class::Whole,
        kind: None,
        parts: &[],
    },
    Function {
        name: "dialogs.ask-text",
        handler: false,
        is_async: false,
        params: &["prompt", "initial", "error", "arguments"],
        class: Class::Whole,
        kind: None,
        parts: &[],
    },
    Function {
        name: "dialogs.confirm",
        handler: false,
        is_async: false,
        params: &["confirmation", "texts", "arguments"],
        class: Class::Whole,
        kind: None,
        parts: &[],
    },
    Function {
        name: "terminals.run",
        handler: false,
        is_async: true,
        params: &["title", "command"],
        class: Class::Whole,
        kind: None,
        parts: &[],
    },
    Function {
        name: "terminals.wait",
        handler: false,
        is_async: true,
        params: &["run"],
        class: Class::Whole,
        kind: None,
        parts: &[],
    },
    Function {
        name: "terminals.stop",
        handler: false,
        is_async: false,
        params: &["run"],
        class: Class::Whole,
        kind: None,
        parts: &[],
    },
    Function {
        name: "terminals.ended",
        handler: false,
        is_async: false,
        params: &["provider", "run", "code"],
        class: Class::Whole,
        kind: None,
        parts: &[],
    },
    Function {
        name: "system.open-url",
        handler: false,
        is_async: true,
        params: &["url"],
        class: Class::Whole,
        kind: None,
        parts: &[],
    },
    Function {
        name: "storage.get",
        handler: false,
        is_async: false,
        params: &["store", "key"],
        class: Class::Whole,
        kind: None,
        parts: &[],
    },
    Function {
        name: "storage.keys",
        handler: false,
        is_async: false,
        params: &["store", "prefix"],
        class: Class::Whole,
        kind: None,
        parts: &[],
    },
    Function {
        name: "storage.set",
        handler: false,
        is_async: false,
        params: &["store", "key", "value"],
        class: Class::Whole,
        kind: None,
        parts: &[],
    },
    Function {
        name: "storage.flush",
        handler: false,
        is_async: true,
        params: &["store"],
        class: Class::Whole,
        kind: None,
        parts: &[],
    },
    Function {
        name: "clipboard.read-text",
        handler: false,
        is_async: true,
        params: &[],
        class: Class::Withheld,
        kind: Some(Kind::Clipboard),
        parts: &["answer.ok"],
    },
    Function {
        name: "clipboard.write-text",
        handler: false,
        is_async: true,
        params: &["text"],
        class: Class::Withheld,
        kind: Some(Kind::Clipboard),
        parts: &["args.text"],
    },
    Function {
        name: "secrets.get",
        handler: false,
        is_async: true,
        params: &["name"],
        class: Class::Withheld,
        kind: Some(Kind::Secret),
        parts: &["answer.ok"],
    },
    Function {
        name: "secrets.set",
        handler: false,
        is_async: true,
        params: &["name", "value"],
        class: Class::Withheld,
        kind: Some(Kind::Secret),
        parts: &["args.value"],
    },
    Function {
        name: "secrets.delete",
        handler: false,
        is_async: true,
        params: &["name"],
        class: Class::Whole,
        kind: None,
        parts: &[],
    },
    Function {
        name: "leaving.mark",
        handler: false,
        is_async: false,
        params: &["doing"],
        class: Class::Whole,
        kind: None,
        parts: &[],
    },
    Function {
        name: "decorations.set",
        handler: false,
        is_async: false,
        params: &["source", "path", "version", "decorations"],
        class: Class::Whole,
        kind: None,
        parts: &[],
    },
    Function {
        name: "plugins.all",
        handler: false,
        is_async: false,
        params: &[],
        class: Class::Whole,
        kind: None,
        parts: &[],
    },
    Function {
        name: "plugins.console",
        handler: false,
        is_async: false,
        params: &["plugin", "count"],
        class: Class::Whole,
        kind: None,
        parts: &[],
    },
    Function {
        name: "plugins.changed",
        handler: false,
        is_async: true,
        params: &["after"],
        class: Class::Whole,
        kind: None,
        parts: &[],
    },
    Function {
        name: "plugins.reload",
        handler: false,
        is_async: true,
        params: &["plugin"],
        class: Class::Whole,
        kind: None,
        parts: &[],
    },
    Function {
        name: "plugins.set-enabled",
        handler: false,
        is_async: true,
        params: &["plugin", "enabled"],
        class: Class::Whole,
        kind: None,
        parts: &[],
    },
    Function {
        name: "plugins.freeze",
        handler: false,
        is_async: true,
        params: &["plugin"],
        class: Class::Whole,
        kind: None,
        parts: &[],
    },
    Function {
        name: "plugins.unfreeze",
        handler: false,
        is_async: true,
        params: &["plugin"],
        class: Class::Whole,
        kind: None,
        parts: &[],
    },
    Function {
        name: "plugins.show-folder",
        handler: false,
        is_async: true,
        params: &["plugin"],
        class: Class::Whole,
        kind: None,
        parts: &[],
    },
    Function {
        name: "plugins.start-recording",
        handler: false,
        is_async: true,
        params: &["plugin"],
        class: Class::Whole,
        kind: None,
        parts: &[],
    },
    Function {
        name: "plugins.stop-recording",
        handler: false,
        is_async: true,
        params: &["plugin"],
        class: Class::Whole,
        kind: None,
        parts: &[],
    },
    Function {
        name: "plugins.agent-session",
        handler: false,
        is_async: true,
        params: &["agent", "program", "arguments"],
        class: Class::Whole,
        kind: None,
        parts: &[],
    },
    Function {
        name: "command-handler.run",
        handler: true,
        is_async: true,
        params: &["command", "args"],
        class: Class::Withheld,
        kind: Some(Kind::Typed),
        parts: &["args.args.*[typed].value.val"],
    },
    Function {
        name: "settings-handler.changed",
        handler: true,
        is_async: true,
        params: &["key", "value"],
        class: Class::Whole,
        kind: None,
        parts: &[],
    },
    Function {
        name: "tool-window-handler.tree-children",
        handler: true,
        is_async: true,
        params: &["window", "parent"],
        class: Class::Whole,
        kind: None,
        parts: &[],
    },
    Function {
        name: "tool-window-handler.list-items",
        handler: true,
        is_async: true,
        params: &["window"],
        class: Class::Whole,
        kind: None,
        parts: &[],
    },
    Function {
        name: "tool-window-handler.text",
        handler: true,
        is_async: true,
        params: &["window"],
        class: Class::Whole,
        kind: None,
        parts: &[],
    },
    Function {
        name: "tool-window-handler.table-rows",
        handler: true,
        is_async: true,
        params: &["window", "sort", "first", "count"],
        class: Class::Whole,
        kind: None,
        parts: &[],
    },
    Function {
        name: "tool-window-handler.form",
        handler: true,
        is_async: true,
        params: &["window"],
        class: Class::Whole,
        kind: None,
        parts: &[],
    },
    Function {
        name: "tool-window-handler.event",
        handler: true,
        is_async: true,
        params: &["window", "event"],
        class: Class::Whole,
        kind: None,
        parts: &[],
    },
    Function {
        name: "document-handler.event",
        handler: true,
        is_async: true,
        params: &["event"],
        class: Class::Marked,
        kind: Some(Kind::Outside),
        parts: &["args.event.val.edits.*.newText"],
    },
    Function {
        name: "project-handler.event",
        handler: true,
        is_async: true,
        params: &["event"],
        class: Class::Whole,
        kind: None,
        parts: &[],
    },
    Function {
        name: "language-handler.complete",
        handler: true,
        is_async: true,
        params: &["provider", "place", "trigger"],
        class: Class::Whole,
        kind: None,
        parts: &[],
    },
    Function {
        name: "language-handler.resolve-completion",
        handler: true,
        is_async: true,
        params: &["provider", "document", "data"],
        class: Class::Whole,
        kind: None,
        parts: &[],
    },
    Function {
        name: "language-handler.hover",
        handler: true,
        is_async: true,
        params: &["provider", "place"],
        class: Class::Whole,
        kind: None,
        parts: &[],
    },
    Function {
        name: "language-handler.signatures",
        handler: true,
        is_async: true,
        params: &["provider", "place", "reason"],
        class: Class::Whole,
        kind: None,
        parts: &[],
    },
    Function {
        name: "language-handler.locate",
        handler: true,
        is_async: true,
        params: &["provider", "place", "target"],
        class: Class::Whole,
        kind: None,
        parts: &[],
    },
    Function {
        name: "language-handler.prepare-rename",
        handler: true,
        is_async: true,
        params: &["provider", "place"],
        class: Class::Whole,
        kind: None,
        parts: &[],
    },
    Function {
        name: "language-handler.rename",
        handler: true,
        is_async: true,
        params: &["provider", "place", "newName"],
        class: Class::Whole,
        kind: None,
        parts: &[],
    },
    Function {
        name: "language-handler.code-actions",
        handler: true,
        is_async: true,
        params: &["provider", "document", "range", "kind"],
        class: Class::Whole,
        kind: None,
        parts: &[],
    },
    Function {
        name: "language-handler.resolve-code-action",
        handler: true,
        is_async: true,
        params: &["provider", "document", "data"],
        class: Class::Marked,
        kind: Some(Kind::Outside),
        parts: &["answer.ok.*.edits.*.newText"],
    },
    Function {
        name: "language-handler.format",
        handler: true,
        is_async: true,
        params: &["provider", "document", "range"],
        class: Class::Marked,
        kind: Some(Kind::Outside),
        parts: &["answer.ok.*.newText"],
    },
    Function {
        name: "language-handler.document-symbols",
        handler: true,
        is_async: true,
        params: &["provider", "document"],
        class: Class::Whole,
        kind: None,
        parts: &[],
    },
    Function {
        name: "language-handler.line-marks",
        handler: true,
        is_async: true,
        params: &["provider", "document", "lines"],
        class: Class::Whole,
        kind: None,
        parts: &[],
    },
    Function {
        name: "search-handler.search",
        handler: true,
        is_async: true,
        params: &["source", "query"],
        class: Class::Whole,
        kind: None,
        parts: &[],
    },
    Function {
        name: "background-handler.run",
        handler: true,
        is_async: true,
        params: &["task"],
        class: Class::Whole,
        kind: None,
        parts: &[],
    },
    Function {
        name: "vcs-handler.base",
        handler: true,
        is_async: true,
        params: &["provider", "path"],
        class: Class::Whole,
        kind: None,
        parts: &[],
    },
    Function {
        name: "vcs-handler.annotations",
        handler: true,
        is_async: true,
        params: &["provider", "path"],
        class: Class::Whole,
        kind: None,
        parts: &[],
    },
    Function {
        name: "vcs-handler.event",
        handler: true,
        is_async: true,
        params: &["provider", "event"],
        class: Class::Whole,
        kind: None,
        parts: &[],
    },
    Function {
        name: "pick-list-handler.items",
        handler: true,
        is_async: true,
        params: &["list", "context"],
        class: Class::Whole,
        kind: None,
        parts: &[],
    },
    Function {
        name: "terminal-handler.run",
        handler: true,
        is_async: true,
        params: &["provider", "run", "title", "command"],
        class: Class::Whole,
        kind: None,
        parts: &[],
    },
    Function {
        name: "terminal-handler.stop",
        handler: true,
        is_async: true,
        params: &["provider", "run"],
        class: Class::Whole,
        kind: None,
        parts: &[],
    },
];

/// The arguments and the answer of a recorded call of `function` read into the types of the contract and written again; an error says where a value is not one of its type.
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) fn read_back(
    function: &str,
    args: &Json,
    answer: &Json,
) -> Result<(Json, Json), String> {
    let map = object(args, "args")?;
    match function {
        "documents.open-documents" => {
            let args = Map::new();
            let answer: Vec<api::documents::Document> = FromJson::from_json(answer, "answer")?;
            Ok((Json::Object(args), answer.to_json()))
        }
        "documents.active" => {
            let args = Map::new();
            let answer: Option<api::documents::ActiveEditor> =
                FromJson::from_json(answer, "answer")?;
            Ok((Json::Object(args), answer.to_json()))
        }
        "documents.language-of" => {
            let mut args = Map::new();
            let value: String = field(map, "path", "args")?;
            put(&mut args, "path", value.to_json());
            let answer: String = FromJson::from_json(answer, "answer")?;
            Ok((Json::Object(args), answer.to_json()))
        }
        "documents.text" => {
            let mut args = Map::new();
            let value: String = field(map, "path", "args")?;
            put(&mut args, "path", value.to_json());
            let answer: Option<api::documents::DocumentText> =
                FromJson::from_json(answer, "answer")?;
            Ok((Json::Object(args), answer.to_json()))
        }
        "documents.read" => {
            let mut args = Map::new();
            let value: String = field(map, "path", "args")?;
            put(&mut args, "path", value.to_json());
            let answer: Result<String, api::errors::ApiError> =
                FromJson::from_json(answer, "answer")?;
            Ok((Json::Object(args), answer.to_json()))
        }
        "documents.apply" => {
            let mut args = Map::new();
            let value: Vec<api::documents::DocumentEdits> = field(map, "edits", "args")?;
            put(&mut args, "edits", value.to_json());
            let answer: Result<(), api::errors::ApiError> = FromJson::from_json(answer, "answer")?;
            Ok((Json::Object(args), answer.to_json()))
        }
        "documents.save" => {
            let mut args = Map::new();
            let value: Vec<String> = field(map, "paths", "args")?;
            put(&mut args, "paths", value.to_json());
            let answer: Result<(), api::errors::ApiError> = FromJson::from_json(answer, "answer")?;
            Ok((Json::Object(args), answer.to_json()))
        }
        "diagnostics.publish" => {
            let mut args = Map::new();
            let value: String = field(map, "provider", "args")?;
            put(&mut args, "provider", value.to_json());
            let value: String = field(map, "path", "args")?;
            put(&mut args, "path", value.to_json());
            let value: Option<u32> = field(map, "version", "args")?;
            put(&mut args, "version", value.to_json());
            let value: Vec<api::diagnostics::Diagnostic> = field(map, "diagnostics", "args")?;
            put(&mut args, "diagnostics", value.to_json());
            let answer: Result<(), api::errors::ApiError> = FromJson::from_json(answer, "answer")?;
            Ok((Json::Object(args), answer.to_json()))
        }
        "commands.execute" => {
            let mut args = Map::new();
            let value: String = field(map, "command", "args")?;
            put(&mut args, "command", value.to_json());
            let value: Vec<api::commands::Argument> = field(map, "args", "args")?;
            put(&mut args, "args", value.to_json());
            let answer: Result<(), api::errors::ApiError> = FromJson::from_json(answer, "answer")?;
            Ok((Json::Object(args), answer.to_json()))
        }
        "settings.get" => {
            let mut args = Map::new();
            let value: String = field(map, "key", "args")?;
            put(&mut args, "key", value.to_json());
            let answer: Result<api::values::Value, api::errors::ApiError> =
                FromJson::from_json(answer, "answer")?;
            Ok((Json::Object(args), answer.to_json()))
        }
        "tool-windows.refresh" => {
            let mut args = Map::new();
            let value: String = field(map, "window", "args")?;
            put(&mut args, "window", value.to_json());
            let value: Option<String> = field(map, "parent", "args")?;
            put(&mut args, "parent", value.to_json());
            let answer: Result<(), api::errors::ApiError> = FromJson::from_json(answer, "answer")?;
            Ok((Json::Object(args), answer.to_json()))
        }
        "tool-windows.show" => {
            let mut args = Map::new();
            let value: String = field(map, "window", "args")?;
            put(&mut args, "window", value.to_json());
            let value: bool = field(map, "focus", "args")?;
            put(&mut args, "focus", value.to_json());
            let answer: Result<(), api::errors::ApiError> = FromJson::from_json(answer, "answer")?;
            Ok((Json::Object(args), answer.to_json()))
        }
        "tool-windows.toggle" => {
            let mut args = Map::new();
            let value: String = field(map, "window", "args")?;
            put(&mut args, "window", value.to_json());
            let answer: Result<(), api::errors::ApiError> = FromJson::from_json(answer, "answer")?;
            Ok((Json::Object(args), answer.to_json()))
        }
        "tool-windows.select" => {
            let mut args = Map::new();
            let value: String = field(map, "window", "args")?;
            put(&mut args, "window", value.to_json());
            let value: String = field(map, "node", "args")?;
            put(&mut args, "node", value.to_json());
            let answer: Result<(), api::errors::ApiError> = FromJson::from_json(answer, "answer")?;
            Ok((Json::Object(args), answer.to_json()))
        }
        "project.root" => {
            let args = Map::new();
            let answer: String = FromJson::from_json(answer, "answer")?;
            Ok((Json::Object(args), answer.to_json()))
        }
        "project.read-directory" => {
            let mut args = Map::new();
            let value: String = field(map, "path", "args")?;
            put(&mut args, "path", value.to_json());
            let answer: Result<Vec<api::project::DirectoryEntry>, api::errors::ApiError> =
                FromJson::from_json(answer, "answer")?;
            Ok((Json::Object(args), answer.to_json()))
        }
        "project.read-times" => {
            let mut args = Map::new();
            let value: String = field(map, "path", "args")?;
            put(&mut args, "path", value.to_json());
            let answer: Result<Vec<api::project::EntryTime>, api::errors::ApiError> =
                FromJson::from_json(answer, "answer")?;
            Ok((Json::Object(args), answer.to_json()))
        }
        "project.absolute-path" => {
            let mut args = Map::new();
            let value: String = field(map, "path", "args")?;
            put(&mut args, "path", value.to_json());
            let answer: Result<String, api::errors::ApiError> =
                FromJson::from_json(answer, "answer")?;
            Ok((Json::Object(args), answer.to_json()))
        }
        "project.is-trusted" => {
            let args = Map::new();
            let answer: bool = FromJson::from_json(answer, "answer")?;
            Ok((Json::Object(args), answer.to_json()))
        }
        "search.add" => {
            let mut args = Map::new();
            let value: u32 = field(map, "run", "args")?;
            put(&mut args, "run", value.to_json());
            let value: Vec<api::search::SearchResult> = field(map, "results", "args")?;
            put(&mut args, "results", value.to_json());
            let answer: Result<bool, api::errors::ApiError> =
                FromJson::from_json(answer, "answer")?;
            Ok((Json::Object(args), answer.to_json()))
        }
        "status-bar.update" => {
            let mut args = Map::new();
            let value: String = field(map, "item", "args")?;
            put(&mut args, "item", value.to_json());
            let value: Option<api::status_bar::Status> = field(map, "status", "args")?;
            put(&mut args, "status", value.to_json());
            let answer: Result<(), api::errors::ApiError> = FromJson::from_json(answer, "answer")?;
            Ok((Json::Object(args), answer.to_json()))
        }
        "status-bar.progress" => {
            let mut args = Map::new();
            let value: Option<api::status_bar::ProgressReport> = field(map, "report", "args")?;
            put(&mut args, "report", value.to_json());
            let answer: Result<(), api::errors::ApiError> = FromJson::from_json(answer, "answer")?;
            Ok((Json::Object(args), answer.to_json()))
        }
        "notifications.show" => {
            let mut args = Map::new();
            let value: String = field(map, "notification", "args")?;
            put(&mut args, "notification", value.to_json());
            let value: Vec<api::texts::MessageArgument> = field(map, "arguments", "args")?;
            put(&mut args, "arguments", value.to_json());
            let answer: Result<(), api::errors::ApiError> = FromJson::from_json(answer, "answer")?;
            Ok((Json::Object(args), answer.to_json()))
        }
        "notifications.hide" => {
            let mut args = Map::new();
            let value: String = field(map, "notification", "args")?;
            put(&mut args, "notification", value.to_json());
            let answer: Result<(), api::errors::ApiError> = FromJson::from_json(answer, "answer")?;
            Ok((Json::Object(args), answer.to_json()))
        }
        "background.start" => {
            let mut args = Map::new();
            let value: String = field(map, "task", "args")?;
            put(&mut args, "task", value.to_json());
            let answer: Result<(), api::errors::ApiError> = FromJson::from_json(answer, "answer")?;
            Ok((Json::Object(args), answer.to_json()))
        }
        "background.sleep" => {
            let mut args = Map::new();
            let value: u32 = field(map, "milliseconds", "args")?;
            put(&mut args, "milliseconds", value.to_json());
            let answer: () = FromJson::from_json(answer, "answer")?;
            Ok((Json::Object(args), answer.to_json()))
        }
        "background.finish-before-leaving" => {
            let mut args = Map::new();
            let value: String = field(map, "task", "args")?;
            put(&mut args, "task", value.to_json());
            let value: Option<api::texts::Message> = field(map, "doing", "args")?;
            put(&mut args, "doing", value.to_json());
            let answer: Result<(), api::errors::ApiError> = FromJson::from_json(answer, "answer")?;
            Ok((Json::Object(args), answer.to_json()))
        }
        "background.take-turn" => {
            let mut args = Map::new();
            let value: String = field(map, "task", "args")?;
            put(&mut args, "task", value.to_json());
            let answer: Result<(), api::errors::ApiError> = FromJson::from_json(answer, "answer")?;
            Ok((Json::Object(args), answer.to_json()))
        }
        "background.end-turn" => {
            let mut args = Map::new();
            let value: String = field(map, "task", "args")?;
            put(&mut args, "task", value.to_json());
            let answer: Result<(), api::errors::ApiError> = FromJson::from_json(answer, "answer")?;
            Ok((Json::Object(args), answer.to_json()))
        }
        "background.want-turn" => {
            let mut args = Map::new();
            let value: String = field(map, "task", "args")?;
            put(&mut args, "task", value.to_json());
            let answer: Result<(), api::errors::ApiError> = FromJson::from_json(answer, "answer")?;
            Ok((Json::Object(args), answer.to_json()))
        }
        "processes.start" => {
            let mut args = Map::new();
            let value: String = field(map, "process", "args")?;
            put(&mut args, "process", value.to_json());
            let value: api::processes::ProcessCommand = field(map, "command", "args")?;
            put(&mut args, "command", value.to_json());
            let answer: Result<u32, api::errors::ApiError> = FromJson::from_json(answer, "answer")?;
            Ok((Json::Object(args), answer.to_json()))
        }
        "processes.write" => {
            let mut args = Map::new();
            let value: u32 = field(map, "process", "args")?;
            put(&mut args, "process", value.to_json());
            let value: Vec<u8> = field(map, "data", "args")?;
            put(&mut args, "data", value.to_json());
            let answer: Result<(), api::errors::ApiError> = FromJson::from_json(answer, "answer")?;
            Ok((Json::Object(args), answer.to_json()))
        }
        "processes.close-input" => {
            let mut args = Map::new();
            let value: u32 = field(map, "process", "args")?;
            put(&mut args, "process", value.to_json());
            let answer: Result<(), api::errors::ApiError> = FromJson::from_json(answer, "answer")?;
            Ok((Json::Object(args), answer.to_json()))
        }
        "processes.read" => {
            let mut args = Map::new();
            let value: u32 = field(map, "process", "args")?;
            put(&mut args, "process", value.to_json());
            let answer: Result<api::processes::ProcessOutput, api::errors::ApiError> =
                FromJson::from_json(answer, "answer")?;
            Ok((Json::Object(args), answer.to_json()))
        }
        "processes.kill" => {
            let mut args = Map::new();
            let value: u32 = field(map, "process", "args")?;
            put(&mut args, "process", value.to_json());
            let answer: Result<(), api::errors::ApiError> = FromJson::from_json(answer, "answer")?;
            Ok((Json::Object(args), answer.to_json()))
        }
        "processes.finish-before-leaving" => {
            let mut args = Map::new();
            let value: u32 = field(map, "process", "args")?;
            put(&mut args, "process", value.to_json());
            let value: api::texts::Message = field(map, "doing", "args")?;
            put(&mut args, "doing", value.to_json());
            let answer: Result<(), api::errors::ApiError> = FromJson::from_json(answer, "answer")?;
            Ok((Json::Object(args), answer.to_json()))
        }
        "processes.resize" => {
            let mut args = Map::new();
            let value: u32 = field(map, "process", "args")?;
            put(&mut args, "process", value.to_json());
            let value: api::processes::TerminalSize = field(map, "size", "args")?;
            put(&mut args, "size", value.to_json());
            let answer: Result<(), api::errors::ApiError> = FromJson::from_json(answer, "answer")?;
            Ok((Json::Object(args), answer.to_json()))
        }
        "processes.foreground" => {
            let mut args = Map::new();
            let value: u32 = field(map, "process", "args")?;
            put(&mut args, "process", value.to_json());
            let answer: Result<Option<api::processes::ForegroundGroup>, api::errors::ApiError> =
                FromJson::from_json(answer, "answer")?;
            Ok((Json::Object(args), answer.to_json()))
        }
        "downloads.fetch" => {
            let mut args = Map::new();
            let value: String = field(map, "download", "args")?;
            put(&mut args, "download", value.to_json());
            let answer: Result<String, api::errors::ApiError> =
                FromJson::from_json(answer, "answer")?;
            Ok((Json::Object(args), answer.to_json()))
        }
        "downloads.find" => {
            let mut args = Map::new();
            let value: String = field(map, "download", "args")?;
            put(&mut args, "download", value.to_json());
            let answer: Result<Option<String>, api::errors::ApiError> =
                FromJson::from_json(answer, "answer")?;
            Ok((Json::Object(args), answer.to_json()))
        }
        "native-views.open" => {
            let mut args = Map::new();
            let value: String = field(map, "view", "args")?;
            put(&mut args, "view", value.to_json());
            let value: String = field(map, "key", "args")?;
            put(&mut args, "key", value.to_json());
            let value: bool = field(map, "focus", "args")?;
            put(&mut args, "focus", value.to_json());
            let answer: Result<(), api::errors::ApiError> = FromJson::from_json(answer, "answer")?;
            Ok((Json::Object(args), answer.to_json()))
        }
        "native-views.close" => {
            let mut args = Map::new();
            let value: String = field(map, "view", "args")?;
            put(&mut args, "view", value.to_json());
            let value: String = field(map, "key", "args")?;
            put(&mut args, "key", value.to_json());
            let answer: Result<(), api::errors::ApiError> = FromJson::from_json(answer, "answer")?;
            Ok((Json::Object(args), answer.to_json()))
        }
        "vcs.set-statuses" => {
            let mut args = Map::new();
            let value: String = field(map, "provider", "args")?;
            put(&mut args, "provider", value.to_json());
            let value: Vec<api::vcs::FileStatus> = field(map, "statuses", "args")?;
            put(&mut args, "statuses", value.to_json());
            let answer: Result<(), api::errors::ApiError> = FromJson::from_json(answer, "answer")?;
            Ok((Json::Object(args), answer.to_json()))
        }
        "vcs.bases-changed" => {
            let mut args = Map::new();
            let value: String = field(map, "provider", "args")?;
            put(&mut args, "provider", value.to_json());
            let value: Option<Vec<String>> = field(map, "paths", "args")?;
            put(&mut args, "paths", value.to_json());
            let answer: Result<(), api::errors::ApiError> = FromJson::from_json(answer, "answer")?;
            Ok((Json::Object(args), answer.to_json()))
        }
        "vcs.watch" => {
            let mut args = Map::new();
            let value: String = field(map, "provider", "args")?;
            put(&mut args, "provider", value.to_json());
            let value: Vec<String> = field(map, "directories", "args")?;
            put(&mut args, "directories", value.to_json());
            let answer: Result<(), api::errors::ApiError> = FromJson::from_json(answer, "answer")?;
            Ok((Json::Object(args), answer.to_json()))
        }
        "pick-lists.show" => {
            let mut args = Map::new();
            let value: String = field(map, "list", "args")?;
            put(&mut args, "list", value.to_json());
            let value: Option<String> = field(map, "context", "args")?;
            put(&mut args, "context", value.to_json());
            let value: api::pick_lists::PickAnchor = field(map, "anchor", "args")?;
            put(&mut args, "anchor", value.to_json());
            let answer: Result<(), api::errors::ApiError> = FromJson::from_json(answer, "answer")?;
            Ok((Json::Object(args), answer.to_json()))
        }
        "dialogs.ask-text" => {
            let mut args = Map::new();
            let value: String = field(map, "prompt", "args")?;
            put(&mut args, "prompt", value.to_json());
            let value: String = field(map, "initial", "args")?;
            put(&mut args, "initial", value.to_json());
            let value: Option<api::texts::Message> = field(map, "error", "args")?;
            put(&mut args, "error", value.to_json());
            let value: Vec<api::commands::Argument> = field(map, "arguments", "args")?;
            put(&mut args, "arguments", value.to_json());
            let answer: Result<(), api::errors::ApiError> = FromJson::from_json(answer, "answer")?;
            Ok((Json::Object(args), answer.to_json()))
        }
        "dialogs.confirm" => {
            let mut args = Map::new();
            let value: String = field(map, "confirmation", "args")?;
            put(&mut args, "confirmation", value.to_json());
            let value: Vec<api::texts::MessageArgument> = field(map, "texts", "args")?;
            put(&mut args, "texts", value.to_json());
            let value: Vec<api::commands::Argument> = field(map, "arguments", "args")?;
            put(&mut args, "arguments", value.to_json());
            let answer: Result<(), api::errors::ApiError> = FromJson::from_json(answer, "answer")?;
            Ok((Json::Object(args), answer.to_json()))
        }
        "terminals.run" => {
            let mut args = Map::new();
            let value: String = field(map, "title", "args")?;
            put(&mut args, "title", value.to_json());
            let value: api::processes::ProcessCommand = field(map, "command", "args")?;
            put(&mut args, "command", value.to_json());
            let answer: Result<u32, api::errors::ApiError> = FromJson::from_json(answer, "answer")?;
            Ok((Json::Object(args), answer.to_json()))
        }
        "terminals.wait" => {
            let mut args = Map::new();
            let value: u32 = field(map, "run", "args")?;
            put(&mut args, "run", value.to_json());
            let answer: Result<Option<i32>, api::errors::ApiError> =
                FromJson::from_json(answer, "answer")?;
            Ok((Json::Object(args), answer.to_json()))
        }
        "terminals.stop" => {
            let mut args = Map::new();
            let value: u32 = field(map, "run", "args")?;
            put(&mut args, "run", value.to_json());
            let answer: Result<(), api::errors::ApiError> = FromJson::from_json(answer, "answer")?;
            Ok((Json::Object(args), answer.to_json()))
        }
        "terminals.ended" => {
            let mut args = Map::new();
            let value: String = field(map, "provider", "args")?;
            put(&mut args, "provider", value.to_json());
            let value: u32 = field(map, "run", "args")?;
            put(&mut args, "run", value.to_json());
            let value: Option<i32> = field(map, "code", "args")?;
            put(&mut args, "code", value.to_json());
            let answer: Result<(), api::errors::ApiError> = FromJson::from_json(answer, "answer")?;
            Ok((Json::Object(args), answer.to_json()))
        }
        "system.open-url" => {
            let mut args = Map::new();
            let value: String = field(map, "url", "args")?;
            put(&mut args, "url", value.to_json());
            let answer: Result<(), api::errors::ApiError> = FromJson::from_json(answer, "answer")?;
            Ok((Json::Object(args), answer.to_json()))
        }
        "storage.get" => {
            let mut args = Map::new();
            let value: api::storage::Store = field(map, "store", "args")?;
            put(&mut args, "store", value.to_json());
            let value: String = field(map, "key", "args")?;
            put(&mut args, "key", value.to_json());
            let answer: Result<Option<String>, api::errors::ApiError> =
                FromJson::from_json(answer, "answer")?;
            Ok((Json::Object(args), answer.to_json()))
        }
        "storage.keys" => {
            let mut args = Map::new();
            let value: api::storage::Store = field(map, "store", "args")?;
            put(&mut args, "store", value.to_json());
            let value: String = field(map, "prefix", "args")?;
            put(&mut args, "prefix", value.to_json());
            let answer: Result<Vec<String>, api::errors::ApiError> =
                FromJson::from_json(answer, "answer")?;
            Ok((Json::Object(args), answer.to_json()))
        }
        "storage.set" => {
            let mut args = Map::new();
            let value: api::storage::Store = field(map, "store", "args")?;
            put(&mut args, "store", value.to_json());
            let value: String = field(map, "key", "args")?;
            put(&mut args, "key", value.to_json());
            let value: Option<String> = field(map, "value", "args")?;
            put(&mut args, "value", value.to_json());
            let answer: Result<(), api::errors::ApiError> = FromJson::from_json(answer, "answer")?;
            Ok((Json::Object(args), answer.to_json()))
        }
        "storage.flush" => {
            let mut args = Map::new();
            let value: api::storage::Store = field(map, "store", "args")?;
            put(&mut args, "store", value.to_json());
            let answer: Result<(), api::errors::ApiError> = FromJson::from_json(answer, "answer")?;
            Ok((Json::Object(args), answer.to_json()))
        }
        "clipboard.read-text" => {
            let args = Map::new();
            let answer: Result<Option<String>, api::errors::ApiError> =
                FromJson::from_json(answer, "answer")?;
            Ok((Json::Object(args), answer.to_json()))
        }
        "clipboard.write-text" => {
            let mut args = Map::new();
            let value: String = field(map, "text", "args")?;
            put(&mut args, "text", value.to_json());
            let answer: Result<(), api::errors::ApiError> = FromJson::from_json(answer, "answer")?;
            Ok((Json::Object(args), answer.to_json()))
        }
        "secrets.get" => {
            let mut args = Map::new();
            let value: String = field(map, "name", "args")?;
            put(&mut args, "name", value.to_json());
            let answer: Result<Option<String>, api::errors::ApiError> =
                FromJson::from_json(answer, "answer")?;
            Ok((Json::Object(args), answer.to_json()))
        }
        "secrets.set" => {
            let mut args = Map::new();
            let value: String = field(map, "name", "args")?;
            put(&mut args, "name", value.to_json());
            let value: String = field(map, "value", "args")?;
            put(&mut args, "value", value.to_json());
            let answer: Result<(), api::errors::ApiError> = FromJson::from_json(answer, "answer")?;
            Ok((Json::Object(args), answer.to_json()))
        }
        "secrets.delete" => {
            let mut args = Map::new();
            let value: String = field(map, "name", "args")?;
            put(&mut args, "name", value.to_json());
            let answer: Result<(), api::errors::ApiError> = FromJson::from_json(answer, "answer")?;
            Ok((Json::Object(args), answer.to_json()))
        }
        "leaving.mark" => {
            let mut args = Map::new();
            let value: Option<api::texts::Message> = field(map, "doing", "args")?;
            put(&mut args, "doing", value.to_json());
            let answer: Result<(), api::errors::ApiError> = FromJson::from_json(answer, "answer")?;
            Ok((Json::Object(args), answer.to_json()))
        }
        "decorations.set" => {
            let mut args = Map::new();
            let value: String = field(map, "source", "args")?;
            put(&mut args, "source", value.to_json());
            let value: String = field(map, "path", "args")?;
            put(&mut args, "path", value.to_json());
            let value: Option<u32> = field(map, "version", "args")?;
            put(&mut args, "version", value.to_json());
            let value: Vec<api::decorations::Decoration> = field(map, "decorations", "args")?;
            put(&mut args, "decorations", value.to_json());
            let answer: Result<(), api::errors::ApiError> = FromJson::from_json(answer, "answer")?;
            Ok((Json::Object(args), answer.to_json()))
        }
        "plugins.all" => {
            let args = Map::new();
            let answer: Result<Vec<api::plugins::PluginSummary>, api::errors::ApiError> =
                FromJson::from_json(answer, "answer")?;
            Ok((Json::Object(args), answer.to_json()))
        }
        "plugins.console" => {
            let mut args = Map::new();
            let value: String = field(map, "plugin", "args")?;
            put(&mut args, "plugin", value.to_json());
            let value: u32 = field(map, "count", "args")?;
            put(&mut args, "count", value.to_json());
            let answer: Result<Vec<api::plugins::ConsoleEntry>, api::errors::ApiError> =
                FromJson::from_json(answer, "answer")?;
            Ok((Json::Object(args), answer.to_json()))
        }
        "plugins.changed" => {
            let mut args = Map::new();
            let value: u64 = field(map, "after", "args")?;
            put(&mut args, "after", value.to_json());
            let answer: Result<u64, api::errors::ApiError> = FromJson::from_json(answer, "answer")?;
            Ok((Json::Object(args), answer.to_json()))
        }
        "plugins.reload" => {
            let mut args = Map::new();
            let value: String = field(map, "plugin", "args")?;
            put(&mut args, "plugin", value.to_json());
            let answer: Result<(), api::errors::ApiError> = FromJson::from_json(answer, "answer")?;
            Ok((Json::Object(args), answer.to_json()))
        }
        "plugins.set-enabled" => {
            let mut args = Map::new();
            let value: String = field(map, "plugin", "args")?;
            put(&mut args, "plugin", value.to_json());
            let value: bool = field(map, "enabled", "args")?;
            put(&mut args, "enabled", value.to_json());
            let answer: Result<(), api::errors::ApiError> = FromJson::from_json(answer, "answer")?;
            Ok((Json::Object(args), answer.to_json()))
        }
        "plugins.freeze" => {
            let mut args = Map::new();
            let value: String = field(map, "plugin", "args")?;
            put(&mut args, "plugin", value.to_json());
            let answer: Result<(), api::errors::ApiError> = FromJson::from_json(answer, "answer")?;
            Ok((Json::Object(args), answer.to_json()))
        }
        "plugins.unfreeze" => {
            let mut args = Map::new();
            let value: String = field(map, "plugin", "args")?;
            put(&mut args, "plugin", value.to_json());
            let answer: Result<(), api::errors::ApiError> = FromJson::from_json(answer, "answer")?;
            Ok((Json::Object(args), answer.to_json()))
        }
        "plugins.show-folder" => {
            let mut args = Map::new();
            let value: String = field(map, "plugin", "args")?;
            put(&mut args, "plugin", value.to_json());
            let answer: Result<(), api::errors::ApiError> = FromJson::from_json(answer, "answer")?;
            Ok((Json::Object(args), answer.to_json()))
        }
        "plugins.start-recording" => {
            let mut args = Map::new();
            let value: String = field(map, "plugin", "args")?;
            put(&mut args, "plugin", value.to_json());
            let answer: Result<String, api::errors::ApiError> =
                FromJson::from_json(answer, "answer")?;
            Ok((Json::Object(args), answer.to_json()))
        }
        "plugins.stop-recording" => {
            let mut args = Map::new();
            let value: String = field(map, "plugin", "args")?;
            put(&mut args, "plugin", value.to_json());
            let answer: Result<String, api::errors::ApiError> =
                FromJson::from_json(answer, "answer")?;
            Ok((Json::Object(args), answer.to_json()))
        }
        "plugins.agent-session" => {
            let mut args = Map::new();
            let value: String = field(map, "agent", "args")?;
            put(&mut args, "agent", value.to_json());
            let value: String = field(map, "program", "args")?;
            put(&mut args, "program", value.to_json());
            let value: Vec<String> = field(map, "arguments", "args")?;
            put(&mut args, "arguments", value.to_json());
            let answer: Result<api::processes::ProcessCommand, api::errors::ApiError> =
                FromJson::from_json(answer, "answer")?;
            Ok((Json::Object(args), answer.to_json()))
        }
        "command-handler.run" => {
            let mut args = Map::new();
            let value: String = field(map, "command", "args")?;
            put(&mut args, "command", value.to_json());
            let value: Vec<api::commands::Argument> = field(map, "args", "args")?;
            put(&mut args, "args", value.to_json());
            let answer: Result<(), api::errors::ApiError> = FromJson::from_json(answer, "answer")?;
            Ok((Json::Object(args), answer.to_json()))
        }
        "settings-handler.changed" => {
            let mut args = Map::new();
            let value: String = field(map, "key", "args")?;
            put(&mut args, "key", value.to_json());
            let value: api::values::Value = field(map, "value", "args")?;
            put(&mut args, "value", value.to_json());
            let answer: Result<(), api::errors::ApiError> = FromJson::from_json(answer, "answer")?;
            Ok((Json::Object(args), answer.to_json()))
        }
        "tool-window-handler.tree-children" => {
            let mut args = Map::new();
            let value: String = field(map, "window", "args")?;
            put(&mut args, "window", value.to_json());
            let value: Option<String> = field(map, "parent", "args")?;
            put(&mut args, "parent", value.to_json());
            let answer: Result<Vec<api::tool_windows::TreeNode>, api::errors::ApiError> =
                FromJson::from_json(answer, "answer")?;
            Ok((Json::Object(args), answer.to_json()))
        }
        "tool-window-handler.list-items" => {
            let mut args = Map::new();
            let value: String = field(map, "window", "args")?;
            put(&mut args, "window", value.to_json());
            let answer: Result<Vec<api::tool_windows::ListItem>, api::errors::ApiError> =
                FromJson::from_json(answer, "answer")?;
            Ok((Json::Object(args), answer.to_json()))
        }
        "tool-window-handler.text" => {
            let mut args = Map::new();
            let value: String = field(map, "window", "args")?;
            put(&mut args, "window", value.to_json());
            let answer: Result<String, api::errors::ApiError> =
                FromJson::from_json(answer, "answer")?;
            Ok((Json::Object(args), answer.to_json()))
        }
        "tool-window-handler.table-rows" => {
            let mut args = Map::new();
            let value: String = field(map, "window", "args")?;
            put(&mut args, "window", value.to_json());
            let value: Option<api::tool_windows::TableSort> = field(map, "sort", "args")?;
            put(&mut args, "sort", value.to_json());
            let value: u32 = field(map, "first", "args")?;
            put(&mut args, "first", value.to_json());
            let value: u32 = field(map, "count", "args")?;
            put(&mut args, "count", value.to_json());
            let answer: Result<api::tool_windows::TablePage, api::errors::ApiError> =
                FromJson::from_json(answer, "answer")?;
            Ok((Json::Object(args), answer.to_json()))
        }
        "tool-window-handler.form" => {
            let mut args = Map::new();
            let value: String = field(map, "window", "args")?;
            put(&mut args, "window", value.to_json());
            let answer: Result<api::tool_windows::FormContent, api::errors::ApiError> =
                FromJson::from_json(answer, "answer")?;
            Ok((Json::Object(args), answer.to_json()))
        }
        "tool-window-handler.event" => {
            let mut args = Map::new();
            let value: String = field(map, "window", "args")?;
            put(&mut args, "window", value.to_json());
            let value: api::tool_windows::ToolWindowEvent = field(map, "event", "args")?;
            put(&mut args, "event", value.to_json());
            let answer: Result<(), api::errors::ApiError> = FromJson::from_json(answer, "answer")?;
            Ok((Json::Object(args), answer.to_json()))
        }
        "document-handler.event" => {
            let mut args = Map::new();
            let value: api::documents::DocumentEvent = field(map, "event", "args")?;
            put(&mut args, "event", value.to_json());
            let answer: Result<(), api::errors::ApiError> = FromJson::from_json(answer, "answer")?;
            Ok((Json::Object(args), answer.to_json()))
        }
        "project-handler.event" => {
            let mut args = Map::new();
            let value: api::project::ProjectEvent = field(map, "event", "args")?;
            put(&mut args, "event", value.to_json());
            let answer: Result<(), api::errors::ApiError> = FromJson::from_json(answer, "answer")?;
            Ok((Json::Object(args), answer.to_json()))
        }
        "language-handler.complete" => {
            let mut args = Map::new();
            let value: String = field(map, "provider", "args")?;
            put(&mut args, "provider", value.to_json());
            let value: api::languages::Place = field(map, "place", "args")?;
            put(&mut args, "place", value.to_json());
            let value: Option<String> = field(map, "trigger", "args")?;
            put(&mut args, "trigger", value.to_json());
            let answer: Result<api::languages::CompletionList, api::errors::ApiError> =
                FromJson::from_json(answer, "answer")?;
            Ok((Json::Object(args), answer.to_json()))
        }
        "language-handler.resolve-completion" => {
            let mut args = Map::new();
            let value: String = field(map, "provider", "args")?;
            put(&mut args, "provider", value.to_json());
            let value: api::documents::Document = field(map, "document", "args")?;
            put(&mut args, "document", value.to_json());
            let value: String = field(map, "data", "args")?;
            put(&mut args, "data", value.to_json());
            let answer: Result<api::languages::CompletionDetails, api::errors::ApiError> =
                FromJson::from_json(answer, "answer")?;
            Ok((Json::Object(args), answer.to_json()))
        }
        "language-handler.hover" => {
            let mut args = Map::new();
            let value: String = field(map, "provider", "args")?;
            put(&mut args, "provider", value.to_json());
            let value: api::languages::Place = field(map, "place", "args")?;
            put(&mut args, "place", value.to_json());
            let answer: Result<Option<api::languages::HoverText>, api::errors::ApiError> =
                FromJson::from_json(answer, "answer")?;
            Ok((Json::Object(args), answer.to_json()))
        }
        "language-handler.signatures" => {
            let mut args = Map::new();
            let value: String = field(map, "provider", "args")?;
            put(&mut args, "provider", value.to_json());
            let value: api::languages::Place = field(map, "place", "args")?;
            put(&mut args, "place", value.to_json());
            let value: api::languages::SignatureReason = field(map, "reason", "args")?;
            put(&mut args, "reason", value.to_json());
            let answer: Result<Option<api::languages::SignatureHelp>, api::errors::ApiError> =
                FromJson::from_json(answer, "answer")?;
            Ok((Json::Object(args), answer.to_json()))
        }
        "language-handler.locate" => {
            let mut args = Map::new();
            let value: String = field(map, "provider", "args")?;
            put(&mut args, "provider", value.to_json());
            let value: api::languages::Place = field(map, "place", "args")?;
            put(&mut args, "place", value.to_json());
            let value: api::languages::Target = field(map, "target", "args")?;
            put(&mut args, "target", value.to_json());
            let answer: Result<Vec<api::languages::Location>, api::errors::ApiError> =
                FromJson::from_json(answer, "answer")?;
            Ok((Json::Object(args), answer.to_json()))
        }
        "language-handler.prepare-rename" => {
            let mut args = Map::new();
            let value: String = field(map, "provider", "args")?;
            put(&mut args, "provider", value.to_json());
            let value: api::languages::Place = field(map, "place", "args")?;
            put(&mut args, "place", value.to_json());
            let answer: Result<Option<api::languages::RenameCheck>, api::errors::ApiError> =
                FromJson::from_json(answer, "answer")?;
            Ok((Json::Object(args), answer.to_json()))
        }
        "language-handler.rename" => {
            let mut args = Map::new();
            let value: String = field(map, "provider", "args")?;
            put(&mut args, "provider", value.to_json());
            let value: api::languages::Place = field(map, "place", "args")?;
            put(&mut args, "place", value.to_json());
            let value: String = field(map, "newName", "args")?;
            put(&mut args, "newName", value.to_json());
            let answer: Result<api::languages::RenameAnswer, api::errors::ApiError> =
                FromJson::from_json(answer, "answer")?;
            Ok((Json::Object(args), answer.to_json()))
        }
        "language-handler.code-actions" => {
            let mut args = Map::new();
            let value: String = field(map, "provider", "args")?;
            put(&mut args, "provider", value.to_json());
            let value: api::documents::Document = field(map, "document", "args")?;
            put(&mut args, "document", value.to_json());
            let value: api::text::Range = field(map, "range", "args")?;
            put(&mut args, "range", value.to_json());
            let value: Option<api::languages::CodeActionKind> = field(map, "kind", "args")?;
            put(&mut args, "kind", value.to_json());
            let answer: Result<Vec<api::languages::CodeAction>, api::errors::ApiError> =
                FromJson::from_json(answer, "answer")?;
            Ok((Json::Object(args), answer.to_json()))
        }
        "language-handler.resolve-code-action" => {
            let mut args = Map::new();
            let value: String = field(map, "provider", "args")?;
            put(&mut args, "provider", value.to_json());
            let value: api::documents::Document = field(map, "document", "args")?;
            put(&mut args, "document", value.to_json());
            let value: String = field(map, "data", "args")?;
            put(&mut args, "data", value.to_json());
            let answer: Result<Vec<api::documents::DocumentEdits>, api::errors::ApiError> =
                FromJson::from_json(answer, "answer")?;
            Ok((Json::Object(args), answer.to_json()))
        }
        "language-handler.format" => {
            let mut args = Map::new();
            let value: String = field(map, "provider", "args")?;
            put(&mut args, "provider", value.to_json());
            let value: api::documents::Document = field(map, "document", "args")?;
            put(&mut args, "document", value.to_json());
            let value: Option<api::text::Range> = field(map, "range", "args")?;
            put(&mut args, "range", value.to_json());
            let answer: Result<Option<Vec<api::text::TextEdit>>, api::errors::ApiError> =
                FromJson::from_json(answer, "answer")?;
            Ok((Json::Object(args), answer.to_json()))
        }
        "language-handler.document-symbols" => {
            let mut args = Map::new();
            let value: String = field(map, "provider", "args")?;
            put(&mut args, "provider", value.to_json());
            let value: api::documents::Document = field(map, "document", "args")?;
            put(&mut args, "document", value.to_json());
            let answer: Result<Vec<api::languages::DocumentSymbol>, api::errors::ApiError> =
                FromJson::from_json(answer, "answer")?;
            Ok((Json::Object(args), answer.to_json()))
        }
        "language-handler.line-marks" => {
            let mut args = Map::new();
            let value: String = field(map, "provider", "args")?;
            put(&mut args, "provider", value.to_json());
            let value: api::documents::Document = field(map, "document", "args")?;
            put(&mut args, "document", value.to_json());
            let value: api::text::Range = field(map, "lines", "args")?;
            put(&mut args, "lines", value.to_json());
            let answer: Result<Vec<api::languages::LineMark>, api::errors::ApiError> =
                FromJson::from_json(answer, "answer")?;
            Ok((Json::Object(args), answer.to_json()))
        }
        "search-handler.search" => {
            let mut args = Map::new();
            let value: String = field(map, "source", "args")?;
            put(&mut args, "source", value.to_json());
            let value: api::search::SearchQuery = field(map, "query", "args")?;
            put(&mut args, "query", value.to_json());
            let answer: Result<(), api::errors::ApiError> = FromJson::from_json(answer, "answer")?;
            Ok((Json::Object(args), answer.to_json()))
        }
        "background-handler.run" => {
            let mut args = Map::new();
            let value: String = field(map, "task", "args")?;
            put(&mut args, "task", value.to_json());
            let answer: Result<(), api::errors::ApiError> = FromJson::from_json(answer, "answer")?;
            Ok((Json::Object(args), answer.to_json()))
        }
        "vcs-handler.base" => {
            let mut args = Map::new();
            let value: String = field(map, "provider", "args")?;
            put(&mut args, "provider", value.to_json());
            let value: String = field(map, "path", "args")?;
            put(&mut args, "path", value.to_json());
            let answer: Result<Option<api::vcs::FileBase>, api::errors::ApiError> =
                FromJson::from_json(answer, "answer")?;
            Ok((Json::Object(args), answer.to_json()))
        }
        "vcs-handler.annotations" => {
            let mut args = Map::new();
            let value: String = field(map, "provider", "args")?;
            put(&mut args, "provider", value.to_json());
            let value: String = field(map, "path", "args")?;
            put(&mut args, "path", value.to_json());
            let answer: Result<Vec<api::vcs::Annotation>, api::errors::ApiError> =
                FromJson::from_json(answer, "answer")?;
            Ok((Json::Object(args), answer.to_json()))
        }
        "vcs-handler.event" => {
            let mut args = Map::new();
            let value: String = field(map, "provider", "args")?;
            put(&mut args, "provider", value.to_json());
            let value: api::vcs::VcsEvent = field(map, "event", "args")?;
            put(&mut args, "event", value.to_json());
            let answer: Result<(), api::errors::ApiError> = FromJson::from_json(answer, "answer")?;
            Ok((Json::Object(args), answer.to_json()))
        }
        "pick-list-handler.items" => {
            let mut args = Map::new();
            let value: String = field(map, "list", "args")?;
            put(&mut args, "list", value.to_json());
            let value: Option<String> = field(map, "context", "args")?;
            put(&mut args, "context", value.to_json());
            let answer: Result<Vec<api::pick_lists::PickItem>, api::errors::ApiError> =
                FromJson::from_json(answer, "answer")?;
            Ok((Json::Object(args), answer.to_json()))
        }
        "terminal-handler.run" => {
            let mut args = Map::new();
            let value: String = field(map, "provider", "args")?;
            put(&mut args, "provider", value.to_json());
            let value: u32 = field(map, "run", "args")?;
            put(&mut args, "run", value.to_json());
            let value: String = field(map, "title", "args")?;
            put(&mut args, "title", value.to_json());
            let value: api::processes::ProcessCommand = field(map, "command", "args")?;
            put(&mut args, "command", value.to_json());
            let answer: Result<(), api::errors::ApiError> = FromJson::from_json(answer, "answer")?;
            Ok((Json::Object(args), answer.to_json()))
        }
        "terminal-handler.stop" => {
            let mut args = Map::new();
            let value: String = field(map, "provider", "args")?;
            put(&mut args, "provider", value.to_json());
            let value: u32 = field(map, "run", "args")?;
            put(&mut args, "run", value.to_json());
            let answer: Result<(), api::errors::ApiError> = FromJson::from_json(answer, "answer")?;
            Ok((Json::Object(args), answer.to_json()))
        }
        other => Err(format!("{other}: not a function of the contract")),
    }
}

/// Whether `args` and `answer` of a recorded call of `function` are values of the types of the contract; an error says where one is not. Without `answer`: the call has none (cancelled, unanswered).
pub(crate) fn check_values(
    function: &str,
    args: &Json,
    answer: Option<&Json>,
) -> Result<(), String> {
    let map = object(args, "args")?;
    match function {
        "documents.open-documents" => {
            if let Some(answer) = answer {
                let _: Vec<api::documents::Document> = FromJson::from_json(answer, "answer")?;
            }
            Ok(())
        }
        "documents.active" => {
            if let Some(answer) = answer {
                let _: Option<api::documents::ActiveEditor> =
                    FromJson::from_json(answer, "answer")?;
            }
            Ok(())
        }
        "documents.language-of" => {
            let _: String = field(map, "path", "args")?;
            if let Some(answer) = answer {
                let _: String = FromJson::from_json(answer, "answer")?;
            }
            Ok(())
        }
        "documents.text" => {
            let _: String = field(map, "path", "args")?;
            if let Some(answer) = answer {
                let _: Option<api::documents::DocumentText> =
                    FromJson::from_json(answer, "answer")?;
            }
            Ok(())
        }
        "documents.read" => {
            let _: String = field(map, "path", "args")?;
            if let Some(answer) = answer {
                let _: Result<String, api::errors::ApiError> =
                    FromJson::from_json(answer, "answer")?;
            }
            Ok(())
        }
        "documents.apply" => {
            let _: Vec<api::documents::DocumentEdits> = field(map, "edits", "args")?;
            if let Some(answer) = answer {
                let _: Result<(), api::errors::ApiError> = FromJson::from_json(answer, "answer")?;
            }
            Ok(())
        }
        "documents.save" => {
            let _: Vec<String> = field(map, "paths", "args")?;
            if let Some(answer) = answer {
                let _: Result<(), api::errors::ApiError> = FromJson::from_json(answer, "answer")?;
            }
            Ok(())
        }
        "diagnostics.publish" => {
            let _: String = field(map, "provider", "args")?;
            let _: String = field(map, "path", "args")?;
            let _: Option<u32> = field(map, "version", "args")?;
            let _: Vec<api::diagnostics::Diagnostic> = field(map, "diagnostics", "args")?;
            if let Some(answer) = answer {
                let _: Result<(), api::errors::ApiError> = FromJson::from_json(answer, "answer")?;
            }
            Ok(())
        }
        "commands.execute" => {
            let _: String = field(map, "command", "args")?;
            let _: Vec<api::commands::Argument> = field(map, "args", "args")?;
            if let Some(answer) = answer {
                let _: Result<(), api::errors::ApiError> = FromJson::from_json(answer, "answer")?;
            }
            Ok(())
        }
        "settings.get" => {
            let _: String = field(map, "key", "args")?;
            if let Some(answer) = answer {
                let _: Result<api::values::Value, api::errors::ApiError> =
                    FromJson::from_json(answer, "answer")?;
            }
            Ok(())
        }
        "tool-windows.refresh" => {
            let _: String = field(map, "window", "args")?;
            let _: Option<String> = field(map, "parent", "args")?;
            if let Some(answer) = answer {
                let _: Result<(), api::errors::ApiError> = FromJson::from_json(answer, "answer")?;
            }
            Ok(())
        }
        "tool-windows.show" => {
            let _: String = field(map, "window", "args")?;
            let _: bool = field(map, "focus", "args")?;
            if let Some(answer) = answer {
                let _: Result<(), api::errors::ApiError> = FromJson::from_json(answer, "answer")?;
            }
            Ok(())
        }
        "tool-windows.toggle" => {
            let _: String = field(map, "window", "args")?;
            if let Some(answer) = answer {
                let _: Result<(), api::errors::ApiError> = FromJson::from_json(answer, "answer")?;
            }
            Ok(())
        }
        "tool-windows.select" => {
            let _: String = field(map, "window", "args")?;
            let _: String = field(map, "node", "args")?;
            if let Some(answer) = answer {
                let _: Result<(), api::errors::ApiError> = FromJson::from_json(answer, "answer")?;
            }
            Ok(())
        }
        "project.root" => {
            if let Some(answer) = answer {
                let _: String = FromJson::from_json(answer, "answer")?;
            }
            Ok(())
        }
        "project.read-directory" => {
            let _: String = field(map, "path", "args")?;
            if let Some(answer) = answer {
                let _: Result<Vec<api::project::DirectoryEntry>, api::errors::ApiError> =
                    FromJson::from_json(answer, "answer")?;
            }
            Ok(())
        }
        "project.read-times" => {
            let _: String = field(map, "path", "args")?;
            if let Some(answer) = answer {
                let _: Result<Vec<api::project::EntryTime>, api::errors::ApiError> =
                    FromJson::from_json(answer, "answer")?;
            }
            Ok(())
        }
        "project.absolute-path" => {
            let _: String = field(map, "path", "args")?;
            if let Some(answer) = answer {
                let _: Result<String, api::errors::ApiError> =
                    FromJson::from_json(answer, "answer")?;
            }
            Ok(())
        }
        "project.is-trusted" => {
            if let Some(answer) = answer {
                let _: bool = FromJson::from_json(answer, "answer")?;
            }
            Ok(())
        }
        "search.add" => {
            let _: u32 = field(map, "run", "args")?;
            let _: Vec<api::search::SearchResult> = field(map, "results", "args")?;
            if let Some(answer) = answer {
                let _: Result<bool, api::errors::ApiError> = FromJson::from_json(answer, "answer")?;
            }
            Ok(())
        }
        "status-bar.update" => {
            let _: String = field(map, "item", "args")?;
            let _: Option<api::status_bar::Status> = field(map, "status", "args")?;
            if let Some(answer) = answer {
                let _: Result<(), api::errors::ApiError> = FromJson::from_json(answer, "answer")?;
            }
            Ok(())
        }
        "status-bar.progress" => {
            let _: Option<api::status_bar::ProgressReport> = field(map, "report", "args")?;
            if let Some(answer) = answer {
                let _: Result<(), api::errors::ApiError> = FromJson::from_json(answer, "answer")?;
            }
            Ok(())
        }
        "notifications.show" => {
            let _: String = field(map, "notification", "args")?;
            let _: Vec<api::texts::MessageArgument> = field(map, "arguments", "args")?;
            if let Some(answer) = answer {
                let _: Result<(), api::errors::ApiError> = FromJson::from_json(answer, "answer")?;
            }
            Ok(())
        }
        "notifications.hide" => {
            let _: String = field(map, "notification", "args")?;
            if let Some(answer) = answer {
                let _: Result<(), api::errors::ApiError> = FromJson::from_json(answer, "answer")?;
            }
            Ok(())
        }
        "background.start" => {
            let _: String = field(map, "task", "args")?;
            if let Some(answer) = answer {
                let _: Result<(), api::errors::ApiError> = FromJson::from_json(answer, "answer")?;
            }
            Ok(())
        }
        "background.sleep" => {
            let _: u32 = field(map, "milliseconds", "args")?;
            if let Some(answer) = answer {
                let _: () = FromJson::from_json(answer, "answer")?;
            }
            Ok(())
        }
        "background.finish-before-leaving" => {
            let _: String = field(map, "task", "args")?;
            let _: Option<api::texts::Message> = field(map, "doing", "args")?;
            if let Some(answer) = answer {
                let _: Result<(), api::errors::ApiError> = FromJson::from_json(answer, "answer")?;
            }
            Ok(())
        }
        "background.take-turn" => {
            let _: String = field(map, "task", "args")?;
            if let Some(answer) = answer {
                let _: Result<(), api::errors::ApiError> = FromJson::from_json(answer, "answer")?;
            }
            Ok(())
        }
        "background.end-turn" => {
            let _: String = field(map, "task", "args")?;
            if let Some(answer) = answer {
                let _: Result<(), api::errors::ApiError> = FromJson::from_json(answer, "answer")?;
            }
            Ok(())
        }
        "background.want-turn" => {
            let _: String = field(map, "task", "args")?;
            if let Some(answer) = answer {
                let _: Result<(), api::errors::ApiError> = FromJson::from_json(answer, "answer")?;
            }
            Ok(())
        }
        "processes.start" => {
            let _: String = field(map, "process", "args")?;
            let _: api::processes::ProcessCommand = field(map, "command", "args")?;
            if let Some(answer) = answer {
                let _: Result<u32, api::errors::ApiError> = FromJson::from_json(answer, "answer")?;
            }
            Ok(())
        }
        "processes.write" => {
            let _: u32 = field(map, "process", "args")?;
            let _: Vec<u8> = field(map, "data", "args")?;
            if let Some(answer) = answer {
                let _: Result<(), api::errors::ApiError> = FromJson::from_json(answer, "answer")?;
            }
            Ok(())
        }
        "processes.close-input" => {
            let _: u32 = field(map, "process", "args")?;
            if let Some(answer) = answer {
                let _: Result<(), api::errors::ApiError> = FromJson::from_json(answer, "answer")?;
            }
            Ok(())
        }
        "processes.read" => {
            let _: u32 = field(map, "process", "args")?;
            if let Some(answer) = answer {
                let _: Result<api::processes::ProcessOutput, api::errors::ApiError> =
                    FromJson::from_json(answer, "answer")?;
            }
            Ok(())
        }
        "processes.kill" => {
            let _: u32 = field(map, "process", "args")?;
            if let Some(answer) = answer {
                let _: Result<(), api::errors::ApiError> = FromJson::from_json(answer, "answer")?;
            }
            Ok(())
        }
        "processes.finish-before-leaving" => {
            let _: u32 = field(map, "process", "args")?;
            let _: api::texts::Message = field(map, "doing", "args")?;
            if let Some(answer) = answer {
                let _: Result<(), api::errors::ApiError> = FromJson::from_json(answer, "answer")?;
            }
            Ok(())
        }
        "processes.resize" => {
            let _: u32 = field(map, "process", "args")?;
            let _: api::processes::TerminalSize = field(map, "size", "args")?;
            if let Some(answer) = answer {
                let _: Result<(), api::errors::ApiError> = FromJson::from_json(answer, "answer")?;
            }
            Ok(())
        }
        "processes.foreground" => {
            let _: u32 = field(map, "process", "args")?;
            if let Some(answer) = answer {
                let _: Result<Option<api::processes::ForegroundGroup>, api::errors::ApiError> =
                    FromJson::from_json(answer, "answer")?;
            }
            Ok(())
        }
        "downloads.fetch" => {
            let _: String = field(map, "download", "args")?;
            if let Some(answer) = answer {
                let _: Result<String, api::errors::ApiError> =
                    FromJson::from_json(answer, "answer")?;
            }
            Ok(())
        }
        "downloads.find" => {
            let _: String = field(map, "download", "args")?;
            if let Some(answer) = answer {
                let _: Result<Option<String>, api::errors::ApiError> =
                    FromJson::from_json(answer, "answer")?;
            }
            Ok(())
        }
        "native-views.open" => {
            let _: String = field(map, "view", "args")?;
            let _: String = field(map, "key", "args")?;
            let _: bool = field(map, "focus", "args")?;
            if let Some(answer) = answer {
                let _: Result<(), api::errors::ApiError> = FromJson::from_json(answer, "answer")?;
            }
            Ok(())
        }
        "native-views.close" => {
            let _: String = field(map, "view", "args")?;
            let _: String = field(map, "key", "args")?;
            if let Some(answer) = answer {
                let _: Result<(), api::errors::ApiError> = FromJson::from_json(answer, "answer")?;
            }
            Ok(())
        }
        "vcs.set-statuses" => {
            let _: String = field(map, "provider", "args")?;
            let _: Vec<api::vcs::FileStatus> = field(map, "statuses", "args")?;
            if let Some(answer) = answer {
                let _: Result<(), api::errors::ApiError> = FromJson::from_json(answer, "answer")?;
            }
            Ok(())
        }
        "vcs.bases-changed" => {
            let _: String = field(map, "provider", "args")?;
            let _: Option<Vec<String>> = field(map, "paths", "args")?;
            if let Some(answer) = answer {
                let _: Result<(), api::errors::ApiError> = FromJson::from_json(answer, "answer")?;
            }
            Ok(())
        }
        "vcs.watch" => {
            let _: String = field(map, "provider", "args")?;
            let _: Vec<String> = field(map, "directories", "args")?;
            if let Some(answer) = answer {
                let _: Result<(), api::errors::ApiError> = FromJson::from_json(answer, "answer")?;
            }
            Ok(())
        }
        "pick-lists.show" => {
            let _: String = field(map, "list", "args")?;
            let _: Option<String> = field(map, "context", "args")?;
            let _: api::pick_lists::PickAnchor = field(map, "anchor", "args")?;
            if let Some(answer) = answer {
                let _: Result<(), api::errors::ApiError> = FromJson::from_json(answer, "answer")?;
            }
            Ok(())
        }
        "dialogs.ask-text" => {
            let _: String = field(map, "prompt", "args")?;
            let _: String = field(map, "initial", "args")?;
            let _: Option<api::texts::Message> = field(map, "error", "args")?;
            let _: Vec<api::commands::Argument> = field(map, "arguments", "args")?;
            if let Some(answer) = answer {
                let _: Result<(), api::errors::ApiError> = FromJson::from_json(answer, "answer")?;
            }
            Ok(())
        }
        "dialogs.confirm" => {
            let _: String = field(map, "confirmation", "args")?;
            let _: Vec<api::texts::MessageArgument> = field(map, "texts", "args")?;
            let _: Vec<api::commands::Argument> = field(map, "arguments", "args")?;
            if let Some(answer) = answer {
                let _: Result<(), api::errors::ApiError> = FromJson::from_json(answer, "answer")?;
            }
            Ok(())
        }
        "terminals.run" => {
            let _: String = field(map, "title", "args")?;
            let _: api::processes::ProcessCommand = field(map, "command", "args")?;
            if let Some(answer) = answer {
                let _: Result<u32, api::errors::ApiError> = FromJson::from_json(answer, "answer")?;
            }
            Ok(())
        }
        "terminals.wait" => {
            let _: u32 = field(map, "run", "args")?;
            if let Some(answer) = answer {
                let _: Result<Option<i32>, api::errors::ApiError> =
                    FromJson::from_json(answer, "answer")?;
            }
            Ok(())
        }
        "terminals.stop" => {
            let _: u32 = field(map, "run", "args")?;
            if let Some(answer) = answer {
                let _: Result<(), api::errors::ApiError> = FromJson::from_json(answer, "answer")?;
            }
            Ok(())
        }
        "terminals.ended" => {
            let _: String = field(map, "provider", "args")?;
            let _: u32 = field(map, "run", "args")?;
            let _: Option<i32> = field(map, "code", "args")?;
            if let Some(answer) = answer {
                let _: Result<(), api::errors::ApiError> = FromJson::from_json(answer, "answer")?;
            }
            Ok(())
        }
        "system.open-url" => {
            let _: String = field(map, "url", "args")?;
            if let Some(answer) = answer {
                let _: Result<(), api::errors::ApiError> = FromJson::from_json(answer, "answer")?;
            }
            Ok(())
        }
        "storage.get" => {
            let _: api::storage::Store = field(map, "store", "args")?;
            let _: String = field(map, "key", "args")?;
            if let Some(answer) = answer {
                let _: Result<Option<String>, api::errors::ApiError> =
                    FromJson::from_json(answer, "answer")?;
            }
            Ok(())
        }
        "storage.keys" => {
            let _: api::storage::Store = field(map, "store", "args")?;
            let _: String = field(map, "prefix", "args")?;
            if let Some(answer) = answer {
                let _: Result<Vec<String>, api::errors::ApiError> =
                    FromJson::from_json(answer, "answer")?;
            }
            Ok(())
        }
        "storage.set" => {
            let _: api::storage::Store = field(map, "store", "args")?;
            let _: String = field(map, "key", "args")?;
            let _: Option<String> = field(map, "value", "args")?;
            if let Some(answer) = answer {
                let _: Result<(), api::errors::ApiError> = FromJson::from_json(answer, "answer")?;
            }
            Ok(())
        }
        "storage.flush" => {
            let _: api::storage::Store = field(map, "store", "args")?;
            if let Some(answer) = answer {
                let _: Result<(), api::errors::ApiError> = FromJson::from_json(answer, "answer")?;
            }
            Ok(())
        }
        "clipboard.read-text" => {
            if let Some(answer) = answer {
                let _: Result<Option<String>, api::errors::ApiError> =
                    FromJson::from_json(answer, "answer")?;
            }
            Ok(())
        }
        "clipboard.write-text" => {
            let _: String = field(map, "text", "args")?;
            if let Some(answer) = answer {
                let _: Result<(), api::errors::ApiError> = FromJson::from_json(answer, "answer")?;
            }
            Ok(())
        }
        "secrets.get" => {
            let _: String = field(map, "name", "args")?;
            if let Some(answer) = answer {
                let _: Result<Option<String>, api::errors::ApiError> =
                    FromJson::from_json(answer, "answer")?;
            }
            Ok(())
        }
        "secrets.set" => {
            let _: String = field(map, "name", "args")?;
            let _: String = field(map, "value", "args")?;
            if let Some(answer) = answer {
                let _: Result<(), api::errors::ApiError> = FromJson::from_json(answer, "answer")?;
            }
            Ok(())
        }
        "secrets.delete" => {
            let _: String = field(map, "name", "args")?;
            if let Some(answer) = answer {
                let _: Result<(), api::errors::ApiError> = FromJson::from_json(answer, "answer")?;
            }
            Ok(())
        }
        "leaving.mark" => {
            let _: Option<api::texts::Message> = field(map, "doing", "args")?;
            if let Some(answer) = answer {
                let _: Result<(), api::errors::ApiError> = FromJson::from_json(answer, "answer")?;
            }
            Ok(())
        }
        "decorations.set" => {
            let _: String = field(map, "source", "args")?;
            let _: String = field(map, "path", "args")?;
            let _: Option<u32> = field(map, "version", "args")?;
            let _: Vec<api::decorations::Decoration> = field(map, "decorations", "args")?;
            if let Some(answer) = answer {
                let _: Result<(), api::errors::ApiError> = FromJson::from_json(answer, "answer")?;
            }
            Ok(())
        }
        "plugins.all" => {
            if let Some(answer) = answer {
                let _: Result<Vec<api::plugins::PluginSummary>, api::errors::ApiError> =
                    FromJson::from_json(answer, "answer")?;
            }
            Ok(())
        }
        "plugins.console" => {
            let _: String = field(map, "plugin", "args")?;
            let _: u32 = field(map, "count", "args")?;
            if let Some(answer) = answer {
                let _: Result<Vec<api::plugins::ConsoleEntry>, api::errors::ApiError> =
                    FromJson::from_json(answer, "answer")?;
            }
            Ok(())
        }
        "plugins.changed" => {
            let _: u64 = field(map, "after", "args")?;
            if let Some(answer) = answer {
                let _: Result<u64, api::errors::ApiError> = FromJson::from_json(answer, "answer")?;
            }
            Ok(())
        }
        "plugins.reload" => {
            let _: String = field(map, "plugin", "args")?;
            if let Some(answer) = answer {
                let _: Result<(), api::errors::ApiError> = FromJson::from_json(answer, "answer")?;
            }
            Ok(())
        }
        "plugins.set-enabled" => {
            let _: String = field(map, "plugin", "args")?;
            let _: bool = field(map, "enabled", "args")?;
            if let Some(answer) = answer {
                let _: Result<(), api::errors::ApiError> = FromJson::from_json(answer, "answer")?;
            }
            Ok(())
        }
        "plugins.freeze" => {
            let _: String = field(map, "plugin", "args")?;
            if let Some(answer) = answer {
                let _: Result<(), api::errors::ApiError> = FromJson::from_json(answer, "answer")?;
            }
            Ok(())
        }
        "plugins.unfreeze" => {
            let _: String = field(map, "plugin", "args")?;
            if let Some(answer) = answer {
                let _: Result<(), api::errors::ApiError> = FromJson::from_json(answer, "answer")?;
            }
            Ok(())
        }
        "plugins.show-folder" => {
            let _: String = field(map, "plugin", "args")?;
            if let Some(answer) = answer {
                let _: Result<(), api::errors::ApiError> = FromJson::from_json(answer, "answer")?;
            }
            Ok(())
        }
        "plugins.start-recording" => {
            let _: String = field(map, "plugin", "args")?;
            if let Some(answer) = answer {
                let _: Result<String, api::errors::ApiError> =
                    FromJson::from_json(answer, "answer")?;
            }
            Ok(())
        }
        "plugins.stop-recording" => {
            let _: String = field(map, "plugin", "args")?;
            if let Some(answer) = answer {
                let _: Result<String, api::errors::ApiError> =
                    FromJson::from_json(answer, "answer")?;
            }
            Ok(())
        }
        "plugins.agent-session" => {
            let _: String = field(map, "agent", "args")?;
            let _: String = field(map, "program", "args")?;
            let _: Vec<String> = field(map, "arguments", "args")?;
            if let Some(answer) = answer {
                let _: Result<api::processes::ProcessCommand, api::errors::ApiError> =
                    FromJson::from_json(answer, "answer")?;
            }
            Ok(())
        }
        "command-handler.run" => {
            let _: String = field(map, "command", "args")?;
            let _: Vec<api::commands::Argument> = field(map, "args", "args")?;
            if let Some(answer) = answer {
                let _: Result<(), api::errors::ApiError> = FromJson::from_json(answer, "answer")?;
            }
            Ok(())
        }
        "settings-handler.changed" => {
            let _: String = field(map, "key", "args")?;
            let _: api::values::Value = field(map, "value", "args")?;
            if let Some(answer) = answer {
                let _: Result<(), api::errors::ApiError> = FromJson::from_json(answer, "answer")?;
            }
            Ok(())
        }
        "tool-window-handler.tree-children" => {
            let _: String = field(map, "window", "args")?;
            let _: Option<String> = field(map, "parent", "args")?;
            if let Some(answer) = answer {
                let _: Result<Vec<api::tool_windows::TreeNode>, api::errors::ApiError> =
                    FromJson::from_json(answer, "answer")?;
            }
            Ok(())
        }
        "tool-window-handler.list-items" => {
            let _: String = field(map, "window", "args")?;
            if let Some(answer) = answer {
                let _: Result<Vec<api::tool_windows::ListItem>, api::errors::ApiError> =
                    FromJson::from_json(answer, "answer")?;
            }
            Ok(())
        }
        "tool-window-handler.text" => {
            let _: String = field(map, "window", "args")?;
            if let Some(answer) = answer {
                let _: Result<String, api::errors::ApiError> =
                    FromJson::from_json(answer, "answer")?;
            }
            Ok(())
        }
        "tool-window-handler.table-rows" => {
            let _: String = field(map, "window", "args")?;
            let _: Option<api::tool_windows::TableSort> = field(map, "sort", "args")?;
            let _: u32 = field(map, "first", "args")?;
            let _: u32 = field(map, "count", "args")?;
            if let Some(answer) = answer {
                let _: Result<api::tool_windows::TablePage, api::errors::ApiError> =
                    FromJson::from_json(answer, "answer")?;
            }
            Ok(())
        }
        "tool-window-handler.form" => {
            let _: String = field(map, "window", "args")?;
            if let Some(answer) = answer {
                let _: Result<api::tool_windows::FormContent, api::errors::ApiError> =
                    FromJson::from_json(answer, "answer")?;
            }
            Ok(())
        }
        "tool-window-handler.event" => {
            let _: String = field(map, "window", "args")?;
            let _: api::tool_windows::ToolWindowEvent = field(map, "event", "args")?;
            if let Some(answer) = answer {
                let _: Result<(), api::errors::ApiError> = FromJson::from_json(answer, "answer")?;
            }
            Ok(())
        }
        "document-handler.event" => {
            let _: api::documents::DocumentEvent = field(map, "event", "args")?;
            if let Some(answer) = answer {
                let _: Result<(), api::errors::ApiError> = FromJson::from_json(answer, "answer")?;
            }
            Ok(())
        }
        "project-handler.event" => {
            let _: api::project::ProjectEvent = field(map, "event", "args")?;
            if let Some(answer) = answer {
                let _: Result<(), api::errors::ApiError> = FromJson::from_json(answer, "answer")?;
            }
            Ok(())
        }
        "language-handler.complete" => {
            let _: String = field(map, "provider", "args")?;
            let _: api::languages::Place = field(map, "place", "args")?;
            let _: Option<String> = field(map, "trigger", "args")?;
            if let Some(answer) = answer {
                let _: Result<api::languages::CompletionList, api::errors::ApiError> =
                    FromJson::from_json(answer, "answer")?;
            }
            Ok(())
        }
        "language-handler.resolve-completion" => {
            let _: String = field(map, "provider", "args")?;
            let _: api::documents::Document = field(map, "document", "args")?;
            let _: String = field(map, "data", "args")?;
            if let Some(answer) = answer {
                let _: Result<api::languages::CompletionDetails, api::errors::ApiError> =
                    FromJson::from_json(answer, "answer")?;
            }
            Ok(())
        }
        "language-handler.hover" => {
            let _: String = field(map, "provider", "args")?;
            let _: api::languages::Place = field(map, "place", "args")?;
            if let Some(answer) = answer {
                let _: Result<Option<api::languages::HoverText>, api::errors::ApiError> =
                    FromJson::from_json(answer, "answer")?;
            }
            Ok(())
        }
        "language-handler.signatures" => {
            let _: String = field(map, "provider", "args")?;
            let _: api::languages::Place = field(map, "place", "args")?;
            let _: api::languages::SignatureReason = field(map, "reason", "args")?;
            if let Some(answer) = answer {
                let _: Result<Option<api::languages::SignatureHelp>, api::errors::ApiError> =
                    FromJson::from_json(answer, "answer")?;
            }
            Ok(())
        }
        "language-handler.locate" => {
            let _: String = field(map, "provider", "args")?;
            let _: api::languages::Place = field(map, "place", "args")?;
            let _: api::languages::Target = field(map, "target", "args")?;
            if let Some(answer) = answer {
                let _: Result<Vec<api::languages::Location>, api::errors::ApiError> =
                    FromJson::from_json(answer, "answer")?;
            }
            Ok(())
        }
        "language-handler.prepare-rename" => {
            let _: String = field(map, "provider", "args")?;
            let _: api::languages::Place = field(map, "place", "args")?;
            if let Some(answer) = answer {
                let _: Result<Option<api::languages::RenameCheck>, api::errors::ApiError> =
                    FromJson::from_json(answer, "answer")?;
            }
            Ok(())
        }
        "language-handler.rename" => {
            let _: String = field(map, "provider", "args")?;
            let _: api::languages::Place = field(map, "place", "args")?;
            let _: String = field(map, "newName", "args")?;
            if let Some(answer) = answer {
                let _: Result<api::languages::RenameAnswer, api::errors::ApiError> =
                    FromJson::from_json(answer, "answer")?;
            }
            Ok(())
        }
        "language-handler.code-actions" => {
            let _: String = field(map, "provider", "args")?;
            let _: api::documents::Document = field(map, "document", "args")?;
            let _: api::text::Range = field(map, "range", "args")?;
            let _: Option<api::languages::CodeActionKind> = field(map, "kind", "args")?;
            if let Some(answer) = answer {
                let _: Result<Vec<api::languages::CodeAction>, api::errors::ApiError> =
                    FromJson::from_json(answer, "answer")?;
            }
            Ok(())
        }
        "language-handler.resolve-code-action" => {
            let _: String = field(map, "provider", "args")?;
            let _: api::documents::Document = field(map, "document", "args")?;
            let _: String = field(map, "data", "args")?;
            if let Some(answer) = answer {
                let _: Result<Vec<api::documents::DocumentEdits>, api::errors::ApiError> =
                    FromJson::from_json(answer, "answer")?;
            }
            Ok(())
        }
        "language-handler.format" => {
            let _: String = field(map, "provider", "args")?;
            let _: api::documents::Document = field(map, "document", "args")?;
            let _: Option<api::text::Range> = field(map, "range", "args")?;
            if let Some(answer) = answer {
                let _: Result<Option<Vec<api::text::TextEdit>>, api::errors::ApiError> =
                    FromJson::from_json(answer, "answer")?;
            }
            Ok(())
        }
        "language-handler.document-symbols" => {
            let _: String = field(map, "provider", "args")?;
            let _: api::documents::Document = field(map, "document", "args")?;
            if let Some(answer) = answer {
                let _: Result<Vec<api::languages::DocumentSymbol>, api::errors::ApiError> =
                    FromJson::from_json(answer, "answer")?;
            }
            Ok(())
        }
        "language-handler.line-marks" => {
            let _: String = field(map, "provider", "args")?;
            let _: api::documents::Document = field(map, "document", "args")?;
            let _: api::text::Range = field(map, "lines", "args")?;
            if let Some(answer) = answer {
                let _: Result<Vec<api::languages::LineMark>, api::errors::ApiError> =
                    FromJson::from_json(answer, "answer")?;
            }
            Ok(())
        }
        "search-handler.search" => {
            let _: String = field(map, "source", "args")?;
            let _: api::search::SearchQuery = field(map, "query", "args")?;
            if let Some(answer) = answer {
                let _: Result<(), api::errors::ApiError> = FromJson::from_json(answer, "answer")?;
            }
            Ok(())
        }
        "background-handler.run" => {
            let _: String = field(map, "task", "args")?;
            if let Some(answer) = answer {
                let _: Result<(), api::errors::ApiError> = FromJson::from_json(answer, "answer")?;
            }
            Ok(())
        }
        "vcs-handler.base" => {
            let _: String = field(map, "provider", "args")?;
            let _: String = field(map, "path", "args")?;
            if let Some(answer) = answer {
                let _: Result<Option<api::vcs::FileBase>, api::errors::ApiError> =
                    FromJson::from_json(answer, "answer")?;
            }
            Ok(())
        }
        "vcs-handler.annotations" => {
            let _: String = field(map, "provider", "args")?;
            let _: String = field(map, "path", "args")?;
            if let Some(answer) = answer {
                let _: Result<Vec<api::vcs::Annotation>, api::errors::ApiError> =
                    FromJson::from_json(answer, "answer")?;
            }
            Ok(())
        }
        "vcs-handler.event" => {
            let _: String = field(map, "provider", "args")?;
            let _: api::vcs::VcsEvent = field(map, "event", "args")?;
            if let Some(answer) = answer {
                let _: Result<(), api::errors::ApiError> = FromJson::from_json(answer, "answer")?;
            }
            Ok(())
        }
        "pick-list-handler.items" => {
            let _: String = field(map, "list", "args")?;
            let _: Option<String> = field(map, "context", "args")?;
            if let Some(answer) = answer {
                let _: Result<Vec<api::pick_lists::PickItem>, api::errors::ApiError> =
                    FromJson::from_json(answer, "answer")?;
            }
            Ok(())
        }
        "terminal-handler.run" => {
            let _: String = field(map, "provider", "args")?;
            let _: u32 = field(map, "run", "args")?;
            let _: String = field(map, "title", "args")?;
            let _: api::processes::ProcessCommand = field(map, "command", "args")?;
            if let Some(answer) = answer {
                let _: Result<(), api::errors::ApiError> = FromJson::from_json(answer, "answer")?;
            }
            Ok(())
        }
        "terminal-handler.stop" => {
            let _: String = field(map, "provider", "args")?;
            let _: u32 = field(map, "run", "args")?;
            if let Some(answer) = answer {
                let _: Result<(), api::errors::ApiError> = FromJson::from_json(answer, "answer")?;
            }
            Ok(())
        }
        other => Err(format!("{other}: not a function of the contract")),
    }
}

/// Calls the handler `function` of `handlers` with the arguments of a recording; its answer as a recording keeps it. An error says why it cannot be called: no such handler, arguments that are not of its types.
pub(crate) fn dispatch(
    handlers: &api::Handlers,
    function: &str,
    args: &Json,
) -> Result<api::BoxFuture<'static, Json>, String> {
    let map = object(args, "args")?;
    match function {
        "command-handler.run" => {
            let handler = handlers
                .command_handler
                .clone()
                .ok_or("the plugin has no handler command-handler")?;
            let p_command: String = field(map, "command", "args")?;
            let p_args: Vec<api::commands::Argument> = field(map, "args", "args")?;
            Ok(Box::pin(async move {
                handler.run(p_command, p_args).await.to_json()
            }))
        }
        "settings-handler.changed" => {
            let handler = handlers
                .settings_handler
                .clone()
                .ok_or("the plugin has no handler settings-handler")?;
            let p_key: String = field(map, "key", "args")?;
            let p_value: api::values::Value = field(map, "value", "args")?;
            Ok(Box::pin(async move {
                handler.changed(p_key, p_value).await.to_json()
            }))
        }
        "tool-window-handler.tree-children" => {
            let handler = handlers
                .tool_window_handler
                .clone()
                .ok_or("the plugin has no handler tool-window-handler")?;
            let p_window: String = field(map, "window", "args")?;
            let p_parent: Option<String> = field(map, "parent", "args")?;
            Ok(Box::pin(async move {
                handler.tree_children(p_window, p_parent).await.to_json()
            }))
        }
        "tool-window-handler.list-items" => {
            let handler = handlers
                .tool_window_handler
                .clone()
                .ok_or("the plugin has no handler tool-window-handler")?;
            let p_window: String = field(map, "window", "args")?;
            Ok(Box::pin(async move {
                handler.list_items(p_window).await.to_json()
            }))
        }
        "tool-window-handler.text" => {
            let handler = handlers
                .tool_window_handler
                .clone()
                .ok_or("the plugin has no handler tool-window-handler")?;
            let p_window: String = field(map, "window", "args")?;
            Ok(Box::pin(
                async move { handler.text(p_window).await.to_json() },
            ))
        }
        "tool-window-handler.table-rows" => {
            let handler = handlers
                .tool_window_handler
                .clone()
                .ok_or("the plugin has no handler tool-window-handler")?;
            let p_window: String = field(map, "window", "args")?;
            let p_sort: Option<api::tool_windows::TableSort> = field(map, "sort", "args")?;
            let p_first: u32 = field(map, "first", "args")?;
            let p_count: u32 = field(map, "count", "args")?;
            Ok(Box::pin(async move {
                handler
                    .table_rows(p_window, p_sort, p_first, p_count)
                    .await
                    .to_json()
            }))
        }
        "tool-window-handler.form" => {
            let handler = handlers
                .tool_window_handler
                .clone()
                .ok_or("the plugin has no handler tool-window-handler")?;
            let p_window: String = field(map, "window", "args")?;
            Ok(Box::pin(
                async move { handler.form(p_window).await.to_json() },
            ))
        }
        "tool-window-handler.event" => {
            let handler = handlers
                .tool_window_handler
                .clone()
                .ok_or("the plugin has no handler tool-window-handler")?;
            let p_window: String = field(map, "window", "args")?;
            let p_event: api::tool_windows::ToolWindowEvent = field(map, "event", "args")?;
            Ok(Box::pin(async move {
                handler.event(p_window, p_event).await.to_json()
            }))
        }
        "document-handler.event" => {
            let handler = handlers
                .document_handler
                .clone()
                .ok_or("the plugin has no handler document-handler")?;
            let p_event: api::documents::DocumentEvent = field(map, "event", "args")?;
            Ok(Box::pin(
                async move { handler.event(p_event).await.to_json() },
            ))
        }
        "project-handler.event" => {
            let handler = handlers
                .project_handler
                .clone()
                .ok_or("the plugin has no handler project-handler")?;
            let p_event: api::project::ProjectEvent = field(map, "event", "args")?;
            Ok(Box::pin(
                async move { handler.event(p_event).await.to_json() },
            ))
        }
        "language-handler.complete" => {
            let handler = handlers
                .language_handler
                .clone()
                .ok_or("the plugin has no handler language-handler")?;
            let p_provider: String = field(map, "provider", "args")?;
            let p_place: api::languages::Place = field(map, "place", "args")?;
            let p_trigger: Option<String> = field(map, "trigger", "args")?;
            Ok(Box::pin(async move {
                handler
                    .complete(p_provider, p_place, p_trigger)
                    .await
                    .to_json()
            }))
        }
        "language-handler.resolve-completion" => {
            let handler = handlers
                .language_handler
                .clone()
                .ok_or("the plugin has no handler language-handler")?;
            let p_provider: String = field(map, "provider", "args")?;
            let p_document: api::documents::Document = field(map, "document", "args")?;
            let p_data: String = field(map, "data", "args")?;
            Ok(Box::pin(async move {
                handler
                    .resolve_completion(p_provider, p_document, p_data)
                    .await
                    .to_json()
            }))
        }
        "language-handler.hover" => {
            let handler = handlers
                .language_handler
                .clone()
                .ok_or("the plugin has no handler language-handler")?;
            let p_provider: String = field(map, "provider", "args")?;
            let p_place: api::languages::Place = field(map, "place", "args")?;
            Ok(Box::pin(async move {
                handler.hover(p_provider, p_place).await.to_json()
            }))
        }
        "language-handler.signatures" => {
            let handler = handlers
                .language_handler
                .clone()
                .ok_or("the plugin has no handler language-handler")?;
            let p_provider: String = field(map, "provider", "args")?;
            let p_place: api::languages::Place = field(map, "place", "args")?;
            let p_reason: api::languages::SignatureReason = field(map, "reason", "args")?;
            Ok(Box::pin(async move {
                handler
                    .signatures(p_provider, p_place, p_reason)
                    .await
                    .to_json()
            }))
        }
        "language-handler.locate" => {
            let handler = handlers
                .language_handler
                .clone()
                .ok_or("the plugin has no handler language-handler")?;
            let p_provider: String = field(map, "provider", "args")?;
            let p_place: api::languages::Place = field(map, "place", "args")?;
            let p_target: api::languages::Target = field(map, "target", "args")?;
            Ok(Box::pin(async move {
                handler
                    .locate(p_provider, p_place, p_target)
                    .await
                    .to_json()
            }))
        }
        "language-handler.prepare-rename" => {
            let handler = handlers
                .language_handler
                .clone()
                .ok_or("the plugin has no handler language-handler")?;
            let p_provider: String = field(map, "provider", "args")?;
            let p_place: api::languages::Place = field(map, "place", "args")?;
            Ok(Box::pin(async move {
                handler.prepare_rename(p_provider, p_place).await.to_json()
            }))
        }
        "language-handler.rename" => {
            let handler = handlers
                .language_handler
                .clone()
                .ok_or("the plugin has no handler language-handler")?;
            let p_provider: String = field(map, "provider", "args")?;
            let p_place: api::languages::Place = field(map, "place", "args")?;
            let p_new_name: String = field(map, "newName", "args")?;
            Ok(Box::pin(async move {
                handler
                    .rename(p_provider, p_place, p_new_name)
                    .await
                    .to_json()
            }))
        }
        "language-handler.code-actions" => {
            let handler = handlers
                .language_handler
                .clone()
                .ok_or("the plugin has no handler language-handler")?;
            let p_provider: String = field(map, "provider", "args")?;
            let p_document: api::documents::Document = field(map, "document", "args")?;
            let p_range: api::text::Range = field(map, "range", "args")?;
            let p_kind: Option<api::languages::CodeActionKind> = field(map, "kind", "args")?;
            Ok(Box::pin(async move {
                handler
                    .code_actions(p_provider, p_document, p_range, p_kind)
                    .await
                    .to_json()
            }))
        }
        "language-handler.resolve-code-action" => {
            let handler = handlers
                .language_handler
                .clone()
                .ok_or("the plugin has no handler language-handler")?;
            let p_provider: String = field(map, "provider", "args")?;
            let p_document: api::documents::Document = field(map, "document", "args")?;
            let p_data: String = field(map, "data", "args")?;
            Ok(Box::pin(async move {
                handler
                    .resolve_code_action(p_provider, p_document, p_data)
                    .await
                    .to_json()
            }))
        }
        "language-handler.format" => {
            let handler = handlers
                .language_handler
                .clone()
                .ok_or("the plugin has no handler language-handler")?;
            let p_provider: String = field(map, "provider", "args")?;
            let p_document: api::documents::Document = field(map, "document", "args")?;
            let p_range: Option<api::text::Range> = field(map, "range", "args")?;
            Ok(Box::pin(async move {
                handler
                    .format(p_provider, p_document, p_range)
                    .await
                    .to_json()
            }))
        }
        "language-handler.document-symbols" => {
            let handler = handlers
                .language_handler
                .clone()
                .ok_or("the plugin has no handler language-handler")?;
            let p_provider: String = field(map, "provider", "args")?;
            let p_document: api::documents::Document = field(map, "document", "args")?;
            Ok(Box::pin(async move {
                handler
                    .document_symbols(p_provider, p_document)
                    .await
                    .to_json()
            }))
        }
        "language-handler.line-marks" => {
            let handler = handlers
                .language_handler
                .clone()
                .ok_or("the plugin has no handler language-handler")?;
            let p_provider: String = field(map, "provider", "args")?;
            let p_document: api::documents::Document = field(map, "document", "args")?;
            let p_lines: api::text::Range = field(map, "lines", "args")?;
            Ok(Box::pin(async move {
                handler
                    .line_marks(p_provider, p_document, p_lines)
                    .await
                    .to_json()
            }))
        }
        "search-handler.search" => {
            let handler = handlers
                .search_handler
                .clone()
                .ok_or("the plugin has no handler search-handler")?;
            let p_source: String = field(map, "source", "args")?;
            let p_query: api::search::SearchQuery = field(map, "query", "args")?;
            Ok(Box::pin(async move {
                handler.search(p_source, p_query).await.to_json()
            }))
        }
        "background-handler.run" => {
            let handler = handlers
                .background_handler
                .clone()
                .ok_or("the plugin has no handler background-handler")?;
            let p_task: String = field(map, "task", "args")?;
            Ok(Box::pin(async move { handler.run(p_task).await.to_json() }))
        }
        "vcs-handler.base" => {
            let handler = handlers
                .vcs_handler
                .clone()
                .ok_or("the plugin has no handler vcs-handler")?;
            let p_provider: String = field(map, "provider", "args")?;
            let p_path: String = field(map, "path", "args")?;
            Ok(Box::pin(async move {
                handler.base(p_provider, p_path).await.to_json()
            }))
        }
        "vcs-handler.annotations" => {
            let handler = handlers
                .vcs_handler
                .clone()
                .ok_or("the plugin has no handler vcs-handler")?;
            let p_provider: String = field(map, "provider", "args")?;
            let p_path: String = field(map, "path", "args")?;
            Ok(Box::pin(async move {
                handler.annotations(p_provider, p_path).await.to_json()
            }))
        }
        "vcs-handler.event" => {
            let handler = handlers
                .vcs_handler
                .clone()
                .ok_or("the plugin has no handler vcs-handler")?;
            let p_provider: String = field(map, "provider", "args")?;
            let p_event: api::vcs::VcsEvent = field(map, "event", "args")?;
            Ok(Box::pin(async move {
                handler.event(p_provider, p_event).await.to_json()
            }))
        }
        "pick-list-handler.items" => {
            let handler = handlers
                .pick_list_handler
                .clone()
                .ok_or("the plugin has no handler pick-list-handler")?;
            let p_list: String = field(map, "list", "args")?;
            let p_context: Option<String> = field(map, "context", "args")?;
            Ok(Box::pin(async move {
                handler.items(p_list, p_context).await.to_json()
            }))
        }
        "terminal-handler.run" => {
            let handler = handlers
                .terminal_handler
                .clone()
                .ok_or("the plugin has no handler terminal-handler")?;
            let p_provider: String = field(map, "provider", "args")?;
            let p_run: u32 = field(map, "run", "args")?;
            let p_title: String = field(map, "title", "args")?;
            let p_command: api::processes::ProcessCommand = field(map, "command", "args")?;
            Ok(Box::pin(async move {
                handler
                    .run(p_provider, p_run, p_title, p_command)
                    .await
                    .to_json()
            }))
        }
        "terminal-handler.stop" => {
            let handler = handlers
                .terminal_handler
                .clone()
                .ok_or("the plugin has no handler terminal-handler")?;
            let p_provider: String = field(map, "provider", "args")?;
            let p_run: u32 = field(map, "run", "args")?;
            Ok(Box::pin(async move {
                handler.stop(p_provider, p_run).await.to_json()
            }))
        }
        other => Err(format!("{other}: not a handler of the contract")),
    }
}

/// Calls every handler of `handlers` once with empty arguments, in the order of [`FUNCTIONS`].
#[cfg(test)]
pub(crate) async fn every_handler(handlers: &api::Handlers) {
    use super::json::Zero;
    if let Some(handler) = &handlers.command_handler {
        let _ = handler.run(Zero::zero(), Zero::zero()).await;
    }
    if let Some(handler) = &handlers.settings_handler {
        let _ = handler.changed(Zero::zero(), Zero::zero()).await;
    }
    if let Some(handler) = &handlers.tool_window_handler {
        let _ = handler.tree_children(Zero::zero(), Zero::zero()).await;
        let _ = handler.list_items(Zero::zero()).await;
        let _ = handler.text(Zero::zero()).await;
        let _ = handler
            .table_rows(Zero::zero(), Zero::zero(), Zero::zero(), Zero::zero())
            .await;
        let _ = handler.form(Zero::zero()).await;
        let _ = handler.event(Zero::zero(), Zero::zero()).await;
    }
    if let Some(handler) = &handlers.document_handler {
        let _ = handler.event(Zero::zero()).await;
    }
    if let Some(handler) = &handlers.project_handler {
        let _ = handler.event(Zero::zero()).await;
    }
    if let Some(handler) = &handlers.language_handler {
        let _ = handler
            .complete(Zero::zero(), Zero::zero(), Zero::zero())
            .await;
        let _ = handler
            .resolve_completion(Zero::zero(), Zero::zero(), Zero::zero())
            .await;
        let _ = handler.hover(Zero::zero(), Zero::zero()).await;
        let _ = handler
            .signatures(Zero::zero(), Zero::zero(), Zero::zero())
            .await;
        let _ = handler
            .locate(Zero::zero(), Zero::zero(), Zero::zero())
            .await;
        let _ = handler.prepare_rename(Zero::zero(), Zero::zero()).await;
        let _ = handler
            .rename(Zero::zero(), Zero::zero(), Zero::zero())
            .await;
        let _ = handler
            .code_actions(Zero::zero(), Zero::zero(), Zero::zero(), Zero::zero())
            .await;
        let _ = handler
            .resolve_code_action(Zero::zero(), Zero::zero(), Zero::zero())
            .await;
        let _ = handler
            .format(Zero::zero(), Zero::zero(), Zero::zero())
            .await;
        let _ = handler.document_symbols(Zero::zero(), Zero::zero()).await;
        let _ = handler
            .line_marks(Zero::zero(), Zero::zero(), Zero::zero())
            .await;
    }
    if let Some(handler) = &handlers.search_handler {
        let _ = handler.search(Zero::zero(), Zero::zero()).await;
    }
    if let Some(handler) = &handlers.background_handler {
        let _ = handler.run(Zero::zero()).await;
    }
    if let Some(handler) = &handlers.vcs_handler {
        let _ = handler.base(Zero::zero(), Zero::zero()).await;
        let _ = handler.annotations(Zero::zero(), Zero::zero()).await;
        let _ = handler.event(Zero::zero(), Zero::zero()).await;
    }
    if let Some(handler) = &handlers.pick_list_handler {
        let _ = handler.items(Zero::zero(), Zero::zero()).await;
    }
    if let Some(handler) = &handlers.terminal_handler {
        let _ = handler
            .run(Zero::zero(), Zero::zero(), Zero::zero(), Zero::zero())
            .await;
        let _ = handler.stop(Zero::zero(), Zero::zero()).await;
    }
}

/// The JavaScript of a plugin whose command calls every service of the world once with empty arguments.
#[cfg(test)]
pub(crate) const EVERY_SERVICE: &str = r#"import { documents, diagnostics, commands, settings, toolWindows, project, search, statusBar, notifications, background, processes, downloads, nativeViews, vcs, pickLists, dialogs, terminals, system, storage, clipboard, secrets, leaving, decorations, plugins } from "webcyclone:plugin";
const calls = [
  () => documents.openDocuments(),
  () => documents.active(),
  () => documents.languageOf(""),
  () => documents.text(""),
  () => documents.read(""),
  () => documents.apply([]),
  () => documents.save([]),
  () => diagnostics.publish("", "", undefined, []),
  () => commands.execute("", []),
  () => settings.get(""),
  () => toolWindows.refresh("", undefined),
  () => toolWindows.show("", false),
  () => toolWindows.toggle(""),
  () => toolWindows.select("", ""),
  () => project.root(),
  () => project.readDirectory(""),
  () => project.readTimes(""),
  () => project.absolutePath(""),
  () => project.isTrusted(),
  () => search.add(0, []),
  () => statusBar.update("", undefined),
  () => statusBar.progress(undefined),
  () => notifications.show("", []),
  () => notifications.hide(""),
  () => background.start(""),
  () => background.sleep(0),
  () => background.finishBeforeLeaving("", undefined),
  () => background.takeTurn(""),
  () => background.endTurn(""),
  () => background.wantTurn(""),
  () => processes.start("", { program: "", arguments: [], directory: undefined, environment: [], argv0: undefined, terminal: undefined }),
  () => processes.write(0, new Uint8Array(0)),
  () => processes.closeInput(0),
  () => processes.read(0),
  () => processes.kill(0),
  () => processes.finishBeforeLeaving(0, { key: "", arguments: [] }),
  () => processes.resize(0, { columns: 0, rows: 0 }),
  () => processes.foreground(0),
  () => downloads.fetch(""),
  () => downloads.find(""),
  () => nativeViews.open("", "", false),
  () => nativeViews.close("", ""),
  () => vcs.setStatuses("", []),
  () => vcs.basesChanged("", undefined),
  () => vcs.watch("", []),
  () => pickLists.show("", undefined, { tag: "center" }),
  () => dialogs.askText("", "", undefined, []),
  () => dialogs.confirm("", [], []),
  () => terminals.run("", { program: "", arguments: [], directory: undefined, environment: [], argv0: undefined, terminal: undefined }),
  () => terminals.wait(0),
  () => terminals.stop(0),
  () => terminals.ended("", 0, undefined),
  () => system.openUrl(""),
  () => storage.get("global", ""),
  () => storage.keys("global", ""),
  () => storage.set("global", "", undefined),
  () => storage.flush("global"),
  () => clipboard.readText(),
  () => clipboard.writeText(""),
  () => secrets.get(""),
  () => secrets.set("", ""),
  () => secrets.delete(""),
  () => leaving.mark(undefined),
  () => decorations.set("", "", undefined, []),
  () => plugins.all(),
  () => plugins.console("", 0),
  () => plugins.changed(0),
  () => plugins.reload(""),
  () => plugins.setEnabled("", false),
  () => plugins.freeze(""),
  () => plugins.unfreeze(""),
  () => plugins.showFolder(""),
  () => plugins.startRecording(""),
  () => plugins.stopRecording(""),
  () => plugins.agentSession("", "", []),
];
export default {
  commandHandler: {
    async run() {
      for (const call of calls) {
        try { await call(); } catch (error) {}
      }
    },
  },
};
"#;
