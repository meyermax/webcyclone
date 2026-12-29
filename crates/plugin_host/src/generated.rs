//! Generated from `crates/plugin_api/wit` (AR-2) by `crates/plugin_api/bindgen/tests/bindings/bridge.rs`. Do
//! not edit: change the WIT files and run `sh scripts/update-plugin-api.sh`.
//!
//! The types of `bindgen!` and the types of `webcyclone-plugin-api`, the services of the core for the instance
//! with the check of each call, the handlers that call it.

use std::sync::Arc;

use wasmtime::component::{Accessor, HasSelf};
use webcyclone_plugin_api as api;

use crate::{
    bindings::webcyclone::plugin as wit,
    instance::{Bridge, State},
    recording::{self, ToJson as _},
};
impl From<wit::text::Position> for api::text::Position {
    fn from(value: wit::text::Position) -> Self {
        Self {
            line: value.line,
            character: value.character,
        }
    }
}

impl From<api::text::Position> for wit::text::Position {
    fn from(value: api::text::Position) -> Self {
        Self {
            line: value.line,
            character: value.character,
        }
    }
}

impl crate::size::Size for wit::text::Position {
    fn size(&self) -> u64 {
        0u64.saturating_add(self.line.size())
            .saturating_add(self.character.size())
    }
}

impl From<wit::text::Range> for api::text::Range {
    fn from(value: wit::text::Range) -> Self {
        Self {
            start: value.start.into(),
            end: value.end.into(),
        }
    }
}

impl From<api::text::Range> for wit::text::Range {
    fn from(value: api::text::Range) -> Self {
        Self {
            start: value.start.into(),
            end: value.end.into(),
        }
    }
}

impl crate::size::Size for wit::text::Range {
    fn size(&self) -> u64 {
        0u64.saturating_add(self.start.size())
            .saturating_add(self.end.size())
    }
}

impl From<wit::text::TextEdit> for api::text::TextEdit {
    fn from(value: wit::text::TextEdit) -> Self {
        Self {
            range: value.range.into(),
            new_text: value.new_text,
        }
    }
}

impl From<api::text::TextEdit> for wit::text::TextEdit {
    fn from(value: api::text::TextEdit) -> Self {
        Self {
            range: value.range.into(),
            new_text: value.new_text,
        }
    }
}

impl crate::size::Size for wit::text::TextEdit {
    fn size(&self) -> u64 {
        0u64.saturating_add(self.range.size())
            .saturating_add(self.new_text.size())
    }
}

impl From<wit::text::Span> for api::text::Span {
    fn from(value: wit::text::Span) -> Self {
        Self {
            start: value.start,
            end: value.end,
        }
    }
}

impl From<api::text::Span> for wit::text::Span {
    fn from(value: api::text::Span) -> Self {
        Self {
            start: value.start,
            end: value.end,
        }
    }
}

impl crate::size::Size for wit::text::Span {
    fn size(&self) -> u64 {
        0u64.saturating_add(self.start.size())
            .saturating_add(self.end.size())
    }
}

impl From<wit::errors::SourcePlace> for api::errors::SourcePlace {
    fn from(value: wit::errors::SourcePlace) -> Self {
        Self {
            path: value.path,
            position: value.position.into(),
        }
    }
}

impl From<api::errors::SourcePlace> for wit::errors::SourcePlace {
    fn from(value: api::errors::SourcePlace) -> Self {
        Self {
            path: value.path,
            position: value.position.into(),
        }
    }
}

impl crate::size::Size for wit::errors::SourcePlace {
    fn size(&self) -> u64 {
        0u64.saturating_add(self.path.size())
            .saturating_add(self.position.size())
    }
}

impl From<wit::errors::ApiError> for api::errors::ApiError {
    fn from(value: wit::errors::ApiError) -> Self {
        Self {
            code: value.code,
            place: value.place,
            message: value.message,
            expected: value.expected,
            fix: value.fix,
            source: value.source.map(|value| value.into()),
        }
    }
}

impl From<api::errors::ApiError> for wit::errors::ApiError {
    fn from(value: api::errors::ApiError) -> Self {
        Self {
            code: value.code,
            place: value.place,
            message: value.message,
            expected: value.expected,
            fix: value.fix,
            source: value.source.map(|value| value.into()),
        }
    }
}

impl crate::size::Size for wit::errors::ApiError {
    fn size(&self) -> u64 {
        0u64.saturating_add(self.code.size())
            .saturating_add(self.place.size())
            .saturating_add(self.message.size())
            .saturating_add(self.expected.size())
            .saturating_add(self.fix.size())
            .saturating_add(self.source.size())
    }
}

impl From<wit::values::ValueKind> for api::values::ValueKind {
    fn from(value: wit::values::ValueKind) -> Self {
        match value {
            wit::values::ValueKind::Boolean => Self::Boolean,
            wit::values::ValueKind::Integer => Self::Integer,
            wit::values::ValueKind::Number => Self::Number,
            wit::values::ValueKind::Text => Self::Text,
            wit::values::ValueKind::Texts => Self::Texts,
        }
    }
}

impl From<api::values::ValueKind> for wit::values::ValueKind {
    fn from(value: api::values::ValueKind) -> Self {
        match value {
            api::values::ValueKind::Boolean => Self::Boolean,
            api::values::ValueKind::Integer => Self::Integer,
            api::values::ValueKind::Number => Self::Number,
            api::values::ValueKind::Text => Self::Text,
            api::values::ValueKind::Texts => Self::Texts,
        }
    }
}

impl crate::size::Size for wit::values::ValueKind {
    fn size(&self) -> u64 {
        0
    }
}

impl From<wit::values::Value> for api::values::Value {
    fn from(value: wit::values::Value) -> Self {
        match value {
            wit::values::Value::Boolean(value) => Self::Boolean(value),
            wit::values::Value::Integer(value) => Self::Integer(value),
            wit::values::Value::Number(value) => Self::Number(value),
            wit::values::Value::Text(value) => Self::Text(value),
            wit::values::Value::Texts(value) => Self::Texts(value),
        }
    }
}

impl From<api::values::Value> for wit::values::Value {
    fn from(value: api::values::Value) -> Self {
        match value {
            api::values::Value::Boolean(value) => Self::Boolean(value),
            api::values::Value::Integer(value) => Self::Integer(value),
            api::values::Value::Number(value) => Self::Number(value),
            api::values::Value::Text(value) => Self::Text(value),
            api::values::Value::Texts(value) => Self::Texts(value),
        }
    }
}

impl crate::size::Size for wit::values::Value {
    fn size(&self) -> u64 {
        match self {
            Self::Boolean(value) => value.size(),
            Self::Integer(value) => value.size(),
            Self::Number(value) => value.size(),
            Self::Text(value) => value.size(),
            Self::Texts(value) => value.size(),
        }
    }
}

impl From<wit::texts::MessageArgument> for api::texts::MessageArgument {
    fn from(value: wit::texts::MessageArgument) -> Self {
        Self {
            name: value.name,
            value: value.value,
        }
    }
}

impl From<api::texts::MessageArgument> for wit::texts::MessageArgument {
    fn from(value: api::texts::MessageArgument) -> Self {
        Self {
            name: value.name,
            value: value.value,
        }
    }
}

impl crate::size::Size for wit::texts::MessageArgument {
    fn size(&self) -> u64 {
        0u64.saturating_add(self.name.size())
            .saturating_add(self.value.size())
    }
}

impl From<wit::texts::Message> for api::texts::Message {
    fn from(value: wit::texts::Message) -> Self {
        Self {
            key: value.key,
            arguments: value
                .arguments
                .into_iter()
                .map(|value| value.into())
                .collect(),
        }
    }
}

impl From<api::texts::Message> for wit::texts::Message {
    fn from(value: api::texts::Message) -> Self {
        Self {
            key: value.key,
            arguments: value
                .arguments
                .into_iter()
                .map(|value| value.into())
                .collect(),
        }
    }
}

impl crate::size::Size for wit::texts::Message {
    fn size(&self) -> u64 {
        0u64.saturating_add(self.key.size())
            .saturating_add(self.arguments.size())
    }
}

impl From<wit::texts::Label> for api::texts::Label {
    fn from(value: wit::texts::Label) -> Self {
        match value {
            wit::texts::Label::Message(value) => Self::Message(value.into()),
            wit::texts::Label::Data(value) => Self::Data(value),
        }
    }
}

impl From<api::texts::Label> for wit::texts::Label {
    fn from(value: api::texts::Label) -> Self {
        match value {
            api::texts::Label::Message(value) => Self::Message(value.into()),
            api::texts::Label::Data(value) => Self::Data(value),
        }
    }
}

impl crate::size::Size for wit::texts::Label {
    fn size(&self) -> u64 {
        match self {
            Self::Message(value) => value.size(),
            Self::Data(value) => value.size(),
        }
    }
}

impl From<wit::documents::Indentation> for api::documents::Indentation {
    fn from(value: wit::documents::Indentation) -> Self {
        Self {
            size: value.size,
            tabs: value.tabs,
        }
    }
}

impl From<api::documents::Indentation> for wit::documents::Indentation {
    fn from(value: api::documents::Indentation) -> Self {
        Self {
            size: value.size,
            tabs: value.tabs,
        }
    }
}

impl crate::size::Size for wit::documents::Indentation {
    fn size(&self) -> u64 {
        0u64.saturating_add(self.size.size())
            .saturating_add(self.tabs.size())
    }
}

impl From<wit::documents::Document> for api::documents::Document {
    fn from(value: wit::documents::Document) -> Self {
        Self {
            path: value.path,
            language: value.language,
            version: value.version,
            indentation: value.indentation.into(),
        }
    }
}

impl From<api::documents::Document> for wit::documents::Document {
    fn from(value: api::documents::Document) -> Self {
        Self {
            path: value.path,
            language: value.language,
            version: value.version,
            indentation: value.indentation.into(),
        }
    }
}

impl crate::size::Size for wit::documents::Document {
    fn size(&self) -> u64 {
        0u64.saturating_add(self.path.size())
            .saturating_add(self.language.size())
            .saturating_add(self.version.size())
            .saturating_add(self.indentation.size())
    }
}

impl From<wit::documents::DocumentText> for api::documents::DocumentText {
    fn from(value: wit::documents::DocumentText) -> Self {
        Self {
            version: value.version,
            text: value.text,
        }
    }
}

impl From<api::documents::DocumentText> for wit::documents::DocumentText {
    fn from(value: api::documents::DocumentText) -> Self {
        Self {
            version: value.version,
            text: value.text,
        }
    }
}

impl crate::size::Size for wit::documents::DocumentText {
    fn size(&self) -> u64 {
        0u64.saturating_add(self.version.size())
            .saturating_add(self.text.size())
    }
}

impl From<wit::documents::DocumentChange> for api::documents::DocumentChange {
    fn from(value: wit::documents::DocumentChange) -> Self {
        Self {
            path: value.path,
            previous_version: value.previous_version,
            version: value.version,
            edits: value
                .edits
                .map(|value| value.into_iter().map(|value| value.into()).collect()),
        }
    }
}

impl From<api::documents::DocumentChange> for wit::documents::DocumentChange {
    fn from(value: api::documents::DocumentChange) -> Self {
        Self {
            path: value.path,
            previous_version: value.previous_version,
            version: value.version,
            edits: value
                .edits
                .map(|value| value.into_iter().map(|value| value.into()).collect()),
        }
    }
}

impl crate::size::Size for wit::documents::DocumentChange {
    fn size(&self) -> u64 {
        0u64.saturating_add(self.path.size())
            .saturating_add(self.previous_version.size())
            .saturating_add(self.version.size())
            .saturating_add(self.edits.size())
    }
}

impl From<wit::documents::DocumentEdits> for api::documents::DocumentEdits {
    fn from(value: wit::documents::DocumentEdits) -> Self {
        Self {
            path: value.path,
            version: value.version,
            edits: value.edits.into_iter().map(|value| value.into()).collect(),
        }
    }
}

impl From<api::documents::DocumentEdits> for wit::documents::DocumentEdits {
    fn from(value: api::documents::DocumentEdits) -> Self {
        Self {
            path: value.path,
            version: value.version,
            edits: value.edits.into_iter().map(|value| value.into()).collect(),
        }
    }
}

impl crate::size::Size for wit::documents::DocumentEdits {
    fn size(&self) -> u64 {
        0u64.saturating_add(self.path.size())
            .saturating_add(self.version.size())
            .saturating_add(self.edits.size())
    }
}

impl From<wit::documents::ActiveEditor> for api::documents::ActiveEditor {
    fn from(value: wit::documents::ActiveEditor) -> Self {
        Self {
            path: value.path,
            version: value.version,
            selection: value.selection.into(),
            caret: value.caret.into(),
        }
    }
}

impl From<api::documents::ActiveEditor> for wit::documents::ActiveEditor {
    fn from(value: api::documents::ActiveEditor) -> Self {
        Self {
            path: value.path,
            version: value.version,
            selection: value.selection.into(),
            caret: value.caret.into(),
        }
    }
}

impl crate::size::Size for wit::documents::ActiveEditor {
    fn size(&self) -> u64 {
        0u64.saturating_add(self.path.size())
            .saturating_add(self.version.size())
            .saturating_add(self.selection.size())
            .saturating_add(self.caret.size())
    }
}

impl From<wit::documents::DocumentEvent> for api::documents::DocumentEvent {
    fn from(value: wit::documents::DocumentEvent) -> Self {
        match value {
            wit::documents::DocumentEvent::Opened(value) => Self::Opened(value.into()),
            wit::documents::DocumentEvent::Changed(value) => Self::Changed(value.into()),
            wit::documents::DocumentEvent::IndentationChanged(value) => {
                Self::IndentationChanged(value.into())
            }
            wit::documents::DocumentEvent::Saved(value) => Self::Saved(value.into()),
            wit::documents::DocumentEvent::Closed(value) => Self::Closed(value),
            wit::documents::DocumentEvent::Lost => Self::Lost,
            wit::documents::DocumentEvent::SelectionChanged(value) => {
                Self::SelectionChanged(value.into())
            }
        }
    }
}

impl From<api::documents::DocumentEvent> for wit::documents::DocumentEvent {
    fn from(value: api::documents::DocumentEvent) -> Self {
        match value {
            api::documents::DocumentEvent::Opened(value) => Self::Opened(value.into()),
            api::documents::DocumentEvent::Changed(value) => Self::Changed(value.into()),
            api::documents::DocumentEvent::IndentationChanged(value) => {
                Self::IndentationChanged(value.into())
            }
            api::documents::DocumentEvent::Saved(value) => Self::Saved(value.into()),
            api::documents::DocumentEvent::Closed(value) => Self::Closed(value),
            api::documents::DocumentEvent::Lost => Self::Lost,
            api::documents::DocumentEvent::SelectionChanged(value) => {
                Self::SelectionChanged(value.into())
            }
        }
    }
}

impl crate::size::Size for wit::documents::DocumentEvent {
    fn size(&self) -> u64 {
        match self {
            Self::Opened(value) => value.size(),
            Self::Changed(value) => value.size(),
            Self::IndentationChanged(value) => value.size(),
            Self::Saved(value) => value.size(),
            Self::Closed(value) => value.size(),
            Self::Lost => 0,
            Self::SelectionChanged(value) => value.size(),
        }
    }
}

impl From<wit::languages::Delimiters> for api::languages::Delimiters {
    fn from(value: wit::languages::Delimiters) -> Self {
        Self {
            open: value.open,
            close: value.close,
        }
    }
}

impl From<api::languages::Delimiters> for wit::languages::Delimiters {
    fn from(value: api::languages::Delimiters) -> Self {
        Self {
            open: value.open,
            close: value.close,
        }
    }
}

impl crate::size::Size for wit::languages::Delimiters {
    fn size(&self) -> u64 {
        0u64.saturating_add(self.open.size())
            .saturating_add(self.close.size())
    }
}

impl From<wit::languages::Grammar> for api::languages::Grammar {
    fn from(value: wit::languages::Grammar) -> Self {
        Self {
            module: value.module,
            highlights: value.highlights,
            folds: value.folds,
            structure: value.structure,
            injections: value.injections,
        }
    }
}

impl From<api::languages::Grammar> for wit::languages::Grammar {
    fn from(value: api::languages::Grammar) -> Self {
        Self {
            module: value.module,
            highlights: value.highlights,
            folds: value.folds,
            structure: value.structure,
            injections: value.injections,
        }
    }
}

impl crate::size::Size for wit::languages::Grammar {
    fn size(&self) -> u64 {
        0u64.saturating_add(self.module.size())
            .saturating_add(self.highlights.size())
            .saturating_add(self.folds.size())
            .saturating_add(self.structure.size())
            .saturating_add(self.injections.size())
    }
}

impl From<wit::languages::Language> for api::languages::Language {
    fn from(value: wit::languages::Language) -> Self {
        Self {
            id: value.id,
            name_key: value.name_key,
            extensions: value.extensions,
            file_names: value.file_names,
            comment: value.comment,
            block_comment: value.block_comment.map(|value| value.into()),
            brackets: value
                .brackets
                .into_iter()
                .map(|value| value.into())
                .collect(),
            auto_closing: value
                .auto_closing
                .into_iter()
                .map(|value| value.into())
                .collect(),
            grammar: value.grammar.map(|value| value.into()),
        }
    }
}

impl From<api::languages::Language> for wit::languages::Language {
    fn from(value: api::languages::Language) -> Self {
        Self {
            id: value.id,
            name_key: value.name_key,
            extensions: value.extensions,
            file_names: value.file_names,
            comment: value.comment,
            block_comment: value.block_comment.map(|value| value.into()),
            brackets: value
                .brackets
                .into_iter()
                .map(|value| value.into())
                .collect(),
            auto_closing: value
                .auto_closing
                .into_iter()
                .map(|value| value.into())
                .collect(),
            grammar: value.grammar.map(|value| value.into()),
        }
    }
}

impl crate::size::Size for wit::languages::Language {
    fn size(&self) -> u64 {
        0u64.saturating_add(self.id.size())
            .saturating_add(self.name_key.size())
            .saturating_add(self.extensions.size())
            .saturating_add(self.file_names.size())
            .saturating_add(self.comment.size())
            .saturating_add(self.block_comment.size())
            .saturating_add(self.brackets.size())
            .saturating_add(self.auto_closing.size())
            .saturating_add(self.grammar.size())
    }
}

impl From<wit::languages::Feature> for api::languages::Feature {
    fn from(value: wit::languages::Feature) -> Self {
        match value {
            wit::languages::Feature::Completion => Self::Completion,
            wit::languages::Feature::Hover => Self::Hover,
            wit::languages::Feature::Signatures => Self::Signatures,
            wit::languages::Feature::Declaration => Self::Declaration,
            wit::languages::Feature::Implementation => Self::Implementation,
            wit::languages::Feature::TypeDefinition => Self::TypeDefinition,
            wit::languages::Feature::Usages => Self::Usages,
            wit::languages::Feature::Rename => Self::Rename,
            wit::languages::Feature::CodeActions => Self::CodeActions,
            wit::languages::Feature::Formatting => Self::Formatting,
            wit::languages::Feature::DocumentSymbols => Self::DocumentSymbols,
            wit::languages::Feature::LineMarks => Self::LineMarks,
            wit::languages::Feature::DocumentHighlights => Self::DocumentHighlights,
            wit::languages::Feature::CompletionStops => Self::CompletionStops,
            wit::languages::Feature::InlayHints => Self::InlayHints,
            wit::languages::Feature::CallHierarchy => Self::CallHierarchy,
            wit::languages::Feature::TypeHierarchy => Self::TypeHierarchy,
            wit::languages::Feature::CodeActionPreviews => Self::CodeActionPreviews,
            wit::languages::Feature::Members => Self::Members,
            wit::languages::Feature::SourceDefinitions => Self::SourceDefinitions,
        }
    }
}

impl From<api::languages::Feature> for wit::languages::Feature {
    fn from(value: api::languages::Feature) -> Self {
        match value {
            api::languages::Feature::Completion => Self::Completion,
            api::languages::Feature::Hover => Self::Hover,
            api::languages::Feature::Signatures => Self::Signatures,
            api::languages::Feature::Declaration => Self::Declaration,
            api::languages::Feature::Implementation => Self::Implementation,
            api::languages::Feature::TypeDefinition => Self::TypeDefinition,
            api::languages::Feature::Usages => Self::Usages,
            api::languages::Feature::Rename => Self::Rename,
            api::languages::Feature::CodeActions => Self::CodeActions,
            api::languages::Feature::Formatting => Self::Formatting,
            api::languages::Feature::DocumentSymbols => Self::DocumentSymbols,
            api::languages::Feature::LineMarks => Self::LineMarks,
            api::languages::Feature::DocumentHighlights => Self::DocumentHighlights,
            api::languages::Feature::CompletionStops => Self::CompletionStops,
            api::languages::Feature::InlayHints => Self::InlayHints,
            api::languages::Feature::CallHierarchy => Self::CallHierarchy,
            api::languages::Feature::TypeHierarchy => Self::TypeHierarchy,
            api::languages::Feature::CodeActionPreviews => Self::CodeActionPreviews,
            api::languages::Feature::Members => Self::Members,
            api::languages::Feature::SourceDefinitions => Self::SourceDefinitions,
        }
    }
}

impl crate::size::Size for wit::languages::Feature {
    fn size(&self) -> u64 {
        0
    }
}

impl From<wit::languages::LanguageProvider> for api::languages::LanguageProvider {
    fn from(value: wit::languages::LanguageProvider) -> Self {
        Self {
            id: value.id,
            languages: value.languages,
            features: value
                .features
                .into_iter()
                .map(|value| value.into())
                .collect(),
            completion_triggers: value.completion_triggers,
            signature_triggers: value.signature_triggers,
        }
    }
}

impl From<api::languages::LanguageProvider> for wit::languages::LanguageProvider {
    fn from(value: api::languages::LanguageProvider) -> Self {
        Self {
            id: value.id,
            languages: value.languages,
            features: value
                .features
                .into_iter()
                .map(|value| value.into())
                .collect(),
            completion_triggers: value.completion_triggers,
            signature_triggers: value.signature_triggers,
        }
    }
}

impl crate::size::Size for wit::languages::LanguageProvider {
    fn size(&self) -> u64 {
        0u64.saturating_add(self.id.size())
            .saturating_add(self.languages.size())
            .saturating_add(self.features.size())
            .saturating_add(self.completion_triggers.size())
            .saturating_add(self.signature_triggers.size())
    }
}

impl From<wit::languages::Place> for api::languages::Place {
    fn from(value: wit::languages::Place) -> Self {
        Self {
            document: value.document.into(),
            position: value.position.into(),
        }
    }
}

impl From<api::languages::Place> for wit::languages::Place {
    fn from(value: api::languages::Place) -> Self {
        Self {
            document: value.document.into(),
            position: value.position.into(),
        }
    }
}

impl crate::size::Size for wit::languages::Place {
    fn size(&self) -> u64 {
        0u64.saturating_add(self.document.size())
            .saturating_add(self.position.size())
    }
}

impl From<wit::languages::Location> for api::languages::Location {
    fn from(value: wit::languages::Location) -> Self {
        Self {
            path: value.path,
            range: value.range.into(),
        }
    }
}

impl From<api::languages::Location> for wit::languages::Location {
    fn from(value: api::languages::Location) -> Self {
        Self {
            path: value.path,
            range: value.range.into(),
        }
    }
}

impl crate::size::Size for wit::languages::Location {
    fn size(&self) -> u64 {
        0u64.saturating_add(self.path.size())
            .saturating_add(self.range.size())
    }
}

impl From<wit::languages::CompletionEdit> for api::languages::CompletionEdit {
    fn from(value: wit::languages::CompletionEdit) -> Self {
        Self {
            new_text: value.new_text,
            insert: value.insert.into(),
            replace: value.replace.into(),
        }
    }
}

impl From<api::languages::CompletionEdit> for wit::languages::CompletionEdit {
    fn from(value: api::languages::CompletionEdit) -> Self {
        Self {
            new_text: value.new_text,
            insert: value.insert.into(),
            replace: value.replace.into(),
        }
    }
}

impl crate::size::Size for wit::languages::CompletionEdit {
    fn size(&self) -> u64 {
        0u64.saturating_add(self.new_text.size())
            .saturating_add(self.insert.size())
            .saturating_add(self.replace.size())
    }
}

impl From<wit::languages::CompletionDetails> for api::languages::CompletionDetails {
    fn from(value: wit::languages::CompletionDetails) -> Self {
        Self {
            detail: value.detail,
            documentation: value.documentation,
            additional_edits: value
                .additional_edits
                .into_iter()
                .map(|value| value.into())
                .collect(),
        }
    }
}

impl From<api::languages::CompletionDetails> for wit::languages::CompletionDetails {
    fn from(value: api::languages::CompletionDetails) -> Self {
        Self {
            detail: value.detail,
            documentation: value.documentation,
            additional_edits: value
                .additional_edits
                .into_iter()
                .map(|value| value.into())
                .collect(),
        }
    }
}

impl crate::size::Size for wit::languages::CompletionDetails {
    fn size(&self) -> u64 {
        0u64.saturating_add(self.detail.size())
            .saturating_add(self.documentation.size())
            .saturating_add(self.additional_edits.size())
    }
}

impl From<wit::languages::HoverText> for api::languages::HoverText {
    fn from(value: wit::languages::HoverText) -> Self {
        Self {
            contents: value.contents,
            range: value.range.map(|value| value.into()),
        }
    }
}

impl From<api::languages::HoverText> for wit::languages::HoverText {
    fn from(value: api::languages::HoverText) -> Self {
        Self {
            contents: value.contents,
            range: value.range.map(|value| value.into()),
        }
    }
}

impl crate::size::Size for wit::languages::HoverText {
    fn size(&self) -> u64 {
        0u64.saturating_add(self.contents.size())
            .saturating_add(self.range.size())
    }
}

impl From<wit::languages::SignatureParameter> for api::languages::SignatureParameter {
    fn from(value: wit::languages::SignatureParameter) -> Self {
        Self {
            label: value.label.into(),
            documentation: value.documentation,
        }
    }
}

impl From<api::languages::SignatureParameter> for wit::languages::SignatureParameter {
    fn from(value: api::languages::SignatureParameter) -> Self {
        Self {
            label: value.label.into(),
            documentation: value.documentation,
        }
    }
}

impl crate::size::Size for wit::languages::SignatureParameter {
    fn size(&self) -> u64 {
        0u64.saturating_add(self.label.size())
            .saturating_add(self.documentation.size())
    }
}

impl From<wit::languages::Signature> for api::languages::Signature {
    fn from(value: wit::languages::Signature) -> Self {
        Self {
            label: value.label,
            documentation: value.documentation,
            parameters: value
                .parameters
                .into_iter()
                .map(|value| value.into())
                .collect(),
        }
    }
}

impl From<api::languages::Signature> for wit::languages::Signature {
    fn from(value: api::languages::Signature) -> Self {
        Self {
            label: value.label,
            documentation: value.documentation,
            parameters: value
                .parameters
                .into_iter()
                .map(|value| value.into())
                .collect(),
        }
    }
}

impl crate::size::Size for wit::languages::Signature {
    fn size(&self) -> u64 {
        0u64.saturating_add(self.label.size())
            .saturating_add(self.documentation.size())
            .saturating_add(self.parameters.size())
    }
}

impl From<wit::languages::SignatureHelp> for api::languages::SignatureHelp {
    fn from(value: wit::languages::SignatureHelp) -> Self {
        Self {
            signatures: value
                .signatures
                .into_iter()
                .map(|value| value.into())
                .collect(),
            active_signature: value.active_signature,
            active_parameter: value.active_parameter,
        }
    }
}

impl From<api::languages::SignatureHelp> for wit::languages::SignatureHelp {
    fn from(value: api::languages::SignatureHelp) -> Self {
        Self {
            signatures: value
                .signatures
                .into_iter()
                .map(|value| value.into())
                .collect(),
            active_signature: value.active_signature,
            active_parameter: value.active_parameter,
        }
    }
}

impl crate::size::Size for wit::languages::SignatureHelp {
    fn size(&self) -> u64 {
        0u64.saturating_add(self.signatures.size())
            .saturating_add(self.active_signature.size())
            .saturating_add(self.active_parameter.size())
    }
}

impl From<wit::languages::SignatureReason> for api::languages::SignatureReason {
    fn from(value: wit::languages::SignatureReason) -> Self {
        match value {
            wit::languages::SignatureReason::Asked => Self::Asked,
            wit::languages::SignatureReason::Typed(value) => Self::Typed(value),
            wit::languages::SignatureReason::Moved => Self::Moved,
        }
    }
}

impl From<api::languages::SignatureReason> for wit::languages::SignatureReason {
    fn from(value: api::languages::SignatureReason) -> Self {
        match value {
            api::languages::SignatureReason::Asked => Self::Asked,
            api::languages::SignatureReason::Typed(value) => Self::Typed(value),
            api::languages::SignatureReason::Moved => Self::Moved,
        }
    }
}

impl crate::size::Size for wit::languages::SignatureReason {
    fn size(&self) -> u64 {
        match self {
            Self::Asked => 0,
            Self::Typed(value) => value.size(),
            Self::Moved => 0,
        }
    }
}

impl From<wit::languages::Target> for api::languages::Target {
    fn from(value: wit::languages::Target) -> Self {
        match value {
            wit::languages::Target::Declaration => Self::Declaration,
            wit::languages::Target::Implementation => Self::Implementation,
            wit::languages::Target::TypeDefinition => Self::TypeDefinition,
            wit::languages::Target::Usages => Self::Usages,
        }
    }
}

impl From<api::languages::Target> for wit::languages::Target {
    fn from(value: api::languages::Target) -> Self {
        match value {
            api::languages::Target::Declaration => Self::Declaration,
            api::languages::Target::Implementation => Self::Implementation,
            api::languages::Target::TypeDefinition => Self::TypeDefinition,
            api::languages::Target::Usages => Self::Usages,
        }
    }
}

impl crate::size::Size for wit::languages::Target {
    fn size(&self) -> u64 {
        0
    }
}

impl From<wit::languages::RenameTarget> for api::languages::RenameTarget {
    fn from(value: wit::languages::RenameTarget) -> Self {
        Self {
            range: value.range.into(),
            placeholder: value.placeholder,
        }
    }
}

impl From<api::languages::RenameTarget> for wit::languages::RenameTarget {
    fn from(value: api::languages::RenameTarget) -> Self {
        Self {
            range: value.range.into(),
            placeholder: value.placeholder,
        }
    }
}

impl crate::size::Size for wit::languages::RenameTarget {
    fn size(&self) -> u64 {
        0u64.saturating_add(self.range.size())
            .saturating_add(self.placeholder.size())
    }
}

impl From<wit::languages::RenameCheck> for api::languages::RenameCheck {
    fn from(value: wit::languages::RenameCheck) -> Self {
        match value {
            wit::languages::RenameCheck::Possible(value) => Self::Possible(value.into()),
            wit::languages::RenameCheck::Refused(value) => Self::Refused(value.into()),
        }
    }
}

impl From<api::languages::RenameCheck> for wit::languages::RenameCheck {
    fn from(value: api::languages::RenameCheck) -> Self {
        match value {
            api::languages::RenameCheck::Possible(value) => Self::Possible(value.into()),
            api::languages::RenameCheck::Refused(value) => Self::Refused(value.into()),
        }
    }
}

impl crate::size::Size for wit::languages::RenameCheck {
    fn size(&self) -> u64 {
        match self {
            Self::Possible(value) => value.size(),
            Self::Refused(value) => value.size(),
        }
    }
}

impl From<wit::languages::RenameAnswer> for api::languages::RenameAnswer {
    fn from(value: wit::languages::RenameAnswer) -> Self {
        match value {
            wit::languages::RenameAnswer::Edits(value) => {
                Self::Edits(value.into_iter().map(|value| value.into()).collect())
            }
            wit::languages::RenameAnswer::Refused(value) => Self::Refused(value.into()),
        }
    }
}

impl From<api::languages::RenameAnswer> for wit::languages::RenameAnswer {
    fn from(value: api::languages::RenameAnswer) -> Self {
        match value {
            api::languages::RenameAnswer::Edits(value) => {
                Self::Edits(value.into_iter().map(|value| value.into()).collect())
            }
            api::languages::RenameAnswer::Refused(value) => Self::Refused(value.into()),
        }
    }
}

impl crate::size::Size for wit::languages::RenameAnswer {
    fn size(&self) -> u64 {
        match self {
            Self::Edits(value) => value.size(),
            Self::Refused(value) => value.size(),
        }
    }
}

impl From<wit::languages::CodeActionKind> for api::languages::CodeActionKind {
    fn from(value: wit::languages::CodeActionKind) -> Self {
        match value {
            wit::languages::CodeActionKind::QuickFix => Self::QuickFix,
            wit::languages::CodeActionKind::Refactoring => Self::Refactoring,
            wit::languages::CodeActionKind::OrganizeImports => Self::OrganizeImports,
            wit::languages::CodeActionKind::Source => Self::Source,
        }
    }
}

impl From<api::languages::CodeActionKind> for wit::languages::CodeActionKind {
    fn from(value: api::languages::CodeActionKind) -> Self {
        match value {
            api::languages::CodeActionKind::QuickFix => Self::QuickFix,
            api::languages::CodeActionKind::Refactoring => Self::Refactoring,
            api::languages::CodeActionKind::OrganizeImports => Self::OrganizeImports,
            api::languages::CodeActionKind::Source => Self::Source,
        }
    }
}

impl crate::size::Size for wit::languages::CodeActionKind {
    fn size(&self) -> u64 {
        0
    }
}

impl From<wit::languages::CodeAction> for api::languages::CodeAction {
    fn from(value: wit::languages::CodeAction) -> Self {
        Self {
            title: value.title,
            kind: value.kind.into(),
            preferred: value.preferred,
            data: value.data,
        }
    }
}

impl From<api::languages::CodeAction> for wit::languages::CodeAction {
    fn from(value: api::languages::CodeAction) -> Self {
        Self {
            title: value.title,
            kind: value.kind.into(),
            preferred: value.preferred,
            data: value.data,
        }
    }
}

impl crate::size::Size for wit::languages::CodeAction {
    fn size(&self) -> u64 {
        0u64.saturating_add(self.title.size())
            .saturating_add(self.kind.size())
            .saturating_add(self.preferred.size())
            .saturating_add(self.data.size())
    }
}

impl From<wit::languages::LineMarkKind> for api::languages::LineMarkKind {
    fn from(value: wit::languages::LineMarkKind) -> Self {
        match value {
            wit::languages::LineMarkKind::Implemented => Self::Implemented,
            wit::languages::LineMarkKind::Overridden => Self::Overridden,
            wit::languages::LineMarkKind::Implements => Self::Implements,
            wit::languages::LineMarkKind::Overrides => Self::Overrides,
        }
    }
}

impl From<api::languages::LineMarkKind> for wit::languages::LineMarkKind {
    fn from(value: api::languages::LineMarkKind) -> Self {
        match value {
            api::languages::LineMarkKind::Implemented => Self::Implemented,
            api::languages::LineMarkKind::Overridden => Self::Overridden,
            api::languages::LineMarkKind::Implements => Self::Implements,
            api::languages::LineMarkKind::Overrides => Self::Overrides,
        }
    }
}

impl crate::size::Size for wit::languages::LineMarkKind {
    fn size(&self) -> u64 {
        0
    }
}

impl From<wit::languages::LineMark> for api::languages::LineMark {
    fn from(value: wit::languages::LineMark) -> Self {
        Self {
            name: value.name.into(),
            kind: value.kind.into(),
            tooltip: value.tooltip.into(),
            targets: value
                .targets
                .into_iter()
                .map(|value| value.into())
                .collect(),
        }
    }
}

impl From<api::languages::LineMark> for wit::languages::LineMark {
    fn from(value: api::languages::LineMark) -> Self {
        Self {
            name: value.name.into(),
            kind: value.kind.into(),
            tooltip: value.tooltip.into(),
            targets: value
                .targets
                .into_iter()
                .map(|value| value.into())
                .collect(),
        }
    }
}

impl crate::size::Size for wit::languages::LineMark {
    fn size(&self) -> u64 {
        0u64.saturating_add(self.name.size())
            .saturating_add(self.kind.size())
            .saturating_add(self.tooltip.size())
            .saturating_add(self.targets.size())
    }
}

impl From<wit::languages::SymbolKind> for api::languages::SymbolKind {
    fn from(value: wit::languages::SymbolKind) -> Self {
        match value {
            wit::languages::SymbolKind::File => Self::File,
            wit::languages::SymbolKind::Directory => Self::Directory,
            wit::languages::SymbolKind::Module => Self::Module,
            wit::languages::SymbolKind::Class => Self::Class,
            wit::languages::SymbolKind::Interface => Self::Interface,
            wit::languages::SymbolKind::TypeAlias => Self::TypeAlias,
            wit::languages::SymbolKind::Enum => Self::Enum,
            wit::languages::SymbolKind::EnumMember => Self::EnumMember,
            wit::languages::SymbolKind::Function => Self::Function,
            wit::languages::SymbolKind::Method => Self::Method,
            wit::languages::SymbolKind::Constructor => Self::Constructor,
            wit::languages::SymbolKind::Property => Self::Property,
            wit::languages::SymbolKind::Variable => Self::Variable,
            wit::languages::SymbolKind::Constant => Self::Constant,
            wit::languages::SymbolKind::TypeParameter => Self::TypeParameter,
            wit::languages::SymbolKind::Keyword => Self::Keyword,
            wit::languages::SymbolKind::Text => Self::Text,
        }
    }
}

impl From<api::languages::SymbolKind> for wit::languages::SymbolKind {
    fn from(value: api::languages::SymbolKind) -> Self {
        match value {
            api::languages::SymbolKind::File => Self::File,
            api::languages::SymbolKind::Directory => Self::Directory,
            api::languages::SymbolKind::Module => Self::Module,
            api::languages::SymbolKind::Class => Self::Class,
            api::languages::SymbolKind::Interface => Self::Interface,
            api::languages::SymbolKind::TypeAlias => Self::TypeAlias,
            api::languages::SymbolKind::Enum => Self::Enum,
            api::languages::SymbolKind::EnumMember => Self::EnumMember,
            api::languages::SymbolKind::Function => Self::Function,
            api::languages::SymbolKind::Method => Self::Method,
            api::languages::SymbolKind::Constructor => Self::Constructor,
            api::languages::SymbolKind::Property => Self::Property,
            api::languages::SymbolKind::Variable => Self::Variable,
            api::languages::SymbolKind::Constant => Self::Constant,
            api::languages::SymbolKind::TypeParameter => Self::TypeParameter,
            api::languages::SymbolKind::Keyword => Self::Keyword,
            api::languages::SymbolKind::Text => Self::Text,
        }
    }
}

impl crate::size::Size for wit::languages::SymbolKind {
    fn size(&self) -> u64 {
        0
    }
}

impl From<wit::languages::CompletionItem> for api::languages::CompletionItem {
    fn from(value: wit::languages::CompletionItem) -> Self {
        Self {
            label: value.label,
            kind: value.kind.into(),
            detail: value.detail,
            origin: value.origin,
            filter_text: value.filter_text,
            sort_text: value.sort_text,
            edit: value.edit.map(|value| value.into()),
            preselected: value.preselected,
            deprecated: value.deprecated,
            data: value.data,
        }
    }
}

impl From<api::languages::CompletionItem> for wit::languages::CompletionItem {
    fn from(value: api::languages::CompletionItem) -> Self {
        Self {
            label: value.label,
            kind: value.kind.into(),
            detail: value.detail,
            origin: value.origin,
            filter_text: value.filter_text,
            sort_text: value.sort_text,
            edit: value.edit.map(|value| value.into()),
            preselected: value.preselected,
            deprecated: value.deprecated,
            data: value.data,
        }
    }
}

impl crate::size::Size for wit::languages::CompletionItem {
    fn size(&self) -> u64 {
        0u64.saturating_add(self.label.size())
            .saturating_add(self.kind.size())
            .saturating_add(self.detail.size())
            .saturating_add(self.origin.size())
            .saturating_add(self.filter_text.size())
            .saturating_add(self.sort_text.size())
            .saturating_add(self.edit.size())
            .saturating_add(self.preselected.size())
            .saturating_add(self.deprecated.size())
            .saturating_add(self.data.size())
    }
}

impl From<wit::languages::CompletionList> for api::languages::CompletionList {
    fn from(value: wit::languages::CompletionList) -> Self {
        Self {
            items: value.items.into_iter().map(|value| value.into()).collect(),
            incomplete: value.incomplete,
        }
    }
}

impl From<api::languages::CompletionList> for wit::languages::CompletionList {
    fn from(value: api::languages::CompletionList) -> Self {
        Self {
            items: value.items.into_iter().map(|value| value.into()).collect(),
            incomplete: value.incomplete,
        }
    }
}

impl crate::size::Size for wit::languages::CompletionList {
    fn size(&self) -> u64 {
        0u64.saturating_add(self.items.size())
            .saturating_add(self.incomplete.size())
    }
}

impl From<wit::languages::DocumentSymbol> for api::languages::DocumentSymbol {
    fn from(value: wit::languages::DocumentSymbol) -> Self {
        Self {
            name: value.name,
            detail: value.detail,
            kind: value.kind.into(),
            depth: value.depth,
            range: value.range.into(),
            selection: value.selection.into(),
        }
    }
}

impl From<api::languages::DocumentSymbol> for wit::languages::DocumentSymbol {
    fn from(value: api::languages::DocumentSymbol) -> Self {
        Self {
            name: value.name,
            detail: value.detail,
            kind: value.kind.into(),
            depth: value.depth,
            range: value.range.into(),
            selection: value.selection.into(),
        }
    }
}

impl crate::size::Size for wit::languages::DocumentSymbol {
    fn size(&self) -> u64 {
        0u64.saturating_add(self.name.size())
            .saturating_add(self.detail.size())
            .saturating_add(self.kind.size())
            .saturating_add(self.depth.size())
            .saturating_add(self.range.size())
            .saturating_add(self.selection.size())
    }
}

impl From<wit::diagnostics::RelatedPlace> for api::diagnostics::RelatedPlace {
    fn from(value: wit::diagnostics::RelatedPlace) -> Self {
        Self {
            location: value.location.into(),
            message: value.message,
        }
    }
}

impl From<api::diagnostics::RelatedPlace> for wit::diagnostics::RelatedPlace {
    fn from(value: api::diagnostics::RelatedPlace) -> Self {
        Self {
            location: value.location.into(),
            message: value.message,
        }
    }
}

impl crate::size::Size for wit::diagnostics::RelatedPlace {
    fn size(&self) -> u64 {
        0u64.saturating_add(self.location.size())
            .saturating_add(self.message.size())
    }
}

impl From<wit::diagnostics::Severity> for api::diagnostics::Severity {
    fn from(value: wit::diagnostics::Severity) -> Self {
        match value {
            wit::diagnostics::Severity::Error => Self::Error,
            wit::diagnostics::Severity::Warning => Self::Warning,
            wit::diagnostics::Severity::Information => Self::Information,
            wit::diagnostics::Severity::Hint => Self::Hint,
        }
    }
}

impl From<api::diagnostics::Severity> for wit::diagnostics::Severity {
    fn from(value: api::diagnostics::Severity) -> Self {
        match value {
            api::diagnostics::Severity::Error => Self::Error,
            api::diagnostics::Severity::Warning => Self::Warning,
            api::diagnostics::Severity::Information => Self::Information,
            api::diagnostics::Severity::Hint => Self::Hint,
        }
    }
}

impl crate::size::Size for wit::diagnostics::Severity {
    fn size(&self) -> u64 {
        0
    }
}

impl From<wit::diagnostics::DiagnosticTag> for api::diagnostics::DiagnosticTag {
    fn from(value: wit::diagnostics::DiagnosticTag) -> Self {
        match value {
            wit::diagnostics::DiagnosticTag::Unnecessary => Self::Unnecessary,
            wit::diagnostics::DiagnosticTag::Deprecated => Self::Deprecated,
        }
    }
}

impl From<api::diagnostics::DiagnosticTag> for wit::diagnostics::DiagnosticTag {
    fn from(value: api::diagnostics::DiagnosticTag) -> Self {
        match value {
            api::diagnostics::DiagnosticTag::Unnecessary => Self::Unnecessary,
            api::diagnostics::DiagnosticTag::Deprecated => Self::Deprecated,
        }
    }
}

impl crate::size::Size for wit::diagnostics::DiagnosticTag {
    fn size(&self) -> u64 {
        0
    }
}

impl From<wit::diagnostics::Diagnostic> for api::diagnostics::Diagnostic {
    fn from(value: wit::diagnostics::Diagnostic) -> Self {
        Self {
            range: value.range.into(),
            severity: value.severity.into(),
            message: value.message,
            code: value.code,
            source: value.source,
            tags: value.tags.into_iter().map(|value| value.into()).collect(),
            related: value
                .related
                .into_iter()
                .map(|value| value.into())
                .collect(),
        }
    }
}

impl From<api::diagnostics::Diagnostic> for wit::diagnostics::Diagnostic {
    fn from(value: api::diagnostics::Diagnostic) -> Self {
        Self {
            range: value.range.into(),
            severity: value.severity.into(),
            message: value.message,
            code: value.code,
            source: value.source,
            tags: value.tags.into_iter().map(|value| value.into()).collect(),
            related: value
                .related
                .into_iter()
                .map(|value| value.into())
                .collect(),
        }
    }
}

impl crate::size::Size for wit::diagnostics::Diagnostic {
    fn size(&self) -> u64 {
        0u64.saturating_add(self.range.size())
            .saturating_add(self.severity.size())
            .saturating_add(self.message.size())
            .saturating_add(self.code.size())
            .saturating_add(self.source.size())
            .saturating_add(self.tags.size())
            .saturating_add(self.related.size())
    }
}

impl From<wit::icons::ActionIcon> for api::icons::ActionIcon {
    fn from(value: wit::icons::ActionIcon) -> Self {
        match value {
            wit::icons::ActionIcon::Project => Self::Project,
            wit::icons::ActionIcon::Structure => Self::Structure,
            wit::icons::ActionIcon::Problems => Self::Problems,
            wit::icons::ActionIcon::Find => Self::Find,
            wit::icons::ActionIcon::Search => Self::Search,
            wit::icons::ActionIcon::Settings => Self::Settings,
            wit::icons::ActionIcon::Refresh => Self::Refresh,
            wit::icons::ActionIcon::ExpandAll => Self::ExpandAll,
            wit::icons::ActionIcon::CollapseAll => Self::CollapseAll,
            wit::icons::ActionIcon::Previous => Self::Previous,
            wit::icons::ActionIcon::Next => Self::Next,
            wit::icons::ActionIcon::Close => Self::Close,
            wit::icons::ActionIcon::Run => Self::Run,
            wit::icons::ActionIcon::Stop => Self::Stop,
            wit::icons::ActionIcon::Branch => Self::Branch,
            wit::icons::ActionIcon::Tag => Self::Tag,
            wit::icons::ActionIcon::Stash => Self::Stash,
            wit::icons::ActionIcon::Package => Self::Package,
            wit::icons::ActionIcon::Script => Self::Script,
            wit::icons::ActionIcon::Terminal => Self::Terminal,
            wit::icons::ActionIcon::Commit => Self::Commit,
            wit::icons::ActionIcon::History => Self::History,
            wit::icons::ActionIcon::Plugin => Self::Plugin,
            wit::icons::ActionIcon::Sleeping => Self::Sleeping,
            wit::icons::ActionIcon::Disabled => Self::Disabled,
            wit::icons::ActionIcon::Locked => Self::Locked,
            wit::icons::ActionIcon::Draft => Self::Draft,
            wit::icons::ActionIcon::Frozen => Self::Frozen,
            wit::icons::ActionIcon::Add => Self::Add,
            wit::icons::ActionIcon::Locate => Self::Locate,
        }
    }
}

impl From<api::icons::ActionIcon> for wit::icons::ActionIcon {
    fn from(value: api::icons::ActionIcon) -> Self {
        match value {
            api::icons::ActionIcon::Project => Self::Project,
            api::icons::ActionIcon::Structure => Self::Structure,
            api::icons::ActionIcon::Problems => Self::Problems,
            api::icons::ActionIcon::Find => Self::Find,
            api::icons::ActionIcon::Search => Self::Search,
            api::icons::ActionIcon::Settings => Self::Settings,
            api::icons::ActionIcon::Refresh => Self::Refresh,
            api::icons::ActionIcon::ExpandAll => Self::ExpandAll,
            api::icons::ActionIcon::CollapseAll => Self::CollapseAll,
            api::icons::ActionIcon::Previous => Self::Previous,
            api::icons::ActionIcon::Next => Self::Next,
            api::icons::ActionIcon::Close => Self::Close,
            api::icons::ActionIcon::Run => Self::Run,
            api::icons::ActionIcon::Stop => Self::Stop,
            api::icons::ActionIcon::Branch => Self::Branch,
            api::icons::ActionIcon::Tag => Self::Tag,
            api::icons::ActionIcon::Stash => Self::Stash,
            api::icons::ActionIcon::Package => Self::Package,
            api::icons::ActionIcon::Script => Self::Script,
            api::icons::ActionIcon::Terminal => Self::Terminal,
            api::icons::ActionIcon::Commit => Self::Commit,
            api::icons::ActionIcon::History => Self::History,
            api::icons::ActionIcon::Plugin => Self::Plugin,
            api::icons::ActionIcon::Sleeping => Self::Sleeping,
            api::icons::ActionIcon::Disabled => Self::Disabled,
            api::icons::ActionIcon::Locked => Self::Locked,
            api::icons::ActionIcon::Draft => Self::Draft,
            api::icons::ActionIcon::Frozen => Self::Frozen,
            api::icons::ActionIcon::Add => Self::Add,
            api::icons::ActionIcon::Locate => Self::Locate,
        }
    }
}

impl crate::size::Size for wit::icons::ActionIcon {
    fn size(&self) -> u64 {
        0
    }
}

impl From<wit::icons::Icon> for api::icons::Icon {
    fn from(value: wit::icons::Icon) -> Self {
        match value {
            wit::icons::Icon::File(value) => Self::File(value),
            wit::icons::Icon::Directory => Self::Directory,
            wit::icons::Icon::Symbol(value) => Self::Symbol(value.into()),
            wit::icons::Icon::Severity(value) => Self::Severity(value.into()),
            wit::icons::Icon::Action(value) => Self::Action(value.into()),
            wit::icons::Icon::Picture(value) => Self::Picture(value),
        }
    }
}

impl From<api::icons::Icon> for wit::icons::Icon {
    fn from(value: api::icons::Icon) -> Self {
        match value {
            api::icons::Icon::File(value) => Self::File(value),
            api::icons::Icon::Directory => Self::Directory,
            api::icons::Icon::Symbol(value) => Self::Symbol(value.into()),
            api::icons::Icon::Severity(value) => Self::Severity(value.into()),
            api::icons::Icon::Action(value) => Self::Action(value.into()),
            api::icons::Icon::Picture(value) => Self::Picture(value),
        }
    }
}

impl crate::size::Size for wit::icons::Icon {
    fn size(&self) -> u64 {
        match self {
            Self::File(value) => value.size(),
            Self::Directory => 0,
            Self::Symbol(value) => value.size(),
            Self::Severity(value) => value.size(),
            Self::Action(value) => value.size(),
            Self::Picture(value) => value.size(),
        }
    }
}

impl From<wit::commands::Parameter> for api::commands::Parameter {
    fn from(value: wit::commands::Parameter) -> Self {
        Self {
            name: value.name,
            kind: value.kind.into(),
            required: value.required,
        }
    }
}

impl From<api::commands::Parameter> for wit::commands::Parameter {
    fn from(value: api::commands::Parameter) -> Self {
        Self {
            name: value.name,
            kind: value.kind.into(),
            required: value.required,
        }
    }
}

impl crate::size::Size for wit::commands::Parameter {
    fn size(&self) -> u64 {
        0u64.saturating_add(self.name.size())
            .saturating_add(self.kind.size())
            .saturating_add(self.required.size())
    }
}

impl From<wit::commands::Command> for api::commands::Command {
    fn from(value: wit::commands::Command) -> Self {
        Self {
            id: value.id,
            title_key: value.title_key,
            condition: value.condition,
            parameters: value
                .parameters
                .into_iter()
                .map(|value| value.into())
                .collect(),
        }
    }
}

impl From<api::commands::Command> for wit::commands::Command {
    fn from(value: api::commands::Command) -> Self {
        Self {
            id: value.id,
            title_key: value.title_key,
            condition: value.condition,
            parameters: value
                .parameters
                .into_iter()
                .map(|value| value.into())
                .collect(),
        }
    }
}

impl crate::size::Size for wit::commands::Command {
    fn size(&self) -> u64 {
        0u64.saturating_add(self.id.size())
            .saturating_add(self.title_key.size())
            .saturating_add(self.condition.size())
            .saturating_add(self.parameters.size())
    }
}

impl From<wit::commands::Argument> for api::commands::Argument {
    fn from(value: wit::commands::Argument) -> Self {
        Self {
            name: value.name,
            value: value.value.into(),
        }
    }
}

impl From<api::commands::Argument> for wit::commands::Argument {
    fn from(value: api::commands::Argument) -> Self {
        Self {
            name: value.name,
            value: value.value.into(),
        }
    }
}

impl crate::size::Size for wit::commands::Argument {
    fn size(&self) -> u64 {
        0u64.saturating_add(self.name.size())
            .saturating_add(self.value.size())
    }
}

impl From<wit::settings::SettingChoice> for api::settings::SettingChoice {
    fn from(value: wit::settings::SettingChoice) -> Self {
        Self {
            value: value.value.into(),
            title_key: value.title_key,
        }
    }
}

impl From<api::settings::SettingChoice> for wit::settings::SettingChoice {
    fn from(value: api::settings::SettingChoice) -> Self {
        Self {
            value: value.value.into(),
            title_key: value.title_key,
        }
    }
}

impl crate::size::Size for wit::settings::SettingChoice {
    fn size(&self) -> u64 {
        0u64.saturating_add(self.value.size())
            .saturating_add(self.title_key.size())
    }
}

impl From<wit::settings::Setting> for api::settings::Setting {
    fn from(value: wit::settings::Setting) -> Self {
        Self {
            key: value.key,
            kind: value.kind.into(),
            default: value.default.into(),
            description_key: value.description_key,
            choices: value
                .choices
                .into_iter()
                .map(|value| value.into())
                .collect(),
            program: value.program,
        }
    }
}

impl From<api::settings::Setting> for wit::settings::Setting {
    fn from(value: api::settings::Setting) -> Self {
        Self {
            key: value.key,
            kind: value.kind.into(),
            default: value.default.into(),
            description_key: value.description_key,
            choices: value
                .choices
                .into_iter()
                .map(|value| value.into())
                .collect(),
            program: value.program,
        }
    }
}

impl crate::size::Size for wit::settings::Setting {
    fn size(&self) -> u64 {
        0u64.saturating_add(self.key.size())
            .saturating_add(self.kind.size())
            .saturating_add(self.default.size())
            .saturating_add(self.description_key.size())
            .saturating_add(self.choices.size())
            .saturating_add(self.program.size())
    }
}

impl From<wit::tool_windows::WindowAction> for api::tool_windows::WindowAction {
    fn from(value: wit::tool_windows::WindowAction) -> Self {
        Self {
            command: value.command,
            icon: value.icon.into(),
        }
    }
}

impl From<api::tool_windows::WindowAction> for wit::tool_windows::WindowAction {
    fn from(value: api::tool_windows::WindowAction) -> Self {
        Self {
            command: value.command,
            icon: value.icon.into(),
        }
    }
}

impl crate::size::Size for wit::tool_windows::WindowAction {
    fn size(&self) -> u64 {
        0u64.saturating_add(self.command.size())
            .saturating_add(self.icon.size())
    }
}

impl From<wit::tool_windows::Dock> for api::tool_windows::Dock {
    fn from(value: wit::tool_windows::Dock) -> Self {
        match value {
            wit::tool_windows::Dock::Left => Self::Left,
            wit::tool_windows::Dock::Right => Self::Right,
            wit::tool_windows::Dock::Bottom => Self::Bottom,
        }
    }
}

impl From<api::tool_windows::Dock> for wit::tool_windows::Dock {
    fn from(value: api::tool_windows::Dock) -> Self {
        match value {
            api::tool_windows::Dock::Left => Self::Left,
            api::tool_windows::Dock::Right => Self::Right,
            api::tool_windows::Dock::Bottom => Self::Bottom,
        }
    }
}

impl crate::size::Size for wit::tool_windows::Dock {
    fn size(&self) -> u64 {
        0
    }
}

impl From<wit::tool_windows::NativeContent> for api::tool_windows::NativeContent {
    fn from(value: wit::tool_windows::NativeContent) -> Self {
        Self {
            key_context: value.key_context,
        }
    }
}

impl From<api::tool_windows::NativeContent> for wit::tool_windows::NativeContent {
    fn from(value: api::tool_windows::NativeContent) -> Self {
        Self {
            key_context: value.key_context,
        }
    }
}

impl crate::size::Size for wit::tool_windows::NativeContent {
    fn size(&self) -> u64 {
        0u64.saturating_add(self.key_context.size())
    }
}

impl From<wit::tool_windows::TreeNode> for api::tool_windows::TreeNode {
    fn from(value: wit::tool_windows::TreeNode) -> Self {
        Self {
            id: value.id,
            label: value.label.into(),
            matches: value
                .matches
                .into_iter()
                .map(|value| value.into())
                .collect(),
            detail: value.detail,
            icon: value.icon.map(|value| value.into()),
            expandable: value.expandable,
            expanded: value.expanded,
            busy: value.busy,
            path: value.path,
            check: value.check,
        }
    }
}

impl From<api::tool_windows::TreeNode> for wit::tool_windows::TreeNode {
    fn from(value: api::tool_windows::TreeNode) -> Self {
        Self {
            id: value.id,
            label: value.label.into(),
            matches: value
                .matches
                .into_iter()
                .map(|value| value.into())
                .collect(),
            detail: value.detail,
            icon: value.icon.map(|value| value.into()),
            expandable: value.expandable,
            expanded: value.expanded,
            busy: value.busy,
            path: value.path,
            check: value.check,
        }
    }
}

impl crate::size::Size for wit::tool_windows::TreeNode {
    fn size(&self) -> u64 {
        0u64.saturating_add(self.id.size())
            .saturating_add(self.label.size())
            .saturating_add(self.matches.size())
            .saturating_add(self.detail.size())
            .saturating_add(self.icon.size())
            .saturating_add(self.expandable.size())
            .saturating_add(self.expanded.size())
            .saturating_add(self.busy.size())
            .saturating_add(self.path.size())
            .saturating_add(self.check.size())
    }
}

impl From<wit::tool_windows::ListItem> for api::tool_windows::ListItem {
    fn from(value: wit::tool_windows::ListItem) -> Self {
        Self {
            id: value.id,
            label: value.label.into(),
            matches: value
                .matches
                .into_iter()
                .map(|value| value.into())
                .collect(),
            detail: value.detail,
            icon: value.icon.map(|value| value.into()),
            check: value.check,
        }
    }
}

impl From<api::tool_windows::ListItem> for wit::tool_windows::ListItem {
    fn from(value: api::tool_windows::ListItem) -> Self {
        Self {
            id: value.id,
            label: value.label.into(),
            matches: value
                .matches
                .into_iter()
                .map(|value| value.into())
                .collect(),
            detail: value.detail,
            icon: value.icon.map(|value| value.into()),
            check: value.check,
        }
    }
}

impl crate::size::Size for wit::tool_windows::ListItem {
    fn size(&self) -> u64 {
        0u64.saturating_add(self.id.size())
            .saturating_add(self.label.size())
            .saturating_add(self.matches.size())
            .saturating_add(self.detail.size())
            .saturating_add(self.icon.size())
            .saturating_add(self.check.size())
    }
}

impl From<wit::tool_windows::CellKind> for api::tool_windows::CellKind {
    fn from(value: wit::tool_windows::CellKind) -> Self {
        match value {
            wit::tool_windows::CellKind::Text => Self::Text,
            wit::tool_windows::CellKind::Number => Self::Number,
            wit::tool_windows::CellKind::Check => Self::Check,
            wit::tool_windows::CellKind::Icon => Self::Icon,
        }
    }
}

impl From<api::tool_windows::CellKind> for wit::tool_windows::CellKind {
    fn from(value: api::tool_windows::CellKind) -> Self {
        match value {
            api::tool_windows::CellKind::Text => Self::Text,
            api::tool_windows::CellKind::Number => Self::Number,
            api::tool_windows::CellKind::Check => Self::Check,
            api::tool_windows::CellKind::Icon => Self::Icon,
        }
    }
}

impl crate::size::Size for wit::tool_windows::CellKind {
    fn size(&self) -> u64 {
        0
    }
}

impl From<wit::tool_windows::TableColumn> for api::tool_windows::TableColumn {
    fn from(value: wit::tool_windows::TableColumn) -> Self {
        Self {
            id: value.id,
            title_key: value.title_key,
            kind: value.kind.into(),
            width: value.width,
            sortable: value.sortable,
        }
    }
}

impl From<api::tool_windows::TableColumn> for wit::tool_windows::TableColumn {
    fn from(value: api::tool_windows::TableColumn) -> Self {
        Self {
            id: value.id,
            title_key: value.title_key,
            kind: value.kind.into(),
            width: value.width,
            sortable: value.sortable,
        }
    }
}

impl crate::size::Size for wit::tool_windows::TableColumn {
    fn size(&self) -> u64 {
        0u64.saturating_add(self.id.size())
            .saturating_add(self.title_key.size())
            .saturating_add(self.kind.size())
            .saturating_add(self.width.size())
            .saturating_add(self.sortable.size())
    }
}

impl From<wit::tool_windows::TableContent> for api::tool_windows::TableContent {
    fn from(value: wit::tool_windows::TableContent) -> Self {
        Self {
            columns: value
                .columns
                .into_iter()
                .map(|value| value.into())
                .collect(),
        }
    }
}

impl From<api::tool_windows::TableContent> for wit::tool_windows::TableContent {
    fn from(value: api::tool_windows::TableContent) -> Self {
        Self {
            columns: value
                .columns
                .into_iter()
                .map(|value| value.into())
                .collect(),
        }
    }
}

impl crate::size::Size for wit::tool_windows::TableContent {
    fn size(&self) -> u64 {
        0u64.saturating_add(self.columns.size())
    }
}

impl From<wit::tool_windows::ContentKind> for api::tool_windows::ContentKind {
    fn from(value: wit::tool_windows::ContentKind) -> Self {
        match value {
            wit::tool_windows::ContentKind::Tree => Self::Tree,
            wit::tool_windows::ContentKind::List => Self::List,
            wit::tool_windows::ContentKind::Text => Self::Text,
            wit::tool_windows::ContentKind::Table(value) => Self::Table(value.into()),
            wit::tool_windows::ContentKind::Form => Self::Form,
            wit::tool_windows::ContentKind::Native(value) => Self::Native(value.into()),
        }
    }
}

impl From<api::tool_windows::ContentKind> for wit::tool_windows::ContentKind {
    fn from(value: api::tool_windows::ContentKind) -> Self {
        match value {
            api::tool_windows::ContentKind::Tree => Self::Tree,
            api::tool_windows::ContentKind::List => Self::List,
            api::tool_windows::ContentKind::Text => Self::Text,
            api::tool_windows::ContentKind::Table(value) => Self::Table(value.into()),
            api::tool_windows::ContentKind::Form => Self::Form,
            api::tool_windows::ContentKind::Native(value) => Self::Native(value.into()),
        }
    }
}

impl crate::size::Size for wit::tool_windows::ContentKind {
    fn size(&self) -> u64 {
        match self {
            Self::Tree => 0,
            Self::List => 0,
            Self::Text => 0,
            Self::Table(value) => value.size(),
            Self::Form => 0,
            Self::Native(value) => value.size(),
        }
    }
}

impl From<wit::tool_windows::ToolWindow> for api::tool_windows::ToolWindow {
    fn from(value: wit::tool_windows::ToolWindow) -> Self {
        Self {
            id: value.id,
            title_key: value.title_key,
            location: value.location.into(),
            icon: value.icon.map(|value| value.into()),
            toggle_command: value.toggle_command,
            content: value.content.into(),
            open_at_start: value.open_at_start,
            actions: value
                .actions
                .into_iter()
                .map(|value| value.into())
                .collect(),
        }
    }
}

impl From<api::tool_windows::ToolWindow> for wit::tool_windows::ToolWindow {
    fn from(value: api::tool_windows::ToolWindow) -> Self {
        Self {
            id: value.id,
            title_key: value.title_key,
            location: value.location.into(),
            icon: value.icon.map(|value| value.into()),
            toggle_command: value.toggle_command,
            content: value.content.into(),
            open_at_start: value.open_at_start,
            actions: value
                .actions
                .into_iter()
                .map(|value| value.into())
                .collect(),
        }
    }
}

impl crate::size::Size for wit::tool_windows::ToolWindow {
    fn size(&self) -> u64 {
        0u64.saturating_add(self.id.size())
            .saturating_add(self.title_key.size())
            .saturating_add(self.location.size())
            .saturating_add(self.icon.size())
            .saturating_add(self.toggle_command.size())
            .saturating_add(self.content.size())
            .saturating_add(self.open_at_start.size())
            .saturating_add(self.actions.size())
    }
}

impl From<wit::tool_windows::CellIcon> for api::tool_windows::CellIcon {
    fn from(value: wit::tool_windows::CellIcon) -> Self {
        Self {
            icon: value.icon.into(),
            label: value.label.into(),
        }
    }
}

impl From<api::tool_windows::CellIcon> for wit::tool_windows::CellIcon {
    fn from(value: api::tool_windows::CellIcon) -> Self {
        Self {
            icon: value.icon.into(),
            label: value.label.into(),
        }
    }
}

impl crate::size::Size for wit::tool_windows::CellIcon {
    fn size(&self) -> u64 {
        0u64.saturating_add(self.icon.size())
            .saturating_add(self.label.size())
    }
}

impl From<wit::tool_windows::TableCell> for api::tool_windows::TableCell {
    fn from(value: wit::tool_windows::TableCell) -> Self {
        match value {
            wit::tool_windows::TableCell::Label(value) => Self::Label(value.into()),
            wit::tool_windows::TableCell::Number(value) => Self::Number(value),
            wit::tool_windows::TableCell::Check(value) => Self::Check(value),
            wit::tool_windows::TableCell::Icon(value) => Self::Icon(value.into()),
        }
    }
}

impl From<api::tool_windows::TableCell> for wit::tool_windows::TableCell {
    fn from(value: api::tool_windows::TableCell) -> Self {
        match value {
            api::tool_windows::TableCell::Label(value) => Self::Label(value.into()),
            api::tool_windows::TableCell::Number(value) => Self::Number(value),
            api::tool_windows::TableCell::Check(value) => Self::Check(value),
            api::tool_windows::TableCell::Icon(value) => Self::Icon(value.into()),
        }
    }
}

impl crate::size::Size for wit::tool_windows::TableCell {
    fn size(&self) -> u64 {
        match self {
            Self::Label(value) => value.size(),
            Self::Number(value) => value.size(),
            Self::Check(value) => value.size(),
            Self::Icon(value) => value.size(),
        }
    }
}

impl From<wit::tool_windows::TableRow> for api::tool_windows::TableRow {
    fn from(value: wit::tool_windows::TableRow) -> Self {
        Self {
            id: value.id,
            cells: value.cells.into_iter().map(|value| value.into()).collect(),
        }
    }
}

impl From<api::tool_windows::TableRow> for wit::tool_windows::TableRow {
    fn from(value: api::tool_windows::TableRow) -> Self {
        Self {
            id: value.id,
            cells: value.cells.into_iter().map(|value| value.into()).collect(),
        }
    }
}

impl crate::size::Size for wit::tool_windows::TableRow {
    fn size(&self) -> u64 {
        0u64.saturating_add(self.id.size())
            .saturating_add(self.cells.size())
    }
}

impl From<wit::tool_windows::TableSort> for api::tool_windows::TableSort {
    fn from(value: wit::tool_windows::TableSort) -> Self {
        Self {
            by: value.by,
            descending: value.descending,
        }
    }
}

impl From<api::tool_windows::TableSort> for wit::tool_windows::TableSort {
    fn from(value: api::tool_windows::TableSort) -> Self {
        Self {
            by: value.by,
            descending: value.descending,
        }
    }
}

impl crate::size::Size for wit::tool_windows::TableSort {
    fn size(&self) -> u64 {
        0u64.saturating_add(self.by.size())
            .saturating_add(self.descending.size())
    }
}

impl From<wit::tool_windows::TablePage> for api::tool_windows::TablePage {
    fn from(value: wit::tool_windows::TablePage) -> Self {
        Self {
            total: value.total,
            first: value.first,
            rows: value.rows.into_iter().map(|value| value.into()).collect(),
        }
    }
}

impl From<api::tool_windows::TablePage> for wit::tool_windows::TablePage {
    fn from(value: api::tool_windows::TablePage) -> Self {
        Self {
            total: value.total,
            first: value.first,
            rows: value.rows.into_iter().map(|value| value.into()).collect(),
        }
    }
}

impl crate::size::Size for wit::tool_windows::TablePage {
    fn size(&self) -> u64 {
        0u64.saturating_add(self.total.size())
            .saturating_add(self.first.size())
            .saturating_add(self.rows.size())
    }
}

impl From<wit::tool_windows::TextField> for api::tool_windows::TextField {
    fn from(value: wit::tool_windows::TextField) -> Self {
        Self {
            value: value.value,
            placeholder_key: value.placeholder_key,
        }
    }
}

impl From<api::tool_windows::TextField> for wit::tool_windows::TextField {
    fn from(value: api::tool_windows::TextField) -> Self {
        Self {
            value: value.value,
            placeholder_key: value.placeholder_key,
        }
    }
}

impl crate::size::Size for wit::tool_windows::TextField {
    fn size(&self) -> u64 {
        0u64.saturating_add(self.value.size())
            .saturating_add(self.placeholder_key.size())
    }
}

impl From<wit::tool_windows::NumberField> for api::tool_windows::NumberField {
    fn from(value: wit::tool_windows::NumberField) -> Self {
        Self {
            value: value.value,
            min: value.min,
            max: value.max,
            integer: value.integer,
        }
    }
}

impl From<api::tool_windows::NumberField> for wit::tool_windows::NumberField {
    fn from(value: api::tool_windows::NumberField) -> Self {
        Self {
            value: value.value,
            min: value.min,
            max: value.max,
            integer: value.integer,
        }
    }
}

impl crate::size::Size for wit::tool_windows::NumberField {
    fn size(&self) -> u64 {
        0u64.saturating_add(self.value.size())
            .saturating_add(self.min.size())
            .saturating_add(self.max.size())
            .saturating_add(self.integer.size())
    }
}

impl From<wit::tool_windows::FieldChoice> for api::tool_windows::FieldChoice {
    fn from(value: wit::tool_windows::FieldChoice) -> Self {
        Self {
            value: value.value,
            label: value.label.into(),
        }
    }
}

impl From<api::tool_windows::FieldChoice> for wit::tool_windows::FieldChoice {
    fn from(value: api::tool_windows::FieldChoice) -> Self {
        Self {
            value: value.value,
            label: value.label.into(),
        }
    }
}

impl crate::size::Size for wit::tool_windows::FieldChoice {
    fn size(&self) -> u64 {
        0u64.saturating_add(self.value.size())
            .saturating_add(self.label.size())
    }
}

impl From<wit::tool_windows::ChoiceField> for api::tool_windows::ChoiceField {
    fn from(value: wit::tool_windows::ChoiceField) -> Self {
        Self {
            value: value.value,
            choices: value
                .choices
                .into_iter()
                .map(|value| value.into())
                .collect(),
        }
    }
}

impl From<api::tool_windows::ChoiceField> for wit::tool_windows::ChoiceField {
    fn from(value: api::tool_windows::ChoiceField) -> Self {
        Self {
            value: value.value,
            choices: value
                .choices
                .into_iter()
                .map(|value| value.into())
                .collect(),
        }
    }
}

impl crate::size::Size for wit::tool_windows::ChoiceField {
    fn size(&self) -> u64 {
        0u64.saturating_add(self.value.size())
            .saturating_add(self.choices.size())
    }
}

impl From<wit::tool_windows::FieldKind> for api::tool_windows::FieldKind {
    fn from(value: wit::tool_windows::FieldKind) -> Self {
        match value {
            wit::tool_windows::FieldKind::Text(value) => Self::Text(value.into()),
            wit::tool_windows::FieldKind::Number(value) => Self::Number(value.into()),
            wit::tool_windows::FieldKind::Check(value) => Self::Check(value),
            wit::tool_windows::FieldKind::Choice(value) => Self::Choice(value.into()),
        }
    }
}

impl From<api::tool_windows::FieldKind> for wit::tool_windows::FieldKind {
    fn from(value: api::tool_windows::FieldKind) -> Self {
        match value {
            api::tool_windows::FieldKind::Text(value) => Self::Text(value.into()),
            api::tool_windows::FieldKind::Number(value) => Self::Number(value.into()),
            api::tool_windows::FieldKind::Check(value) => Self::Check(value),
            api::tool_windows::FieldKind::Choice(value) => Self::Choice(value.into()),
        }
    }
}

impl crate::size::Size for wit::tool_windows::FieldKind {
    fn size(&self) -> u64 {
        match self {
            Self::Text(value) => value.size(),
            Self::Number(value) => value.size(),
            Self::Check(value) => value.size(),
            Self::Choice(value) => value.size(),
        }
    }
}

impl From<wit::tool_windows::FormField> for api::tool_windows::FormField {
    fn from(value: wit::tool_windows::FormField) -> Self {
        Self {
            id: value.id,
            label_key: value.label_key,
            description_key: value.description_key,
            required: value.required,
            kind: value.kind.into(),
            error: value.error.map(|value| value.into()),
        }
    }
}

impl From<api::tool_windows::FormField> for wit::tool_windows::FormField {
    fn from(value: api::tool_windows::FormField) -> Self {
        Self {
            id: value.id,
            label_key: value.label_key,
            description_key: value.description_key,
            required: value.required,
            kind: value.kind.into(),
            error: value.error.map(|value| value.into()),
        }
    }
}

impl crate::size::Size for wit::tool_windows::FormField {
    fn size(&self) -> u64 {
        0u64.saturating_add(self.id.size())
            .saturating_add(self.label_key.size())
            .saturating_add(self.description_key.size())
            .saturating_add(self.required.size())
            .saturating_add(self.kind.size())
            .saturating_add(self.error.size())
    }
}

impl From<wit::tool_windows::FormSubmit> for api::tool_windows::FormSubmit {
    fn from(value: wit::tool_windows::FormSubmit) -> Self {
        Self {
            title_key: value.title_key,
            command: value.command,
        }
    }
}

impl From<api::tool_windows::FormSubmit> for wit::tool_windows::FormSubmit {
    fn from(value: api::tool_windows::FormSubmit) -> Self {
        Self {
            title_key: value.title_key,
            command: value.command,
        }
    }
}

impl crate::size::Size for wit::tool_windows::FormSubmit {
    fn size(&self) -> u64 {
        0u64.saturating_add(self.title_key.size())
            .saturating_add(self.command.size())
    }
}

impl From<wit::tool_windows::FormContent> for api::tool_windows::FormContent {
    fn from(value: wit::tool_windows::FormContent) -> Self {
        Self {
            fields: value.fields.into_iter().map(|value| value.into()).collect(),
            submit: value.submit.into(),
        }
    }
}

impl From<api::tool_windows::FormContent> for wit::tool_windows::FormContent {
    fn from(value: api::tool_windows::FormContent) -> Self {
        Self {
            fields: value.fields.into_iter().map(|value| value.into()).collect(),
            submit: value.submit.into(),
        }
    }
}

impl crate::size::Size for wit::tool_windows::FormContent {
    fn size(&self) -> u64 {
        0u64.saturating_add(self.fields.size())
            .saturating_add(self.submit.size())
    }
}

impl From<wit::tool_windows::CheckChange> for api::tool_windows::CheckChange {
    fn from(value: wit::tool_windows::CheckChange) -> Self {
        Self {
            element: value.element,
            cell: value.cell,
            checked: value.checked,
        }
    }
}

impl From<api::tool_windows::CheckChange> for wit::tool_windows::CheckChange {
    fn from(value: api::tool_windows::CheckChange) -> Self {
        Self {
            element: value.element,
            cell: value.cell,
            checked: value.checked,
        }
    }
}

impl crate::size::Size for wit::tool_windows::CheckChange {
    fn size(&self) -> u64 {
        0u64.saturating_add(self.element.size())
            .saturating_add(self.cell.size())
            .saturating_add(self.checked.size())
    }
}

impl From<wit::tool_windows::ToolWindowEvent> for api::tool_windows::ToolWindowEvent {
    fn from(value: wit::tool_windows::ToolWindowEvent) -> Self {
        match value {
            wit::tool_windows::ToolWindowEvent::Expanded(value) => Self::Expanded(value),
            wit::tool_windows::ToolWindowEvent::Selected(value) => Self::Selected(value),
            wit::tool_windows::ToolWindowEvent::Activated(value) => Self::Activated(value),
            wit::tool_windows::ToolWindowEvent::Checked(value) => Self::Checked(value.into()),
        }
    }
}

impl From<api::tool_windows::ToolWindowEvent> for wit::tool_windows::ToolWindowEvent {
    fn from(value: api::tool_windows::ToolWindowEvent) -> Self {
        match value {
            api::tool_windows::ToolWindowEvent::Expanded(value) => Self::Expanded(value),
            api::tool_windows::ToolWindowEvent::Selected(value) => Self::Selected(value),
            api::tool_windows::ToolWindowEvent::Activated(value) => Self::Activated(value),
            api::tool_windows::ToolWindowEvent::Checked(value) => Self::Checked(value.into()),
        }
    }
}

impl crate::size::Size for wit::tool_windows::ToolWindowEvent {
    fn size(&self) -> u64 {
        match self {
            Self::Expanded(value) => value.size(),
            Self::Selected(value) => value.size(),
            Self::Activated(value) => value.size(),
            Self::Checked(value) => value.size(),
        }
    }
}

impl From<wit::project::EntryKind> for api::project::EntryKind {
    fn from(value: wit::project::EntryKind) -> Self {
        match value {
            wit::project::EntryKind::File => Self::File,
            wit::project::EntryKind::Directory => Self::Directory,
            wit::project::EntryKind::Other => Self::Other,
        }
    }
}

impl From<api::project::EntryKind> for wit::project::EntryKind {
    fn from(value: api::project::EntryKind) -> Self {
        match value {
            api::project::EntryKind::File => Self::File,
            api::project::EntryKind::Directory => Self::Directory,
            api::project::EntryKind::Other => Self::Other,
        }
    }
}

impl crate::size::Size for wit::project::EntryKind {
    fn size(&self) -> u64 {
        0
    }
}

impl From<wit::project::DirectoryEntry> for api::project::DirectoryEntry {
    fn from(value: wit::project::DirectoryEntry) -> Self {
        Self {
            name: value.name,
            kind: value.kind.into(),
            symbolic_link: value.symbolic_link,
        }
    }
}

impl From<api::project::DirectoryEntry> for wit::project::DirectoryEntry {
    fn from(value: api::project::DirectoryEntry) -> Self {
        Self {
            name: value.name,
            kind: value.kind.into(),
            symbolic_link: value.symbolic_link,
        }
    }
}

impl crate::size::Size for wit::project::DirectoryEntry {
    fn size(&self) -> u64 {
        0u64.saturating_add(self.name.size())
            .saturating_add(self.kind.size())
            .saturating_add(self.symbolic_link.size())
    }
}

impl From<wit::project::EntryTime> for api::project::EntryTime {
    fn from(value: wit::project::EntryTime) -> Self {
        Self {
            name: value.name,
            modified: value.modified,
        }
    }
}

impl From<api::project::EntryTime> for wit::project::EntryTime {
    fn from(value: api::project::EntryTime) -> Self {
        Self {
            name: value.name,
            modified: value.modified,
        }
    }
}

impl crate::size::Size for wit::project::EntryTime {
    fn size(&self) -> u64 {
        0u64.saturating_add(self.name.size())
            .saturating_add(self.modified.size())
    }
}

impl From<wit::project::EndedProgram> for api::project::EndedProgram {
    fn from(value: wit::project::EndedProgram) -> Self {
        match value {
            wit::project::EndedProgram::Process(value) => Self::Process(value),
            wit::project::EndedProgram::Run(value) => Self::Run(value),
        }
    }
}

impl From<api::project::EndedProgram> for wit::project::EndedProgram {
    fn from(value: api::project::EndedProgram) -> Self {
        match value {
            api::project::EndedProgram::Process(value) => Self::Process(value),
            api::project::EndedProgram::Run(value) => Self::Run(value),
        }
    }
}

impl crate::size::Size for wit::project::EndedProgram {
    fn size(&self) -> u64 {
        match self {
            Self::Process(value) => value.size(),
            Self::Run(value) => value.size(),
        }
    }
}

impl From<wit::project::ProgramEnd> for api::project::ProgramEnd {
    fn from(value: wit::project::ProgramEnd) -> Self {
        Self {
            program: value.program.into(),
            code: value.code,
        }
    }
}

impl From<api::project::ProgramEnd> for wit::project::ProgramEnd {
    fn from(value: api::project::ProgramEnd) -> Self {
        Self {
            program: value.program.into(),
            code: value.code,
        }
    }
}

impl crate::size::Size for wit::project::ProgramEnd {
    fn size(&self) -> u64 {
        0u64.saturating_add(self.program.size())
            .saturating_add(self.code.size())
    }
}

impl From<wit::project::ChangeKind> for api::project::ChangeKind {
    fn from(value: wit::project::ChangeKind) -> Self {
        match value {
            wit::project::ChangeKind::Created => Self::Created,
            wit::project::ChangeKind::Changed => Self::Changed,
            wit::project::ChangeKind::Deleted => Self::Deleted,
        }
    }
}

impl From<api::project::ChangeKind> for wit::project::ChangeKind {
    fn from(value: api::project::ChangeKind) -> Self {
        match value {
            api::project::ChangeKind::Created => Self::Created,
            api::project::ChangeKind::Changed => Self::Changed,
            api::project::ChangeKind::Deleted => Self::Deleted,
        }
    }
}

impl crate::size::Size for wit::project::ChangeKind {
    fn size(&self) -> u64 {
        0
    }
}

impl From<wit::project::FileChange> for api::project::FileChange {
    fn from(value: wit::project::FileChange) -> Self {
        Self {
            path: value.path,
            kind: value.kind.into(),
        }
    }
}

impl From<api::project::FileChange> for wit::project::FileChange {
    fn from(value: api::project::FileChange) -> Self {
        Self {
            path: value.path,
            kind: value.kind.into(),
        }
    }
}

impl crate::size::Size for wit::project::FileChange {
    fn size(&self) -> u64 {
        0u64.saturating_add(self.path.size())
            .saturating_add(self.kind.size())
    }
}

impl From<wit::project::ProjectEvent> for api::project::ProjectEvent {
    fn from(value: wit::project::ProjectEvent) -> Self {
        match value {
            wit::project::ProjectEvent::TrustChanged(value) => Self::TrustChanged(value),
            wit::project::ProjectEvent::FilesChanged(value) => {
                Self::FilesChanged(value.into_iter().map(|value| value.into()).collect())
            }
            wit::project::ProjectEvent::Rescan(value) => Self::Rescan(value),
            wit::project::ProjectEvent::ProgramEnded(value) => Self::ProgramEnded(value.into()),
        }
    }
}

impl From<api::project::ProjectEvent> for wit::project::ProjectEvent {
    fn from(value: api::project::ProjectEvent) -> Self {
        match value {
            api::project::ProjectEvent::TrustChanged(value) => Self::TrustChanged(value),
            api::project::ProjectEvent::FilesChanged(value) => {
                Self::FilesChanged(value.into_iter().map(|value| value.into()).collect())
            }
            api::project::ProjectEvent::Rescan(value) => Self::Rescan(value),
            api::project::ProjectEvent::ProgramEnded(value) => Self::ProgramEnded(value.into()),
        }
    }
}

impl crate::size::Size for wit::project::ProjectEvent {
    fn size(&self) -> u64 {
        match self {
            Self::TrustChanged(value) => value.size(),
            Self::FilesChanged(value) => value.size(),
            Self::Rescan(value) => value.size(),
            Self::ProgramEnded(value) => value.size(),
        }
    }
}

impl From<wit::search::SearchKind> for api::search::SearchKind {
    fn from(value: wit::search::SearchKind) -> Self {
        match value {
            wit::search::SearchKind::Files => Self::Files,
            wit::search::SearchKind::Symbols => Self::Symbols,
            wit::search::SearchKind::Actions => Self::Actions,
            wit::search::SearchKind::Text => Self::Text,
        }
    }
}

impl From<api::search::SearchKind> for wit::search::SearchKind {
    fn from(value: api::search::SearchKind) -> Self {
        match value {
            api::search::SearchKind::Files => Self::Files,
            api::search::SearchKind::Symbols => Self::Symbols,
            api::search::SearchKind::Actions => Self::Actions,
            api::search::SearchKind::Text => Self::Text,
        }
    }
}

impl crate::size::Size for wit::search::SearchKind {
    fn size(&self) -> u64 {
        0
    }
}

impl From<wit::search::SearchSource> for api::search::SearchSource {
    fn from(value: wit::search::SearchSource) -> Self {
        Self {
            id: value.id,
            kind: value.kind.into(),
        }
    }
}

impl From<api::search::SearchSource> for wit::search::SearchSource {
    fn from(value: api::search::SearchSource) -> Self {
        Self {
            id: value.id,
            kind: value.kind.into(),
        }
    }
}

impl crate::size::Size for wit::search::SearchSource {
    fn size(&self) -> u64 {
        0u64.saturating_add(self.id.size())
            .saturating_add(self.kind.size())
    }
}

impl From<wit::search::SearchOptions> for api::search::SearchOptions {
    fn from(value: wit::search::SearchOptions) -> Self {
        Self {
            directory: value.directory,
            match_case: value.match_case,
            whole_word: value.whole_word,
            regular_expression: value.regular_expression,
            files: value.files,
        }
    }
}

impl From<api::search::SearchOptions> for wit::search::SearchOptions {
    fn from(value: api::search::SearchOptions) -> Self {
        Self {
            directory: value.directory,
            match_case: value.match_case,
            whole_word: value.whole_word,
            regular_expression: value.regular_expression,
            files: value.files,
        }
    }
}

impl crate::size::Size for wit::search::SearchOptions {
    fn size(&self) -> u64 {
        0u64.saturating_add(self.directory.size())
            .saturating_add(self.match_case.size())
            .saturating_add(self.whole_word.size())
            .saturating_add(self.regular_expression.size())
            .saturating_add(self.files.size())
    }
}

impl From<wit::search::SearchQuery> for api::search::SearchQuery {
    fn from(value: wit::search::SearchQuery) -> Self {
        Self {
            run: value.run,
            text: value.text,
            limit: value.limit,
            options: value.options.into(),
        }
    }
}

impl From<api::search::SearchQuery> for wit::search::SearchQuery {
    fn from(value: api::search::SearchQuery) -> Self {
        Self {
            run: value.run,
            text: value.text,
            limit: value.limit,
            options: value.options.into(),
        }
    }
}

impl crate::size::Size for wit::search::SearchQuery {
    fn size(&self) -> u64 {
        0u64.saturating_add(self.run.size())
            .saturating_add(self.text.size())
            .saturating_add(self.limit.size())
            .saturating_add(self.options.size())
    }
}

impl From<wit::search::CommandTarget> for api::search::CommandTarget {
    fn from(value: wit::search::CommandTarget) -> Self {
        Self {
            command: value.command,
            arguments: value
                .arguments
                .into_iter()
                .map(|value| value.into())
                .collect(),
        }
    }
}

impl From<api::search::CommandTarget> for wit::search::CommandTarget {
    fn from(value: api::search::CommandTarget) -> Self {
        Self {
            command: value.command,
            arguments: value
                .arguments
                .into_iter()
                .map(|value| value.into())
                .collect(),
        }
    }
}

impl crate::size::Size for wit::search::CommandTarget {
    fn size(&self) -> u64 {
        0u64.saturating_add(self.command.size())
            .saturating_add(self.arguments.size())
    }
}

impl From<wit::search::SearchTarget> for api::search::SearchTarget {
    fn from(value: wit::search::SearchTarget) -> Self {
        match value {
            wit::search::SearchTarget::File(value) => Self::File(value),
            wit::search::SearchTarget::Location(value) => Self::Location(value.into()),
            wit::search::SearchTarget::Command(value) => Self::Command(value.into()),
        }
    }
}

impl From<api::search::SearchTarget> for wit::search::SearchTarget {
    fn from(value: api::search::SearchTarget) -> Self {
        match value {
            api::search::SearchTarget::File(value) => Self::File(value),
            api::search::SearchTarget::Location(value) => Self::Location(value.into()),
            api::search::SearchTarget::Command(value) => Self::Command(value.into()),
        }
    }
}

impl crate::size::Size for wit::search::SearchTarget {
    fn size(&self) -> u64 {
        match self {
            Self::File(value) => value.size(),
            Self::Location(value) => value.size(),
            Self::Command(value) => value.size(),
        }
    }
}

impl From<wit::search::SearchResult> for api::search::SearchResult {
    fn from(value: wit::search::SearchResult) -> Self {
        Self {
            label: value.label,
            matches: value
                .matches
                .into_iter()
                .map(|value| value.into())
                .collect(),
            detail: value.detail,
            icon: value.icon.map(|value| value.into()),
            rank: value.rank,
            target: value.target.into(),
        }
    }
}

impl From<api::search::SearchResult> for wit::search::SearchResult {
    fn from(value: api::search::SearchResult) -> Self {
        Self {
            label: value.label,
            matches: value
                .matches
                .into_iter()
                .map(|value| value.into())
                .collect(),
            detail: value.detail,
            icon: value.icon.map(|value| value.into()),
            rank: value.rank,
            target: value.target.into(),
        }
    }
}

impl crate::size::Size for wit::search::SearchResult {
    fn size(&self) -> u64 {
        0u64.saturating_add(self.label.size())
            .saturating_add(self.matches.size())
            .saturating_add(self.detail.size())
            .saturating_add(self.icon.size())
            .saturating_add(self.rank.size())
            .saturating_add(self.target.size())
    }
}

impl From<wit::status_bar::Side> for api::status_bar::Side {
    fn from(value: wit::status_bar::Side) -> Self {
        match value {
            wit::status_bar::Side::Left => Self::Left,
            wit::status_bar::Side::Right => Self::Right,
        }
    }
}

impl From<api::status_bar::Side> for wit::status_bar::Side {
    fn from(value: api::status_bar::Side) -> Self {
        match value {
            api::status_bar::Side::Left => Self::Left,
            api::status_bar::Side::Right => Self::Right,
        }
    }
}

impl crate::size::Size for wit::status_bar::Side {
    fn size(&self) -> u64 {
        0
    }
}

impl From<wit::status_bar::StatusLevel> for api::status_bar::StatusLevel {
    fn from(value: wit::status_bar::StatusLevel) -> Self {
        match value {
            wit::status_bar::StatusLevel::Normal => Self::Normal,
            wit::status_bar::StatusLevel::Busy => Self::Busy,
            wit::status_bar::StatusLevel::Warning => Self::Warning,
            wit::status_bar::StatusLevel::Error => Self::Error,
        }
    }
}

impl From<api::status_bar::StatusLevel> for wit::status_bar::StatusLevel {
    fn from(value: api::status_bar::StatusLevel) -> Self {
        match value {
            api::status_bar::StatusLevel::Normal => Self::Normal,
            api::status_bar::StatusLevel::Busy => Self::Busy,
            api::status_bar::StatusLevel::Warning => Self::Warning,
            api::status_bar::StatusLevel::Error => Self::Error,
        }
    }
}

impl crate::size::Size for wit::status_bar::StatusLevel {
    fn size(&self) -> u64 {
        0
    }
}

impl From<wit::status_bar::Status> for api::status_bar::Status {
    fn from(value: wit::status_bar::Status) -> Self {
        Self {
            text: value.text.into(),
            tooltip: value.tooltip.map(|value| value.into()),
            level: value.level.into(),
            command: value.command,
            icon: value.icon.map(|value| value.into()),
        }
    }
}

impl From<api::status_bar::Status> for wit::status_bar::Status {
    fn from(value: api::status_bar::Status) -> Self {
        Self {
            text: value.text.into(),
            tooltip: value.tooltip.map(|value| value.into()),
            level: value.level.into(),
            command: value.command,
            icon: value.icon.map(|value| value.into()),
        }
    }
}

impl crate::size::Size for wit::status_bar::Status {
    fn size(&self) -> u64 {
        0u64.saturating_add(self.text.size())
            .saturating_add(self.tooltip.size())
            .saturating_add(self.level.size())
            .saturating_add(self.command.size())
            .saturating_add(self.icon.size())
    }
}

impl From<wit::status_bar::StatusItem> for api::status_bar::StatusItem {
    fn from(value: wit::status_bar::StatusItem) -> Self {
        Self {
            id: value.id,
            side: value.side.into(),
            order: value.order,
            initial: value.initial.map(|value| value.into()),
        }
    }
}

impl From<api::status_bar::StatusItem> for wit::status_bar::StatusItem {
    fn from(value: api::status_bar::StatusItem) -> Self {
        Self {
            id: value.id,
            side: value.side.into(),
            order: value.order,
            initial: value.initial.map(|value| value.into()),
        }
    }
}

impl crate::size::Size for wit::status_bar::StatusItem {
    fn size(&self) -> u64 {
        0u64.saturating_add(self.id.size())
            .saturating_add(self.side.size())
            .saturating_add(self.order.size())
            .saturating_add(self.initial.size())
    }
}

impl From<wit::status_bar::ProgressReport> for api::status_bar::ProgressReport {
    fn from(value: wit::status_bar::ProgressReport) -> Self {
        Self {
            title: value.title.map(|value| value.into()),
            detail: value.detail.map(|value| value.into()),
            fraction: value.fraction,
            stoppable: value.stoppable,
        }
    }
}

impl From<api::status_bar::ProgressReport> for wit::status_bar::ProgressReport {
    fn from(value: api::status_bar::ProgressReport) -> Self {
        Self {
            title: value.title.map(|value| value.into()),
            detail: value.detail.map(|value| value.into()),
            fraction: value.fraction,
            stoppable: value.stoppable,
        }
    }
}

impl crate::size::Size for wit::status_bar::ProgressReport {
    fn size(&self) -> u64 {
        0u64.saturating_add(self.title.size())
            .saturating_add(self.detail.size())
            .saturating_add(self.fraction.size())
            .saturating_add(self.stoppable.size())
    }
}

impl From<wit::notifications::NotificationAction> for api::notifications::NotificationAction {
    fn from(value: wit::notifications::NotificationAction) -> Self {
        Self {
            title_key: value.title_key,
            command: value.command,
        }
    }
}

impl From<api::notifications::NotificationAction> for wit::notifications::NotificationAction {
    fn from(value: api::notifications::NotificationAction) -> Self {
        Self {
            title_key: value.title_key,
            command: value.command,
        }
    }
}

impl crate::size::Size for wit::notifications::NotificationAction {
    fn size(&self) -> u64 {
        0u64.saturating_add(self.title_key.size())
            .saturating_add(self.command.size())
    }
}

impl From<wit::notifications::Notification> for api::notifications::Notification {
    fn from(value: wit::notifications::Notification) -> Self {
        Self {
            id: value.id,
            severity: value.severity.into(),
            text_key: value.text_key,
            actions: value
                .actions
                .into_iter()
                .map(|value| value.into())
                .collect(),
        }
    }
}

impl From<api::notifications::Notification> for wit::notifications::Notification {
    fn from(value: api::notifications::Notification) -> Self {
        Self {
            id: value.id,
            severity: value.severity.into(),
            text_key: value.text_key,
            actions: value
                .actions
                .into_iter()
                .map(|value| value.into())
                .collect(),
        }
    }
}

impl crate::size::Size for wit::notifications::Notification {
    fn size(&self) -> u64 {
        0u64.saturating_add(self.id.size())
            .saturating_add(self.severity.size())
            .saturating_add(self.text_key.size())
            .saturating_add(self.actions.size())
    }
}

impl From<wit::background::BackgroundTask> for api::background::BackgroundTask {
    fn from(value: wit::background::BackgroundTask) -> Self {
        Self {
            id: value.id,
            at_start: value.at_start,
        }
    }
}

impl From<api::background::BackgroundTask> for wit::background::BackgroundTask {
    fn from(value: api::background::BackgroundTask) -> Self {
        Self {
            id: value.id,
            at_start: value.at_start,
        }
    }
}

impl crate::size::Size for wit::background::BackgroundTask {
    fn size(&self) -> u64 {
        0u64.saturating_add(self.id.size())
            .saturating_add(self.at_start.size())
    }
}

impl From<wit::processes::Process> for api::processes::Process {
    fn from(value: wit::processes::Process) -> Self {
        Self { id: value.id }
    }
}

impl From<api::processes::Process> for wit::processes::Process {
    fn from(value: api::processes::Process) -> Self {
        Self { id: value.id }
    }
}

impl crate::size::Size for wit::processes::Process {
    fn size(&self) -> u64 {
        0u64.saturating_add(self.id.size())
    }
}

impl From<wit::processes::EnvironmentVariable> for api::processes::EnvironmentVariable {
    fn from(value: wit::processes::EnvironmentVariable) -> Self {
        Self {
            name: value.name,
            value: value.value,
        }
    }
}

impl From<api::processes::EnvironmentVariable> for wit::processes::EnvironmentVariable {
    fn from(value: api::processes::EnvironmentVariable) -> Self {
        Self {
            name: value.name,
            value: value.value,
        }
    }
}

impl crate::size::Size for wit::processes::EnvironmentVariable {
    fn size(&self) -> u64 {
        0u64.saturating_add(self.name.size())
            .saturating_add(self.value.size())
    }
}

impl From<wit::processes::TerminalSize> for api::processes::TerminalSize {
    fn from(value: wit::processes::TerminalSize) -> Self {
        Self {
            columns: value.columns,
            rows: value.rows,
        }
    }
}

impl From<api::processes::TerminalSize> for wit::processes::TerminalSize {
    fn from(value: api::processes::TerminalSize) -> Self {
        Self {
            columns: value.columns,
            rows: value.rows,
        }
    }
}

impl crate::size::Size for wit::processes::TerminalSize {
    fn size(&self) -> u64 {
        0u64.saturating_add(self.columns.size())
            .saturating_add(self.rows.size())
    }
}

impl From<wit::processes::ProcessCommand> for api::processes::ProcessCommand {
    fn from(value: wit::processes::ProcessCommand) -> Self {
        Self {
            program: value.program,
            arguments: value.arguments,
            directory: value.directory,
            environment: value
                .environment
                .into_iter()
                .map(|value| value.into())
                .collect(),
            argv0: value.argv0,
            terminal: value.terminal.map(|value| value.into()),
        }
    }
}

impl From<api::processes::ProcessCommand> for wit::processes::ProcessCommand {
    fn from(value: api::processes::ProcessCommand) -> Self {
        Self {
            program: value.program,
            arguments: value.arguments,
            directory: value.directory,
            environment: value
                .environment
                .into_iter()
                .map(|value| value.into())
                .collect(),
            argv0: value.argv0,
            terminal: value.terminal.map(|value| value.into()),
        }
    }
}

impl crate::size::Size for wit::processes::ProcessCommand {
    fn size(&self) -> u64 {
        0u64.saturating_add(self.program.size())
            .saturating_add(self.arguments.size())
            .saturating_add(self.directory.size())
            .saturating_add(self.environment.size())
            .saturating_add(self.argv0.size())
            .saturating_add(self.terminal.size())
    }
}

impl From<wit::processes::ForegroundGroup> for api::processes::ForegroundGroup {
    fn from(value: wit::processes::ForegroundGroup) -> Self {
        Self {
            program: value.program,
            directory: value.directory,
            leader: value.leader,
        }
    }
}

impl From<api::processes::ForegroundGroup> for wit::processes::ForegroundGroup {
    fn from(value: api::processes::ForegroundGroup) -> Self {
        Self {
            program: value.program,
            directory: value.directory,
            leader: value.leader,
        }
    }
}

impl crate::size::Size for wit::processes::ForegroundGroup {
    fn size(&self) -> u64 {
        0u64.saturating_add(self.program.size())
            .saturating_add(self.directory.size())
            .saturating_add(self.leader.size())
    }
}

impl From<wit::processes::ProcessOutput> for api::processes::ProcessOutput {
    fn from(value: wit::processes::ProcessOutput) -> Self {
        match value {
            wit::processes::ProcessOutput::Standard(value) => Self::Standard(value),
            wit::processes::ProcessOutput::Error(value) => Self::Error(value),
            wit::processes::ProcessOutput::Exited(value) => Self::Exited(value),
        }
    }
}

impl From<api::processes::ProcessOutput> for wit::processes::ProcessOutput {
    fn from(value: api::processes::ProcessOutput) -> Self {
        match value {
            api::processes::ProcessOutput::Standard(value) => Self::Standard(value),
            api::processes::ProcessOutput::Error(value) => Self::Error(value),
            api::processes::ProcessOutput::Exited(value) => Self::Exited(value),
        }
    }
}

impl crate::size::Size for wit::processes::ProcessOutput {
    fn size(&self) -> u64 {
        match self {
            Self::Standard(value) => value.size(),
            Self::Error(value) => value.size(),
            Self::Exited(value) => value.size(),
        }
    }
}

impl From<wit::downloads::DownloadContent> for api::downloads::DownloadContent {
    fn from(value: wit::downloads::DownloadContent) -> Self {
        match value {
            wit::downloads::DownloadContent::File => Self::File,
            wit::downloads::DownloadContent::TarGz => Self::TarGz,
        }
    }
}

impl From<api::downloads::DownloadContent> for wit::downloads::DownloadContent {
    fn from(value: api::downloads::DownloadContent) -> Self {
        match value {
            api::downloads::DownloadContent::File => Self::File,
            api::downloads::DownloadContent::TarGz => Self::TarGz,
        }
    }
}

impl crate::size::Size for wit::downloads::DownloadContent {
    fn size(&self) -> u64 {
        0
    }
}

impl From<wit::downloads::Download> for api::downloads::Download {
    fn from(value: wit::downloads::Download) -> Self {
        Self {
            id: value.id,
            url: value.url,
            sha512: value.sha512,
            content: value.content.into(),
        }
    }
}

impl From<api::downloads::Download> for wit::downloads::Download {
    fn from(value: api::downloads::Download) -> Self {
        Self {
            id: value.id,
            url: value.url,
            sha512: value.sha512,
            content: value.content.into(),
        }
    }
}

impl crate::size::Size for wit::downloads::Download {
    fn size(&self) -> u64 {
        0u64.saturating_add(self.id.size())
            .saturating_add(self.url.size())
            .saturating_add(self.sha512.size())
            .saturating_add(self.content.size())
    }
}

impl From<wit::native_views::EditorView> for api::native_views::EditorView {
    fn from(value: wit::native_views::EditorView) -> Self {
        Self { id: value.id }
    }
}

impl From<api::native_views::EditorView> for wit::native_views::EditorView {
    fn from(value: api::native_views::EditorView) -> Self {
        Self { id: value.id }
    }
}

impl crate::size::Size for wit::native_views::EditorView {
    fn size(&self) -> u64 {
        0u64.saturating_add(self.id.size())
    }
}

impl From<wit::vcs::VcsProvider> for api::vcs::VcsProvider {
    fn from(value: wit::vcs::VcsProvider) -> Self {
        Self {
            id: value.id,
            annotation_command: value.annotation_command,
            diff_command: value.diff_command,
            ignored: value.ignored,
        }
    }
}

impl From<api::vcs::VcsProvider> for wit::vcs::VcsProvider {
    fn from(value: api::vcs::VcsProvider) -> Self {
        Self {
            id: value.id,
            annotation_command: value.annotation_command,
            diff_command: value.diff_command,
            ignored: value.ignored,
        }
    }
}

impl crate::size::Size for wit::vcs::VcsProvider {
    fn size(&self) -> u64 {
        0u64.saturating_add(self.id.size())
            .saturating_add(self.annotation_command.size())
            .saturating_add(self.diff_command.size())
            .saturating_add(self.ignored.size())
    }
}

impl From<wit::vcs::FileState> for api::vcs::FileState {
    fn from(value: wit::vcs::FileState) -> Self {
        match value {
            wit::vcs::FileState::Added => Self::Added,
            wit::vcs::FileState::Modified => Self::Modified,
            wit::vcs::FileState::Deleted => Self::Deleted,
            wit::vcs::FileState::Renamed => Self::Renamed,
            wit::vcs::FileState::Untracked => Self::Untracked,
            wit::vcs::FileState::Ignored => Self::Ignored,
            wit::vcs::FileState::Conflicted => Self::Conflicted,
        }
    }
}

impl From<api::vcs::FileState> for wit::vcs::FileState {
    fn from(value: api::vcs::FileState) -> Self {
        match value {
            api::vcs::FileState::Added => Self::Added,
            api::vcs::FileState::Modified => Self::Modified,
            api::vcs::FileState::Deleted => Self::Deleted,
            api::vcs::FileState::Renamed => Self::Renamed,
            api::vcs::FileState::Untracked => Self::Untracked,
            api::vcs::FileState::Ignored => Self::Ignored,
            api::vcs::FileState::Conflicted => Self::Conflicted,
        }
    }
}

impl crate::size::Size for wit::vcs::FileState {
    fn size(&self) -> u64 {
        0
    }
}

impl From<wit::vcs::FileStatus> for api::vcs::FileStatus {
    fn from(value: wit::vcs::FileStatus) -> Self {
        Self {
            path: value.path,
            state: value.state.into(),
        }
    }
}

impl From<api::vcs::FileStatus> for wit::vcs::FileStatus {
    fn from(value: api::vcs::FileStatus) -> Self {
        Self {
            path: value.path,
            state: value.state.into(),
        }
    }
}

impl crate::size::Size for wit::vcs::FileStatus {
    fn size(&self) -> u64 {
        0u64.saturating_add(self.path.size())
            .saturating_add(self.state.size())
    }
}

impl From<wit::vcs::FileBase> for api::vcs::FileBase {
    fn from(value: wit::vcs::FileBase) -> Self {
        Self {
            content: value.content,
            revision: value.revision,
        }
    }
}

impl From<api::vcs::FileBase> for wit::vcs::FileBase {
    fn from(value: api::vcs::FileBase) -> Self {
        Self {
            content: value.content,
            revision: value.revision,
        }
    }
}

impl crate::size::Size for wit::vcs::FileBase {
    fn size(&self) -> u64 {
        0u64.saturating_add(self.content.size())
            .saturating_add(self.revision.size())
    }
}

impl From<wit::vcs::Annotation> for api::vcs::Annotation {
    fn from(value: wit::vcs::Annotation) -> Self {
        Self {
            lines: value.lines.into(),
            revision: value.revision,
            author: value.author,
            time: value.time,
            summary: value.summary,
        }
    }
}

impl From<api::vcs::Annotation> for wit::vcs::Annotation {
    fn from(value: api::vcs::Annotation) -> Self {
        Self {
            lines: value.lines.into(),
            revision: value.revision,
            author: value.author,
            time: value.time,
            summary: value.summary,
        }
    }
}

impl crate::size::Size for wit::vcs::Annotation {
    fn size(&self) -> u64 {
        0u64.saturating_add(self.lines.size())
            .saturating_add(self.revision.size())
            .saturating_add(self.author.size())
            .saturating_add(self.time.size())
            .saturating_add(self.summary.size())
    }
}

impl From<wit::vcs::DirectoryChange> for api::vcs::DirectoryChange {
    fn from(value: wit::vcs::DirectoryChange) -> Self {
        Self {
            directory: value.directory,
            paths: value.paths,
        }
    }
}

impl From<api::vcs::DirectoryChange> for wit::vcs::DirectoryChange {
    fn from(value: api::vcs::DirectoryChange) -> Self {
        Self {
            directory: value.directory,
            paths: value.paths,
        }
    }
}

impl crate::size::Size for wit::vcs::DirectoryChange {
    fn size(&self) -> u64 {
        0u64.saturating_add(self.directory.size())
            .saturating_add(self.paths.size())
    }
}

impl From<wit::vcs::VcsEvent> for api::vcs::VcsEvent {
    fn from(value: wit::vcs::VcsEvent) -> Self {
        match value {
            wit::vcs::VcsEvent::Changed(value) => {
                Self::Changed(value.into_iter().map(|value| value.into()).collect())
            }
            wit::vcs::VcsEvent::Rescan(value) => Self::Rescan(value),
        }
    }
}

impl From<api::vcs::VcsEvent> for wit::vcs::VcsEvent {
    fn from(value: api::vcs::VcsEvent) -> Self {
        match value {
            api::vcs::VcsEvent::Changed(value) => {
                Self::Changed(value.into_iter().map(|value| value.into()).collect())
            }
            api::vcs::VcsEvent::Rescan(value) => Self::Rescan(value),
        }
    }
}

impl crate::size::Size for wit::vcs::VcsEvent {
    fn size(&self) -> u64 {
        match self {
            Self::Changed(value) => value.size(),
            Self::Rescan(value) => value.size(),
        }
    }
}

impl From<wit::pick_lists::PickList> for api::pick_lists::PickList {
    fn from(value: wit::pick_lists::PickList) -> Self {
        Self {
            id: value.id,
            title_key: value.title_key,
            placeholder_key: value.placeholder_key,
        }
    }
}

impl From<api::pick_lists::PickList> for wit::pick_lists::PickList {
    fn from(value: api::pick_lists::PickList) -> Self {
        Self {
            id: value.id,
            title_key: value.title_key,
            placeholder_key: value.placeholder_key,
        }
    }
}

impl crate::size::Size for wit::pick_lists::PickList {
    fn size(&self) -> u64 {
        0u64.saturating_add(self.id.size())
            .saturating_add(self.title_key.size())
            .saturating_add(self.placeholder_key.size())
    }
}

impl From<wit::pick_lists::PickItem> for api::pick_lists::PickItem {
    fn from(value: wit::pick_lists::PickItem) -> Self {
        Self {
            label: value.label.into(),
            detail: value.detail,
            icon: value.icon.map(|value| value.into()),
            group_key: value.group_key,
            pinned: value.pinned,
            command: value.command.into(),
        }
    }
}

impl From<api::pick_lists::PickItem> for wit::pick_lists::PickItem {
    fn from(value: api::pick_lists::PickItem) -> Self {
        Self {
            label: value.label.into(),
            detail: value.detail,
            icon: value.icon.map(|value| value.into()),
            group_key: value.group_key,
            pinned: value.pinned,
            command: value.command.into(),
        }
    }
}

impl crate::size::Size for wit::pick_lists::PickItem {
    fn size(&self) -> u64 {
        0u64.saturating_add(self.label.size())
            .saturating_add(self.detail.size())
            .saturating_add(self.icon.size())
            .saturating_add(self.group_key.size())
            .saturating_add(self.pinned.size())
            .saturating_add(self.command.size())
    }
}

impl From<wit::pick_lists::PickAnchor> for api::pick_lists::PickAnchor {
    fn from(value: wit::pick_lists::PickAnchor) -> Self {
        match value {
            wit::pick_lists::PickAnchor::Center => Self::Center,
            wit::pick_lists::PickAnchor::StatusItem(value) => Self::StatusItem(value),
        }
    }
}

impl From<api::pick_lists::PickAnchor> for wit::pick_lists::PickAnchor {
    fn from(value: api::pick_lists::PickAnchor) -> Self {
        match value {
            api::pick_lists::PickAnchor::Center => Self::Center,
            api::pick_lists::PickAnchor::StatusItem(value) => Self::StatusItem(value),
        }
    }
}

impl crate::size::Size for wit::pick_lists::PickAnchor {
    fn size(&self) -> u64 {
        match self {
            Self::Center => 0,
            Self::StatusItem(value) => value.size(),
        }
    }
}

impl From<wit::dialogs::TextPrompt> for api::dialogs::TextPrompt {
    fn from(value: wit::dialogs::TextPrompt) -> Self {
        Self {
            id: value.id,
            title_key: value.title_key,
            placeholder_key: value.placeholder_key,
            command: value.command,
        }
    }
}

impl From<api::dialogs::TextPrompt> for wit::dialogs::TextPrompt {
    fn from(value: api::dialogs::TextPrompt) -> Self {
        Self {
            id: value.id,
            title_key: value.title_key,
            placeholder_key: value.placeholder_key,
            command: value.command,
        }
    }
}

impl crate::size::Size for wit::dialogs::TextPrompt {
    fn size(&self) -> u64 {
        0u64.saturating_add(self.id.size())
            .saturating_add(self.title_key.size())
            .saturating_add(self.placeholder_key.size())
            .saturating_add(self.command.size())
    }
}

impl From<wit::dialogs::Confirmation> for api::dialogs::Confirmation {
    fn from(value: wit::dialogs::Confirmation) -> Self {
        Self {
            id: value.id,
            title_key: value.title_key,
            text_key: value.text_key,
            confirm_key: value.confirm_key,
            command: value.command,
        }
    }
}

impl From<api::dialogs::Confirmation> for wit::dialogs::Confirmation {
    fn from(value: api::dialogs::Confirmation) -> Self {
        Self {
            id: value.id,
            title_key: value.title_key,
            text_key: value.text_key,
            confirm_key: value.confirm_key,
            command: value.command,
        }
    }
}

impl crate::size::Size for wit::dialogs::Confirmation {
    fn size(&self) -> u64 {
        0u64.saturating_add(self.id.size())
            .saturating_add(self.title_key.size())
            .saturating_add(self.text_key.size())
            .saturating_add(self.confirm_key.size())
            .saturating_add(self.command.size())
    }
}

impl From<wit::terminals::TerminalProvider> for api::terminals::TerminalProvider {
    fn from(value: wit::terminals::TerminalProvider) -> Self {
        Self { id: value.id }
    }
}

impl From<api::terminals::TerminalProvider> for wit::terminals::TerminalProvider {
    fn from(value: api::terminals::TerminalProvider) -> Self {
        Self { id: value.id }
    }
}

impl crate::size::Size for wit::terminals::TerminalProvider {
    fn size(&self) -> u64 {
        0u64.saturating_add(self.id.size())
    }
}

impl From<wit::storage::Store> for api::storage::Store {
    fn from(value: wit::storage::Store) -> Self {
        match value {
            wit::storage::Store::Global => Self::Global,
            wit::storage::Store::Project => Self::Project,
        }
    }
}

impl From<api::storage::Store> for wit::storage::Store {
    fn from(value: api::storage::Store) -> Self {
        match value {
            api::storage::Store::Global => Self::Global,
            api::storage::Store::Project => Self::Project,
        }
    }
}

impl crate::size::Size for wit::storage::Store {
    fn size(&self) -> u64 {
        0
    }
}

impl From<wit::themes::Appearance> for api::themes::Appearance {
    fn from(value: wit::themes::Appearance) -> Self {
        match value {
            wit::themes::Appearance::Light => Self::Light,
            wit::themes::Appearance::Dark => Self::Dark,
        }
    }
}

impl From<api::themes::Appearance> for wit::themes::Appearance {
    fn from(value: api::themes::Appearance) -> Self {
        match value {
            api::themes::Appearance::Light => Self::Light,
            api::themes::Appearance::Dark => Self::Dark,
        }
    }
}

impl crate::size::Size for wit::themes::Appearance {
    fn size(&self) -> u64 {
        0
    }
}

impl From<wit::themes::Color> for api::themes::Color {
    fn from(value: wit::themes::Color) -> Self {
        Self {
            red: value.red,
            green: value.green,
            blue: value.blue,
            alpha: value.alpha,
        }
    }
}

impl From<api::themes::Color> for wit::themes::Color {
    fn from(value: api::themes::Color) -> Self {
        Self {
            red: value.red,
            green: value.green,
            blue: value.blue,
            alpha: value.alpha,
        }
    }
}

impl crate::size::Size for wit::themes::Color {
    fn size(&self) -> u64 {
        0u64.saturating_add(self.red.size())
            .saturating_add(self.green.size())
            .saturating_add(self.blue.size())
            .saturating_add(self.alpha.size())
    }
}

impl From<wit::themes::ColorRole> for api::themes::ColorRole {
    fn from(value: wit::themes::ColorRole) -> Self {
        match value {
            wit::themes::ColorRole::Background => Self::Background,
            wit::themes::ColorRole::Foreground => Self::Foreground,
            wit::themes::ColorRole::MutedForeground => Self::MutedForeground,
            wit::themes::ColorRole::Border => Self::Border,
            wit::themes::ColorRole::Accent => Self::Accent,
            wit::themes::ColorRole::AccentForeground => Self::AccentForeground,
            wit::themes::ColorRole::FocusBorder => Self::FocusBorder,
            wit::themes::ColorRole::Selection => Self::Selection,
            wit::themes::ColorRole::Caret => Self::Caret,
            wit::themes::ColorRole::Link => Self::Link,
            wit::themes::ColorRole::PanelBackground => Self::PanelBackground,
            wit::themes::ColorRole::PanelForeground => Self::PanelForeground,
            wit::themes::ColorRole::TitleBarBackground => Self::TitleBarBackground,
            wit::themes::ColorRole::StatusBarBackground => Self::StatusBarBackground,
            wit::themes::ColorRole::TabBarBackground => Self::TabBarBackground,
            wit::themes::ColorRole::TabActiveBackground => Self::TabActiveBackground,
            wit::themes::ColorRole::TabActiveForeground => Self::TabActiveForeground,
            wit::themes::ColorRole::RowHoverBackground => Self::RowHoverBackground,
            wit::themes::ColorRole::RowSelectedBackground => Self::RowSelectedBackground,
            wit::themes::ColorRole::PopupBackground => Self::PopupBackground,
            wit::themes::ColorRole::PopupForeground => Self::PopupForeground,
            wit::themes::ColorRole::InputBorder => Self::InputBorder,
            wit::themes::ColorRole::Scrollbar => Self::Scrollbar,
            wit::themes::ColorRole::Error => Self::Error,
            wit::themes::ColorRole::Warning => Self::Warning,
            wit::themes::ColorRole::Success => Self::Success,
            wit::themes::ColorRole::Info => Self::Info,
            wit::themes::ColorRole::MutedBackground => Self::MutedBackground,
            wit::themes::ColorRole::VcsAdded => Self::VcsAdded,
            wit::themes::ColorRole::VcsModified => Self::VcsModified,
            wit::themes::ColorRole::VcsDeleted => Self::VcsDeleted,
            wit::themes::ColorRole::VcsRenamed => Self::VcsRenamed,
            wit::themes::ColorRole::VcsUntracked => Self::VcsUntracked,
            wit::themes::ColorRole::VcsIgnored => Self::VcsIgnored,
            wit::themes::ColorRole::VcsConflicted => Self::VcsConflicted,
            wit::themes::ColorRole::Graph1 => Self::Graph1,
            wit::themes::ColorRole::Graph2 => Self::Graph2,
            wit::themes::ColorRole::Graph3 => Self::Graph3,
            wit::themes::ColorRole::Graph4 => Self::Graph4,
            wit::themes::ColorRole::Graph5 => Self::Graph5,
            wit::themes::ColorRole::Graph6 => Self::Graph6,
            wit::themes::ColorRole::Graph7 => Self::Graph7,
            wit::themes::ColorRole::Graph8 => Self::Graph8,
            wit::themes::ColorRole::TerminalForeground => Self::TerminalForeground,
            wit::themes::ColorRole::TerminalBackground => Self::TerminalBackground,
            wit::themes::ColorRole::TerminalCursor => Self::TerminalCursor,
            wit::themes::ColorRole::TerminalSelection => Self::TerminalSelection,
            wit::themes::ColorRole::AnsiBlack => Self::AnsiBlack,
            wit::themes::ColorRole::AnsiRed => Self::AnsiRed,
            wit::themes::ColorRole::AnsiGreen => Self::AnsiGreen,
            wit::themes::ColorRole::AnsiYellow => Self::AnsiYellow,
            wit::themes::ColorRole::AnsiBlue => Self::AnsiBlue,
            wit::themes::ColorRole::AnsiMagenta => Self::AnsiMagenta,
            wit::themes::ColorRole::AnsiCyan => Self::AnsiCyan,
            wit::themes::ColorRole::AnsiWhite => Self::AnsiWhite,
            wit::themes::ColorRole::AnsiBrightBlack => Self::AnsiBrightBlack,
            wit::themes::ColorRole::AnsiBrightRed => Self::AnsiBrightRed,
            wit::themes::ColorRole::AnsiBrightGreen => Self::AnsiBrightGreen,
            wit::themes::ColorRole::AnsiBrightYellow => Self::AnsiBrightYellow,
            wit::themes::ColorRole::AnsiBrightBlue => Self::AnsiBrightBlue,
            wit::themes::ColorRole::AnsiBrightMagenta => Self::AnsiBrightMagenta,
            wit::themes::ColorRole::AnsiBrightCyan => Self::AnsiBrightCyan,
            wit::themes::ColorRole::AnsiBrightWhite => Self::AnsiBrightWhite,
        }
    }
}

impl From<api::themes::ColorRole> for wit::themes::ColorRole {
    fn from(value: api::themes::ColorRole) -> Self {
        match value {
            api::themes::ColorRole::Background => Self::Background,
            api::themes::ColorRole::Foreground => Self::Foreground,
            api::themes::ColorRole::MutedForeground => Self::MutedForeground,
            api::themes::ColorRole::Border => Self::Border,
            api::themes::ColorRole::Accent => Self::Accent,
            api::themes::ColorRole::AccentForeground => Self::AccentForeground,
            api::themes::ColorRole::FocusBorder => Self::FocusBorder,
            api::themes::ColorRole::Selection => Self::Selection,
            api::themes::ColorRole::Caret => Self::Caret,
            api::themes::ColorRole::Link => Self::Link,
            api::themes::ColorRole::PanelBackground => Self::PanelBackground,
            api::themes::ColorRole::PanelForeground => Self::PanelForeground,
            api::themes::ColorRole::TitleBarBackground => Self::TitleBarBackground,
            api::themes::ColorRole::StatusBarBackground => Self::StatusBarBackground,
            api::themes::ColorRole::TabBarBackground => Self::TabBarBackground,
            api::themes::ColorRole::TabActiveBackground => Self::TabActiveBackground,
            api::themes::ColorRole::TabActiveForeground => Self::TabActiveForeground,
            api::themes::ColorRole::RowHoverBackground => Self::RowHoverBackground,
            api::themes::ColorRole::RowSelectedBackground => Self::RowSelectedBackground,
            api::themes::ColorRole::PopupBackground => Self::PopupBackground,
            api::themes::ColorRole::PopupForeground => Self::PopupForeground,
            api::themes::ColorRole::InputBorder => Self::InputBorder,
            api::themes::ColorRole::Scrollbar => Self::Scrollbar,
            api::themes::ColorRole::Error => Self::Error,
            api::themes::ColorRole::Warning => Self::Warning,
            api::themes::ColorRole::Success => Self::Success,
            api::themes::ColorRole::Info => Self::Info,
            api::themes::ColorRole::MutedBackground => Self::MutedBackground,
            api::themes::ColorRole::VcsAdded => Self::VcsAdded,
            api::themes::ColorRole::VcsModified => Self::VcsModified,
            api::themes::ColorRole::VcsDeleted => Self::VcsDeleted,
            api::themes::ColorRole::VcsRenamed => Self::VcsRenamed,
            api::themes::ColorRole::VcsUntracked => Self::VcsUntracked,
            api::themes::ColorRole::VcsIgnored => Self::VcsIgnored,
            api::themes::ColorRole::VcsConflicted => Self::VcsConflicted,
            api::themes::ColorRole::Graph1 => Self::Graph1,
            api::themes::ColorRole::Graph2 => Self::Graph2,
            api::themes::ColorRole::Graph3 => Self::Graph3,
            api::themes::ColorRole::Graph4 => Self::Graph4,
            api::themes::ColorRole::Graph5 => Self::Graph5,
            api::themes::ColorRole::Graph6 => Self::Graph6,
            api::themes::ColorRole::Graph7 => Self::Graph7,
            api::themes::ColorRole::Graph8 => Self::Graph8,
            api::themes::ColorRole::TerminalForeground => Self::TerminalForeground,
            api::themes::ColorRole::TerminalBackground => Self::TerminalBackground,
            api::themes::ColorRole::TerminalCursor => Self::TerminalCursor,
            api::themes::ColorRole::TerminalSelection => Self::TerminalSelection,
            api::themes::ColorRole::AnsiBlack => Self::AnsiBlack,
            api::themes::ColorRole::AnsiRed => Self::AnsiRed,
            api::themes::ColorRole::AnsiGreen => Self::AnsiGreen,
            api::themes::ColorRole::AnsiYellow => Self::AnsiYellow,
            api::themes::ColorRole::AnsiBlue => Self::AnsiBlue,
            api::themes::ColorRole::AnsiMagenta => Self::AnsiMagenta,
            api::themes::ColorRole::AnsiCyan => Self::AnsiCyan,
            api::themes::ColorRole::AnsiWhite => Self::AnsiWhite,
            api::themes::ColorRole::AnsiBrightBlack => Self::AnsiBrightBlack,
            api::themes::ColorRole::AnsiBrightRed => Self::AnsiBrightRed,
            api::themes::ColorRole::AnsiBrightGreen => Self::AnsiBrightGreen,
            api::themes::ColorRole::AnsiBrightYellow => Self::AnsiBrightYellow,
            api::themes::ColorRole::AnsiBrightBlue => Self::AnsiBrightBlue,
            api::themes::ColorRole::AnsiBrightMagenta => Self::AnsiBrightMagenta,
            api::themes::ColorRole::AnsiBrightCyan => Self::AnsiBrightCyan,
            api::themes::ColorRole::AnsiBrightWhite => Self::AnsiBrightWhite,
        }
    }
}

impl crate::size::Size for wit::themes::ColorRole {
    fn size(&self) -> u64 {
        0
    }
}

impl From<wit::themes::ThemeColor> for api::themes::ThemeColor {
    fn from(value: wit::themes::ThemeColor) -> Self {
        Self {
            role: value.role.into(),
            color: value.color.into(),
        }
    }
}

impl From<api::themes::ThemeColor> for wit::themes::ThemeColor {
    fn from(value: api::themes::ThemeColor) -> Self {
        Self {
            role: value.role.into(),
            color: value.color.into(),
        }
    }
}

impl crate::size::Size for wit::themes::ThemeColor {
    fn size(&self) -> u64 {
        0u64.saturating_add(self.role.size())
            .saturating_add(self.color.size())
    }
}

impl From<wit::themes::Theme> for api::themes::Theme {
    fn from(value: wit::themes::Theme) -> Self {
        Self {
            id: value.id,
            name_key: value.name_key,
            appearance: value.appearance.into(),
            colors: value.colors.into_iter().map(|value| value.into()).collect(),
        }
    }
}

impl From<api::themes::Theme> for wit::themes::Theme {
    fn from(value: api::themes::Theme) -> Self {
        Self {
            id: value.id,
            name_key: value.name_key,
            appearance: value.appearance.into(),
            colors: value.colors.into_iter().map(|value| value.into()).collect(),
        }
    }
}

impl crate::size::Size for wit::themes::Theme {
    fn size(&self) -> u64 {
        0u64.saturating_add(self.id.size())
            .saturating_add(self.name_key.size())
            .saturating_add(self.appearance.size())
            .saturating_add(self.colors.size())
    }
}

impl From<wit::decorations::DecorationSource> for api::decorations::DecorationSource {
    fn from(value: wit::decorations::DecorationSource) -> Self {
        Self { id: value.id }
    }
}

impl From<api::decorations::DecorationSource> for wit::decorations::DecorationSource {
    fn from(value: api::decorations::DecorationSource) -> Self {
        Self { id: value.id }
    }
}

impl crate::size::Size for wit::decorations::DecorationSource {
    fn size(&self) -> u64 {
        0u64.saturating_add(self.id.size())
    }
}

impl From<wit::decorations::Underline> for api::decorations::Underline {
    fn from(value: wit::decorations::Underline) -> Self {
        Self {
            wavy: value.wavy,
            color: value.color.into(),
        }
    }
}

impl From<api::decorations::Underline> for wit::decorations::Underline {
    fn from(value: api::decorations::Underline) -> Self {
        Self {
            wavy: value.wavy,
            color: value.color.into(),
        }
    }
}

impl crate::size::Size for wit::decorations::Underline {
    fn size(&self) -> u64 {
        0u64.saturating_add(self.wavy.size())
            .saturating_add(self.color.size())
    }
}

impl From<wit::decorations::GutterIcon> for api::decorations::GutterIcon {
    fn from(value: wit::decorations::GutterIcon) -> Self {
        Self {
            icon: value.icon.into(),
            tooltip: value.tooltip.map(|value| value.into()),
            command: value.command.map(|value| value.into()),
        }
    }
}

impl From<api::decorations::GutterIcon> for wit::decorations::GutterIcon {
    fn from(value: api::decorations::GutterIcon) -> Self {
        Self {
            icon: value.icon.into(),
            tooltip: value.tooltip.map(|value| value.into()),
            command: value.command.map(|value| value.into()),
        }
    }
}

impl crate::size::Size for wit::decorations::GutterIcon {
    fn size(&self) -> u64 {
        0u64.saturating_add(self.icon.size())
            .saturating_add(self.tooltip.size())
            .saturating_add(self.command.size())
    }
}

impl From<wit::decorations::DecorationKind> for api::decorations::DecorationKind {
    fn from(value: wit::decorations::DecorationKind) -> Self {
        match value {
            wit::decorations::DecorationKind::Underline(value) => Self::Underline(value.into()),
            wit::decorations::DecorationKind::Strikethrough => Self::Strikethrough,
            wit::decorations::DecorationKind::Faded => Self::Faded,
            wit::decorations::DecorationKind::TextColor(value) => Self::TextColor(value.into()),
            wit::decorations::DecorationKind::Background(value) => Self::Background(value.into()),
            wit::decorations::DecorationKind::GutterIcon(value) => Self::GutterIcon(value.into()),
            wit::decorations::DecorationKind::Ruler(value) => Self::Ruler(value.into()),
        }
    }
}

impl From<api::decorations::DecorationKind> for wit::decorations::DecorationKind {
    fn from(value: api::decorations::DecorationKind) -> Self {
        match value {
            api::decorations::DecorationKind::Underline(value) => Self::Underline(value.into()),
            api::decorations::DecorationKind::Strikethrough => Self::Strikethrough,
            api::decorations::DecorationKind::Faded => Self::Faded,
            api::decorations::DecorationKind::TextColor(value) => Self::TextColor(value.into()),
            api::decorations::DecorationKind::Background(value) => Self::Background(value.into()),
            api::decorations::DecorationKind::GutterIcon(value) => Self::GutterIcon(value.into()),
            api::decorations::DecorationKind::Ruler(value) => Self::Ruler(value.into()),
        }
    }
}

impl crate::size::Size for wit::decorations::DecorationKind {
    fn size(&self) -> u64 {
        match self {
            Self::Underline(value) => value.size(),
            Self::Strikethrough => 0,
            Self::Faded => 0,
            Self::TextColor(value) => value.size(),
            Self::Background(value) => value.size(),
            Self::GutterIcon(value) => value.size(),
            Self::Ruler(value) => value.size(),
        }
    }
}

impl From<wit::decorations::Decoration> for api::decorations::Decoration {
    fn from(value: wit::decorations::Decoration) -> Self {
        Self {
            range: value.range.into(),
            kind: value.kind.into(),
        }
    }
}

impl From<api::decorations::Decoration> for wit::decorations::Decoration {
    fn from(value: api::decorations::Decoration) -> Self {
        Self {
            range: value.range.into(),
            kind: value.kind.into(),
        }
    }
}

impl crate::size::Size for wit::decorations::Decoration {
    fn size(&self) -> u64 {
        0u64.saturating_add(self.range.size())
            .saturating_add(self.kind.size())
    }
}

impl From<wit::plugins::PluginOrigin> for api::plugins::PluginOrigin {
    fn from(value: wit::plugins::PluginOrigin) -> Self {
        match value {
            wit::plugins::PluginOrigin::BuiltIn => Self::BuiltIn,
            wit::plugins::PluginOrigin::Global => Self::Global,
            wit::plugins::PluginOrigin::Project => Self::Project,
        }
    }
}

impl From<api::plugins::PluginOrigin> for wit::plugins::PluginOrigin {
    fn from(value: api::plugins::PluginOrigin) -> Self {
        match value {
            api::plugins::PluginOrigin::BuiltIn => Self::BuiltIn,
            api::plugins::PluginOrigin::Global => Self::Global,
            api::plugins::PluginOrigin::Project => Self::Project,
        }
    }
}

impl crate::size::Size for wit::plugins::PluginOrigin {
    fn size(&self) -> u64 {
        0
    }
}

impl From<wit::plugins::PluginState> for api::plugins::PluginState {
    fn from(value: wit::plugins::PluginState) -> Self {
        match value {
            wit::plugins::PluginState::Found => Self::Found,
            wit::plugins::PluginState::Sleeping => Self::Sleeping,
            wit::plugins::PluginState::WaitsForWindow => Self::WaitsForWindow,
            wit::plugins::PluginState::Running => Self::Running,
            wit::plugins::PluginState::WaitsForPermissions => Self::WaitsForPermissions,
            wit::plugins::PluginState::Failed(value) => Self::Failed(value.into()),
            wit::plugins::PluginState::Disabled => Self::Disabled,
            wit::plugins::PluginState::SafeMode => Self::SafeMode,
            wit::plugins::PluginState::UntrustedProject => Self::UntrustedProject,
        }
    }
}

impl From<api::plugins::PluginState> for wit::plugins::PluginState {
    fn from(value: api::plugins::PluginState) -> Self {
        match value {
            api::plugins::PluginState::Found => Self::Found,
            api::plugins::PluginState::Sleeping => Self::Sleeping,
            api::plugins::PluginState::WaitsForWindow => Self::WaitsForWindow,
            api::plugins::PluginState::Running => Self::Running,
            api::plugins::PluginState::WaitsForPermissions => Self::WaitsForPermissions,
            api::plugins::PluginState::Failed(value) => Self::Failed(value.into()),
            api::plugins::PluginState::Disabled => Self::Disabled,
            api::plugins::PluginState::SafeMode => Self::SafeMode,
            api::plugins::PluginState::UntrustedProject => Self::UntrustedProject,
        }
    }
}

impl crate::size::Size for wit::plugins::PluginState {
    fn size(&self) -> u64 {
        match self {
            Self::Found => 0,
            Self::Sleeping => 0,
            Self::WaitsForWindow => 0,
            Self::Running => 0,
            Self::WaitsForPermissions => 0,
            Self::Failed(value) => value.size(),
            Self::Disabled => 0,
            Self::SafeMode => 0,
            Self::UntrustedProject => 0,
        }
    }
}

impl From<wit::plugins::PluginAccount> for api::plugins::PluginAccount {
    fn from(value: wit::plugins::PluginAccount) -> Self {
        Self {
            calls: value.calls,
            errors: value.errors,
            total_microseconds: value.total_microseconds,
            worst_microseconds: value.worst_microseconds,
            memory_bytes: value.memory_bytes,
            reloads: value.reloads,
            last_error: value.last_error.map(|value| value.into()),
            code_microseconds: value.code_microseconds,
            busiest_code_microseconds: value.busiest_code_microseconds,
        }
    }
}

impl From<api::plugins::PluginAccount> for wit::plugins::PluginAccount {
    fn from(value: api::plugins::PluginAccount) -> Self {
        Self {
            calls: value.calls,
            errors: value.errors,
            total_microseconds: value.total_microseconds,
            worst_microseconds: value.worst_microseconds,
            memory_bytes: value.memory_bytes,
            reloads: value.reloads,
            last_error: value.last_error.map(|value| value.into()),
            code_microseconds: value.code_microseconds,
            busiest_code_microseconds: value.busiest_code_microseconds,
        }
    }
}

impl crate::size::Size for wit::plugins::PluginAccount {
    fn size(&self) -> u64 {
        0u64.saturating_add(self.calls.size())
            .saturating_add(self.errors.size())
            .saturating_add(self.total_microseconds.size())
            .saturating_add(self.worst_microseconds.size())
            .saturating_add(self.memory_bytes.size())
            .saturating_add(self.reloads.size())
            .saturating_add(self.last_error.size())
            .saturating_add(self.code_microseconds.size())
            .saturating_add(self.busiest_code_microseconds.size())
    }
}

impl From<wit::plugins::PortState> for api::plugins::PortState {
    fn from(value: wit::plugins::PortState) -> Self {
        match value {
            wit::plugins::PortState::None => Self::None,
            wit::plugins::PortState::Suggested => Self::Suggested,
            wit::plugins::PortState::Project => Self::Project,
            wit::plugins::PortState::Active => Self::Active,
            wit::plugins::PortState::Stale(value) => Self::Stale(value.into()),
            wit::plugins::PortState::FellBack(value) => Self::FellBack(value.into()),
        }
    }
}

impl From<api::plugins::PortState> for wit::plugins::PortState {
    fn from(value: api::plugins::PortState) -> Self {
        match value {
            api::plugins::PortState::None => Self::None,
            api::plugins::PortState::Suggested => Self::Suggested,
            api::plugins::PortState::Project => Self::Project,
            api::plugins::PortState::Active => Self::Active,
            api::plugins::PortState::Stale(value) => Self::Stale(value.into()),
            api::plugins::PortState::FellBack(value) => Self::FellBack(value.into()),
        }
    }
}

impl crate::size::Size for wit::plugins::PortState {
    fn size(&self) -> u64 {
        match self {
            Self::None => 0,
            Self::Suggested => 0,
            Self::Project => 0,
            Self::Active => 0,
            Self::Stale(value) => value.size(),
            Self::FellBack(value) => value.size(),
        }
    }
}

impl From<wit::plugins::PermissionLine> for api::plugins::PermissionLine {
    fn from(value: wit::plugins::PermissionLine) -> Self {
        Self {
            text: value.text,
            granted: value.granted,
            new: value.new,
            dangerous: value.dangerous,
        }
    }
}

impl From<api::plugins::PermissionLine> for wit::plugins::PermissionLine {
    fn from(value: api::plugins::PermissionLine) -> Self {
        Self {
            text: value.text,
            granted: value.granted,
            new: value.new,
            dangerous: value.dangerous,
        }
    }
}

impl crate::size::Size for wit::plugins::PermissionLine {
    fn size(&self) -> u64 {
        0u64.saturating_add(self.text.size())
            .saturating_add(self.granted.size())
            .saturating_add(self.new.size())
            .saturating_add(self.dangerous.size())
    }
}

impl From<wit::plugins::PluginSummary> for api::plugins::PluginSummary {
    fn from(value: wit::plugins::PluginSummary) -> Self {
        Self {
            id: value.id,
            name: value.name,
            author: value.author,
            version: value.version,
            origin: value.origin.into(),
            state: value.state.into(),
            frozen: value.frozen,
            draft_differs: value.draft_differs,
            folder: value.folder,
            owner: value.owner,
            problems: value
                .problems
                .into_iter()
                .map(|value| value.into())
                .collect(),
            permissions: value
                .permissions
                .into_iter()
                .map(|value| value.into())
                .collect(),
            asking: value.asking,
            account: value.account.into(),
            recording: value.recording,
            port: value.port.into(),
        }
    }
}

impl From<api::plugins::PluginSummary> for wit::plugins::PluginSummary {
    fn from(value: api::plugins::PluginSummary) -> Self {
        Self {
            id: value.id,
            name: value.name,
            author: value.author,
            version: value.version,
            origin: value.origin.into(),
            state: value.state.into(),
            frozen: value.frozen,
            draft_differs: value.draft_differs,
            folder: value.folder,
            owner: value.owner,
            problems: value
                .problems
                .into_iter()
                .map(|value| value.into())
                .collect(),
            permissions: value
                .permissions
                .into_iter()
                .map(|value| value.into())
                .collect(),
            asking: value.asking,
            account: value.account.into(),
            recording: value.recording,
            port: value.port.into(),
        }
    }
}

impl crate::size::Size for wit::plugins::PluginSummary {
    fn size(&self) -> u64 {
        0u64.saturating_add(self.id.size())
            .saturating_add(self.name.size())
            .saturating_add(self.author.size())
            .saturating_add(self.version.size())
            .saturating_add(self.origin.size())
            .saturating_add(self.state.size())
            .saturating_add(self.frozen.size())
            .saturating_add(self.draft_differs.size())
            .saturating_add(self.folder.size())
            .saturating_add(self.owner.size())
            .saturating_add(self.problems.size())
            .saturating_add(self.permissions.size())
            .saturating_add(self.asking.size())
            .saturating_add(self.account.size())
            .saturating_add(self.recording.size())
            .saturating_add(self.port.size())
    }
}

impl From<wit::plugins::ConsoleLevel> for api::plugins::ConsoleLevel {
    fn from(value: wit::plugins::ConsoleLevel) -> Self {
        match value {
            wit::plugins::ConsoleLevel::Debug => Self::Debug,
            wit::plugins::ConsoleLevel::Info => Self::Info,
            wit::plugins::ConsoleLevel::Warn => Self::Warn,
            wit::plugins::ConsoleLevel::Error => Self::Error,
        }
    }
}

impl From<api::plugins::ConsoleLevel> for wit::plugins::ConsoleLevel {
    fn from(value: api::plugins::ConsoleLevel) -> Self {
        match value {
            api::plugins::ConsoleLevel::Debug => Self::Debug,
            api::plugins::ConsoleLevel::Info => Self::Info,
            api::plugins::ConsoleLevel::Warn => Self::Warn,
            api::plugins::ConsoleLevel::Error => Self::Error,
        }
    }
}

impl crate::size::Size for wit::plugins::ConsoleLevel {
    fn size(&self) -> u64 {
        0
    }
}

impl From<wit::plugins::ConsoleEntry> for api::plugins::ConsoleEntry {
    fn from(value: wit::plugins::ConsoleEntry) -> Self {
        Self {
            level: value.level.into(),
            text: value.text,
        }
    }
}

impl From<api::plugins::ConsoleEntry> for wit::plugins::ConsoleEntry {
    fn from(value: api::plugins::ConsoleEntry) -> Self {
        Self {
            level: value.level.into(),
            text: value.text,
        }
    }
}

impl crate::size::Size for wit::plugins::ConsoleEntry {
    fn size(&self) -> u64 {
        0u64.saturating_add(self.level.size())
            .saturating_add(self.text.size())
    }
}

impl wit::text::Host for State {}

impl wit::errors::Host for State {}

impl wit::values::Host for State {}

impl wit::texts::Host for State {}

impl wit::documents::Host for State {
    fn open_documents(&mut self) -> wasmtime::Result<Vec<wit::documents::Document>> {
        let recorded = match self.record("documents.open-documents", Vec::new) {
            recording::Hook::Answer(given) => {
                let answer: Vec<api::documents::Document> = given.value();
                return Ok(answer.into_iter().map(|value| value.into()).collect());
            }
            hook => hook.begun(),
        };
        let answer = self.services.documents.open_documents();
        let answer = self.checks.documents_open_documents(answer);
        recording::answered(recorded, &answer);
        Ok(answer.into_iter().map(|value| value.into()).collect())
    }
    fn active(&mut self) -> wasmtime::Result<Option<wit::documents::ActiveEditor>> {
        let recorded = match self.record("documents.active", Vec::new) {
            recording::Hook::Answer(given) => {
                let answer: Option<api::documents::ActiveEditor> = given.value();
                return Ok(answer.map(|value| value.into()));
            }
            hook => hook.begun(),
        };
        let answer = self.services.documents.active();
        let answer = self.checks.documents_active(answer);
        recording::answered(recorded, &answer);
        Ok(answer.map(|value| value.into()))
    }
    fn language_of(&mut self, path: String) -> wasmtime::Result<String> {
        let path: String = path;
        let recorded = match self.record("documents.language-of", || vec![("path", path.to_json())])
        {
            recording::Hook::Answer(given) => {
                let answer: String = given.value();
                return Ok(answer);
            }
            hook => hook.begun(),
        };
        let answer = self.services.documents.language_of(path.clone());
        let answer = self.checks.documents_language_of(&path, answer);
        recording::answered(recorded, &answer);
        Ok(answer)
    }
    fn text(&mut self, path: String) -> wasmtime::Result<Option<wit::documents::DocumentText>> {
        let path: String = path;
        let recorded = match self.record("documents.text", || vec![("path", path.to_json())]) {
            recording::Hook::Answer(given) => {
                let answer: Option<api::documents::DocumentText> = given.value();
                return Ok(answer.map(|value| value.into()));
            }
            hook => hook.begun(),
        };
        let answer = self.services.documents.text(path.clone());
        let answer = self.checks.documents_text(&path, answer);
        recording::answered(recorded, &answer);
        Ok(answer.map(|value| value.into()))
    }
}

impl wit::documents::HostWithStore<State> for HasSelf<State> {
    fn read(
        accessor: &Accessor<State, Self>,
        path: String,
    ) -> impl Future<Output = wasmtime::Result<Result<String, wit::errors::ApiError>>> + Send {
        let path: String = path;
        let begun = accessor.with(|mut access| {
            let state = access.get();
            match state.record("documents.read", || vec![("path", path.to_json())]) {
                recording::Hook::Answer(given) => Err(given),
                hook => Ok((
                    state.services.documents.clone(),
                    state.checks.documents_read(&path),
                    hook.begun(),
                )),
            }
        });
        async move {
            let (service, check, recorded) = match begun {
                Err(given) => {
                    let answer = given.wait_result::<String>().await;
                    return Ok(answer.map_err(|value| value.into()));
                }
                Ok(begun) => begun,
            };
            if let Err(error) = check.await {
                recording::refused(recorded, &error);
                return Ok(Err(error.into()));
            }
            let answer = service.read(path).await;
            recording::answered(recorded, &answer);
            Ok(answer.map_err(|value| value.into()))
        }
    }
    fn apply(
        accessor: &Accessor<State, Self>,
        edits: Vec<wit::documents::DocumentEdits>,
    ) -> impl Future<Output = wasmtime::Result<Result<(), wit::errors::ApiError>>> + Send {
        let edits: Vec<api::documents::DocumentEdits> =
            edits.into_iter().map(|value| value.into()).collect();
        let begun = accessor.with(|mut access| {
            let state = access.get();
            match state.record("documents.apply", || vec![("edits", edits.to_json())]) {
                recording::Hook::Answer(given) => Err(given),
                hook => Ok((
                    state.services.documents.clone(),
                    state.checks.documents_apply(&edits),
                    hook.begun(),
                )),
            }
        });
        async move {
            let (service, check, recorded) = match begun {
                Err(given) => {
                    let answer = given.wait_result::<()>().await;
                    return Ok(answer.map_err(|value| value.into()));
                }
                Ok(begun) => begun,
            };
            if let Err(error) = check.await {
                recording::refused(recorded, &error);
                return Ok(Err(error.into()));
            }
            let answer = service.apply(edits).await;
            recording::answered(recorded, &answer);
            Ok(answer.map_err(|value| value.into()))
        }
    }
    fn save(
        accessor: &Accessor<State, Self>,
        paths: Vec<String>,
    ) -> impl Future<Output = wasmtime::Result<Result<(), wit::errors::ApiError>>> + Send {
        let paths: Vec<String> = paths;
        let begun = accessor.with(|mut access| {
            let state = access.get();
            match state.record("documents.save", || vec![("paths", paths.to_json())]) {
                recording::Hook::Answer(given) => Err(given),
                hook => Ok((
                    state.services.documents.clone(),
                    state.checks.documents_save(&paths),
                    hook.begun(),
                )),
            }
        });
        async move {
            let (service, check, recorded) = match begun {
                Err(given) => {
                    let answer = given.wait_result::<()>().await;
                    return Ok(answer.map_err(|value| value.into()));
                }
                Ok(begun) => begun,
            };
            if let Err(error) = check.await {
                recording::refused(recorded, &error);
                return Ok(Err(error.into()));
            }
            let answer = service.save(paths).await;
            recording::answered(recorded, &answer);
            Ok(answer.map_err(|value| value.into()))
        }
    }
}

impl wit::languages::Host for State {}

impl wit::diagnostics::Host for State {
    fn publish(
        &mut self,
        provider: String,
        path: String,
        version: Option<u32>,
        diagnostics: Vec<wit::diagnostics::Diagnostic>,
    ) -> wasmtime::Result<Result<(), wit::errors::ApiError>> {
        let provider: String = provider;
        let path: String = path;
        let version: Option<u32> = version;
        let diagnostics: Vec<api::diagnostics::Diagnostic> =
            diagnostics.into_iter().map(|value| value.into()).collect();
        let recorded = match self.record("diagnostics.publish", || {
            vec![
                ("provider", provider.to_json()),
                ("path", path.to_json()),
                ("version", version.to_json()),
                ("diagnostics", diagnostics.to_json()),
            ]
        }) {
            recording::Hook::Answer(given) => {
                let answer = given.result::<()>();
                return Ok(answer.map_err(|value| value.into()));
            }
            hook => hook.begun(),
        };
        if let Err(error) =
            self.checks
                .diagnostics_publish(&provider, &path, &version, &diagnostics)
        {
            recording::refused(recorded, &error);
            return Ok(Err(error.into()));
        }
        let answer = self
            .services
            .diagnostics
            .publish(provider, path, version, diagnostics);
        recording::answered(recorded, &answer);
        Ok(answer.map_err(|value| value.into()))
    }
}

impl wit::icons::Host for State {}

impl wit::commands::Host for State {
    fn execute(
        &mut self,
        command: String,
        args: Vec<wit::commands::Argument>,
    ) -> wasmtime::Result<Result<(), wit::errors::ApiError>> {
        let command: String = command;
        let args: Vec<api::commands::Argument> =
            args.into_iter().map(|value| value.into()).collect();
        let recorded = match self.record("commands.execute", || {
            vec![("command", command.to_json()), ("args", args.to_json())]
        }) {
            recording::Hook::Answer(given) => {
                let answer = given.result::<()>();
                return Ok(answer.map_err(|value| value.into()));
            }
            hook => hook.begun(),
        };
        if let Err(error) = self.checks.commands_execute(&command, &args) {
            recording::refused(recorded, &error);
            return Ok(Err(error.into()));
        }
        let answer = self.services.commands.execute(command, args);
        recording::answered(recorded, &answer);
        Ok(answer.map_err(|value| value.into()))
    }
}

impl wit::settings::Host for State {
    fn get(
        &mut self,
        key: String,
    ) -> wasmtime::Result<Result<wit::values::Value, wit::errors::ApiError>> {
        let key: String = key;
        let recorded = match self.record("settings.get", || vec![("key", key.to_json())]) {
            recording::Hook::Answer(given) => {
                let answer = given.result::<api::values::Value>();
                return Ok(answer
                    .map(|value| value.into())
                    .map_err(|value| value.into()));
            }
            hook => hook.begun(),
        };
        if let Err(error) = self.checks.settings_get(&key) {
            recording::refused(recorded, &error);
            return Ok(Err(error.into()));
        }
        let answer = self.services.settings.get(key);
        recording::answered(recorded, &answer);
        Ok(answer
            .map(|value| value.into())
            .map_err(|value| value.into()))
    }
}

impl wit::tool_windows::Host for State {
    fn refresh(
        &mut self,
        window: String,
        parent: Option<String>,
    ) -> wasmtime::Result<Result<(), wit::errors::ApiError>> {
        let window: String = window;
        let parent: Option<String> = parent;
        let recorded = match self.record("tool-windows.refresh", || {
            vec![("window", window.to_json()), ("parent", parent.to_json())]
        }) {
            recording::Hook::Answer(given) => {
                let answer = given.result::<()>();
                return Ok(answer.map_err(|value| value.into()));
            }
            hook => hook.begun(),
        };
        if let Err(error) = self.checks.tool_windows_refresh(&window, &parent) {
            recording::refused(recorded, &error);
            return Ok(Err(error.into()));
        }
        let answer = self.services.tool_windows.refresh(window, parent);
        recording::answered(recorded, &answer);
        Ok(answer.map_err(|value| value.into()))
    }
    fn show(
        &mut self,
        window: String,
        focus: bool,
    ) -> wasmtime::Result<Result<(), wit::errors::ApiError>> {
        let window: String = window;
        let focus: bool = focus;
        let recorded = match self.record("tool-windows.show", || {
            vec![("window", window.to_json()), ("focus", focus.to_json())]
        }) {
            recording::Hook::Answer(given) => {
                let answer = given.result::<()>();
                return Ok(answer.map_err(|value| value.into()));
            }
            hook => hook.begun(),
        };
        if let Err(error) = self.checks.tool_windows_show(&window, focus) {
            recording::refused(recorded, &error);
            return Ok(Err(error.into()));
        }
        let answer = self.services.tool_windows.show(window, focus);
        recording::answered(recorded, &answer);
        Ok(answer.map_err(|value| value.into()))
    }
    fn toggle(&mut self, window: String) -> wasmtime::Result<Result<(), wit::errors::ApiError>> {
        let window: String = window;
        let recorded =
            match self.record("tool-windows.toggle", || vec![("window", window.to_json())]) {
                recording::Hook::Answer(given) => {
                    let answer = given.result::<()>();
                    return Ok(answer.map_err(|value| value.into()));
                }
                hook => hook.begun(),
            };
        if let Err(error) = self.checks.tool_windows_toggle(&window) {
            recording::refused(recorded, &error);
            return Ok(Err(error.into()));
        }
        let answer = self.services.tool_windows.toggle(window);
        recording::answered(recorded, &answer);
        Ok(answer.map_err(|value| value.into()))
    }
    fn select(
        &mut self,
        window: String,
        node: String,
    ) -> wasmtime::Result<Result<(), wit::errors::ApiError>> {
        let window: String = window;
        let node: String = node;
        let recorded = match self.record("tool-windows.select", || {
            vec![("window", window.to_json()), ("node", node.to_json())]
        }) {
            recording::Hook::Answer(given) => {
                let answer = given.result::<()>();
                return Ok(answer.map_err(|value| value.into()));
            }
            hook => hook.begun(),
        };
        if let Err(error) = self.checks.tool_windows_select(&window, &node) {
            recording::refused(recorded, &error);
            return Ok(Err(error.into()));
        }
        let answer = self.services.tool_windows.select(window, node);
        recording::answered(recorded, &answer);
        Ok(answer.map_err(|value| value.into()))
    }
}

impl wit::project::Host for State {
    fn absolute_path(
        &mut self,
        path: String,
    ) -> wasmtime::Result<Result<String, wit::errors::ApiError>> {
        let path: String = path;
        let recorded = match self.record("project.absolute-path", || vec![("path", path.to_json())])
        {
            recording::Hook::Answer(given) => {
                let answer = given.result::<String>();
                return Ok(answer.map_err(|value| value.into()));
            }
            hook => hook.begun(),
        };
        if let Err(error) = self.checks.project_absolute_path(&path) {
            recording::refused(recorded, &error);
            return Ok(Err(error.into()));
        }
        let answer = self.services.project.absolute_path(path);
        recording::answered(recorded, &answer);
        Ok(answer.map_err(|value| value.into()))
    }
    fn is_trusted(&mut self) -> wasmtime::Result<bool> {
        let recorded = match self.record("project.is-trusted", Vec::new) {
            recording::Hook::Answer(given) => {
                let answer: bool = given.value();
                return Ok(answer);
            }
            hook => hook.begun(),
        };
        let answer = self.services.project.is_trusted();
        let answer = self.checks.project_is_trusted(answer);
        recording::answered(recorded, &answer);
        Ok(answer)
    }
}

impl wit::project::HostWithStore<State> for HasSelf<State> {
    fn root(
        accessor: &Accessor<State, Self>,
    ) -> impl Future<Output = wasmtime::Result<String>> + Send {
        let begun = accessor.with(|mut access| {
            let state = access.get();
            match state.record("project.root", Vec::new) {
                recording::Hook::Answer(given) => Err(given),
                hook => Ok((
                    state.services.project.clone(),
                    state.checks.clone(),
                    hook.begun(),
                )),
            }
        });
        async move {
            let (service, checks, recorded) = match begun {
                Err(given) => {
                    let answer: String = given.wait_value().await;
                    return Ok(answer);
                }
                Ok(begun) => begun,
            };
            let answer = service.root().await;
            let answer = checks.project_root(answer);
            recording::answered(recorded, &answer);
            Ok(answer)
        }
    }
    fn read_directory(
        accessor: &Accessor<State, Self>,
        path: String,
    ) -> impl Future<
        Output = wasmtime::Result<Result<Vec<wit::project::DirectoryEntry>, wit::errors::ApiError>>,
    > + Send {
        let path: String = path;
        let begun = accessor.with(|mut access| {
            let state = access.get();
            match state.record("project.read-directory", || vec![("path", path.to_json())]) {
                recording::Hook::Answer(given) => Err(given),
                hook => Ok((
                    state.services.project.clone(),
                    state.checks.project_read_directory(&path),
                    hook.begun(),
                )),
            }
        });
        async move {
            let (service, check, recorded) = match begun {
                Err(given) => {
                    let answer = given
                        .wait_result::<Vec<api::project::DirectoryEntry>>()
                        .await;
                    return Ok(answer
                        .map(|value| value.into_iter().map(|value| value.into()).collect())
                        .map_err(|value| value.into()));
                }
                Ok(begun) => begun,
            };
            if let Err(error) = check.await {
                recording::refused(recorded, &error);
                return Ok(Err(error.into()));
            }
            let answer = service.read_directory(path).await;
            recording::answered(recorded, &answer);
            Ok(answer
                .map(|value| value.into_iter().map(|value| value.into()).collect())
                .map_err(|value| value.into()))
        }
    }
    fn read_times(
        accessor: &Accessor<State, Self>,
        path: String,
    ) -> impl Future<
        Output = wasmtime::Result<Result<Vec<wit::project::EntryTime>, wit::errors::ApiError>>,
    > + Send {
        let path: String = path;
        let begun = accessor.with(|mut access| {
            let state = access.get();
            match state.record("project.read-times", || vec![("path", path.to_json())]) {
                recording::Hook::Answer(given) => Err(given),
                hook => Ok((
                    state.services.project.clone(),
                    state.checks.project_read_times(&path),
                    hook.begun(),
                )),
            }
        });
        async move {
            let (service, check, recorded) = match begun {
                Err(given) => {
                    let answer = given.wait_result::<Vec<api::project::EntryTime>>().await;
                    return Ok(answer
                        .map(|value| value.into_iter().map(|value| value.into()).collect())
                        .map_err(|value| value.into()));
                }
                Ok(begun) => begun,
            };
            if let Err(error) = check.await {
                recording::refused(recorded, &error);
                return Ok(Err(error.into()));
            }
            let answer = service.read_times(path).await;
            recording::answered(recorded, &answer);
            Ok(answer
                .map(|value| value.into_iter().map(|value| value.into()).collect())
                .map_err(|value| value.into()))
        }
    }
}

impl wit::search::Host for State {
    fn add(
        &mut self,
        run: u32,
        results: Vec<wit::search::SearchResult>,
    ) -> wasmtime::Result<Result<bool, wit::errors::ApiError>> {
        let run: u32 = run;
        let results: Vec<api::search::SearchResult> =
            results.into_iter().map(|value| value.into()).collect();
        let recorded = match self.record("search.add", || {
            vec![("run", run.to_json()), ("results", results.to_json())]
        }) {
            recording::Hook::Answer(given) => {
                let answer = given.result::<bool>();
                return Ok(answer.map_err(|value| value.into()));
            }
            hook => hook.begun(),
        };
        if let Err(error) = self.checks.search_add(run, &results) {
            recording::refused(recorded, &error);
            return Ok(Err(error.into()));
        }
        let answer = self.services.search.add(run, results);
        recording::answered(recorded, &answer);
        Ok(answer.map_err(|value| value.into()))
    }
}

impl wit::status_bar::Host for State {
    fn update(
        &mut self,
        item: String,
        status: Option<wit::status_bar::Status>,
    ) -> wasmtime::Result<Result<(), wit::errors::ApiError>> {
        let item: String = item;
        let status: Option<api::status_bar::Status> = status.map(|value| value.into());
        let recorded = match self.record("status-bar.update", || {
            vec![("item", item.to_json()), ("status", status.to_json())]
        }) {
            recording::Hook::Answer(given) => {
                let answer = given.result::<()>();
                return Ok(answer.map_err(|value| value.into()));
            }
            hook => hook.begun(),
        };
        if let Err(error) = self.checks.status_bar_update(&item, &status) {
            recording::refused(recorded, &error);
            return Ok(Err(error.into()));
        }
        let answer = self.services.status_bar.update(item, status);
        recording::answered(recorded, &answer);
        Ok(answer.map_err(|value| value.into()))
    }
    fn progress(
        &mut self,
        report: Option<wit::status_bar::ProgressReport>,
    ) -> wasmtime::Result<Result<(), wit::errors::ApiError>> {
        let report: Option<api::status_bar::ProgressReport> = report.map(|value| value.into());
        let recorded =
            match self.record("status-bar.progress", || vec![("report", report.to_json())]) {
                recording::Hook::Answer(given) => {
                    let answer = given.result::<()>();
                    return Ok(answer.map_err(|value| value.into()));
                }
                hook => hook.begun(),
            };
        if let Err(error) = self.checks.status_bar_progress(&report) {
            recording::refused(recorded, &error);
            return Ok(Err(error.into()));
        }
        let answer = self.services.status_bar.progress(report);
        recording::answered(recorded, &answer);
        Ok(answer.map_err(|value| value.into()))
    }
}

impl wit::notifications::Host for State {
    fn show(
        &mut self,
        notification: String,
        arguments: Vec<wit::texts::MessageArgument>,
    ) -> wasmtime::Result<Result<(), wit::errors::ApiError>> {
        let notification: String = notification;
        let arguments: Vec<api::texts::MessageArgument> =
            arguments.into_iter().map(|value| value.into()).collect();
        let recorded = match self.record("notifications.show", || {
            vec![
                ("notification", notification.to_json()),
                ("arguments", arguments.to_json()),
            ]
        }) {
            recording::Hook::Answer(given) => {
                let answer = given.result::<()>();
                return Ok(answer.map_err(|value| value.into()));
            }
            hook => hook.begun(),
        };
        if let Err(error) = self.checks.notifications_show(&notification, &arguments) {
            recording::refused(recorded, &error);
            return Ok(Err(error.into()));
        }
        let answer = self.services.notifications.show(notification, arguments);
        recording::answered(recorded, &answer);
        Ok(answer.map_err(|value| value.into()))
    }
    fn hide(
        &mut self,
        notification: String,
    ) -> wasmtime::Result<Result<(), wit::errors::ApiError>> {
        let notification: String = notification;
        let recorded = match self.record("notifications.hide", || {
            vec![("notification", notification.to_json())]
        }) {
            recording::Hook::Answer(given) => {
                let answer = given.result::<()>();
                return Ok(answer.map_err(|value| value.into()));
            }
            hook => hook.begun(),
        };
        if let Err(error) = self.checks.notifications_hide(&notification) {
            recording::refused(recorded, &error);
            return Ok(Err(error.into()));
        }
        let answer = self.services.notifications.hide(notification);
        recording::answered(recorded, &answer);
        Ok(answer.map_err(|value| value.into()))
    }
}

impl wit::background::Host for State {
    fn start(&mut self, task: String) -> wasmtime::Result<Result<(), wit::errors::ApiError>> {
        let task: String = task;
        let recorded = match self.record("background.start", || vec![("task", task.to_json())]) {
            recording::Hook::Answer(given) => {
                let answer = given.result::<()>();
                return Ok(answer.map_err(|value| value.into()));
            }
            hook => hook.begun(),
        };
        if let Err(error) = self.checks.background_start(&task) {
            recording::refused(recorded, &error);
            return Ok(Err(error.into()));
        }
        let answer = self.services.background.start(task);
        recording::answered(recorded, &answer);
        Ok(answer.map_err(|value| value.into()))
    }
    fn finish_before_leaving(
        &mut self,
        task: String,
        doing: Option<wit::texts::Message>,
    ) -> wasmtime::Result<Result<(), wit::errors::ApiError>> {
        let task: String = task;
        let doing: Option<api::texts::Message> = doing.map(|value| value.into());
        let recorded = match self.record("background.finish-before-leaving", || {
            vec![("task", task.to_json()), ("doing", doing.to_json())]
        }) {
            recording::Hook::Answer(given) => {
                let answer = given.result::<()>();
                return Ok(answer.map_err(|value| value.into()));
            }
            hook => hook.begun(),
        };
        if let Err(error) = self.checks.background_finish_before_leaving(&task, &doing) {
            recording::refused(recorded, &error);
            return Ok(Err(error.into()));
        }
        let answer = self.services.background.finish_before_leaving(task, doing);
        recording::answered(recorded, &answer);
        Ok(answer.map_err(|value| value.into()))
    }
    fn end_turn(&mut self, task: String) -> wasmtime::Result<Result<(), wit::errors::ApiError>> {
        let task: String = task;
        let recorded = match self.record("background.end-turn", || vec![("task", task.to_json())]) {
            recording::Hook::Answer(given) => {
                let answer = given.result::<()>();
                return Ok(answer.map_err(|value| value.into()));
            }
            hook => hook.begun(),
        };
        if let Err(error) = self.checks.background_end_turn(&task) {
            recording::refused(recorded, &error);
            return Ok(Err(error.into()));
        }
        let answer = self.services.background.end_turn(task);
        recording::answered(recorded, &answer);
        Ok(answer.map_err(|value| value.into()))
    }
    fn want_turn(&mut self, task: String) -> wasmtime::Result<Result<(), wit::errors::ApiError>> {
        let task: String = task;
        let recorded = match self.record("background.want-turn", || vec![("task", task.to_json())])
        {
            recording::Hook::Answer(given) => {
                let answer = given.result::<()>();
                return Ok(answer.map_err(|value| value.into()));
            }
            hook => hook.begun(),
        };
        if let Err(error) = self.checks.background_want_turn(&task) {
            recording::refused(recorded, &error);
            return Ok(Err(error.into()));
        }
        let answer = self.services.background.want_turn(task);
        recording::answered(recorded, &answer);
        Ok(answer.map_err(|value| value.into()))
    }
}

impl wit::background::HostWithStore<State> for HasSelf<State> {
    fn sleep(
        accessor: &Accessor<State, Self>,
        milliseconds: u32,
    ) -> impl Future<Output = wasmtime::Result<()>> + Send {
        let milliseconds: u32 = milliseconds;
        let begun = accessor.with(|mut access| {
            let state = access.get();
            match state.record("background.sleep", || {
                vec![("milliseconds", milliseconds.to_json())]
            }) {
                recording::Hook::Answer(given) => Err(given),
                hook => {
                    state.checks.background_sleep(milliseconds);
                    Ok((state.services.background.clone(), hook.begun()))
                }
            }
        });
        async move {
            let (service, recorded) = match begun {
                Err(given) => {
                    given.wait_value::<()>().await;
                    return Ok(());
                }
                Ok(begun) => begun,
            };
            service.sleep(milliseconds).await;
            recording::answered(recorded, &());
            Ok(())
        }
    }
    fn take_turn(
        accessor: &Accessor<State, Self>,
        task: String,
    ) -> impl Future<Output = wasmtime::Result<Result<(), wit::errors::ApiError>>> + Send {
        let task: String = task;
        let begun = accessor.with(|mut access| {
            let state = access.get();
            match state.record("background.take-turn", || vec![("task", task.to_json())]) {
                recording::Hook::Answer(given) => Err(given),
                hook => Ok((
                    state.services.background.clone(),
                    state.checks.background_take_turn(&task),
                    hook.begun(),
                )),
            }
        });
        async move {
            let (service, check, recorded) = match begun {
                Err(given) => {
                    let answer = given.wait_result::<()>().await;
                    return Ok(answer.map_err(|value| value.into()));
                }
                Ok(begun) => begun,
            };
            if let Err(error) = check.await {
                recording::refused(recorded, &error);
                return Ok(Err(error.into()));
            }
            let answer = service.take_turn(task).await;
            recording::answered(recorded, &answer);
            Ok(answer.map_err(|value| value.into()))
        }
    }
}

impl wit::processes::Host for State {
    fn write(
        &mut self,
        process: u32,
        data: Vec<u8>,
    ) -> wasmtime::Result<Result<(), wit::errors::ApiError>> {
        let process: u32 = process;
        let data: Vec<u8> = data;
        let recorded = match self.record("processes.write", || {
            vec![("process", process.to_json()), ("data", data.to_json())]
        }) {
            recording::Hook::Answer(given) => {
                let answer = given.result::<()>();
                return Ok(answer.map_err(|value| value.into()));
            }
            hook => hook.begun(),
        };
        if let Err(error) = self.checks.processes_write(process, &data) {
            recording::refused(recorded, &error);
            return Ok(Err(error.into()));
        }
        let answer = self.services.processes.write(process, data);
        recording::answered(recorded, &answer);
        Ok(answer.map_err(|value| value.into()))
    }
    fn close_input(&mut self, process: u32) -> wasmtime::Result<Result<(), wit::errors::ApiError>> {
        let process: u32 = process;
        let recorded = match self.record("processes.close-input", || {
            vec![("process", process.to_json())]
        }) {
            recording::Hook::Answer(given) => {
                let answer = given.result::<()>();
                return Ok(answer.map_err(|value| value.into()));
            }
            hook => hook.begun(),
        };
        if let Err(error) = self.checks.processes_close_input(process) {
            recording::refused(recorded, &error);
            return Ok(Err(error.into()));
        }
        let answer = self.services.processes.close_input(process);
        recording::answered(recorded, &answer);
        Ok(answer.map_err(|value| value.into()))
    }
    fn kill(&mut self, process: u32) -> wasmtime::Result<Result<(), wit::errors::ApiError>> {
        let process: u32 = process;
        let recorded = match self.record("processes.kill", || vec![("process", process.to_json())])
        {
            recording::Hook::Answer(given) => {
                let answer = given.result::<()>();
                return Ok(answer.map_err(|value| value.into()));
            }
            hook => hook.begun(),
        };
        if let Err(error) = self.checks.processes_kill(process) {
            recording::refused(recorded, &error);
            return Ok(Err(error.into()));
        }
        let answer = self.services.processes.kill(process);
        recording::answered(recorded, &answer);
        Ok(answer.map_err(|value| value.into()))
    }
    fn finish_before_leaving(
        &mut self,
        process: u32,
        doing: wit::texts::Message,
    ) -> wasmtime::Result<Result<(), wit::errors::ApiError>> {
        let process: u32 = process;
        let doing: api::texts::Message = doing.into();
        let recorded = match self.record("processes.finish-before-leaving", || {
            vec![("process", process.to_json()), ("doing", doing.to_json())]
        }) {
            recording::Hook::Answer(given) => {
                let answer = given.result::<()>();
                return Ok(answer.map_err(|value| value.into()));
            }
            hook => hook.begun(),
        };
        if let Err(error) = self.checks.processes_finish_before_leaving(process, &doing) {
            recording::refused(recorded, &error);
            return Ok(Err(error.into()));
        }
        let answer = self
            .services
            .processes
            .finish_before_leaving(process, doing);
        recording::answered(recorded, &answer);
        Ok(answer.map_err(|value| value.into()))
    }
    fn resize(
        &mut self,
        process: u32,
        size: wit::processes::TerminalSize,
    ) -> wasmtime::Result<Result<(), wit::errors::ApiError>> {
        let process: u32 = process;
        let size: api::processes::TerminalSize = size.into();
        let recorded = match self.record("processes.resize", || {
            vec![("process", process.to_json()), ("size", size.to_json())]
        }) {
            recording::Hook::Answer(given) => {
                let answer = given.result::<()>();
                return Ok(answer.map_err(|value| value.into()));
            }
            hook => hook.begun(),
        };
        if let Err(error) = self.checks.processes_resize(process, &size) {
            recording::refused(recorded, &error);
            return Ok(Err(error.into()));
        }
        let answer = self.services.processes.resize(process, size);
        recording::answered(recorded, &answer);
        Ok(answer.map_err(|value| value.into()))
    }
    fn foreground(
        &mut self,
        process: u32,
    ) -> wasmtime::Result<Result<Option<wit::processes::ForegroundGroup>, wit::errors::ApiError>>
    {
        let process: u32 = process;
        let recorded = match self.record("processes.foreground", || {
            vec![("process", process.to_json())]
        }) {
            recording::Hook::Answer(given) => {
                let answer = given.result::<Option<api::processes::ForegroundGroup>>();
                return Ok(answer
                    .map(|value| value.map(|value| value.into()))
                    .map_err(|value| value.into()));
            }
            hook => hook.begun(),
        };
        if let Err(error) = self.checks.processes_foreground(process) {
            recording::refused(recorded, &error);
            return Ok(Err(error.into()));
        }
        let answer = self.services.processes.foreground(process);
        recording::answered(recorded, &answer);
        Ok(answer
            .map(|value| value.map(|value| value.into()))
            .map_err(|value| value.into()))
    }
}

impl wit::processes::HostWithStore<State> for HasSelf<State> {
    fn start(
        accessor: &Accessor<State, Self>,
        process: String,
        command: wit::processes::ProcessCommand,
    ) -> impl Future<Output = wasmtime::Result<Result<u32, wit::errors::ApiError>>> + Send {
        let process: String = process;
        let command: api::processes::ProcessCommand = command.into();
        let begun = accessor.with(|mut access| {
            let state = access.get();
            match state.record("processes.start", || {
                vec![
                    ("process", process.to_json()),
                    ("command", command.to_json()),
                ]
            }) {
                recording::Hook::Answer(given) => Err(given),
                hook => Ok((
                    state.services.processes.clone(),
                    state.checks.processes_start(&process, &command),
                    hook.begun(),
                )),
            }
        });
        async move {
            let (service, check, recorded) = match begun {
                Err(given) => {
                    let answer = given.wait_result::<u32>().await;
                    return Ok(answer.map_err(|value| value.into()));
                }
                Ok(begun) => begun,
            };
            if let Err(error) = check.await {
                recording::refused(recorded, &error);
                return Ok(Err(error.into()));
            }
            let answer = service.start(process, command).await;
            recording::answered(recorded, &answer);
            Ok(answer.map_err(|value| value.into()))
        }
    }
    fn read(
        accessor: &Accessor<State, Self>,
        process: u32,
    ) -> impl Future<
        Output = wasmtime::Result<Result<wit::processes::ProcessOutput, wit::errors::ApiError>>,
    > + Send {
        let process: u32 = process;
        let begun = accessor.with(|mut access| {
            let state = access.get();
            match state.record("processes.read", || vec![("process", process.to_json())]) {
                recording::Hook::Answer(given) => Err(given),
                hook => Ok((
                    state.services.processes.clone(),
                    state.checks.processes_read(process),
                    hook.begun(),
                )),
            }
        });
        async move {
            let (service, check, recorded) = match begun {
                Err(given) => {
                    let answer = given.wait_result::<api::processes::ProcessOutput>().await;
                    return Ok(answer
                        .map(|value| value.into())
                        .map_err(|value| value.into()));
                }
                Ok(begun) => begun,
            };
            if let Err(error) = check.await {
                recording::refused(recorded, &error);
                return Ok(Err(error.into()));
            }
            let answer = service.read(process).await;
            recording::answered(recorded, &answer);
            Ok(answer
                .map(|value| value.into())
                .map_err(|value| value.into()))
        }
    }
}

impl wit::downloads::Host for State {}

impl wit::downloads::HostWithStore<State> for HasSelf<State> {
    fn fetch(
        accessor: &Accessor<State, Self>,
        download: String,
    ) -> impl Future<Output = wasmtime::Result<Result<String, wit::errors::ApiError>>> + Send {
        let download: String = download;
        let begun = accessor.with(|mut access| {
            let state = access.get();
            match state.record("downloads.fetch", || vec![("download", download.to_json())]) {
                recording::Hook::Answer(given) => Err(given),
                hook => Ok((
                    state.services.downloads.clone(),
                    state.checks.downloads_fetch(&download),
                    hook.begun(),
                )),
            }
        });
        async move {
            let (service, check, recorded) = match begun {
                Err(given) => {
                    let answer = given.wait_result::<String>().await;
                    return Ok(answer.map_err(|value| value.into()));
                }
                Ok(begun) => begun,
            };
            if let Err(error) = check.await {
                recording::refused(recorded, &error);
                return Ok(Err(error.into()));
            }
            let answer = service.fetch(download).await;
            recording::answered(recorded, &answer);
            Ok(answer.map_err(|value| value.into()))
        }
    }
    fn find(
        accessor: &Accessor<State, Self>,
        download: String,
    ) -> impl Future<Output = wasmtime::Result<Result<Option<String>, wit::errors::ApiError>>> + Send
    {
        let download: String = download;
        let begun = accessor.with(|mut access| {
            let state = access.get();
            match state.record("downloads.find", || vec![("download", download.to_json())]) {
                recording::Hook::Answer(given) => Err(given),
                hook => Ok((
                    state.services.downloads.clone(),
                    state.checks.downloads_find(&download),
                    hook.begun(),
                )),
            }
        });
        async move {
            let (service, check, recorded) = match begun {
                Err(given) => {
                    let answer = given.wait_result::<Option<String>>().await;
                    return Ok(answer.map_err(|value| value.into()));
                }
                Ok(begun) => begun,
            };
            if let Err(error) = check.await {
                recording::refused(recorded, &error);
                return Ok(Err(error.into()));
            }
            let answer = service.find(download).await;
            recording::answered(recorded, &answer);
            Ok(answer.map_err(|value| value.into()))
        }
    }
}

impl wit::native_views::Host for State {
    fn open(
        &mut self,
        view: String,
        key: String,
        focus: bool,
    ) -> wasmtime::Result<Result<(), wit::errors::ApiError>> {
        let view: String = view;
        let key: String = key;
        let focus: bool = focus;
        let recorded = match self.record("native-views.open", || {
            vec![
                ("view", view.to_json()),
                ("key", key.to_json()),
                ("focus", focus.to_json()),
            ]
        }) {
            recording::Hook::Answer(given) => {
                let answer = given.result::<()>();
                return Ok(answer.map_err(|value| value.into()));
            }
            hook => hook.begun(),
        };
        if let Err(error) = self.checks.native_views_open(&view, &key, focus) {
            recording::refused(recorded, &error);
            return Ok(Err(error.into()));
        }
        let answer = self.services.native_views.open(view, key, focus);
        recording::answered(recorded, &answer);
        Ok(answer.map_err(|value| value.into()))
    }
    fn close(
        &mut self,
        view: String,
        key: String,
    ) -> wasmtime::Result<Result<(), wit::errors::ApiError>> {
        let view: String = view;
        let key: String = key;
        let recorded = match self.record("native-views.close", || {
            vec![("view", view.to_json()), ("key", key.to_json())]
        }) {
            recording::Hook::Answer(given) => {
                let answer = given.result::<()>();
                return Ok(answer.map_err(|value| value.into()));
            }
            hook => hook.begun(),
        };
        if let Err(error) = self.checks.native_views_close(&view, &key) {
            recording::refused(recorded, &error);
            return Ok(Err(error.into()));
        }
        let answer = self.services.native_views.close(view, key);
        recording::answered(recorded, &answer);
        Ok(answer.map_err(|value| value.into()))
    }
}

impl wit::vcs::Host for State {
    fn set_statuses(
        &mut self,
        provider: String,
        statuses: Vec<wit::vcs::FileStatus>,
    ) -> wasmtime::Result<Result<(), wit::errors::ApiError>> {
        let provider: String = provider;
        let statuses: Vec<api::vcs::FileStatus> =
            statuses.into_iter().map(|value| value.into()).collect();
        let recorded = match self.record("vcs.set-statuses", || {
            vec![
                ("provider", provider.to_json()),
                ("statuses", statuses.to_json()),
            ]
        }) {
            recording::Hook::Answer(given) => {
                let answer = given.result::<()>();
                return Ok(answer.map_err(|value| value.into()));
            }
            hook => hook.begun(),
        };
        if let Err(error) = self.checks.vcs_set_statuses(&provider, &statuses) {
            recording::refused(recorded, &error);
            return Ok(Err(error.into()));
        }
        let answer = self.services.vcs.set_statuses(provider, statuses);
        recording::answered(recorded, &answer);
        Ok(answer.map_err(|value| value.into()))
    }
    fn bases_changed(
        &mut self,
        provider: String,
        paths: Option<Vec<String>>,
    ) -> wasmtime::Result<Result<(), wit::errors::ApiError>> {
        let provider: String = provider;
        let paths: Option<Vec<String>> = paths;
        let recorded = match self.record("vcs.bases-changed", || {
            vec![("provider", provider.to_json()), ("paths", paths.to_json())]
        }) {
            recording::Hook::Answer(given) => {
                let answer = given.result::<()>();
                return Ok(answer.map_err(|value| value.into()));
            }
            hook => hook.begun(),
        };
        if let Err(error) = self.checks.vcs_bases_changed(&provider, &paths) {
            recording::refused(recorded, &error);
            return Ok(Err(error.into()));
        }
        let answer = self.services.vcs.bases_changed(provider, paths);
        recording::answered(recorded, &answer);
        Ok(answer.map_err(|value| value.into()))
    }
    fn watch(
        &mut self,
        provider: String,
        directories: Vec<String>,
    ) -> wasmtime::Result<Result<(), wit::errors::ApiError>> {
        let provider: String = provider;
        let directories: Vec<String> = directories;
        let recorded = match self.record("vcs.watch", || {
            vec![
                ("provider", provider.to_json()),
                ("directories", directories.to_json()),
            ]
        }) {
            recording::Hook::Answer(given) => {
                let answer = given.result::<()>();
                return Ok(answer.map_err(|value| value.into()));
            }
            hook => hook.begun(),
        };
        if let Err(error) = self.checks.vcs_watch(&provider, &directories) {
            recording::refused(recorded, &error);
            return Ok(Err(error.into()));
        }
        let answer = self.services.vcs.watch(provider, directories);
        recording::answered(recorded, &answer);
        Ok(answer.map_err(|value| value.into()))
    }
}

impl wit::pick_lists::Host for State {
    fn show(
        &mut self,
        list: String,
        context: Option<String>,
        anchor: wit::pick_lists::PickAnchor,
    ) -> wasmtime::Result<Result<(), wit::errors::ApiError>> {
        let list: String = list;
        let context: Option<String> = context;
        let anchor: api::pick_lists::PickAnchor = anchor.into();
        let recorded = match self.record("pick-lists.show", || {
            vec![
                ("list", list.to_json()),
                ("context", context.to_json()),
                ("anchor", anchor.to_json()),
            ]
        }) {
            recording::Hook::Answer(given) => {
                let answer = given.result::<()>();
                return Ok(answer.map_err(|value| value.into()));
            }
            hook => hook.begun(),
        };
        if let Err(error) = self.checks.pick_lists_show(&list, &context, &anchor) {
            recording::refused(recorded, &error);
            return Ok(Err(error.into()));
        }
        let answer = self.services.pick_lists.show(list, context, anchor);
        recording::answered(recorded, &answer);
        Ok(answer.map_err(|value| value.into()))
    }
}

impl wit::dialogs::Host for State {
    fn ask_text(
        &mut self,
        prompt: String,
        initial: String,
        error: Option<wit::texts::Message>,
        arguments: Vec<wit::commands::Argument>,
    ) -> wasmtime::Result<Result<(), wit::errors::ApiError>> {
        let prompt: String = prompt;
        let initial: String = initial;
        let error: Option<api::texts::Message> = error.map(|value| value.into());
        let arguments: Vec<api::commands::Argument> =
            arguments.into_iter().map(|value| value.into()).collect();
        let recorded = match self.record("dialogs.ask-text", || {
            vec![
                ("prompt", prompt.to_json()),
                ("initial", initial.to_json()),
                ("error", error.to_json()),
                ("arguments", arguments.to_json()),
            ]
        }) {
            recording::Hook::Answer(given) => {
                let answer = given.result::<()>();
                return Ok(answer.map_err(|value| value.into()));
            }
            hook => hook.begun(),
        };
        if let Err(error) = self
            .checks
            .dialogs_ask_text(&prompt, &initial, &error, &arguments)
        {
            recording::refused(recorded, &error);
            return Ok(Err(error.into()));
        }
        let answer = self
            .services
            .dialogs
            .ask_text(prompt, initial, error, arguments);
        recording::answered(recorded, &answer);
        Ok(answer.map_err(|value| value.into()))
    }
    fn confirm(
        &mut self,
        confirmation: String,
        texts: Vec<wit::texts::MessageArgument>,
        arguments: Vec<wit::commands::Argument>,
    ) -> wasmtime::Result<Result<(), wit::errors::ApiError>> {
        let confirmation: String = confirmation;
        let texts: Vec<api::texts::MessageArgument> =
            texts.into_iter().map(|value| value.into()).collect();
        let arguments: Vec<api::commands::Argument> =
            arguments.into_iter().map(|value| value.into()).collect();
        let recorded = match self.record("dialogs.confirm", || {
            vec![
                ("confirmation", confirmation.to_json()),
                ("texts", texts.to_json()),
                ("arguments", arguments.to_json()),
            ]
        }) {
            recording::Hook::Answer(given) => {
                let answer = given.result::<()>();
                return Ok(answer.map_err(|value| value.into()));
            }
            hook => hook.begun(),
        };
        if let Err(error) = self
            .checks
            .dialogs_confirm(&confirmation, &texts, &arguments)
        {
            recording::refused(recorded, &error);
            return Ok(Err(error.into()));
        }
        let answer = self
            .services
            .dialogs
            .confirm(confirmation, texts, arguments);
        recording::answered(recorded, &answer);
        Ok(answer.map_err(|value| value.into()))
    }
}

impl wit::terminals::Host for State {
    fn stop(&mut self, run: u32) -> wasmtime::Result<Result<(), wit::errors::ApiError>> {
        let run: u32 = run;
        let recorded = match self.record("terminals.stop", || vec![("run", run.to_json())]) {
            recording::Hook::Answer(given) => {
                let answer = given.result::<()>();
                return Ok(answer.map_err(|value| value.into()));
            }
            hook => hook.begun(),
        };
        if let Err(error) = self.checks.terminals_stop(run) {
            recording::refused(recorded, &error);
            return Ok(Err(error.into()));
        }
        let answer = self.services.terminals.stop(run);
        recording::answered(recorded, &answer);
        Ok(answer.map_err(|value| value.into()))
    }
    fn ended(
        &mut self,
        provider: String,
        run: u32,
        code: Option<i32>,
    ) -> wasmtime::Result<Result<(), wit::errors::ApiError>> {
        let provider: String = provider;
        let run: u32 = run;
        let code: Option<i32> = code;
        let recorded = match self.record("terminals.ended", || {
            vec![
                ("provider", provider.to_json()),
                ("run", run.to_json()),
                ("code", code.to_json()),
            ]
        }) {
            recording::Hook::Answer(given) => {
                let answer = given.result::<()>();
                return Ok(answer.map_err(|value| value.into()));
            }
            hook => hook.begun(),
        };
        if let Err(error) = self.checks.terminals_ended(&provider, run, &code) {
            recording::refused(recorded, &error);
            return Ok(Err(error.into()));
        }
        let answer = self.services.terminals.ended(provider, run, code);
        recording::answered(recorded, &answer);
        Ok(answer.map_err(|value| value.into()))
    }
}

impl wit::terminals::HostWithStore<State> for HasSelf<State> {
    fn run(
        accessor: &Accessor<State, Self>,
        title: String,
        command: wit::processes::ProcessCommand,
    ) -> impl Future<Output = wasmtime::Result<Result<u32, wit::errors::ApiError>>> + Send {
        let title: String = title;
        let command: api::processes::ProcessCommand = command.into();
        let begun = accessor.with(|mut access| {
            let state = access.get();
            match state.record("terminals.run", || {
                vec![("title", title.to_json()), ("command", command.to_json())]
            }) {
                recording::Hook::Answer(given) => Err(given),
                hook => Ok((
                    state.services.terminals.clone(),
                    state.checks.terminals_run(&title, &command),
                    hook.begun(),
                )),
            }
        });
        async move {
            let (service, check, recorded) = match begun {
                Err(given) => {
                    let answer = given.wait_result::<u32>().await;
                    return Ok(answer.map_err(|value| value.into()));
                }
                Ok(begun) => begun,
            };
            if let Err(error) = check.await {
                recording::refused(recorded, &error);
                return Ok(Err(error.into()));
            }
            let answer = service.run(title, command).await;
            recording::answered(recorded, &answer);
            Ok(answer.map_err(|value| value.into()))
        }
    }
    fn wait(
        accessor: &Accessor<State, Self>,
        run: u32,
    ) -> impl Future<Output = wasmtime::Result<Result<Option<i32>, wit::errors::ApiError>>> + Send
    {
        let run: u32 = run;
        let begun = accessor.with(|mut access| {
            let state = access.get();
            match state.record("terminals.wait", || vec![("run", run.to_json())]) {
                recording::Hook::Answer(given) => Err(given),
                hook => Ok((
                    state.services.terminals.clone(),
                    state.checks.terminals_wait(run),
                    hook.begun(),
                )),
            }
        });
        async move {
            let (service, check, recorded) = match begun {
                Err(given) => {
                    let answer = given.wait_result::<Option<i32>>().await;
                    return Ok(answer.map_err(|value| value.into()));
                }
                Ok(begun) => begun,
            };
            if let Err(error) = check.await {
                recording::refused(recorded, &error);
                return Ok(Err(error.into()));
            }
            let answer = service.wait(run).await;
            recording::answered(recorded, &answer);
            Ok(answer.map_err(|value| value.into()))
        }
    }
}

impl wit::system::Host for State {}

impl wit::system::HostWithStore<State> for HasSelf<State> {
    fn open_url(
        accessor: &Accessor<State, Self>,
        url: String,
    ) -> impl Future<Output = wasmtime::Result<Result<(), wit::errors::ApiError>>> + Send {
        let url: String = url;
        let begun = accessor.with(|mut access| {
            let state = access.get();
            match state.record("system.open-url", || vec![("url", url.to_json())]) {
                recording::Hook::Answer(given) => Err(given),
                hook => Ok((
                    state.services.system.clone(),
                    state.checks.system_open_url(&url),
                    hook.begun(),
                )),
            }
        });
        async move {
            let (service, check, recorded) = match begun {
                Err(given) => {
                    let answer = given.wait_result::<()>().await;
                    return Ok(answer.map_err(|value| value.into()));
                }
                Ok(begun) => begun,
            };
            if let Err(error) = check.await {
                recording::refused(recorded, &error);
                return Ok(Err(error.into()));
            }
            let answer = service.open_url(url).await;
            recording::answered(recorded, &answer);
            Ok(answer.map_err(|value| value.into()))
        }
    }
}

impl wit::storage::Host for State {
    fn get(
        &mut self,
        store: wit::storage::Store,
        key: String,
    ) -> wasmtime::Result<Result<Option<String>, wit::errors::ApiError>> {
        let store: api::storage::Store = store.into();
        let key: String = key;
        let recorded = match self.record("storage.get", || {
            vec![("store", store.to_json()), ("key", key.to_json())]
        }) {
            recording::Hook::Answer(given) => {
                let answer = given.result::<Option<String>>();
                return Ok(answer.map_err(|value| value.into()));
            }
            hook => hook.begun(),
        };
        if let Err(error) = self.checks.storage_get(&store, &key) {
            recording::refused(recorded, &error);
            return Ok(Err(error.into()));
        }
        let answer = self.services.storage.get(store, key);
        recording::answered(recorded, &answer);
        Ok(answer.map_err(|value| value.into()))
    }
    fn keys(
        &mut self,
        store: wit::storage::Store,
        prefix: String,
    ) -> wasmtime::Result<Result<Vec<String>, wit::errors::ApiError>> {
        let store: api::storage::Store = store.into();
        let prefix: String = prefix;
        let recorded = match self.record("storage.keys", || {
            vec![("store", store.to_json()), ("prefix", prefix.to_json())]
        }) {
            recording::Hook::Answer(given) => {
                let answer = given.result::<Vec<String>>();
                return Ok(answer.map_err(|value| value.into()));
            }
            hook => hook.begun(),
        };
        if let Err(error) = self.checks.storage_keys(&store, &prefix) {
            recording::refused(recorded, &error);
            return Ok(Err(error.into()));
        }
        let answer = self.services.storage.keys(store, prefix);
        recording::answered(recorded, &answer);
        Ok(answer.map_err(|value| value.into()))
    }
    fn set(
        &mut self,
        store: wit::storage::Store,
        key: String,
        value: Option<String>,
    ) -> wasmtime::Result<Result<(), wit::errors::ApiError>> {
        let store: api::storage::Store = store.into();
        let key: String = key;
        let value: Option<String> = value;
        let recorded = match self.record("storage.set", || {
            vec![
                ("store", store.to_json()),
                ("key", key.to_json()),
                ("value", value.to_json()),
            ]
        }) {
            recording::Hook::Answer(given) => {
                let answer = given.result::<()>();
                return Ok(answer.map_err(|value| value.into()));
            }
            hook => hook.begun(),
        };
        if let Err(error) = self.checks.storage_set(&store, &key, &value) {
            recording::refused(recorded, &error);
            return Ok(Err(error.into()));
        }
        let answer = self.services.storage.set(store, key, value);
        recording::answered(recorded, &answer);
        Ok(answer.map_err(|value| value.into()))
    }
}

impl wit::storage::HostWithStore<State> for HasSelf<State> {
    fn flush(
        accessor: &Accessor<State, Self>,
        store: wit::storage::Store,
    ) -> impl Future<Output = wasmtime::Result<Result<(), wit::errors::ApiError>>> + Send {
        let store: api::storage::Store = store.into();
        let begun = accessor.with(|mut access| {
            let state = access.get();
            match state.record("storage.flush", || vec![("store", store.to_json())]) {
                recording::Hook::Answer(given) => Err(given),
                hook => Ok((
                    state.services.storage.clone(),
                    state.checks.storage_flush(&store),
                    hook.begun(),
                )),
            }
        });
        async move {
            let (service, check, recorded) = match begun {
                Err(given) => {
                    let answer = given.wait_result::<()>().await;
                    return Ok(answer.map_err(|value| value.into()));
                }
                Ok(begun) => begun,
            };
            if let Err(error) = check.await {
                recording::refused(recorded, &error);
                return Ok(Err(error.into()));
            }
            let answer = service.flush(store).await;
            recording::answered(recorded, &answer);
            Ok(answer.map_err(|value| value.into()))
        }
    }
}

impl wit::clipboard::Host for State {}

impl wit::clipboard::HostWithStore<State> for HasSelf<State> {
    fn read_text(
        accessor: &Accessor<State, Self>,
    ) -> impl Future<Output = wasmtime::Result<Result<Option<String>, wit::errors::ApiError>>> + Send
    {
        let begun = accessor.with(|mut access| {
            let state = access.get();
            match state.record("clipboard.read-text", Vec::new) {
                recording::Hook::Answer(given) => Err(given),
                hook => Ok((
                    state.services.clipboard.clone(),
                    state.checks.clipboard_read_text(),
                    hook.begun(),
                )),
            }
        });
        async move {
            let (service, check, recorded) = match begun {
                Err(given) => {
                    let answer = given.wait_result::<Option<String>>().await;
                    return Ok(answer.map_err(|value| value.into()));
                }
                Ok(begun) => begun,
            };
            if let Err(error) = check.await {
                recording::refused(recorded, &error);
                return Ok(Err(error.into()));
            }
            let answer = service.read_text().await;
            recording::answered(recorded, &answer);
            Ok(answer.map_err(|value| value.into()))
        }
    }
    fn write_text(
        accessor: &Accessor<State, Self>,
        text: String,
    ) -> impl Future<Output = wasmtime::Result<Result<(), wit::errors::ApiError>>> + Send {
        let text: String = text;
        let begun = accessor.with(|mut access| {
            let state = access.get();
            match state.record("clipboard.write-text", || vec![("text", text.to_json())]) {
                recording::Hook::Answer(given) => Err(given),
                hook => Ok((
                    state.services.clipboard.clone(),
                    state.checks.clipboard_write_text(&text),
                    hook.begun(),
                )),
            }
        });
        async move {
            let (service, check, recorded) = match begun {
                Err(given) => {
                    let answer = given.wait_result::<()>().await;
                    return Ok(answer.map_err(|value| value.into()));
                }
                Ok(begun) => begun,
            };
            if let Err(error) = check.await {
                recording::refused(recorded, &error);
                return Ok(Err(error.into()));
            }
            let answer = service.write_text(text).await;
            recording::answered(recorded, &answer);
            Ok(answer.map_err(|value| value.into()))
        }
    }
}

impl wit::secrets::Host for State {}

impl wit::secrets::HostWithStore<State> for HasSelf<State> {
    fn get(
        accessor: &Accessor<State, Self>,
        name: String,
    ) -> impl Future<Output = wasmtime::Result<Result<Option<String>, wit::errors::ApiError>>> + Send
    {
        let name: String = name;
        let begun = accessor.with(|mut access| {
            let state = access.get();
            match state.record("secrets.get", || vec![("name", name.to_json())]) {
                recording::Hook::Answer(given) => Err(given),
                hook => Ok((
                    state.services.secrets.clone(),
                    state.checks.secrets_get(&name),
                    hook.begun(),
                )),
            }
        });
        async move {
            let (service, check, recorded) = match begun {
                Err(given) => {
                    let answer = given.wait_result::<Option<String>>().await;
                    return Ok(answer.map_err(|value| value.into()));
                }
                Ok(begun) => begun,
            };
            if let Err(error) = check.await {
                recording::refused(recorded, &error);
                return Ok(Err(error.into()));
            }
            let answer = service.get(name).await;
            recording::answered(recorded, &answer);
            Ok(answer.map_err(|value| value.into()))
        }
    }
    fn set(
        accessor: &Accessor<State, Self>,
        name: String,
        value: String,
    ) -> impl Future<Output = wasmtime::Result<Result<(), wit::errors::ApiError>>> + Send {
        let name: String = name;
        let value: String = value;
        let begun = accessor.with(|mut access| {
            let state = access.get();
            match state.record("secrets.set", || {
                vec![("name", name.to_json()), ("value", value.to_json())]
            }) {
                recording::Hook::Answer(given) => Err(given),
                hook => Ok((
                    state.services.secrets.clone(),
                    state.checks.secrets_set(&name, &value),
                    hook.begun(),
                )),
            }
        });
        async move {
            let (service, check, recorded) = match begun {
                Err(given) => {
                    let answer = given.wait_result::<()>().await;
                    return Ok(answer.map_err(|value| value.into()));
                }
                Ok(begun) => begun,
            };
            if let Err(error) = check.await {
                recording::refused(recorded, &error);
                return Ok(Err(error.into()));
            }
            let answer = service.set(name, value).await;
            recording::answered(recorded, &answer);
            Ok(answer.map_err(|value| value.into()))
        }
    }
    fn delete(
        accessor: &Accessor<State, Self>,
        name: String,
    ) -> impl Future<Output = wasmtime::Result<Result<(), wit::errors::ApiError>>> + Send {
        let name: String = name;
        let begun = accessor.with(|mut access| {
            let state = access.get();
            match state.record("secrets.delete", || vec![("name", name.to_json())]) {
                recording::Hook::Answer(given) => Err(given),
                hook => Ok((
                    state.services.secrets.clone(),
                    state.checks.secrets_delete(&name),
                    hook.begun(),
                )),
            }
        });
        async move {
            let (service, check, recorded) = match begun {
                Err(given) => {
                    let answer = given.wait_result::<()>().await;
                    return Ok(answer.map_err(|value| value.into()));
                }
                Ok(begun) => begun,
            };
            if let Err(error) = check.await {
                recording::refused(recorded, &error);
                return Ok(Err(error.into()));
            }
            let answer = service.delete(name).await;
            recording::answered(recorded, &answer);
            Ok(answer.map_err(|value| value.into()))
        }
    }
}

impl wit::leaving::Host for State {
    fn mark(
        &mut self,
        doing: Option<wit::texts::Message>,
    ) -> wasmtime::Result<Result<(), wit::errors::ApiError>> {
        let doing: Option<api::texts::Message> = doing.map(|value| value.into());
        let recorded = match self.record("leaving.mark", || vec![("doing", doing.to_json())]) {
            recording::Hook::Answer(given) => {
                let answer = given.result::<()>();
                return Ok(answer.map_err(|value| value.into()));
            }
            hook => hook.begun(),
        };
        if let Err(error) = self.checks.leaving_mark(&doing) {
            recording::refused(recorded, &error);
            return Ok(Err(error.into()));
        }
        let answer = self.services.leaving.mark(doing);
        recording::answered(recorded, &answer);
        Ok(answer.map_err(|value| value.into()))
    }
}

impl wit::themes::Host for State {}

impl wit::decorations::Host for State {
    fn set(
        &mut self,
        source: String,
        path: String,
        version: Option<u32>,
        decorations: Vec<wit::decorations::Decoration>,
    ) -> wasmtime::Result<Result<(), wit::errors::ApiError>> {
        let source: String = source;
        let path: String = path;
        let version: Option<u32> = version;
        let decorations: Vec<api::decorations::Decoration> =
            decorations.into_iter().map(|value| value.into()).collect();
        let recorded = match self.record("decorations.set", || {
            vec![
                ("source", source.to_json()),
                ("path", path.to_json()),
                ("version", version.to_json()),
                ("decorations", decorations.to_json()),
            ]
        }) {
            recording::Hook::Answer(given) => {
                let answer = given.result::<()>();
                return Ok(answer.map_err(|value| value.into()));
            }
            hook => hook.begun(),
        };
        if let Err(error) = self
            .checks
            .decorations_set(&source, &path, &version, &decorations)
        {
            recording::refused(recorded, &error);
            return Ok(Err(error.into()));
        }
        let answer = self
            .services
            .decorations
            .set(source, path, version, decorations);
        recording::answered(recorded, &answer);
        Ok(answer.map_err(|value| value.into()))
    }
}

impl wit::plugins::Host for State {
    fn all(
        &mut self,
    ) -> wasmtime::Result<Result<Vec<wit::plugins::PluginSummary>, wit::errors::ApiError>> {
        let recorded = match self.record("plugins.all", Vec::new) {
            recording::Hook::Answer(given) => {
                let answer = given.result::<Vec<api::plugins::PluginSummary>>();
                return Ok(answer
                    .map(|value| value.into_iter().map(|value| value.into()).collect())
                    .map_err(|value| value.into()));
            }
            hook => hook.begun(),
        };
        if let Err(error) = self.checks.plugins_all() {
            recording::refused(recorded, &error);
            return Ok(Err(error.into()));
        }
        let answer = self.services.plugins.all();
        recording::answered(recorded, &answer);
        Ok(answer
            .map(|value| value.into_iter().map(|value| value.into()).collect())
            .map_err(|value| value.into()))
    }
    fn console(
        &mut self,
        plugin: String,
        count: u32,
    ) -> wasmtime::Result<Result<Vec<wit::plugins::ConsoleEntry>, wit::errors::ApiError>> {
        let plugin: String = plugin;
        let count: u32 = count;
        let recorded = match self.record("plugins.console", || {
            vec![("plugin", plugin.to_json()), ("count", count.to_json())]
        }) {
            recording::Hook::Answer(given) => {
                let answer = given.result::<Vec<api::plugins::ConsoleEntry>>();
                return Ok(answer
                    .map(|value| value.into_iter().map(|value| value.into()).collect())
                    .map_err(|value| value.into()));
            }
            hook => hook.begun(),
        };
        if let Err(error) = self.checks.plugins_console(&plugin, count) {
            recording::refused(recorded, &error);
            return Ok(Err(error.into()));
        }
        let answer = self.services.plugins.console(plugin, count);
        recording::answered(recorded, &answer);
        Ok(answer
            .map(|value| value.into_iter().map(|value| value.into()).collect())
            .map_err(|value| value.into()))
    }
}

impl wit::plugins::HostWithStore<State> for HasSelf<State> {
    fn changed(
        accessor: &Accessor<State, Self>,
        after: u64,
    ) -> impl Future<Output = wasmtime::Result<Result<u64, wit::errors::ApiError>>> + Send {
        let after: u64 = after;
        let begun = accessor.with(|mut access| {
            let state = access.get();
            match state.record("plugins.changed", || vec![("after", after.to_json())]) {
                recording::Hook::Answer(given) => Err(given),
                hook => Ok((
                    state.services.plugins.clone(),
                    state.checks.plugins_changed(after),
                    hook.begun(),
                )),
            }
        });
        async move {
            let (service, check, recorded) = match begun {
                Err(given) => {
                    let answer = given.wait_result::<u64>().await;
                    return Ok(answer.map_err(|value| value.into()));
                }
                Ok(begun) => begun,
            };
            if let Err(error) = check.await {
                recording::refused(recorded, &error);
                return Ok(Err(error.into()));
            }
            let answer = service.changed(after).await;
            recording::answered(recorded, &answer);
            Ok(answer.map_err(|value| value.into()))
        }
    }
    fn reload(
        accessor: &Accessor<State, Self>,
        plugin: String,
    ) -> impl Future<Output = wasmtime::Result<Result<(), wit::errors::ApiError>>> + Send {
        let plugin: String = plugin;
        let begun = accessor.with(|mut access| {
            let state = access.get();
            match state.record("plugins.reload", || vec![("plugin", plugin.to_json())]) {
                recording::Hook::Answer(given) => Err(given),
                hook => Ok((
                    state.services.plugins.clone(),
                    state.checks.plugins_reload(&plugin),
                    hook.begun(),
                )),
            }
        });
        async move {
            let (service, check, recorded) = match begun {
                Err(given) => {
                    let answer = given.wait_result::<()>().await;
                    return Ok(answer.map_err(|value| value.into()));
                }
                Ok(begun) => begun,
            };
            if let Err(error) = check.await {
                recording::refused(recorded, &error);
                return Ok(Err(error.into()));
            }
            let answer = service.reload(plugin).await;
            recording::answered(recorded, &answer);
            Ok(answer.map_err(|value| value.into()))
        }
    }
    fn set_enabled(
        accessor: &Accessor<State, Self>,
        plugin: String,
        enabled: bool,
    ) -> impl Future<Output = wasmtime::Result<Result<(), wit::errors::ApiError>>> + Send {
        let plugin: String = plugin;
        let enabled: bool = enabled;
        let begun = accessor.with(|mut access| {
            let state = access.get();
            match state.record("plugins.set-enabled", || {
                vec![("plugin", plugin.to_json()), ("enabled", enabled.to_json())]
            }) {
                recording::Hook::Answer(given) => Err(given),
                hook => Ok((
                    state.services.plugins.clone(),
                    state.checks.plugins_set_enabled(&plugin, enabled),
                    hook.begun(),
                )),
            }
        });
        async move {
            let (service, check, recorded) = match begun {
                Err(given) => {
                    let answer = given.wait_result::<()>().await;
                    return Ok(answer.map_err(|value| value.into()));
                }
                Ok(begun) => begun,
            };
            if let Err(error) = check.await {
                recording::refused(recorded, &error);
                return Ok(Err(error.into()));
            }
            let answer = service.set_enabled(plugin, enabled).await;
            recording::answered(recorded, &answer);
            Ok(answer.map_err(|value| value.into()))
        }
    }
    fn freeze(
        accessor: &Accessor<State, Self>,
        plugin: String,
    ) -> impl Future<Output = wasmtime::Result<Result<(), wit::errors::ApiError>>> + Send {
        let plugin: String = plugin;
        let begun = accessor.with(|mut access| {
            let state = access.get();
            match state.record("plugins.freeze", || vec![("plugin", plugin.to_json())]) {
                recording::Hook::Answer(given) => Err(given),
                hook => Ok((
                    state.services.plugins.clone(),
                    state.checks.plugins_freeze(&plugin),
                    hook.begun(),
                )),
            }
        });
        async move {
            let (service, check, recorded) = match begun {
                Err(given) => {
                    let answer = given.wait_result::<()>().await;
                    return Ok(answer.map_err(|value| value.into()));
                }
                Ok(begun) => begun,
            };
            if let Err(error) = check.await {
                recording::refused(recorded, &error);
                return Ok(Err(error.into()));
            }
            let answer = service.freeze(plugin).await;
            recording::answered(recorded, &answer);
            Ok(answer.map_err(|value| value.into()))
        }
    }
    fn unfreeze(
        accessor: &Accessor<State, Self>,
        plugin: String,
    ) -> impl Future<Output = wasmtime::Result<Result<(), wit::errors::ApiError>>> + Send {
        let plugin: String = plugin;
        let begun = accessor.with(|mut access| {
            let state = access.get();
            match state.record("plugins.unfreeze", || vec![("plugin", plugin.to_json())]) {
                recording::Hook::Answer(given) => Err(given),
                hook => Ok((
                    state.services.plugins.clone(),
                    state.checks.plugins_unfreeze(&plugin),
                    hook.begun(),
                )),
            }
        });
        async move {
            let (service, check, recorded) = match begun {
                Err(given) => {
                    let answer = given.wait_result::<()>().await;
                    return Ok(answer.map_err(|value| value.into()));
                }
                Ok(begun) => begun,
            };
            if let Err(error) = check.await {
                recording::refused(recorded, &error);
                return Ok(Err(error.into()));
            }
            let answer = service.unfreeze(plugin).await;
            recording::answered(recorded, &answer);
            Ok(answer.map_err(|value| value.into()))
        }
    }
    fn show_folder(
        accessor: &Accessor<State, Self>,
        plugin: String,
    ) -> impl Future<Output = wasmtime::Result<Result<(), wit::errors::ApiError>>> + Send {
        let plugin: String = plugin;
        let begun = accessor.with(|mut access| {
            let state = access.get();
            match state.record("plugins.show-folder", || vec![("plugin", plugin.to_json())]) {
                recording::Hook::Answer(given) => Err(given),
                hook => Ok((
                    state.services.plugins.clone(),
                    state.checks.plugins_show_folder(&plugin),
                    hook.begun(),
                )),
            }
        });
        async move {
            let (service, check, recorded) = match begun {
                Err(given) => {
                    let answer = given.wait_result::<()>().await;
                    return Ok(answer.map_err(|value| value.into()));
                }
                Ok(begun) => begun,
            };
            if let Err(error) = check.await {
                recording::refused(recorded, &error);
                return Ok(Err(error.into()));
            }
            let answer = service.show_folder(plugin).await;
            recording::answered(recorded, &answer);
            Ok(answer.map_err(|value| value.into()))
        }
    }
    fn start_recording(
        accessor: &Accessor<State, Self>,
        plugin: String,
    ) -> impl Future<Output = wasmtime::Result<Result<String, wit::errors::ApiError>>> + Send {
        let plugin: String = plugin;
        let begun = accessor.with(|mut access| {
            let state = access.get();
            match state.record("plugins.start-recording", || {
                vec![("plugin", plugin.to_json())]
            }) {
                recording::Hook::Answer(given) => Err(given),
                hook => Ok((
                    state.services.plugins.clone(),
                    state.checks.plugins_start_recording(&plugin),
                    hook.begun(),
                )),
            }
        });
        async move {
            let (service, check, recorded) = match begun {
                Err(given) => {
                    let answer = given.wait_result::<String>().await;
                    return Ok(answer.map_err(|value| value.into()));
                }
                Ok(begun) => begun,
            };
            if let Err(error) = check.await {
                recording::refused(recorded, &error);
                return Ok(Err(error.into()));
            }
            let answer = service.start_recording(plugin).await;
            recording::answered(recorded, &answer);
            Ok(answer.map_err(|value| value.into()))
        }
    }
    fn stop_recording(
        accessor: &Accessor<State, Self>,
        plugin: String,
    ) -> impl Future<Output = wasmtime::Result<Result<String, wit::errors::ApiError>>> + Send {
        let plugin: String = plugin;
        let begun = accessor.with(|mut access| {
            let state = access.get();
            match state.record("plugins.stop-recording", || {
                vec![("plugin", plugin.to_json())]
            }) {
                recording::Hook::Answer(given) => Err(given),
                hook => Ok((
                    state.services.plugins.clone(),
                    state.checks.plugins_stop_recording(&plugin),
                    hook.begun(),
                )),
            }
        });
        async move {
            let (service, check, recorded) = match begun {
                Err(given) => {
                    let answer = given.wait_result::<String>().await;
                    return Ok(answer.map_err(|value| value.into()));
                }
                Ok(begun) => begun,
            };
            if let Err(error) = check.await {
                recording::refused(recorded, &error);
                return Ok(Err(error.into()));
            }
            let answer = service.stop_recording(plugin).await;
            recording::answered(recorded, &answer);
            Ok(answer.map_err(|value| value.into()))
        }
    }
    fn agent_session(
        accessor: &Accessor<State, Self>,
        agent: String,
        program: String,
        arguments: Vec<String>,
    ) -> impl Future<
        Output = wasmtime::Result<Result<wit::processes::ProcessCommand, wit::errors::ApiError>>,
    > + Send {
        let agent: String = agent;
        let program: String = program;
        let arguments: Vec<String> = arguments;
        let begun = accessor.with(|mut access| {
            let state = access.get();
            match state.record("plugins.agent-session", || {
                vec![
                    ("agent", agent.to_json()),
                    ("program", program.to_json()),
                    ("arguments", arguments.to_json()),
                ]
            }) {
                recording::Hook::Answer(given) => Err(given),
                hook => Ok((
                    state.services.plugins.clone(),
                    state
                        .checks
                        .plugins_agent_session(&agent, &program, &arguments),
                    hook.begun(),
                )),
            }
        });
        async move {
            let (service, check, recorded) = match begun {
                Err(given) => {
                    let answer = given.wait_result::<api::processes::ProcessCommand>().await;
                    return Ok(answer
                        .map(|value| value.into())
                        .map_err(|value| value.into()));
                }
                Ok(begun) => begun,
            };
            if let Err(error) = check.await {
                recording::refused(recorded, &error);
                return Ok(Err(error.into()));
            }
            let answer = service.agent_session(agent, program, arguments).await;
            recording::answered(recorded, &answer);
            Ok(answer
                .map(|value| value.into())
                .map_err(|value| value.into()))
        }
    }
}

/// The check of every function of the world that a third-party plugin calls (PL-14, docs/decisions/0078): `permissions.rs` decides by `webcyclone_core::PERMISSION_RULES`. A function that answers with an error is refused before its service is called; the answer of one that cannot is given to its check, which keeps what the plugin may see.
pub(crate) trait Checks: Send + Sync + 'static {
    /// `documents.open-documents`.
    fn documents_open_documents(
        &self,
        answer: Vec<api::documents::Document>,
    ) -> Vec<api::documents::Document>;
    /// `documents.active`.
    fn documents_active(
        &self,
        answer: Option<api::documents::ActiveEditor>,
    ) -> Option<api::documents::ActiveEditor>;
    /// `documents.language-of`.
    fn documents_language_of(&self, path: &str, answer: String) -> String;
    /// `documents.text`.
    fn documents_text(
        &self,
        path: &str,
        answer: Option<api::documents::DocumentText>,
    ) -> Option<api::documents::DocumentText>;
    /// `documents.read`.
    fn documents_read(
        &self,
        path: &str,
    ) -> api::BoxFuture<'static, Result<(), api::errors::ApiError>>;
    /// `documents.apply`.
    fn documents_apply(
        &self,
        edits: &[api::documents::DocumentEdits],
    ) -> api::BoxFuture<'static, Result<(), api::errors::ApiError>>;
    /// `documents.save`.
    fn documents_save(
        &self,
        paths: &[String],
    ) -> api::BoxFuture<'static, Result<(), api::errors::ApiError>>;
    /// `diagnostics.publish`.
    fn diagnostics_publish(
        &self,
        provider: &str,
        path: &str,
        version: &Option<u32>,
        diagnostics: &[api::diagnostics::Diagnostic],
    ) -> Result<(), api::errors::ApiError>;
    /// `commands.execute`.
    fn commands_execute(
        &self,
        command: &str,
        args: &[api::commands::Argument],
    ) -> Result<(), api::errors::ApiError>;
    /// `settings.get`.
    fn settings_get(&self, key: &str) -> Result<(), api::errors::ApiError>;
    /// `tool-windows.refresh`.
    fn tool_windows_refresh(
        &self,
        window: &str,
        parent: &Option<String>,
    ) -> Result<(), api::errors::ApiError>;
    /// `tool-windows.show`.
    fn tool_windows_show(&self, window: &str, focus: bool) -> Result<(), api::errors::ApiError>;
    /// `tool-windows.toggle`.
    fn tool_windows_toggle(&self, window: &str) -> Result<(), api::errors::ApiError>;
    /// `tool-windows.select`.
    fn tool_windows_select(&self, window: &str, node: &str) -> Result<(), api::errors::ApiError>;
    /// `project.root`.
    fn project_root(&self, answer: String) -> String;
    /// `project.read-directory`.
    fn project_read_directory(
        &self,
        path: &str,
    ) -> api::BoxFuture<'static, Result<(), api::errors::ApiError>>;
    /// `project.read-times`.
    fn project_read_times(
        &self,
        path: &str,
    ) -> api::BoxFuture<'static, Result<(), api::errors::ApiError>>;
    /// `project.absolute-path`.
    fn project_absolute_path(&self, path: &str) -> Result<(), api::errors::ApiError>;
    /// `project.is-trusted`.
    fn project_is_trusted(&self, answer: bool) -> bool;
    /// `search.add`.
    fn search_add(
        &self,
        run: u32,
        results: &[api::search::SearchResult],
    ) -> Result<(), api::errors::ApiError>;
    /// `status-bar.update`.
    fn status_bar_update(
        &self,
        item: &str,
        status: &Option<api::status_bar::Status>,
    ) -> Result<(), api::errors::ApiError>;
    /// `status-bar.progress`.
    fn status_bar_progress(
        &self,
        report: &Option<api::status_bar::ProgressReport>,
    ) -> Result<(), api::errors::ApiError>;
    /// `notifications.show`.
    fn notifications_show(
        &self,
        notification: &str,
        arguments: &[api::texts::MessageArgument],
    ) -> Result<(), api::errors::ApiError>;
    /// `notifications.hide`.
    fn notifications_hide(&self, notification: &str) -> Result<(), api::errors::ApiError>;
    /// `background.start`.
    fn background_start(&self, task: &str) -> Result<(), api::errors::ApiError>;
    /// `background.sleep`.
    fn background_sleep(&self, milliseconds: u32);
    /// `background.finish-before-leaving`.
    fn background_finish_before_leaving(
        &self,
        task: &str,
        doing: &Option<api::texts::Message>,
    ) -> Result<(), api::errors::ApiError>;
    /// `background.take-turn`.
    fn background_take_turn(
        &self,
        task: &str,
    ) -> api::BoxFuture<'static, Result<(), api::errors::ApiError>>;
    /// `background.end-turn`.
    fn background_end_turn(&self, task: &str) -> Result<(), api::errors::ApiError>;
    /// `background.want-turn`.
    fn background_want_turn(&self, task: &str) -> Result<(), api::errors::ApiError>;
    /// `processes.start`.
    fn processes_start(
        &self,
        process: &str,
        command: &api::processes::ProcessCommand,
    ) -> api::BoxFuture<'static, Result<(), api::errors::ApiError>>;
    /// `processes.write`.
    fn processes_write(&self, process: u32, data: &[u8]) -> Result<(), api::errors::ApiError>;
    /// `processes.close-input`.
    fn processes_close_input(&self, process: u32) -> Result<(), api::errors::ApiError>;
    /// `processes.read`.
    fn processes_read(
        &self,
        process: u32,
    ) -> api::BoxFuture<'static, Result<(), api::errors::ApiError>>;
    /// `processes.kill`.
    fn processes_kill(&self, process: u32) -> Result<(), api::errors::ApiError>;
    /// `processes.finish-before-leaving`.
    fn processes_finish_before_leaving(
        &self,
        process: u32,
        doing: &api::texts::Message,
    ) -> Result<(), api::errors::ApiError>;
    /// `processes.resize`.
    fn processes_resize(
        &self,
        process: u32,
        size: &api::processes::TerminalSize,
    ) -> Result<(), api::errors::ApiError>;
    /// `processes.foreground`.
    fn processes_foreground(&self, process: u32) -> Result<(), api::errors::ApiError>;
    /// `downloads.fetch`.
    fn downloads_fetch(
        &self,
        download: &str,
    ) -> api::BoxFuture<'static, Result<(), api::errors::ApiError>>;
    /// `downloads.find`.
    fn downloads_find(
        &self,
        download: &str,
    ) -> api::BoxFuture<'static, Result<(), api::errors::ApiError>>;
    /// `native-views.open`.
    fn native_views_open(
        &self,
        view: &str,
        key: &str,
        focus: bool,
    ) -> Result<(), api::errors::ApiError>;
    /// `native-views.close`.
    fn native_views_close(&self, view: &str, key: &str) -> Result<(), api::errors::ApiError>;
    /// `vcs.set-statuses`.
    fn vcs_set_statuses(
        &self,
        provider: &str,
        statuses: &[api::vcs::FileStatus],
    ) -> Result<(), api::errors::ApiError>;
    /// `vcs.bases-changed`.
    fn vcs_bases_changed(
        &self,
        provider: &str,
        paths: &Option<Vec<String>>,
    ) -> Result<(), api::errors::ApiError>;
    /// `vcs.watch`.
    fn vcs_watch(
        &self,
        provider: &str,
        directories: &[String],
    ) -> Result<(), api::errors::ApiError>;
    /// `pick-lists.show`.
    fn pick_lists_show(
        &self,
        list: &str,
        context: &Option<String>,
        anchor: &api::pick_lists::PickAnchor,
    ) -> Result<(), api::errors::ApiError>;
    /// `dialogs.ask-text`.
    fn dialogs_ask_text(
        &self,
        prompt: &str,
        initial: &str,
        error: &Option<api::texts::Message>,
        arguments: &[api::commands::Argument],
    ) -> Result<(), api::errors::ApiError>;
    /// `dialogs.confirm`.
    fn dialogs_confirm(
        &self,
        confirmation: &str,
        texts: &[api::texts::MessageArgument],
        arguments: &[api::commands::Argument],
    ) -> Result<(), api::errors::ApiError>;
    /// `terminals.run`.
    fn terminals_run(
        &self,
        title: &str,
        command: &api::processes::ProcessCommand,
    ) -> api::BoxFuture<'static, Result<(), api::errors::ApiError>>;
    /// `terminals.wait`.
    fn terminals_wait(
        &self,
        run: u32,
    ) -> api::BoxFuture<'static, Result<(), api::errors::ApiError>>;
    /// `terminals.stop`.
    fn terminals_stop(&self, run: u32) -> Result<(), api::errors::ApiError>;
    /// `terminals.ended`.
    fn terminals_ended(
        &self,
        provider: &str,
        run: u32,
        code: &Option<i32>,
    ) -> Result<(), api::errors::ApiError>;
    /// `system.open-url`.
    fn system_open_url(
        &self,
        url: &str,
    ) -> api::BoxFuture<'static, Result<(), api::errors::ApiError>>;
    /// `storage.get`.
    fn storage_get(
        &self,
        store: &api::storage::Store,
        key: &str,
    ) -> Result<(), api::errors::ApiError>;
    /// `storage.keys`.
    fn storage_keys(
        &self,
        store: &api::storage::Store,
        prefix: &str,
    ) -> Result<(), api::errors::ApiError>;
    /// `storage.set`.
    fn storage_set(
        &self,
        store: &api::storage::Store,
        key: &str,
        value: &Option<String>,
    ) -> Result<(), api::errors::ApiError>;
    /// `storage.flush`.
    fn storage_flush(
        &self,
        store: &api::storage::Store,
    ) -> api::BoxFuture<'static, Result<(), api::errors::ApiError>>;
    /// `clipboard.read-text`.
    fn clipboard_read_text(&self) -> api::BoxFuture<'static, Result<(), api::errors::ApiError>>;
    /// `clipboard.write-text`.
    fn clipboard_write_text(
        &self,
        text: &str,
    ) -> api::BoxFuture<'static, Result<(), api::errors::ApiError>>;
    /// `secrets.get`.
    fn secrets_get(&self, name: &str)
    -> api::BoxFuture<'static, Result<(), api::errors::ApiError>>;
    /// `secrets.set`.
    fn secrets_set(
        &self,
        name: &str,
        value: &str,
    ) -> api::BoxFuture<'static, Result<(), api::errors::ApiError>>;
    /// `secrets.delete`.
    fn secrets_delete(
        &self,
        name: &str,
    ) -> api::BoxFuture<'static, Result<(), api::errors::ApiError>>;
    /// `leaving.mark`.
    fn leaving_mark(
        &self,
        doing: &Option<api::texts::Message>,
    ) -> Result<(), api::errors::ApiError>;
    /// `decorations.set`.
    fn decorations_set(
        &self,
        source: &str,
        path: &str,
        version: &Option<u32>,
        decorations: &[api::decorations::Decoration],
    ) -> Result<(), api::errors::ApiError>;
    /// `plugins.all`.
    fn plugins_all(&self) -> Result<(), api::errors::ApiError>;
    /// `plugins.console`.
    fn plugins_console(&self, plugin: &str, count: u32) -> Result<(), api::errors::ApiError>;
    /// `plugins.changed`.
    fn plugins_changed(
        &self,
        after: u64,
    ) -> api::BoxFuture<'static, Result<(), api::errors::ApiError>>;
    /// `plugins.reload`.
    fn plugins_reload(
        &self,
        plugin: &str,
    ) -> api::BoxFuture<'static, Result<(), api::errors::ApiError>>;
    /// `plugins.set-enabled`.
    fn plugins_set_enabled(
        &self,
        plugin: &str,
        enabled: bool,
    ) -> api::BoxFuture<'static, Result<(), api::errors::ApiError>>;
    /// `plugins.freeze`.
    fn plugins_freeze(
        &self,
        plugin: &str,
    ) -> api::BoxFuture<'static, Result<(), api::errors::ApiError>>;
    /// `plugins.unfreeze`.
    fn plugins_unfreeze(
        &self,
        plugin: &str,
    ) -> api::BoxFuture<'static, Result<(), api::errors::ApiError>>;
    /// `plugins.show-folder`.
    fn plugins_show_folder(
        &self,
        plugin: &str,
    ) -> api::BoxFuture<'static, Result<(), api::errors::ApiError>>;
    /// `plugins.start-recording`.
    fn plugins_start_recording(
        &self,
        plugin: &str,
    ) -> api::BoxFuture<'static, Result<(), api::errors::ApiError>>;
    /// `plugins.stop-recording`.
    fn plugins_stop_recording(
        &self,
        plugin: &str,
    ) -> api::BoxFuture<'static, Result<(), api::errors::ApiError>>;
    /// `plugins.agent-session`.
    fn plugins_agent_session(
        &self,
        agent: &str,
        program: &str,
        arguments: &[String],
    ) -> api::BoxFuture<'static, Result<(), api::errors::ApiError>>;
}

/// Every function of the world that a plugin calls, `<interface>.<function>`: each has its check.
#[cfg_attr(not(test), allow(dead_code))]
pub const SERVICES: &[&str] = &[
    "documents.open-documents",
    "documents.active",
    "documents.language-of",
    "documents.text",
    "documents.read",
    "documents.apply",
    "documents.save",
    "diagnostics.publish",
    "commands.execute",
    "settings.get",
    "tool-windows.refresh",
    "tool-windows.show",
    "tool-windows.toggle",
    "tool-windows.select",
    "project.root",
    "project.read-directory",
    "project.read-times",
    "project.absolute-path",
    "project.is-trusted",
    "search.add",
    "status-bar.update",
    "status-bar.progress",
    "notifications.show",
    "notifications.hide",
    "background.start",
    "background.sleep",
    "background.finish-before-leaving",
    "background.take-turn",
    "background.end-turn",
    "background.want-turn",
    "processes.start",
    "processes.write",
    "processes.close-input",
    "processes.read",
    "processes.kill",
    "processes.finish-before-leaving",
    "processes.resize",
    "processes.foreground",
    "downloads.fetch",
    "downloads.find",
    "native-views.open",
    "native-views.close",
    "vcs.set-statuses",
    "vcs.bases-changed",
    "vcs.watch",
    "pick-lists.show",
    "dialogs.ask-text",
    "dialogs.confirm",
    "terminals.run",
    "terminals.wait",
    "terminals.stop",
    "terminals.ended",
    "system.open-url",
    "storage.get",
    "storage.keys",
    "storage.set",
    "storage.flush",
    "clipboard.read-text",
    "clipboard.write-text",
    "secrets.get",
    "secrets.set",
    "secrets.delete",
    "leaving.mark",
    "decorations.set",
    "plugins.all",
    "plugins.console",
    "plugins.changed",
    "plugins.reload",
    "plugins.set-enabled",
    "plugins.freeze",
    "plugins.unfreeze",
    "plugins.show-folder",
    "plugins.start-recording",
    "plugins.stop-recording",
    "plugins.agent-session",
];

impl api::command_handler::CommandHandler for Bridge {
    fn run(
        &self,
        command: String,
        args: Vec<api::commands::Argument>,
    ) -> api::BoxFuture<'_, Result<(), api::errors::ApiError>> {
        let recorded = self.record("command-handler.run", || {
            vec![("command", command.to_json()), ("args", args.to_json())]
        });
        let command: String = command;
        let args: Vec<wit::commands::Argument> =
            args.into_iter().map(|value| value.into()).collect();
        self.call(
            "command-handler.run",
            recorded,
            move |accessor, engine| {
                Box::pin(async move {
                    engine
                        .webcyclone_plugin_command_handler()
                        .call_run(accessor, command, args)
                        .await
                })
            },
            |value| value,
        )
    }
}

impl api::settings_handler::SettingsHandler for Bridge {
    fn changed(
        &self,
        key: String,
        value: api::values::Value,
    ) -> api::BoxFuture<'_, Result<(), api::errors::ApiError>> {
        let recorded = self.record("settings-handler.changed", || {
            vec![("key", key.to_json()), ("value", value.to_json())]
        });
        let key: String = key;
        let value: wit::values::Value = value.into();
        self.call(
            "settings-handler.changed",
            recorded,
            move |accessor, engine| {
                Box::pin(async move {
                    engine
                        .webcyclone_plugin_settings_handler()
                        .call_changed(accessor, key, value)
                        .await
                })
            },
            |value| value,
        )
    }
}

impl api::tool_window_handler::ToolWindowHandler for Bridge {
    fn tree_children(
        &self,
        window: String,
        parent: Option<String>,
    ) -> api::BoxFuture<'_, Result<Vec<api::tool_windows::TreeNode>, api::errors::ApiError>> {
        let recorded = self.record("tool-window-handler.tree-children", || {
            vec![("window", window.to_json()), ("parent", parent.to_json())]
        });
        let window: String = window;
        let parent: Option<String> = parent;
        self.call(
            "tool-window-handler.tree-children",
            recorded,
            move |accessor, engine| {
                Box::pin(async move {
                    engine
                        .webcyclone_plugin_tool_window_handler()
                        .call_tree_children(accessor, window, parent)
                        .await
                })
            },
            |value| value.into_iter().map(|value| value.into()).collect(),
        )
    }
    fn list_items(
        &self,
        window: String,
    ) -> api::BoxFuture<'_, Result<Vec<api::tool_windows::ListItem>, api::errors::ApiError>> {
        let recorded = self.record("tool-window-handler.list-items", || {
            vec![("window", window.to_json())]
        });
        let window: String = window;
        self.call(
            "tool-window-handler.list-items",
            recorded,
            move |accessor, engine| {
                Box::pin(async move {
                    engine
                        .webcyclone_plugin_tool_window_handler()
                        .call_list_items(accessor, window)
                        .await
                })
            },
            |value| value.into_iter().map(|value| value.into()).collect(),
        )
    }
    fn text(&self, window: String) -> api::BoxFuture<'_, Result<String, api::errors::ApiError>> {
        let recorded = self.record("tool-window-handler.text", || {
            vec![("window", window.to_json())]
        });
        let window: String = window;
        self.call(
            "tool-window-handler.text",
            recorded,
            move |accessor, engine| {
                Box::pin(async move {
                    engine
                        .webcyclone_plugin_tool_window_handler()
                        .call_text(accessor, window)
                        .await
                })
            },
            |value| value,
        )
    }
    fn table_rows(
        &self,
        window: String,
        sort: Option<api::tool_windows::TableSort>,
        first: u32,
        count: u32,
    ) -> api::BoxFuture<'_, Result<api::tool_windows::TablePage, api::errors::ApiError>> {
        let recorded = self.record("tool-window-handler.table-rows", || {
            vec![
                ("window", window.to_json()),
                ("sort", sort.to_json()),
                ("first", first.to_json()),
                ("count", count.to_json()),
            ]
        });
        let window: String = window;
        let sort: Option<wit::tool_windows::TableSort> = sort.map(|value| value.into());
        let first: u32 = first;
        let count: u32 = count;
        self.call(
            "tool-window-handler.table-rows",
            recorded,
            move |accessor, engine| {
                Box::pin(async move {
                    engine
                        .webcyclone_plugin_tool_window_handler()
                        .call_table_rows(accessor, window, sort, first, count)
                        .await
                })
            },
            |value| value.into(),
        )
    }
    fn form(
        &self,
        window: String,
    ) -> api::BoxFuture<'_, Result<api::tool_windows::FormContent, api::errors::ApiError>> {
        let recorded = self.record("tool-window-handler.form", || {
            vec![("window", window.to_json())]
        });
        let window: String = window;
        self.call(
            "tool-window-handler.form",
            recorded,
            move |accessor, engine| {
                Box::pin(async move {
                    engine
                        .webcyclone_plugin_tool_window_handler()
                        .call_form(accessor, window)
                        .await
                })
            },
            |value| value.into(),
        )
    }
    fn event(
        &self,
        window: String,
        event: api::tool_windows::ToolWindowEvent,
    ) -> api::BoxFuture<'_, Result<(), api::errors::ApiError>> {
        let recorded = self.record("tool-window-handler.event", || {
            vec![("window", window.to_json()), ("event", event.to_json())]
        });
        let window: String = window;
        let event: wit::tool_windows::ToolWindowEvent = event.into();
        self.call(
            "tool-window-handler.event",
            recorded,
            move |accessor, engine| {
                Box::pin(async move {
                    engine
                        .webcyclone_plugin_tool_window_handler()
                        .call_event(accessor, window, event)
                        .await
                })
            },
            |value| value,
        )
    }
}

impl api::document_handler::DocumentHandler for Bridge {
    fn event(
        &self,
        event: api::documents::DocumentEvent,
    ) -> api::BoxFuture<'_, Result<(), api::errors::ApiError>> {
        let recorded = self.record("document-handler.event", || {
            vec![("event", event.to_json())]
        });
        let event: wit::documents::DocumentEvent = event.into();
        self.call(
            "document-handler.event",
            recorded,
            move |accessor, engine| {
                Box::pin(async move {
                    engine
                        .webcyclone_plugin_document_handler()
                        .call_event(accessor, event)
                        .await
                })
            },
            |value| value,
        )
    }
}

impl api::project_handler::ProjectHandler for Bridge {
    fn event(
        &self,
        event: api::project::ProjectEvent,
    ) -> api::BoxFuture<'_, Result<(), api::errors::ApiError>> {
        let recorded = self.record("project-handler.event", || vec![("event", event.to_json())]);
        let event: wit::project::ProjectEvent = event.into();
        self.call(
            "project-handler.event",
            recorded,
            move |accessor, engine| {
                Box::pin(async move {
                    engine
                        .webcyclone_plugin_project_handler()
                        .call_event(accessor, event)
                        .await
                })
            },
            |value| value,
        )
    }
}

impl api::language_handler::LanguageHandler for Bridge {
    fn complete(
        &self,
        provider: String,
        place: api::languages::Place,
        trigger: Option<String>,
    ) -> api::BoxFuture<'_, Result<api::languages::CompletionList, api::errors::ApiError>> {
        let recorded = self.record("language-handler.complete", || {
            vec![
                ("provider", provider.to_json()),
                ("place", place.to_json()),
                ("trigger", trigger.to_json()),
            ]
        });
        let provider: String = provider;
        let place: wit::languages::Place = place.into();
        let trigger: Option<String> = trigger;
        self.call(
            "language-handler.complete",
            recorded,
            move |accessor, engine| {
                Box::pin(async move {
                    engine
                        .webcyclone_plugin_language_handler()
                        .call_complete(accessor, provider, place, trigger)
                        .await
                })
            },
            |value| value.into(),
        )
    }
    fn resolve_completion(
        &self,
        provider: String,
        document: api::documents::Document,
        data: String,
    ) -> api::BoxFuture<'_, Result<api::languages::CompletionDetails, api::errors::ApiError>> {
        let recorded = self.record("language-handler.resolve-completion", || {
            vec![
                ("provider", provider.to_json()),
                ("document", document.to_json()),
                ("data", data.to_json()),
            ]
        });
        let provider: String = provider;
        let document: wit::documents::Document = document.into();
        let data: String = data;
        self.call(
            "language-handler.resolve-completion",
            recorded,
            move |accessor, engine| {
                Box::pin(async move {
                    engine
                        .webcyclone_plugin_language_handler()
                        .call_resolve_completion(accessor, provider, document, data)
                        .await
                })
            },
            |value| value.into(),
        )
    }
    fn hover(
        &self,
        provider: String,
        place: api::languages::Place,
    ) -> api::BoxFuture<'_, Result<Option<api::languages::HoverText>, api::errors::ApiError>> {
        let recorded = self.record("language-handler.hover", || {
            vec![("provider", provider.to_json()), ("place", place.to_json())]
        });
        let provider: String = provider;
        let place: wit::languages::Place = place.into();
        self.call(
            "language-handler.hover",
            recorded,
            move |accessor, engine| {
                Box::pin(async move {
                    engine
                        .webcyclone_plugin_language_handler()
                        .call_hover(accessor, provider, place)
                        .await
                })
            },
            |value| value.map(|value| value.into()),
        )
    }
    fn signatures(
        &self,
        provider: String,
        place: api::languages::Place,
        reason: api::languages::SignatureReason,
    ) -> api::BoxFuture<'_, Result<Option<api::languages::SignatureHelp>, api::errors::ApiError>>
    {
        let recorded = self.record("language-handler.signatures", || {
            vec![
                ("provider", provider.to_json()),
                ("place", place.to_json()),
                ("reason", reason.to_json()),
            ]
        });
        let provider: String = provider;
        let place: wit::languages::Place = place.into();
        let reason: wit::languages::SignatureReason = reason.into();
        self.call(
            "language-handler.signatures",
            recorded,
            move |accessor, engine| {
                Box::pin(async move {
                    engine
                        .webcyclone_plugin_language_handler()
                        .call_signatures(accessor, provider, place, reason)
                        .await
                })
            },
            |value| value.map(|value| value.into()),
        )
    }
    fn locate(
        &self,
        provider: String,
        place: api::languages::Place,
        target: api::languages::Target,
    ) -> api::BoxFuture<'_, Result<Vec<api::languages::Location>, api::errors::ApiError>> {
        let recorded = self.record("language-handler.locate", || {
            vec![
                ("provider", provider.to_json()),
                ("place", place.to_json()),
                ("target", target.to_json()),
            ]
        });
        let provider: String = provider;
        let place: wit::languages::Place = place.into();
        let target: wit::languages::Target = target.into();
        self.call(
            "language-handler.locate",
            recorded,
            move |accessor, engine| {
                Box::pin(async move {
                    engine
                        .webcyclone_plugin_language_handler()
                        .call_locate(accessor, provider, place, target)
                        .await
                })
            },
            |value| value.into_iter().map(|value| value.into()).collect(),
        )
    }
    fn prepare_rename(
        &self,
        provider: String,
        place: api::languages::Place,
    ) -> api::BoxFuture<'_, Result<Option<api::languages::RenameCheck>, api::errors::ApiError>>
    {
        let recorded = self.record("language-handler.prepare-rename", || {
            vec![("provider", provider.to_json()), ("place", place.to_json())]
        });
        let provider: String = provider;
        let place: wit::languages::Place = place.into();
        self.call(
            "language-handler.prepare-rename",
            recorded,
            move |accessor, engine| {
                Box::pin(async move {
                    engine
                        .webcyclone_plugin_language_handler()
                        .call_prepare_rename(accessor, provider, place)
                        .await
                })
            },
            |value| value.map(|value| value.into()),
        )
    }
    fn rename(
        &self,
        provider: String,
        place: api::languages::Place,
        new_name: String,
    ) -> api::BoxFuture<'_, Result<api::languages::RenameAnswer, api::errors::ApiError>> {
        let recorded = self.record("language-handler.rename", || {
            vec![
                ("provider", provider.to_json()),
                ("place", place.to_json()),
                ("newName", new_name.to_json()),
            ]
        });
        let provider: String = provider;
        let place: wit::languages::Place = place.into();
        let new_name: String = new_name;
        self.call(
            "language-handler.rename",
            recorded,
            move |accessor, engine| {
                Box::pin(async move {
                    engine
                        .webcyclone_plugin_language_handler()
                        .call_rename(accessor, provider, place, new_name)
                        .await
                })
            },
            |value| value.into(),
        )
    }
    fn code_actions(
        &self,
        provider: String,
        document: api::documents::Document,
        range: api::text::Range,
        kind: Option<api::languages::CodeActionKind>,
    ) -> api::BoxFuture<'_, Result<Vec<api::languages::CodeAction>, api::errors::ApiError>> {
        let recorded = self.record("language-handler.code-actions", || {
            vec![
                ("provider", provider.to_json()),
                ("document", document.to_json()),
                ("range", range.to_json()),
                ("kind", kind.to_json()),
            ]
        });
        let provider: String = provider;
        let document: wit::documents::Document = document.into();
        let range: wit::text::Range = range.into();
        let kind: Option<wit::languages::CodeActionKind> = kind.map(|value| value.into());
        self.call(
            "language-handler.code-actions",
            recorded,
            move |accessor, engine| {
                Box::pin(async move {
                    engine
                        .webcyclone_plugin_language_handler()
                        .call_code_actions(accessor, provider, document, range, kind)
                        .await
                })
            },
            |value| value.into_iter().map(|value| value.into()).collect(),
        )
    }
    fn resolve_code_action(
        &self,
        provider: String,
        document: api::documents::Document,
        data: String,
    ) -> api::BoxFuture<'_, Result<Vec<api::documents::DocumentEdits>, api::errors::ApiError>> {
        let recorded = self.record("language-handler.resolve-code-action", || {
            vec![
                ("provider", provider.to_json()),
                ("document", document.to_json()),
                ("data", data.to_json()),
            ]
        });
        let provider: String = provider;
        let document: wit::documents::Document = document.into();
        let data: String = data;
        self.call(
            "language-handler.resolve-code-action",
            recorded,
            move |accessor, engine| {
                Box::pin(async move {
                    engine
                        .webcyclone_plugin_language_handler()
                        .call_resolve_code_action(accessor, provider, document, data)
                        .await
                })
            },
            |value| value.into_iter().map(|value| value.into()).collect(),
        )
    }
    fn format(
        &self,
        provider: String,
        document: api::documents::Document,
        range: Option<api::text::Range>,
    ) -> api::BoxFuture<'_, Result<Option<Vec<api::text::TextEdit>>, api::errors::ApiError>> {
        let recorded = self.record("language-handler.format", || {
            vec![
                ("provider", provider.to_json()),
                ("document", document.to_json()),
                ("range", range.to_json()),
            ]
        });
        let provider: String = provider;
        let document: wit::documents::Document = document.into();
        let range: Option<wit::text::Range> = range.map(|value| value.into());
        self.call(
            "language-handler.format",
            recorded,
            move |accessor, engine| {
                Box::pin(async move {
                    engine
                        .webcyclone_plugin_language_handler()
                        .call_format(accessor, provider, document, range)
                        .await
                })
            },
            |value| value.map(|value| value.into_iter().map(|value| value.into()).collect()),
        )
    }
    fn document_symbols(
        &self,
        provider: String,
        document: api::documents::Document,
    ) -> api::BoxFuture<'_, Result<Vec<api::languages::DocumentSymbol>, api::errors::ApiError>>
    {
        let recorded = self.record("language-handler.document-symbols", || {
            vec![
                ("provider", provider.to_json()),
                ("document", document.to_json()),
            ]
        });
        let provider: String = provider;
        let document: wit::documents::Document = document.into();
        self.call(
            "language-handler.document-symbols",
            recorded,
            move |accessor, engine| {
                Box::pin(async move {
                    engine
                        .webcyclone_plugin_language_handler()
                        .call_document_symbols(accessor, provider, document)
                        .await
                })
            },
            |value| value.into_iter().map(|value| value.into()).collect(),
        )
    }
    fn line_marks(
        &self,
        provider: String,
        document: api::documents::Document,
        lines: api::text::Range,
    ) -> api::BoxFuture<'_, Result<Vec<api::languages::LineMark>, api::errors::ApiError>> {
        let recorded = self.record("language-handler.line-marks", || {
            vec![
                ("provider", provider.to_json()),
                ("document", document.to_json()),
                ("lines", lines.to_json()),
            ]
        });
        let provider: String = provider;
        let document: wit::documents::Document = document.into();
        let lines: wit::text::Range = lines.into();
        self.call(
            "language-handler.line-marks",
            recorded,
            move |accessor, engine| {
                Box::pin(async move {
                    engine
                        .webcyclone_plugin_language_handler()
                        .call_line_marks(accessor, provider, document, lines)
                        .await
                })
            },
            |value| value.into_iter().map(|value| value.into()).collect(),
        )
    }
}

impl api::search_handler::SearchHandler for Bridge {
    fn search(
        &self,
        source: String,
        query: api::search::SearchQuery,
    ) -> api::BoxFuture<'_, Result<(), api::errors::ApiError>> {
        let recorded = self.record("search-handler.search", || {
            vec![("source", source.to_json()), ("query", query.to_json())]
        });
        let source: String = source;
        let query: wit::search::SearchQuery = query.into();
        self.call(
            "search-handler.search",
            recorded,
            move |accessor, engine| {
                Box::pin(async move {
                    engine
                        .webcyclone_plugin_search_handler()
                        .call_search(accessor, source, query)
                        .await
                })
            },
            |value| value,
        )
    }
}

impl api::background_handler::BackgroundHandler for Bridge {
    fn run(&self, task: String) -> api::BoxFuture<'_, Result<(), api::errors::ApiError>> {
        let recorded = self.record("background-handler.run", || vec![("task", task.to_json())]);
        let task: String = task;
        self.call(
            "background-handler.run",
            recorded,
            move |accessor, engine| {
                Box::pin(async move {
                    engine
                        .webcyclone_plugin_background_handler()
                        .call_run(accessor, task)
                        .await
                })
            },
            |value| value,
        )
    }
}

impl api::vcs_handler::VcsHandler for Bridge {
    fn base(
        &self,
        provider: String,
        path: String,
    ) -> api::BoxFuture<'_, Result<Option<api::vcs::FileBase>, api::errors::ApiError>> {
        let recorded = self.record("vcs-handler.base", || {
            vec![("provider", provider.to_json()), ("path", path.to_json())]
        });
        let provider: String = provider;
        let path: String = path;
        self.call(
            "vcs-handler.base",
            recorded,
            move |accessor, engine| {
                Box::pin(async move {
                    engine
                        .webcyclone_plugin_vcs_handler()
                        .call_base(accessor, provider, path)
                        .await
                })
            },
            |value| value.map(|value| value.into()),
        )
    }
    fn annotations(
        &self,
        provider: String,
        path: String,
    ) -> api::BoxFuture<'_, Result<Vec<api::vcs::Annotation>, api::errors::ApiError>> {
        let recorded = self.record("vcs-handler.annotations", || {
            vec![("provider", provider.to_json()), ("path", path.to_json())]
        });
        let provider: String = provider;
        let path: String = path;
        self.call(
            "vcs-handler.annotations",
            recorded,
            move |accessor, engine| {
                Box::pin(async move {
                    engine
                        .webcyclone_plugin_vcs_handler()
                        .call_annotations(accessor, provider, path)
                        .await
                })
            },
            |value| value.into_iter().map(|value| value.into()).collect(),
        )
    }
    fn event(
        &self,
        provider: String,
        event: api::vcs::VcsEvent,
    ) -> api::BoxFuture<'_, Result<(), api::errors::ApiError>> {
        let recorded = self.record("vcs-handler.event", || {
            vec![("provider", provider.to_json()), ("event", event.to_json())]
        });
        let provider: String = provider;
        let event: wit::vcs::VcsEvent = event.into();
        self.call(
            "vcs-handler.event",
            recorded,
            move |accessor, engine| {
                Box::pin(async move {
                    engine
                        .webcyclone_plugin_vcs_handler()
                        .call_event(accessor, provider, event)
                        .await
                })
            },
            |value| value,
        )
    }
}

impl api::pick_list_handler::PickListHandler for Bridge {
    fn items(
        &self,
        list: String,
        context: Option<String>,
    ) -> api::BoxFuture<'_, Result<Vec<api::pick_lists::PickItem>, api::errors::ApiError>> {
        let recorded = self.record("pick-list-handler.items", || {
            vec![("list", list.to_json()), ("context", context.to_json())]
        });
        let list: String = list;
        let context: Option<String> = context;
        self.call(
            "pick-list-handler.items",
            recorded,
            move |accessor, engine| {
                Box::pin(async move {
                    engine
                        .webcyclone_plugin_pick_list_handler()
                        .call_items(accessor, list, context)
                        .await
                })
            },
            |value| value.into_iter().map(|value| value.into()).collect(),
        )
    }
}

impl api::terminal_handler::TerminalHandler for Bridge {
    fn run(
        &self,
        provider: String,
        run: u32,
        title: String,
        command: api::processes::ProcessCommand,
    ) -> api::BoxFuture<'_, Result<(), api::errors::ApiError>> {
        let recorded = self.record("terminal-handler.run", || {
            vec![
                ("provider", provider.to_json()),
                ("run", run.to_json()),
                ("title", title.to_json()),
                ("command", command.to_json()),
            ]
        });
        let provider: String = provider;
        let run: u32 = run;
        let title: String = title;
        let command: wit::processes::ProcessCommand = command.into();
        self.call(
            "terminal-handler.run",
            recorded,
            move |accessor, engine| {
                Box::pin(async move {
                    engine
                        .webcyclone_plugin_terminal_handler()
                        .call_run(accessor, provider, run, title, command)
                        .await
                })
            },
            |value| value,
        )
    }
    fn stop(
        &self,
        provider: String,
        run: u32,
    ) -> api::BoxFuture<'_, Result<(), api::errors::ApiError>> {
        let recorded = self.record("terminal-handler.stop", || {
            vec![("provider", provider.to_json()), ("run", run.to_json())]
        });
        let provider: String = provider;
        let run: u32 = run;
        self.call(
            "terminal-handler.stop",
            recorded,
            move |accessor, engine| {
                Box::pin(async move {
                    engine
                        .webcyclone_plugin_terminal_handler()
                        .call_stop(accessor, provider, run)
                        .await
                })
            },
            |value| value,
        )
    }
}

/// Every handler function of the world, `<interface>.<function>`: each has a limit (`limits.rs`).
#[cfg_attr(not(test), allow(dead_code))]
pub const HANDLERS: &[&str] = &[
    "command-handler.run",
    "settings-handler.changed",
    "tool-window-handler.tree-children",
    "tool-window-handler.list-items",
    "tool-window-handler.text",
    "tool-window-handler.table-rows",
    "tool-window-handler.form",
    "tool-window-handler.event",
    "document-handler.event",
    "project-handler.event",
    "language-handler.complete",
    "language-handler.resolve-completion",
    "language-handler.hover",
    "language-handler.signatures",
    "language-handler.locate",
    "language-handler.prepare-rename",
    "language-handler.rename",
    "language-handler.code-actions",
    "language-handler.resolve-code-action",
    "language-handler.format",
    "language-handler.document-symbols",
    "language-handler.line-marks",
    "search-handler.search",
    "background-handler.run",
    "vcs-handler.base",
    "vcs-handler.annotations",
    "vcs-handler.event",
    "pick-list-handler.items",
    "terminal-handler.run",
    "terminal-handler.stop",
];

/// The handlers of the plugin: all of them; the ones its code lacks answer `plugin.no-handler`.
pub fn handlers(bridge: &Bridge) -> api::Handlers {
    api::Handlers {
        command_handler: Some(Arc::new(bridge.clone())),
        settings_handler: Some(Arc::new(bridge.clone())),
        tool_window_handler: Some(Arc::new(bridge.clone())),
        document_handler: Some(Arc::new(bridge.clone())),
        project_handler: Some(Arc::new(bridge.clone())),
        language_handler: Some(Arc::new(bridge.clone())),
        search_handler: Some(Arc::new(bridge.clone())),
        background_handler: Some(Arc::new(bridge.clone())),
        vcs_handler: Some(Arc::new(bridge.clone())),
        pick_list_handler: Some(Arc::new(bridge.clone())),
        terminal_handler: Some(Arc::new(bridge.clone())),
        // What only built-in plugins answer is not in the world.
        ..api::Handlers::default()
    }
}
