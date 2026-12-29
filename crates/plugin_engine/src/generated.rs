//! Generated from `crates/plugin_api/wit` (AR-2) by `crates/plugin_api/bindgen/tests/bindings/engine.rs`. Do
//! not edit: change the WIT files and run `sh scripts/update-plugin-api.sh`.
//!
//! Values of the world and values of JavaScript, the services of the module `webcyclone:plugin`, the handlers.

use rquickjs::{Ctx, Function, IntoJs, Object, Value, function::Rest};

use crate::{
    bindings::{exports::webcyclone::plugin as handlers, webcyclone::plugin as wit},
    convert::{self as cv, Conv, Pass as _},
};

/// Version of the API (PL-4).
pub const API_VERSION: &str = "0.4.3";

impl<'js> IntoJs<'js> for wit::text::Position {
    fn into_js(self, ctx: &Ctx<'js>) -> rquickjs::Result<Value<'js>> {
        let object = Object::new(ctx.clone())?;
        object.set("line", self.line.into_js(ctx)?)?;
        object.set("character", self.character.into_js(ctx)?)?;
        Ok(object.into_value())
    }
}

impl<'js> IntoJs<'js> for wit::text::Range {
    fn into_js(self, ctx: &Ctx<'js>) -> rquickjs::Result<Value<'js>> {
        let object = Object::new(ctx.clone())?;
        object.set("start", self.start.into_js(ctx)?)?;
        object.set("end", self.end.into_js(ctx)?)?;
        Ok(object.into_value())
    }
}

impl<'js> IntoJs<'js> for wit::text::TextEdit {
    fn into_js(self, ctx: &Ctx<'js>) -> rquickjs::Result<Value<'js>> {
        let object = Object::new(ctx.clone())?;
        object.set("range", self.range.into_js(ctx)?)?;
        object.set("newText", self.new_text.into_js(ctx)?)?;
        Ok(object.into_value())
    }
}

impl<'js> IntoJs<'js> for wit::text::Span {
    fn into_js(self, ctx: &Ctx<'js>) -> rquickjs::Result<Value<'js>> {
        let object = Object::new(ctx.clone())?;
        object.set("start", self.start.into_js(ctx)?)?;
        object.set("end", self.end.into_js(ctx)?)?;
        Ok(object.into_value())
    }
}

impl<'js> IntoJs<'js> for wit::errors::SourcePlace {
    fn into_js(self, ctx: &Ctx<'js>) -> rquickjs::Result<Value<'js>> {
        let object = Object::new(ctx.clone())?;
        object.set("path", self.path.into_js(ctx)?)?;
        object.set("position", self.position.into_js(ctx)?)?;
        Ok(object.into_value())
    }
}

impl<'js> IntoJs<'js> for wit::errors::ApiError {
    fn into_js(self, ctx: &Ctx<'js>) -> rquickjs::Result<Value<'js>> {
        let object = Object::new(ctx.clone())?;
        object.set("code", self.code.into_js(ctx)?)?;
        object.set("place", self.place.into_js(ctx)?)?;
        object.set("message", self.message.into_js(ctx)?)?;
        object.set("expected", self.expected.into_js(ctx)?)?;
        object.set("fix", self.fix.into_js(ctx)?)?;
        if let value @ Some(_) = self.source {
            object.set(
                "source",
                cv::from_option(ctx, value, |ctx, value| value.into_js(ctx))?,
            )?;
        }
        Ok(object.into_value())
    }
}

impl<'js> IntoJs<'js> for wit::values::ValueKind {
    fn into_js(self, ctx: &Ctx<'js>) -> rquickjs::Result<Value<'js>> {
        let case = match self {
            Self::Boolean => "boolean",
            Self::Integer => "integer",
            Self::Number => "number",
            Self::Text => "text",
            Self::Texts => "texts",
        };
        case.into_js(ctx)
    }
}

impl<'js> IntoJs<'js> for wit::values::Value {
    fn into_js(self, ctx: &Ctx<'js>) -> rquickjs::Result<Value<'js>> {
        match self {
            Self::Boolean(value) => cv::case(ctx, "boolean", Some(value.into_js(ctx)?)),
            Self::Integer(value) => cv::case(ctx, "integer", Some(cv::from_s64(ctx, value)?)),
            Self::Number(value) => cv::case(ctx, "number", Some(value.into_js(ctx)?)),
            Self::Text(value) => cv::case(ctx, "text", Some(value.into_js(ctx)?)),
            Self::Texts(value) => cv::case(
                ctx,
                "texts",
                Some(cv::from_list(ctx, value, |ctx, value| value.into_js(ctx))?),
            ),
        }
    }
}

impl<'js> IntoJs<'js> for wit::texts::MessageArgument {
    fn into_js(self, ctx: &Ctx<'js>) -> rquickjs::Result<Value<'js>> {
        let object = Object::new(ctx.clone())?;
        object.set("name", self.name.into_js(ctx)?)?;
        object.set("value", self.value.into_js(ctx)?)?;
        Ok(object.into_value())
    }
}

impl<'js> IntoJs<'js> for wit::texts::Message {
    fn into_js(self, ctx: &Ctx<'js>) -> rquickjs::Result<Value<'js>> {
        let object = Object::new(ctx.clone())?;
        object.set("key", self.key.into_js(ctx)?)?;
        object.set(
            "arguments",
            cv::from_list(ctx, self.arguments, |ctx, value| value.into_js(ctx))?,
        )?;
        Ok(object.into_value())
    }
}

impl<'js> IntoJs<'js> for wit::texts::Label {
    fn into_js(self, ctx: &Ctx<'js>) -> rquickjs::Result<Value<'js>> {
        match self {
            Self::Message(value) => cv::case(ctx, "message", Some(value.into_js(ctx)?)),
            Self::Data(value) => cv::case(ctx, "data", Some(value.into_js(ctx)?)),
        }
    }
}

impl<'js> IntoJs<'js> for wit::documents::Indentation {
    fn into_js(self, ctx: &Ctx<'js>) -> rquickjs::Result<Value<'js>> {
        let object = Object::new(ctx.clone())?;
        object.set("size", self.size.into_js(ctx)?)?;
        object.set("tabs", self.tabs.into_js(ctx)?)?;
        Ok(object.into_value())
    }
}

impl<'js> IntoJs<'js> for wit::documents::Document {
    fn into_js(self, ctx: &Ctx<'js>) -> rquickjs::Result<Value<'js>> {
        let object = Object::new(ctx.clone())?;
        object.set("path", self.path.into_js(ctx)?)?;
        object.set("language", self.language.into_js(ctx)?)?;
        object.set("version", self.version.into_js(ctx)?)?;
        object.set("indentation", self.indentation.into_js(ctx)?)?;
        Ok(object.into_value())
    }
}

impl<'js> IntoJs<'js> for wit::documents::DocumentText {
    fn into_js(self, ctx: &Ctx<'js>) -> rquickjs::Result<Value<'js>> {
        let object = Object::new(ctx.clone())?;
        object.set("version", self.version.into_js(ctx)?)?;
        object.set("text", self.text.into_js(ctx)?)?;
        Ok(object.into_value())
    }
}

impl<'js> IntoJs<'js> for wit::documents::DocumentChange {
    fn into_js(self, ctx: &Ctx<'js>) -> rquickjs::Result<Value<'js>> {
        let object = Object::new(ctx.clone())?;
        object.set("path", self.path.into_js(ctx)?)?;
        object.set("previousVersion", self.previous_version.into_js(ctx)?)?;
        object.set("version", self.version.into_js(ctx)?)?;
        if let value @ Some(_) = self.edits {
            object.set(
                "edits",
                cv::from_option(ctx, value, |ctx, value| {
                    cv::from_list(ctx, value, |ctx, value| value.into_js(ctx))
                })?,
            )?;
        }
        Ok(object.into_value())
    }
}

impl<'js> IntoJs<'js> for wit::documents::DocumentEdits {
    fn into_js(self, ctx: &Ctx<'js>) -> rquickjs::Result<Value<'js>> {
        let object = Object::new(ctx.clone())?;
        object.set("path", self.path.into_js(ctx)?)?;
        if let value @ Some(_) = self.version {
            object.set(
                "version",
                cv::from_option(ctx, value, |ctx, value| value.into_js(ctx))?,
            )?;
        }
        object.set(
            "edits",
            cv::from_list(ctx, self.edits, |ctx, value| value.into_js(ctx))?,
        )?;
        Ok(object.into_value())
    }
}

impl<'js> IntoJs<'js> for wit::documents::ActiveEditor {
    fn into_js(self, ctx: &Ctx<'js>) -> rquickjs::Result<Value<'js>> {
        let object = Object::new(ctx.clone())?;
        object.set("path", self.path.into_js(ctx)?)?;
        object.set("version", self.version.into_js(ctx)?)?;
        object.set("selection", self.selection.into_js(ctx)?)?;
        object.set("caret", self.caret.into_js(ctx)?)?;
        Ok(object.into_value())
    }
}

impl<'js> IntoJs<'js> for wit::documents::DocumentEvent {
    fn into_js(self, ctx: &Ctx<'js>) -> rquickjs::Result<Value<'js>> {
        match self {
            Self::Opened(value) => cv::case(ctx, "opened", Some(value.into_js(ctx)?)),
            Self::Changed(value) => cv::case(ctx, "changed", Some(value.into_js(ctx)?)),
            Self::IndentationChanged(value) => {
                cv::case(ctx, "indentation-changed", Some(value.into_js(ctx)?))
            }
            Self::Saved(value) => cv::case(ctx, "saved", Some(value.into_js(ctx)?)),
            Self::Closed(value) => cv::case(ctx, "closed", Some(value.into_js(ctx)?)),
            Self::Lost => cv::case(ctx, "lost", None),
            Self::SelectionChanged(value) => {
                cv::case(ctx, "selection-changed", Some(value.into_js(ctx)?))
            }
        }
    }
}

impl<'js> IntoJs<'js> for wit::languages::Delimiters {
    fn into_js(self, ctx: &Ctx<'js>) -> rquickjs::Result<Value<'js>> {
        let object = Object::new(ctx.clone())?;
        object.set("open", self.open.into_js(ctx)?)?;
        object.set("close", self.close.into_js(ctx)?)?;
        Ok(object.into_value())
    }
}

impl<'js> IntoJs<'js> for wit::languages::Grammar {
    fn into_js(self, ctx: &Ctx<'js>) -> rquickjs::Result<Value<'js>> {
        let object = Object::new(ctx.clone())?;
        object.set("module", self.module.into_js(ctx)?)?;
        object.set("highlights", self.highlights.into_js(ctx)?)?;
        if let value @ Some(_) = self.folds {
            object.set(
                "folds",
                cv::from_option(ctx, value, |ctx, value| value.into_js(ctx))?,
            )?;
        }
        if let value @ Some(_) = self.structure {
            object.set(
                "structure",
                cv::from_option(ctx, value, |ctx, value| value.into_js(ctx))?,
            )?;
        }
        if let value @ Some(_) = self.injections {
            object.set(
                "injections",
                cv::from_option(ctx, value, |ctx, value| value.into_js(ctx))?,
            )?;
        }
        Ok(object.into_value())
    }
}

impl<'js> IntoJs<'js> for wit::languages::Language {
    fn into_js(self, ctx: &Ctx<'js>) -> rquickjs::Result<Value<'js>> {
        let object = Object::new(ctx.clone())?;
        object.set("id", self.id.into_js(ctx)?)?;
        object.set("nameKey", self.name_key.into_js(ctx)?)?;
        object.set(
            "extensions",
            cv::from_list(ctx, self.extensions, |ctx, value| value.into_js(ctx))?,
        )?;
        object.set(
            "fileNames",
            cv::from_list(ctx, self.file_names, |ctx, value| value.into_js(ctx))?,
        )?;
        if let value @ Some(_) = self.comment {
            object.set(
                "comment",
                cv::from_option(ctx, value, |ctx, value| value.into_js(ctx))?,
            )?;
        }
        if let value @ Some(_) = self.block_comment {
            object.set(
                "blockComment",
                cv::from_option(ctx, value, |ctx, value| value.into_js(ctx))?,
            )?;
        }
        object.set(
            "brackets",
            cv::from_list(ctx, self.brackets, |ctx, value| value.into_js(ctx))?,
        )?;
        object.set(
            "autoClosing",
            cv::from_list(ctx, self.auto_closing, |ctx, value| value.into_js(ctx))?,
        )?;
        if let value @ Some(_) = self.grammar {
            object.set(
                "grammar",
                cv::from_option(ctx, value, |ctx, value| value.into_js(ctx))?,
            )?;
        }
        Ok(object.into_value())
    }
}

impl<'js> IntoJs<'js> for wit::languages::Feature {
    fn into_js(self, ctx: &Ctx<'js>) -> rquickjs::Result<Value<'js>> {
        let case = match self {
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
        };
        case.into_js(ctx)
    }
}

impl<'js> IntoJs<'js> for wit::languages::LanguageProvider {
    fn into_js(self, ctx: &Ctx<'js>) -> rquickjs::Result<Value<'js>> {
        let object = Object::new(ctx.clone())?;
        object.set("id", self.id.into_js(ctx)?)?;
        object.set(
            "languages",
            cv::from_list(ctx, self.languages, |ctx, value| value.into_js(ctx))?,
        )?;
        object.set(
            "features",
            cv::from_list(ctx, self.features, |ctx, value| value.into_js(ctx))?,
        )?;
        object.set(
            "completionTriggers",
            cv::from_list(ctx, self.completion_triggers, |ctx, value| {
                value.into_js(ctx)
            })?,
        )?;
        object.set(
            "signatureTriggers",
            cv::from_list(ctx, self.signature_triggers, |ctx, value| {
                value.into_js(ctx)
            })?,
        )?;
        Ok(object.into_value())
    }
}

impl<'js> IntoJs<'js> for wit::languages::Place {
    fn into_js(self, ctx: &Ctx<'js>) -> rquickjs::Result<Value<'js>> {
        let object = Object::new(ctx.clone())?;
        object.set("document", self.document.into_js(ctx)?)?;
        object.set("position", self.position.into_js(ctx)?)?;
        Ok(object.into_value())
    }
}

impl<'js> IntoJs<'js> for wit::languages::Location {
    fn into_js(self, ctx: &Ctx<'js>) -> rquickjs::Result<Value<'js>> {
        let object = Object::new(ctx.clone())?;
        object.set("path", self.path.into_js(ctx)?)?;
        object.set("range", self.range.into_js(ctx)?)?;
        Ok(object.into_value())
    }
}

impl<'js> IntoJs<'js> for wit::languages::CompletionEdit {
    fn into_js(self, ctx: &Ctx<'js>) -> rquickjs::Result<Value<'js>> {
        let object = Object::new(ctx.clone())?;
        object.set("newText", self.new_text.into_js(ctx)?)?;
        object.set("insert", self.insert.into_js(ctx)?)?;
        object.set("replace", self.replace.into_js(ctx)?)?;
        Ok(object.into_value())
    }
}

impl<'js> IntoJs<'js> for wit::languages::CompletionDetails {
    fn into_js(self, ctx: &Ctx<'js>) -> rquickjs::Result<Value<'js>> {
        let object = Object::new(ctx.clone())?;
        if let value @ Some(_) = self.detail {
            object.set(
                "detail",
                cv::from_option(ctx, value, |ctx, value| value.into_js(ctx))?,
            )?;
        }
        if let value @ Some(_) = self.documentation {
            object.set(
                "documentation",
                cv::from_option(ctx, value, |ctx, value| value.into_js(ctx))?,
            )?;
        }
        object.set(
            "additionalEdits",
            cv::from_list(ctx, self.additional_edits, |ctx, value| value.into_js(ctx))?,
        )?;
        Ok(object.into_value())
    }
}

impl<'js> IntoJs<'js> for wit::languages::HoverText {
    fn into_js(self, ctx: &Ctx<'js>) -> rquickjs::Result<Value<'js>> {
        let object = Object::new(ctx.clone())?;
        object.set("contents", self.contents.into_js(ctx)?)?;
        if let value @ Some(_) = self.range {
            object.set(
                "range",
                cv::from_option(ctx, value, |ctx, value| value.into_js(ctx))?,
            )?;
        }
        Ok(object.into_value())
    }
}

impl<'js> IntoJs<'js> for wit::languages::SignatureParameter {
    fn into_js(self, ctx: &Ctx<'js>) -> rquickjs::Result<Value<'js>> {
        let object = Object::new(ctx.clone())?;
        object.set("label", self.label.into_js(ctx)?)?;
        if let value @ Some(_) = self.documentation {
            object.set(
                "documentation",
                cv::from_option(ctx, value, |ctx, value| value.into_js(ctx))?,
            )?;
        }
        Ok(object.into_value())
    }
}

impl<'js> IntoJs<'js> for wit::languages::Signature {
    fn into_js(self, ctx: &Ctx<'js>) -> rquickjs::Result<Value<'js>> {
        let object = Object::new(ctx.clone())?;
        object.set("label", self.label.into_js(ctx)?)?;
        if let value @ Some(_) = self.documentation {
            object.set(
                "documentation",
                cv::from_option(ctx, value, |ctx, value| value.into_js(ctx))?,
            )?;
        }
        object.set(
            "parameters",
            cv::from_list(ctx, self.parameters, |ctx, value| value.into_js(ctx))?,
        )?;
        Ok(object.into_value())
    }
}

impl<'js> IntoJs<'js> for wit::languages::SignatureHelp {
    fn into_js(self, ctx: &Ctx<'js>) -> rquickjs::Result<Value<'js>> {
        let object = Object::new(ctx.clone())?;
        object.set(
            "signatures",
            cv::from_list(ctx, self.signatures, |ctx, value| value.into_js(ctx))?,
        )?;
        object.set("activeSignature", self.active_signature.into_js(ctx)?)?;
        if let value @ Some(_) = self.active_parameter {
            object.set(
                "activeParameter",
                cv::from_option(ctx, value, |ctx, value| value.into_js(ctx))?,
            )?;
        }
        Ok(object.into_value())
    }
}

impl<'js> IntoJs<'js> for wit::languages::SignatureReason {
    fn into_js(self, ctx: &Ctx<'js>) -> rquickjs::Result<Value<'js>> {
        match self {
            Self::Asked => cv::case(ctx, "asked", None),
            Self::Typed(value) => cv::case(ctx, "typed", Some(value.into_js(ctx)?)),
            Self::Moved => cv::case(ctx, "moved", None),
        }
    }
}

impl<'js> IntoJs<'js> for wit::languages::Target {
    fn into_js(self, ctx: &Ctx<'js>) -> rquickjs::Result<Value<'js>> {
        let case = match self {
            Self::Declaration => "declaration",
            Self::Implementation => "implementation",
            Self::TypeDefinition => "type-definition",
            Self::Usages => "usages",
        };
        case.into_js(ctx)
    }
}

impl<'js> IntoJs<'js> for wit::languages::RenameTarget {
    fn into_js(self, ctx: &Ctx<'js>) -> rquickjs::Result<Value<'js>> {
        let object = Object::new(ctx.clone())?;
        object.set("range", self.range.into_js(ctx)?)?;
        object.set("placeholder", self.placeholder.into_js(ctx)?)?;
        Ok(object.into_value())
    }
}

impl<'js> IntoJs<'js> for wit::languages::RenameCheck {
    fn into_js(self, ctx: &Ctx<'js>) -> rquickjs::Result<Value<'js>> {
        match self {
            Self::Possible(value) => cv::case(ctx, "possible", Some(value.into_js(ctx)?)),
            Self::Refused(value) => cv::case(ctx, "refused", Some(value.into_js(ctx)?)),
        }
    }
}

impl<'js> IntoJs<'js> for wit::languages::RenameAnswer {
    fn into_js(self, ctx: &Ctx<'js>) -> rquickjs::Result<Value<'js>> {
        match self {
            Self::Edits(value) => cv::case(
                ctx,
                "edits",
                Some(cv::from_list(ctx, value, |ctx, value| value.into_js(ctx))?),
            ),
            Self::Refused(value) => cv::case(ctx, "refused", Some(value.into_js(ctx)?)),
        }
    }
}

impl<'js> IntoJs<'js> for wit::languages::CodeActionKind {
    fn into_js(self, ctx: &Ctx<'js>) -> rquickjs::Result<Value<'js>> {
        let case = match self {
            Self::QuickFix => "quick-fix",
            Self::Refactoring => "refactoring",
            Self::OrganizeImports => "organize-imports",
            Self::Source => "source",
        };
        case.into_js(ctx)
    }
}

impl<'js> IntoJs<'js> for wit::languages::CodeAction {
    fn into_js(self, ctx: &Ctx<'js>) -> rquickjs::Result<Value<'js>> {
        let object = Object::new(ctx.clone())?;
        object.set("title", self.title.into_js(ctx)?)?;
        object.set("kind", self.kind.into_js(ctx)?)?;
        object.set("preferred", self.preferred.into_js(ctx)?)?;
        object.set("data", self.data.into_js(ctx)?)?;
        Ok(object.into_value())
    }
}

impl<'js> IntoJs<'js> for wit::languages::LineMarkKind {
    fn into_js(self, ctx: &Ctx<'js>) -> rquickjs::Result<Value<'js>> {
        let case = match self {
            Self::Implemented => "implemented",
            Self::Overridden => "overridden",
            Self::Implements => "implements",
            Self::Overrides => "overrides",
        };
        case.into_js(ctx)
    }
}

impl<'js> IntoJs<'js> for wit::languages::LineMark {
    fn into_js(self, ctx: &Ctx<'js>) -> rquickjs::Result<Value<'js>> {
        let object = Object::new(ctx.clone())?;
        object.set("name", self.name.into_js(ctx)?)?;
        object.set("kind", self.kind.into_js(ctx)?)?;
        object.set("tooltip", self.tooltip.into_js(ctx)?)?;
        object.set(
            "targets",
            cv::from_list(ctx, self.targets, |ctx, value| value.into_js(ctx))?,
        )?;
        Ok(object.into_value())
    }
}

impl<'js> IntoJs<'js> for wit::languages::SymbolKind {
    fn into_js(self, ctx: &Ctx<'js>) -> rquickjs::Result<Value<'js>> {
        let case = match self {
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
        };
        case.into_js(ctx)
    }
}

impl<'js> IntoJs<'js> for wit::languages::CompletionItem {
    fn into_js(self, ctx: &Ctx<'js>) -> rquickjs::Result<Value<'js>> {
        let object = Object::new(ctx.clone())?;
        object.set("label", self.label.into_js(ctx)?)?;
        object.set("kind", self.kind.into_js(ctx)?)?;
        if let value @ Some(_) = self.detail {
            object.set(
                "detail",
                cv::from_option(ctx, value, |ctx, value| value.into_js(ctx))?,
            )?;
        }
        if let value @ Some(_) = self.origin {
            object.set(
                "origin",
                cv::from_option(ctx, value, |ctx, value| value.into_js(ctx))?,
            )?;
        }
        if let value @ Some(_) = self.filter_text {
            object.set(
                "filterText",
                cv::from_option(ctx, value, |ctx, value| value.into_js(ctx))?,
            )?;
        }
        if let value @ Some(_) = self.sort_text {
            object.set(
                "sortText",
                cv::from_option(ctx, value, |ctx, value| value.into_js(ctx))?,
            )?;
        }
        if let value @ Some(_) = self.edit {
            object.set(
                "edit",
                cv::from_option(ctx, value, |ctx, value| value.into_js(ctx))?,
            )?;
        }
        object.set("preselected", self.preselected.into_js(ctx)?)?;
        object.set("deprecated", self.deprecated.into_js(ctx)?)?;
        object.set("data", self.data.into_js(ctx)?)?;
        Ok(object.into_value())
    }
}

impl<'js> IntoJs<'js> for wit::languages::CompletionList {
    fn into_js(self, ctx: &Ctx<'js>) -> rquickjs::Result<Value<'js>> {
        let object = Object::new(ctx.clone())?;
        object.set(
            "items",
            cv::from_list(ctx, self.items, |ctx, value| value.into_js(ctx))?,
        )?;
        object.set("incomplete", self.incomplete.into_js(ctx)?)?;
        Ok(object.into_value())
    }
}

impl<'js> IntoJs<'js> for wit::languages::DocumentSymbol {
    fn into_js(self, ctx: &Ctx<'js>) -> rquickjs::Result<Value<'js>> {
        let object = Object::new(ctx.clone())?;
        object.set("name", self.name.into_js(ctx)?)?;
        if let value @ Some(_) = self.detail {
            object.set(
                "detail",
                cv::from_option(ctx, value, |ctx, value| value.into_js(ctx))?,
            )?;
        }
        object.set("kind", self.kind.into_js(ctx)?)?;
        object.set("depth", self.depth.into_js(ctx)?)?;
        object.set("range", self.range.into_js(ctx)?)?;
        object.set("selection", self.selection.into_js(ctx)?)?;
        Ok(object.into_value())
    }
}

impl<'js> IntoJs<'js> for wit::diagnostics::RelatedPlace {
    fn into_js(self, ctx: &Ctx<'js>) -> rquickjs::Result<Value<'js>> {
        let object = Object::new(ctx.clone())?;
        object.set("location", self.location.into_js(ctx)?)?;
        object.set("message", self.message.into_js(ctx)?)?;
        Ok(object.into_value())
    }
}

impl<'js> IntoJs<'js> for wit::diagnostics::Severity {
    fn into_js(self, ctx: &Ctx<'js>) -> rquickjs::Result<Value<'js>> {
        let case = match self {
            Self::Error => "error",
            Self::Warning => "warning",
            Self::Information => "information",
            Self::Hint => "hint",
        };
        case.into_js(ctx)
    }
}

impl<'js> IntoJs<'js> for wit::diagnostics::DiagnosticTag {
    fn into_js(self, ctx: &Ctx<'js>) -> rquickjs::Result<Value<'js>> {
        let case = match self {
            Self::Unnecessary => "unnecessary",
            Self::Deprecated => "deprecated",
        };
        case.into_js(ctx)
    }
}

impl<'js> IntoJs<'js> for wit::diagnostics::Diagnostic {
    fn into_js(self, ctx: &Ctx<'js>) -> rquickjs::Result<Value<'js>> {
        let object = Object::new(ctx.clone())?;
        object.set("range", self.range.into_js(ctx)?)?;
        object.set("severity", self.severity.into_js(ctx)?)?;
        object.set("message", self.message.into_js(ctx)?)?;
        if let value @ Some(_) = self.code {
            object.set(
                "code",
                cv::from_option(ctx, value, |ctx, value| value.into_js(ctx))?,
            )?;
        }
        if let value @ Some(_) = self.source {
            object.set(
                "source",
                cv::from_option(ctx, value, |ctx, value| value.into_js(ctx))?,
            )?;
        }
        object.set(
            "tags",
            cv::from_list(ctx, self.tags, |ctx, value| value.into_js(ctx))?,
        )?;
        object.set(
            "related",
            cv::from_list(ctx, self.related, |ctx, value| value.into_js(ctx))?,
        )?;
        Ok(object.into_value())
    }
}

impl<'js> IntoJs<'js> for wit::icons::ActionIcon {
    fn into_js(self, ctx: &Ctx<'js>) -> rquickjs::Result<Value<'js>> {
        let case = match self {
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
        };
        case.into_js(ctx)
    }
}

impl<'js> IntoJs<'js> for wit::icons::Icon {
    fn into_js(self, ctx: &Ctx<'js>) -> rquickjs::Result<Value<'js>> {
        match self {
            Self::File(value) => cv::case(ctx, "file", Some(value.into_js(ctx)?)),
            Self::Directory => cv::case(ctx, "directory", None),
            Self::Symbol(value) => cv::case(ctx, "symbol", Some(value.into_js(ctx)?)),
            Self::Severity(value) => cv::case(ctx, "severity", Some(value.into_js(ctx)?)),
            Self::Action(value) => cv::case(ctx, "action", Some(value.into_js(ctx)?)),
            Self::Picture(value) => cv::case(ctx, "picture", Some(value.into_js(ctx)?)),
        }
    }
}

impl<'js> IntoJs<'js> for wit::commands::Parameter {
    fn into_js(self, ctx: &Ctx<'js>) -> rquickjs::Result<Value<'js>> {
        let object = Object::new(ctx.clone())?;
        object.set("name", self.name.into_js(ctx)?)?;
        object.set("kind", self.kind.into_js(ctx)?)?;
        object.set("required", self.required.into_js(ctx)?)?;
        Ok(object.into_value())
    }
}

impl<'js> IntoJs<'js> for wit::commands::Command {
    fn into_js(self, ctx: &Ctx<'js>) -> rquickjs::Result<Value<'js>> {
        let object = Object::new(ctx.clone())?;
        object.set("id", self.id.into_js(ctx)?)?;
        object.set("titleKey", self.title_key.into_js(ctx)?)?;
        if let value @ Some(_) = self.condition {
            object.set(
                "condition",
                cv::from_option(ctx, value, |ctx, value| value.into_js(ctx))?,
            )?;
        }
        object.set(
            "parameters",
            cv::from_list(ctx, self.parameters, |ctx, value| value.into_js(ctx))?,
        )?;
        Ok(object.into_value())
    }
}

impl<'js> IntoJs<'js> for wit::commands::Argument {
    fn into_js(self, ctx: &Ctx<'js>) -> rquickjs::Result<Value<'js>> {
        let object = Object::new(ctx.clone())?;
        object.set("name", self.name.into_js(ctx)?)?;
        object.set("value", self.value.into_js(ctx)?)?;
        Ok(object.into_value())
    }
}

impl<'js> IntoJs<'js> for wit::settings::SettingChoice {
    fn into_js(self, ctx: &Ctx<'js>) -> rquickjs::Result<Value<'js>> {
        let object = Object::new(ctx.clone())?;
        object.set("value", self.value.into_js(ctx)?)?;
        object.set("titleKey", self.title_key.into_js(ctx)?)?;
        Ok(object.into_value())
    }
}

impl<'js> IntoJs<'js> for wit::settings::Setting {
    fn into_js(self, ctx: &Ctx<'js>) -> rquickjs::Result<Value<'js>> {
        let object = Object::new(ctx.clone())?;
        object.set("key", self.key.into_js(ctx)?)?;
        object.set("kind", self.kind.into_js(ctx)?)?;
        object.set("default", self.default.into_js(ctx)?)?;
        object.set("descriptionKey", self.description_key.into_js(ctx)?)?;
        object.set(
            "choices",
            cv::from_list(ctx, self.choices, |ctx, value| value.into_js(ctx))?,
        )?;
        object.set("program", self.program.into_js(ctx)?)?;
        Ok(object.into_value())
    }
}

impl<'js> IntoJs<'js> for wit::tool_windows::WindowAction {
    fn into_js(self, ctx: &Ctx<'js>) -> rquickjs::Result<Value<'js>> {
        let object = Object::new(ctx.clone())?;
        object.set("command", self.command.into_js(ctx)?)?;
        object.set("icon", self.icon.into_js(ctx)?)?;
        Ok(object.into_value())
    }
}

impl<'js> IntoJs<'js> for wit::tool_windows::Dock {
    fn into_js(self, ctx: &Ctx<'js>) -> rquickjs::Result<Value<'js>> {
        let case = match self {
            Self::Left => "left",
            Self::Right => "right",
            Self::Bottom => "bottom",
        };
        case.into_js(ctx)
    }
}

impl<'js> IntoJs<'js> for wit::tool_windows::NativeContent {
    fn into_js(self, ctx: &Ctx<'js>) -> rquickjs::Result<Value<'js>> {
        let object = Object::new(ctx.clone())?;
        if let value @ Some(_) = self.key_context {
            object.set(
                "keyContext",
                cv::from_option(ctx, value, |ctx, value| value.into_js(ctx))?,
            )?;
        }
        Ok(object.into_value())
    }
}

impl<'js> IntoJs<'js> for wit::tool_windows::TreeNode {
    fn into_js(self, ctx: &Ctx<'js>) -> rquickjs::Result<Value<'js>> {
        let object = Object::new(ctx.clone())?;
        object.set("id", self.id.into_js(ctx)?)?;
        object.set("label", self.label.into_js(ctx)?)?;
        object.set(
            "matches",
            cv::from_list(ctx, self.matches, |ctx, value| value.into_js(ctx))?,
        )?;
        if let value @ Some(_) = self.detail {
            object.set(
                "detail",
                cv::from_option(ctx, value, |ctx, value| value.into_js(ctx))?,
            )?;
        }
        if let value @ Some(_) = self.icon {
            object.set(
                "icon",
                cv::from_option(ctx, value, |ctx, value| value.into_js(ctx))?,
            )?;
        }
        object.set("expandable", self.expandable.into_js(ctx)?)?;
        object.set("expanded", self.expanded.into_js(ctx)?)?;
        object.set("busy", self.busy.into_js(ctx)?)?;
        if let value @ Some(_) = self.path {
            object.set(
                "path",
                cv::from_option(ctx, value, |ctx, value| value.into_js(ctx))?,
            )?;
        }
        if let value @ Some(_) = self.check {
            object.set(
                "check",
                cv::from_option(ctx, value, |ctx, value| value.into_js(ctx))?,
            )?;
        }
        Ok(object.into_value())
    }
}

impl<'js> IntoJs<'js> for wit::tool_windows::ListItem {
    fn into_js(self, ctx: &Ctx<'js>) -> rquickjs::Result<Value<'js>> {
        let object = Object::new(ctx.clone())?;
        object.set("id", self.id.into_js(ctx)?)?;
        object.set("label", self.label.into_js(ctx)?)?;
        object.set(
            "matches",
            cv::from_list(ctx, self.matches, |ctx, value| value.into_js(ctx))?,
        )?;
        if let value @ Some(_) = self.detail {
            object.set(
                "detail",
                cv::from_option(ctx, value, |ctx, value| value.into_js(ctx))?,
            )?;
        }
        if let value @ Some(_) = self.icon {
            object.set(
                "icon",
                cv::from_option(ctx, value, |ctx, value| value.into_js(ctx))?,
            )?;
        }
        if let value @ Some(_) = self.check {
            object.set(
                "check",
                cv::from_option(ctx, value, |ctx, value| value.into_js(ctx))?,
            )?;
        }
        Ok(object.into_value())
    }
}

impl<'js> IntoJs<'js> for wit::tool_windows::CellKind {
    fn into_js(self, ctx: &Ctx<'js>) -> rquickjs::Result<Value<'js>> {
        let case = match self {
            Self::Text => "text",
            Self::Number => "number",
            Self::Check => "check",
            Self::Icon => "icon",
        };
        case.into_js(ctx)
    }
}

impl<'js> IntoJs<'js> for wit::tool_windows::TableColumn {
    fn into_js(self, ctx: &Ctx<'js>) -> rquickjs::Result<Value<'js>> {
        let object = Object::new(ctx.clone())?;
        object.set("id", self.id.into_js(ctx)?)?;
        object.set("titleKey", self.title_key.into_js(ctx)?)?;
        object.set("kind", self.kind.into_js(ctx)?)?;
        if let value @ Some(_) = self.width {
            object.set(
                "width",
                cv::from_option(ctx, value, |ctx, value| value.into_js(ctx))?,
            )?;
        }
        object.set("sortable", self.sortable.into_js(ctx)?)?;
        Ok(object.into_value())
    }
}

impl<'js> IntoJs<'js> for wit::tool_windows::TableContent {
    fn into_js(self, ctx: &Ctx<'js>) -> rquickjs::Result<Value<'js>> {
        let object = Object::new(ctx.clone())?;
        object.set(
            "columns",
            cv::from_list(ctx, self.columns, |ctx, value| value.into_js(ctx))?,
        )?;
        Ok(object.into_value())
    }
}

impl<'js> IntoJs<'js> for wit::tool_windows::ContentKind {
    fn into_js(self, ctx: &Ctx<'js>) -> rquickjs::Result<Value<'js>> {
        match self {
            Self::Tree => cv::case(ctx, "tree", None),
            Self::List => cv::case(ctx, "list", None),
            Self::Text => cv::case(ctx, "text", None),
            Self::Table(value) => cv::case(ctx, "table", Some(value.into_js(ctx)?)),
            Self::Form => cv::case(ctx, "form", None),
            Self::Native(value) => cv::case(ctx, "native", Some(value.into_js(ctx)?)),
        }
    }
}

impl<'js> IntoJs<'js> for wit::tool_windows::ToolWindow {
    fn into_js(self, ctx: &Ctx<'js>) -> rquickjs::Result<Value<'js>> {
        let object = Object::new(ctx.clone())?;
        object.set("id", self.id.into_js(ctx)?)?;
        object.set("titleKey", self.title_key.into_js(ctx)?)?;
        object.set("location", self.location.into_js(ctx)?)?;
        if let value @ Some(_) = self.icon {
            object.set(
                "icon",
                cv::from_option(ctx, value, |ctx, value| value.into_js(ctx))?,
            )?;
        }
        object.set("toggleCommand", self.toggle_command.into_js(ctx)?)?;
        object.set("content", self.content.into_js(ctx)?)?;
        object.set("openAtStart", self.open_at_start.into_js(ctx)?)?;
        object.set(
            "actions",
            cv::from_list(ctx, self.actions, |ctx, value| value.into_js(ctx))?,
        )?;
        Ok(object.into_value())
    }
}

impl<'js> IntoJs<'js> for wit::tool_windows::CellIcon {
    fn into_js(self, ctx: &Ctx<'js>) -> rquickjs::Result<Value<'js>> {
        let object = Object::new(ctx.clone())?;
        object.set("icon", self.icon.into_js(ctx)?)?;
        object.set("label", self.label.into_js(ctx)?)?;
        Ok(object.into_value())
    }
}

impl<'js> IntoJs<'js> for wit::tool_windows::TableCell {
    fn into_js(self, ctx: &Ctx<'js>) -> rquickjs::Result<Value<'js>> {
        match self {
            Self::Label(value) => cv::case(ctx, "label", Some(value.into_js(ctx)?)),
            Self::Number(value) => cv::case(ctx, "number", Some(value.into_js(ctx)?)),
            Self::Check(value) => cv::case(ctx, "check", Some(value.into_js(ctx)?)),
            Self::Icon(value) => cv::case(ctx, "icon", Some(value.into_js(ctx)?)),
        }
    }
}

impl<'js> IntoJs<'js> for wit::tool_windows::TableRow {
    fn into_js(self, ctx: &Ctx<'js>) -> rquickjs::Result<Value<'js>> {
        let object = Object::new(ctx.clone())?;
        object.set("id", self.id.into_js(ctx)?)?;
        object.set(
            "cells",
            cv::from_list(ctx, self.cells, |ctx, value| value.into_js(ctx))?,
        )?;
        Ok(object.into_value())
    }
}

impl<'js> IntoJs<'js> for wit::tool_windows::TableSort {
    fn into_js(self, ctx: &Ctx<'js>) -> rquickjs::Result<Value<'js>> {
        let object = Object::new(ctx.clone())?;
        object.set("by", self.by.into_js(ctx)?)?;
        object.set("descending", self.descending.into_js(ctx)?)?;
        Ok(object.into_value())
    }
}

impl<'js> IntoJs<'js> for wit::tool_windows::TablePage {
    fn into_js(self, ctx: &Ctx<'js>) -> rquickjs::Result<Value<'js>> {
        let object = Object::new(ctx.clone())?;
        object.set("total", self.total.into_js(ctx)?)?;
        object.set("first", self.first.into_js(ctx)?)?;
        object.set(
            "rows",
            cv::from_list(ctx, self.rows, |ctx, value| value.into_js(ctx))?,
        )?;
        Ok(object.into_value())
    }
}

impl<'js> IntoJs<'js> for wit::tool_windows::TextField {
    fn into_js(self, ctx: &Ctx<'js>) -> rquickjs::Result<Value<'js>> {
        let object = Object::new(ctx.clone())?;
        object.set("value", self.value.into_js(ctx)?)?;
        if let value @ Some(_) = self.placeholder_key {
            object.set(
                "placeholderKey",
                cv::from_option(ctx, value, |ctx, value| value.into_js(ctx))?,
            )?;
        }
        Ok(object.into_value())
    }
}

impl<'js> IntoJs<'js> for wit::tool_windows::NumberField {
    fn into_js(self, ctx: &Ctx<'js>) -> rquickjs::Result<Value<'js>> {
        let object = Object::new(ctx.clone())?;
        if let value @ Some(_) = self.value {
            object.set(
                "value",
                cv::from_option(ctx, value, |ctx, value| value.into_js(ctx))?,
            )?;
        }
        if let value @ Some(_) = self.min {
            object.set(
                "min",
                cv::from_option(ctx, value, |ctx, value| value.into_js(ctx))?,
            )?;
        }
        if let value @ Some(_) = self.max {
            object.set(
                "max",
                cv::from_option(ctx, value, |ctx, value| value.into_js(ctx))?,
            )?;
        }
        object.set("integer", self.integer.into_js(ctx)?)?;
        Ok(object.into_value())
    }
}

impl<'js> IntoJs<'js> for wit::tool_windows::FieldChoice {
    fn into_js(self, ctx: &Ctx<'js>) -> rquickjs::Result<Value<'js>> {
        let object = Object::new(ctx.clone())?;
        object.set("value", self.value.into_js(ctx)?)?;
        object.set("label", self.label.into_js(ctx)?)?;
        Ok(object.into_value())
    }
}

impl<'js> IntoJs<'js> for wit::tool_windows::ChoiceField {
    fn into_js(self, ctx: &Ctx<'js>) -> rquickjs::Result<Value<'js>> {
        let object = Object::new(ctx.clone())?;
        if let value @ Some(_) = self.value {
            object.set(
                "value",
                cv::from_option(ctx, value, |ctx, value| value.into_js(ctx))?,
            )?;
        }
        object.set(
            "choices",
            cv::from_list(ctx, self.choices, |ctx, value| value.into_js(ctx))?,
        )?;
        Ok(object.into_value())
    }
}

impl<'js> IntoJs<'js> for wit::tool_windows::FieldKind {
    fn into_js(self, ctx: &Ctx<'js>) -> rquickjs::Result<Value<'js>> {
        match self {
            Self::Text(value) => cv::case(ctx, "text", Some(value.into_js(ctx)?)),
            Self::Number(value) => cv::case(ctx, "number", Some(value.into_js(ctx)?)),
            Self::Check(value) => cv::case(ctx, "check", Some(value.into_js(ctx)?)),
            Self::Choice(value) => cv::case(ctx, "choice", Some(value.into_js(ctx)?)),
        }
    }
}

impl<'js> IntoJs<'js> for wit::tool_windows::FormField {
    fn into_js(self, ctx: &Ctx<'js>) -> rquickjs::Result<Value<'js>> {
        let object = Object::new(ctx.clone())?;
        object.set("id", self.id.into_js(ctx)?)?;
        object.set("labelKey", self.label_key.into_js(ctx)?)?;
        if let value @ Some(_) = self.description_key {
            object.set(
                "descriptionKey",
                cv::from_option(ctx, value, |ctx, value| value.into_js(ctx))?,
            )?;
        }
        object.set("required", self.required.into_js(ctx)?)?;
        object.set("kind", self.kind.into_js(ctx)?)?;
        if let value @ Some(_) = self.error {
            object.set(
                "error",
                cv::from_option(ctx, value, |ctx, value| value.into_js(ctx))?,
            )?;
        }
        Ok(object.into_value())
    }
}

impl<'js> IntoJs<'js> for wit::tool_windows::FormSubmit {
    fn into_js(self, ctx: &Ctx<'js>) -> rquickjs::Result<Value<'js>> {
        let object = Object::new(ctx.clone())?;
        object.set("titleKey", self.title_key.into_js(ctx)?)?;
        object.set("command", self.command.into_js(ctx)?)?;
        Ok(object.into_value())
    }
}

impl<'js> IntoJs<'js> for wit::tool_windows::FormContent {
    fn into_js(self, ctx: &Ctx<'js>) -> rquickjs::Result<Value<'js>> {
        let object = Object::new(ctx.clone())?;
        object.set(
            "fields",
            cv::from_list(ctx, self.fields, |ctx, value| value.into_js(ctx))?,
        )?;
        object.set("submit", self.submit.into_js(ctx)?)?;
        Ok(object.into_value())
    }
}

impl<'js> IntoJs<'js> for wit::tool_windows::CheckChange {
    fn into_js(self, ctx: &Ctx<'js>) -> rquickjs::Result<Value<'js>> {
        let object = Object::new(ctx.clone())?;
        object.set("element", self.element.into_js(ctx)?)?;
        if let value @ Some(_) = self.cell {
            object.set(
                "cell",
                cv::from_option(ctx, value, |ctx, value| value.into_js(ctx))?,
            )?;
        }
        object.set("checked", self.checked.into_js(ctx)?)?;
        Ok(object.into_value())
    }
}

impl<'js> IntoJs<'js> for wit::tool_windows::ToolWindowEvent {
    fn into_js(self, ctx: &Ctx<'js>) -> rquickjs::Result<Value<'js>> {
        match self {
            Self::Expanded(value) => cv::case(ctx, "expanded", Some(value.into_js(ctx)?)),
            Self::Selected(value) => cv::case(ctx, "selected", Some(value.into_js(ctx)?)),
            Self::Activated(value) => cv::case(ctx, "activated", Some(value.into_js(ctx)?)),
            Self::Checked(value) => cv::case(ctx, "checked", Some(value.into_js(ctx)?)),
        }
    }
}

impl<'js> IntoJs<'js> for wit::project::EntryKind {
    fn into_js(self, ctx: &Ctx<'js>) -> rquickjs::Result<Value<'js>> {
        let case = match self {
            Self::File => "file",
            Self::Directory => "directory",
            Self::Other => "other",
        };
        case.into_js(ctx)
    }
}

impl<'js> IntoJs<'js> for wit::project::DirectoryEntry {
    fn into_js(self, ctx: &Ctx<'js>) -> rquickjs::Result<Value<'js>> {
        let object = Object::new(ctx.clone())?;
        object.set("name", self.name.into_js(ctx)?)?;
        object.set("kind", self.kind.into_js(ctx)?)?;
        object.set("symbolicLink", self.symbolic_link.into_js(ctx)?)?;
        Ok(object.into_value())
    }
}

impl<'js> IntoJs<'js> for wit::project::EntryTime {
    fn into_js(self, ctx: &Ctx<'js>) -> rquickjs::Result<Value<'js>> {
        let object = Object::new(ctx.clone())?;
        object.set("name", self.name.into_js(ctx)?)?;
        object.set("modified", cv::from_u64(ctx, self.modified)?)?;
        Ok(object.into_value())
    }
}

impl<'js> IntoJs<'js> for wit::project::EndedProgram {
    fn into_js(self, ctx: &Ctx<'js>) -> rquickjs::Result<Value<'js>> {
        match self {
            Self::Process(value) => cv::case(ctx, "process", Some(value.into_js(ctx)?)),
            Self::Run(value) => cv::case(ctx, "run", Some(value.into_js(ctx)?)),
        }
    }
}

impl<'js> IntoJs<'js> for wit::project::ProgramEnd {
    fn into_js(self, ctx: &Ctx<'js>) -> rquickjs::Result<Value<'js>> {
        let object = Object::new(ctx.clone())?;
        object.set("program", self.program.into_js(ctx)?)?;
        if let value @ Some(_) = self.code {
            object.set(
                "code",
                cv::from_option(ctx, value, |ctx, value| value.into_js(ctx))?,
            )?;
        }
        Ok(object.into_value())
    }
}

impl<'js> IntoJs<'js> for wit::project::ChangeKind {
    fn into_js(self, ctx: &Ctx<'js>) -> rquickjs::Result<Value<'js>> {
        let case = match self {
            Self::Created => "created",
            Self::Changed => "changed",
            Self::Deleted => "deleted",
        };
        case.into_js(ctx)
    }
}

impl<'js> IntoJs<'js> for wit::project::FileChange {
    fn into_js(self, ctx: &Ctx<'js>) -> rquickjs::Result<Value<'js>> {
        let object = Object::new(ctx.clone())?;
        object.set("path", self.path.into_js(ctx)?)?;
        object.set("kind", self.kind.into_js(ctx)?)?;
        Ok(object.into_value())
    }
}

impl<'js> IntoJs<'js> for wit::project::ProjectEvent {
    fn into_js(self, ctx: &Ctx<'js>) -> rquickjs::Result<Value<'js>> {
        match self {
            Self::TrustChanged(value) => cv::case(ctx, "trust-changed", Some(value.into_js(ctx)?)),
            Self::FilesChanged(value) => cv::case(
                ctx,
                "files-changed",
                Some(cv::from_list(ctx, value, |ctx, value| value.into_js(ctx))?),
            ),
            Self::Rescan(value) => cv::case(
                ctx,
                "rescan",
                Some(cv::from_list(ctx, value, |ctx, value| value.into_js(ctx))?),
            ),
            Self::ProgramEnded(value) => cv::case(ctx, "program-ended", Some(value.into_js(ctx)?)),
        }
    }
}

impl<'js> IntoJs<'js> for wit::search::SearchKind {
    fn into_js(self, ctx: &Ctx<'js>) -> rquickjs::Result<Value<'js>> {
        let case = match self {
            Self::Files => "files",
            Self::Symbols => "symbols",
            Self::Actions => "actions",
            Self::Text => "text",
        };
        case.into_js(ctx)
    }
}

impl<'js> IntoJs<'js> for wit::search::SearchSource {
    fn into_js(self, ctx: &Ctx<'js>) -> rquickjs::Result<Value<'js>> {
        let object = Object::new(ctx.clone())?;
        object.set("id", self.id.into_js(ctx)?)?;
        object.set("kind", self.kind.into_js(ctx)?)?;
        Ok(object.into_value())
    }
}

impl<'js> IntoJs<'js> for wit::search::SearchOptions {
    fn into_js(self, ctx: &Ctx<'js>) -> rquickjs::Result<Value<'js>> {
        let object = Object::new(ctx.clone())?;
        if let value @ Some(_) = self.directory {
            object.set(
                "directory",
                cv::from_option(ctx, value, |ctx, value| value.into_js(ctx))?,
            )?;
        }
        object.set("matchCase", self.match_case.into_js(ctx)?)?;
        object.set("wholeWord", self.whole_word.into_js(ctx)?)?;
        object.set("regularExpression", self.regular_expression.into_js(ctx)?)?;
        object.set(
            "files",
            cv::from_list(ctx, self.files, |ctx, value| value.into_js(ctx))?,
        )?;
        Ok(object.into_value())
    }
}

impl<'js> IntoJs<'js> for wit::search::SearchQuery {
    fn into_js(self, ctx: &Ctx<'js>) -> rquickjs::Result<Value<'js>> {
        let object = Object::new(ctx.clone())?;
        object.set("run", self.run.into_js(ctx)?)?;
        object.set("text", self.text.into_js(ctx)?)?;
        object.set("limit", self.limit.into_js(ctx)?)?;
        object.set("options", self.options.into_js(ctx)?)?;
        Ok(object.into_value())
    }
}

impl<'js> IntoJs<'js> for wit::search::CommandTarget {
    fn into_js(self, ctx: &Ctx<'js>) -> rquickjs::Result<Value<'js>> {
        let object = Object::new(ctx.clone())?;
        object.set("command", self.command.into_js(ctx)?)?;
        object.set(
            "arguments",
            cv::from_list(ctx, self.arguments, |ctx, value| value.into_js(ctx))?,
        )?;
        Ok(object.into_value())
    }
}

impl<'js> IntoJs<'js> for wit::search::SearchTarget {
    fn into_js(self, ctx: &Ctx<'js>) -> rquickjs::Result<Value<'js>> {
        match self {
            Self::File(value) => cv::case(ctx, "file", Some(value.into_js(ctx)?)),
            Self::Location(value) => cv::case(ctx, "location", Some(value.into_js(ctx)?)),
            Self::Command(value) => cv::case(ctx, "command", Some(value.into_js(ctx)?)),
        }
    }
}

impl<'js> IntoJs<'js> for wit::search::SearchResult {
    fn into_js(self, ctx: &Ctx<'js>) -> rquickjs::Result<Value<'js>> {
        let object = Object::new(ctx.clone())?;
        object.set("label", self.label.into_js(ctx)?)?;
        object.set(
            "matches",
            cv::from_list(ctx, self.matches, |ctx, value| value.into_js(ctx))?,
        )?;
        if let value @ Some(_) = self.detail {
            object.set(
                "detail",
                cv::from_option(ctx, value, |ctx, value| value.into_js(ctx))?,
            )?;
        }
        if let value @ Some(_) = self.icon {
            object.set(
                "icon",
                cv::from_option(ctx, value, |ctx, value| value.into_js(ctx))?,
            )?;
        }
        object.set("rank", self.rank.into_js(ctx)?)?;
        object.set("target", self.target.into_js(ctx)?)?;
        Ok(object.into_value())
    }
}

impl<'js> IntoJs<'js> for wit::status_bar::Side {
    fn into_js(self, ctx: &Ctx<'js>) -> rquickjs::Result<Value<'js>> {
        let case = match self {
            Self::Left => "left",
            Self::Right => "right",
        };
        case.into_js(ctx)
    }
}

impl<'js> IntoJs<'js> for wit::status_bar::StatusLevel {
    fn into_js(self, ctx: &Ctx<'js>) -> rquickjs::Result<Value<'js>> {
        let case = match self {
            Self::Normal => "normal",
            Self::Busy => "busy",
            Self::Warning => "warning",
            Self::Error => "error",
        };
        case.into_js(ctx)
    }
}

impl<'js> IntoJs<'js> for wit::status_bar::Status {
    fn into_js(self, ctx: &Ctx<'js>) -> rquickjs::Result<Value<'js>> {
        let object = Object::new(ctx.clone())?;
        object.set("text", self.text.into_js(ctx)?)?;
        if let value @ Some(_) = self.tooltip {
            object.set(
                "tooltip",
                cv::from_option(ctx, value, |ctx, value| value.into_js(ctx))?,
            )?;
        }
        object.set("level", self.level.into_js(ctx)?)?;
        if let value @ Some(_) = self.command {
            object.set(
                "command",
                cv::from_option(ctx, value, |ctx, value| value.into_js(ctx))?,
            )?;
        }
        if let value @ Some(_) = self.icon {
            object.set(
                "icon",
                cv::from_option(ctx, value, |ctx, value| value.into_js(ctx))?,
            )?;
        }
        Ok(object.into_value())
    }
}

impl<'js> IntoJs<'js> for wit::status_bar::StatusItem {
    fn into_js(self, ctx: &Ctx<'js>) -> rquickjs::Result<Value<'js>> {
        let object = Object::new(ctx.clone())?;
        object.set("id", self.id.into_js(ctx)?)?;
        object.set("side", self.side.into_js(ctx)?)?;
        object.set("order", self.order.into_js(ctx)?)?;
        if let value @ Some(_) = self.initial {
            object.set(
                "initial",
                cv::from_option(ctx, value, |ctx, value| value.into_js(ctx))?,
            )?;
        }
        Ok(object.into_value())
    }
}

impl<'js> IntoJs<'js> for wit::status_bar::ProgressReport {
    fn into_js(self, ctx: &Ctx<'js>) -> rquickjs::Result<Value<'js>> {
        let object = Object::new(ctx.clone())?;
        if let value @ Some(_) = self.title {
            object.set(
                "title",
                cv::from_option(ctx, value, |ctx, value| value.into_js(ctx))?,
            )?;
        }
        if let value @ Some(_) = self.detail {
            object.set(
                "detail",
                cv::from_option(ctx, value, |ctx, value| value.into_js(ctx))?,
            )?;
        }
        if let value @ Some(_) = self.fraction {
            object.set(
                "fraction",
                cv::from_option(ctx, value, |ctx, value| value.into_js(ctx))?,
            )?;
        }
        object.set("stoppable", self.stoppable.into_js(ctx)?)?;
        Ok(object.into_value())
    }
}

impl<'js> IntoJs<'js> for wit::notifications::NotificationAction {
    fn into_js(self, ctx: &Ctx<'js>) -> rquickjs::Result<Value<'js>> {
        let object = Object::new(ctx.clone())?;
        object.set("titleKey", self.title_key.into_js(ctx)?)?;
        object.set("command", self.command.into_js(ctx)?)?;
        Ok(object.into_value())
    }
}

impl<'js> IntoJs<'js> for wit::notifications::Notification {
    fn into_js(self, ctx: &Ctx<'js>) -> rquickjs::Result<Value<'js>> {
        let object = Object::new(ctx.clone())?;
        object.set("id", self.id.into_js(ctx)?)?;
        object.set("severity", self.severity.into_js(ctx)?)?;
        object.set("textKey", self.text_key.into_js(ctx)?)?;
        object.set(
            "actions",
            cv::from_list(ctx, self.actions, |ctx, value| value.into_js(ctx))?,
        )?;
        Ok(object.into_value())
    }
}

impl<'js> IntoJs<'js> for wit::background::BackgroundTask {
    fn into_js(self, ctx: &Ctx<'js>) -> rquickjs::Result<Value<'js>> {
        let object = Object::new(ctx.clone())?;
        object.set("id", self.id.into_js(ctx)?)?;
        object.set("atStart", self.at_start.into_js(ctx)?)?;
        Ok(object.into_value())
    }
}

impl<'js> IntoJs<'js> for wit::processes::Process {
    fn into_js(self, ctx: &Ctx<'js>) -> rquickjs::Result<Value<'js>> {
        let object = Object::new(ctx.clone())?;
        object.set("id", self.id.into_js(ctx)?)?;
        Ok(object.into_value())
    }
}

impl<'js> IntoJs<'js> for wit::processes::EnvironmentVariable {
    fn into_js(self, ctx: &Ctx<'js>) -> rquickjs::Result<Value<'js>> {
        let object = Object::new(ctx.clone())?;
        object.set("name", self.name.into_js(ctx)?)?;
        if let value @ Some(_) = self.value {
            object.set(
                "value",
                cv::from_option(ctx, value, |ctx, value| value.into_js(ctx))?,
            )?;
        }
        Ok(object.into_value())
    }
}

impl<'js> IntoJs<'js> for wit::processes::TerminalSize {
    fn into_js(self, ctx: &Ctx<'js>) -> rquickjs::Result<Value<'js>> {
        let object = Object::new(ctx.clone())?;
        object.set("columns", self.columns.into_js(ctx)?)?;
        object.set("rows", self.rows.into_js(ctx)?)?;
        Ok(object.into_value())
    }
}

impl<'js> IntoJs<'js> for wit::processes::ProcessCommand {
    fn into_js(self, ctx: &Ctx<'js>) -> rquickjs::Result<Value<'js>> {
        let object = Object::new(ctx.clone())?;
        object.set("program", self.program.into_js(ctx)?)?;
        object.set(
            "arguments",
            cv::from_list(ctx, self.arguments, |ctx, value| value.into_js(ctx))?,
        )?;
        if let value @ Some(_) = self.directory {
            object.set(
                "directory",
                cv::from_option(ctx, value, |ctx, value| value.into_js(ctx))?,
            )?;
        }
        object.set(
            "environment",
            cv::from_list(ctx, self.environment, |ctx, value| value.into_js(ctx))?,
        )?;
        if let value @ Some(_) = self.argv0 {
            object.set(
                "argv0",
                cv::from_option(ctx, value, |ctx, value| value.into_js(ctx))?,
            )?;
        }
        if let value @ Some(_) = self.terminal {
            object.set(
                "terminal",
                cv::from_option(ctx, value, |ctx, value| value.into_js(ctx))?,
            )?;
        }
        Ok(object.into_value())
    }
}

impl<'js> IntoJs<'js> for wit::processes::ForegroundGroup {
    fn into_js(self, ctx: &Ctx<'js>) -> rquickjs::Result<Value<'js>> {
        let object = Object::new(ctx.clone())?;
        object.set("program", self.program.into_js(ctx)?)?;
        if let value @ Some(_) = self.directory {
            object.set(
                "directory",
                cv::from_option(ctx, value, |ctx, value| value.into_js(ctx))?,
            )?;
        }
        object.set("leader", self.leader.into_js(ctx)?)?;
        Ok(object.into_value())
    }
}

impl<'js> IntoJs<'js> for wit::processes::ProcessOutput {
    fn into_js(self, ctx: &Ctx<'js>) -> rquickjs::Result<Value<'js>> {
        match self {
            Self::Standard(value) => cv::case(ctx, "standard", Some(cv::from_bytes(ctx, value)?)),
            Self::Error(value) => cv::case(ctx, "error", Some(cv::from_bytes(ctx, value)?)),
            Self::Exited(value) => cv::case(
                ctx,
                "exited",
                Some(cv::from_option(ctx, value, |ctx, value| {
                    value.into_js(ctx)
                })?),
            ),
        }
    }
}

impl<'js> IntoJs<'js> for wit::downloads::DownloadContent {
    fn into_js(self, ctx: &Ctx<'js>) -> rquickjs::Result<Value<'js>> {
        let case = match self {
            Self::File => "file",
            Self::TarGz => "tar-gz",
        };
        case.into_js(ctx)
    }
}

impl<'js> IntoJs<'js> for wit::downloads::Download {
    fn into_js(self, ctx: &Ctx<'js>) -> rquickjs::Result<Value<'js>> {
        let object = Object::new(ctx.clone())?;
        object.set("id", self.id.into_js(ctx)?)?;
        object.set("url", self.url.into_js(ctx)?)?;
        object.set("sha512", self.sha512.into_js(ctx)?)?;
        object.set("content", self.content.into_js(ctx)?)?;
        Ok(object.into_value())
    }
}

impl<'js> IntoJs<'js> for wit::native_views::EditorView {
    fn into_js(self, ctx: &Ctx<'js>) -> rquickjs::Result<Value<'js>> {
        let object = Object::new(ctx.clone())?;
        object.set("id", self.id.into_js(ctx)?)?;
        Ok(object.into_value())
    }
}

impl<'js> IntoJs<'js> for wit::vcs::VcsProvider {
    fn into_js(self, ctx: &Ctx<'js>) -> rquickjs::Result<Value<'js>> {
        let object = Object::new(ctx.clone())?;
        object.set("id", self.id.into_js(ctx)?)?;
        if let value @ Some(_) = self.annotation_command {
            object.set(
                "annotationCommand",
                cv::from_option(ctx, value, |ctx, value| value.into_js(ctx))?,
            )?;
        }
        if let value @ Some(_) = self.diff_command {
            object.set(
                "diffCommand",
                cv::from_option(ctx, value, |ctx, value| value.into_js(ctx))?,
            )?;
        }
        object.set(
            "ignored",
            cv::from_list(ctx, self.ignored, |ctx, value| value.into_js(ctx))?,
        )?;
        Ok(object.into_value())
    }
}

impl<'js> IntoJs<'js> for wit::vcs::FileState {
    fn into_js(self, ctx: &Ctx<'js>) -> rquickjs::Result<Value<'js>> {
        let case = match self {
            Self::Added => "added",
            Self::Modified => "modified",
            Self::Deleted => "deleted",
            Self::Renamed => "renamed",
            Self::Untracked => "untracked",
            Self::Ignored => "ignored",
            Self::Conflicted => "conflicted",
        };
        case.into_js(ctx)
    }
}

impl<'js> IntoJs<'js> for wit::vcs::FileStatus {
    fn into_js(self, ctx: &Ctx<'js>) -> rquickjs::Result<Value<'js>> {
        let object = Object::new(ctx.clone())?;
        object.set("path", self.path.into_js(ctx)?)?;
        object.set("state", self.state.into_js(ctx)?)?;
        Ok(object.into_value())
    }
}

impl<'js> IntoJs<'js> for wit::vcs::FileBase {
    fn into_js(self, ctx: &Ctx<'js>) -> rquickjs::Result<Value<'js>> {
        let object = Object::new(ctx.clone())?;
        object.set("content", cv::from_bytes(ctx, self.content)?)?;
        object.set("revision", self.revision.into_js(ctx)?)?;
        Ok(object.into_value())
    }
}

impl<'js> IntoJs<'js> for wit::vcs::Annotation {
    fn into_js(self, ctx: &Ctx<'js>) -> rquickjs::Result<Value<'js>> {
        let object = Object::new(ctx.clone())?;
        object.set("lines", self.lines.into_js(ctx)?)?;
        object.set("revision", self.revision.into_js(ctx)?)?;
        object.set("author", self.author.into_js(ctx)?)?;
        object.set("time", cv::from_s64(ctx, self.time)?)?;
        object.set("summary", self.summary.into_js(ctx)?)?;
        Ok(object.into_value())
    }
}

impl<'js> IntoJs<'js> for wit::vcs::DirectoryChange {
    fn into_js(self, ctx: &Ctx<'js>) -> rquickjs::Result<Value<'js>> {
        let object = Object::new(ctx.clone())?;
        object.set("directory", self.directory.into_js(ctx)?)?;
        object.set(
            "paths",
            cv::from_list(ctx, self.paths, |ctx, value| value.into_js(ctx))?,
        )?;
        Ok(object.into_value())
    }
}

impl<'js> IntoJs<'js> for wit::vcs::VcsEvent {
    fn into_js(self, ctx: &Ctx<'js>) -> rquickjs::Result<Value<'js>> {
        match self {
            Self::Changed(value) => cv::case(
                ctx,
                "changed",
                Some(cv::from_list(ctx, value, |ctx, value| value.into_js(ctx))?),
            ),
            Self::Rescan(value) => cv::case(
                ctx,
                "rescan",
                Some(cv::from_list(ctx, value, |ctx, value| value.into_js(ctx))?),
            ),
        }
    }
}

impl<'js> IntoJs<'js> for wit::pick_lists::PickList {
    fn into_js(self, ctx: &Ctx<'js>) -> rquickjs::Result<Value<'js>> {
        let object = Object::new(ctx.clone())?;
        object.set("id", self.id.into_js(ctx)?)?;
        object.set("titleKey", self.title_key.into_js(ctx)?)?;
        if let value @ Some(_) = self.placeholder_key {
            object.set(
                "placeholderKey",
                cv::from_option(ctx, value, |ctx, value| value.into_js(ctx))?,
            )?;
        }
        Ok(object.into_value())
    }
}

impl<'js> IntoJs<'js> for wit::pick_lists::PickItem {
    fn into_js(self, ctx: &Ctx<'js>) -> rquickjs::Result<Value<'js>> {
        let object = Object::new(ctx.clone())?;
        object.set("label", self.label.into_js(ctx)?)?;
        if let value @ Some(_) = self.detail {
            object.set(
                "detail",
                cv::from_option(ctx, value, |ctx, value| value.into_js(ctx))?,
            )?;
        }
        if let value @ Some(_) = self.icon {
            object.set(
                "icon",
                cv::from_option(ctx, value, |ctx, value| value.into_js(ctx))?,
            )?;
        }
        if let value @ Some(_) = self.group_key {
            object.set(
                "groupKey",
                cv::from_option(ctx, value, |ctx, value| value.into_js(ctx))?,
            )?;
        }
        object.set("pinned", self.pinned.into_js(ctx)?)?;
        object.set("command", self.command.into_js(ctx)?)?;
        Ok(object.into_value())
    }
}

impl<'js> IntoJs<'js> for wit::pick_lists::PickAnchor {
    fn into_js(self, ctx: &Ctx<'js>) -> rquickjs::Result<Value<'js>> {
        match self {
            Self::Center => cv::case(ctx, "center", None),
            Self::StatusItem(value) => cv::case(ctx, "status-item", Some(value.into_js(ctx)?)),
        }
    }
}

impl<'js> IntoJs<'js> for wit::dialogs::TextPrompt {
    fn into_js(self, ctx: &Ctx<'js>) -> rquickjs::Result<Value<'js>> {
        let object = Object::new(ctx.clone())?;
        object.set("id", self.id.into_js(ctx)?)?;
        object.set("titleKey", self.title_key.into_js(ctx)?)?;
        if let value @ Some(_) = self.placeholder_key {
            object.set(
                "placeholderKey",
                cv::from_option(ctx, value, |ctx, value| value.into_js(ctx))?,
            )?;
        }
        object.set("command", self.command.into_js(ctx)?)?;
        Ok(object.into_value())
    }
}

impl<'js> IntoJs<'js> for wit::dialogs::Confirmation {
    fn into_js(self, ctx: &Ctx<'js>) -> rquickjs::Result<Value<'js>> {
        let object = Object::new(ctx.clone())?;
        object.set("id", self.id.into_js(ctx)?)?;
        object.set("titleKey", self.title_key.into_js(ctx)?)?;
        object.set("textKey", self.text_key.into_js(ctx)?)?;
        object.set("confirmKey", self.confirm_key.into_js(ctx)?)?;
        object.set("command", self.command.into_js(ctx)?)?;
        Ok(object.into_value())
    }
}

impl<'js> IntoJs<'js> for wit::terminals::TerminalProvider {
    fn into_js(self, ctx: &Ctx<'js>) -> rquickjs::Result<Value<'js>> {
        let object = Object::new(ctx.clone())?;
        object.set("id", self.id.into_js(ctx)?)?;
        Ok(object.into_value())
    }
}

impl<'js> IntoJs<'js> for wit::storage::Store {
    fn into_js(self, ctx: &Ctx<'js>) -> rquickjs::Result<Value<'js>> {
        let case = match self {
            Self::Global => "global",
            Self::Project => "project",
        };
        case.into_js(ctx)
    }
}

impl<'js> IntoJs<'js> for wit::themes::Appearance {
    fn into_js(self, ctx: &Ctx<'js>) -> rquickjs::Result<Value<'js>> {
        let case = match self {
            Self::Light => "light",
            Self::Dark => "dark",
        };
        case.into_js(ctx)
    }
}

impl<'js> IntoJs<'js> for wit::themes::Color {
    fn into_js(self, ctx: &Ctx<'js>) -> rquickjs::Result<Value<'js>> {
        let object = Object::new(ctx.clone())?;
        object.set("red", self.red.into_js(ctx)?)?;
        object.set("green", self.green.into_js(ctx)?)?;
        object.set("blue", self.blue.into_js(ctx)?)?;
        object.set("alpha", self.alpha.into_js(ctx)?)?;
        Ok(object.into_value())
    }
}

impl<'js> IntoJs<'js> for wit::themes::ColorRole {
    fn into_js(self, ctx: &Ctx<'js>) -> rquickjs::Result<Value<'js>> {
        let case = match self {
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
        };
        case.into_js(ctx)
    }
}

impl<'js> IntoJs<'js> for wit::themes::ThemeColor {
    fn into_js(self, ctx: &Ctx<'js>) -> rquickjs::Result<Value<'js>> {
        let object = Object::new(ctx.clone())?;
        object.set("role", self.role.into_js(ctx)?)?;
        object.set("color", self.color.into_js(ctx)?)?;
        Ok(object.into_value())
    }
}

impl<'js> IntoJs<'js> for wit::themes::Theme {
    fn into_js(self, ctx: &Ctx<'js>) -> rquickjs::Result<Value<'js>> {
        let object = Object::new(ctx.clone())?;
        object.set("id", self.id.into_js(ctx)?)?;
        object.set("nameKey", self.name_key.into_js(ctx)?)?;
        object.set("appearance", self.appearance.into_js(ctx)?)?;
        object.set(
            "colors",
            cv::from_list(ctx, self.colors, |ctx, value| value.into_js(ctx))?,
        )?;
        Ok(object.into_value())
    }
}

impl<'js> IntoJs<'js> for wit::decorations::DecorationSource {
    fn into_js(self, ctx: &Ctx<'js>) -> rquickjs::Result<Value<'js>> {
        let object = Object::new(ctx.clone())?;
        object.set("id", self.id.into_js(ctx)?)?;
        Ok(object.into_value())
    }
}

impl<'js> IntoJs<'js> for wit::decorations::Underline {
    fn into_js(self, ctx: &Ctx<'js>) -> rquickjs::Result<Value<'js>> {
        let object = Object::new(ctx.clone())?;
        object.set("wavy", self.wavy.into_js(ctx)?)?;
        object.set("color", self.color.into_js(ctx)?)?;
        Ok(object.into_value())
    }
}

impl<'js> IntoJs<'js> for wit::decorations::GutterIcon {
    fn into_js(self, ctx: &Ctx<'js>) -> rquickjs::Result<Value<'js>> {
        let object = Object::new(ctx.clone())?;
        object.set("icon", self.icon.into_js(ctx)?)?;
        if let value @ Some(_) = self.tooltip {
            object.set(
                "tooltip",
                cv::from_option(ctx, value, |ctx, value| value.into_js(ctx))?,
            )?;
        }
        if let value @ Some(_) = self.command {
            object.set(
                "command",
                cv::from_option(ctx, value, |ctx, value| value.into_js(ctx))?,
            )?;
        }
        Ok(object.into_value())
    }
}

impl<'js> IntoJs<'js> for wit::decorations::DecorationKind {
    fn into_js(self, ctx: &Ctx<'js>) -> rquickjs::Result<Value<'js>> {
        match self {
            Self::Underline(value) => cv::case(ctx, "underline", Some(value.into_js(ctx)?)),
            Self::Strikethrough => cv::case(ctx, "strikethrough", None),
            Self::Faded => cv::case(ctx, "faded", None),
            Self::TextColor(value) => cv::case(ctx, "text-color", Some(value.into_js(ctx)?)),
            Self::Background(value) => cv::case(ctx, "background", Some(value.into_js(ctx)?)),
            Self::GutterIcon(value) => cv::case(ctx, "gutter-icon", Some(value.into_js(ctx)?)),
            Self::Ruler(value) => cv::case(ctx, "ruler", Some(value.into_js(ctx)?)),
        }
    }
}

impl<'js> IntoJs<'js> for wit::decorations::Decoration {
    fn into_js(self, ctx: &Ctx<'js>) -> rquickjs::Result<Value<'js>> {
        let object = Object::new(ctx.clone())?;
        object.set("range", self.range.into_js(ctx)?)?;
        object.set("kind", self.kind.into_js(ctx)?)?;
        Ok(object.into_value())
    }
}

impl<'js> IntoJs<'js> for wit::plugins::PluginOrigin {
    fn into_js(self, ctx: &Ctx<'js>) -> rquickjs::Result<Value<'js>> {
        let case = match self {
            Self::BuiltIn => "built-in",
            Self::Global => "global",
            Self::Project => "project",
        };
        case.into_js(ctx)
    }
}

impl<'js> IntoJs<'js> for wit::plugins::PluginState {
    fn into_js(self, ctx: &Ctx<'js>) -> rquickjs::Result<Value<'js>> {
        match self {
            Self::Found => cv::case(ctx, "found", None),
            Self::Sleeping => cv::case(ctx, "sleeping", None),
            Self::WaitsForWindow => cv::case(ctx, "waits-for-window", None),
            Self::Running => cv::case(ctx, "running", None),
            Self::WaitsForPermissions => cv::case(ctx, "waits-for-permissions", None),
            Self::Failed(value) => cv::case(ctx, "failed", Some(value.into_js(ctx)?)),
            Self::Disabled => cv::case(ctx, "disabled", None),
            Self::SafeMode => cv::case(ctx, "safe-mode", None),
            Self::UntrustedProject => cv::case(ctx, "untrusted-project", None),
        }
    }
}

impl<'js> IntoJs<'js> for wit::plugins::PluginAccount {
    fn into_js(self, ctx: &Ctx<'js>) -> rquickjs::Result<Value<'js>> {
        let object = Object::new(ctx.clone())?;
        object.set("calls", cv::from_u64(ctx, self.calls)?)?;
        object.set("errors", cv::from_u64(ctx, self.errors)?)?;
        object.set(
            "totalMicroseconds",
            cv::from_u64(ctx, self.total_microseconds)?,
        )?;
        object.set(
            "worstMicroseconds",
            cv::from_u64(ctx, self.worst_microseconds)?,
        )?;
        if let value @ Some(_) = self.memory_bytes {
            object.set(
                "memoryBytes",
                cv::from_option(ctx, value, |ctx, value| cv::from_u64(ctx, value))?,
            )?;
        }
        object.set("reloads", cv::from_u64(ctx, self.reloads)?)?;
        if let value @ Some(_) = self.last_error {
            object.set(
                "lastError",
                cv::from_option(ctx, value, |ctx, value| value.into_js(ctx))?,
            )?;
        }
        if let value @ Some(_) = self.code_microseconds {
            object.set(
                "codeMicroseconds",
                cv::from_option(ctx, value, |ctx, value| cv::from_u64(ctx, value))?,
            )?;
        }
        if let value @ Some(_) = self.busiest_code_microseconds {
            object.set(
                "busiestCodeMicroseconds",
                cv::from_option(ctx, value, |ctx, value| cv::from_u64(ctx, value))?,
            )?;
        }
        Ok(object.into_value())
    }
}

impl<'js> IntoJs<'js> for wit::plugins::PortState {
    fn into_js(self, ctx: &Ctx<'js>) -> rquickjs::Result<Value<'js>> {
        match self {
            Self::None => cv::case(ctx, "none", None),
            Self::Suggested => cv::case(ctx, "suggested", None),
            Self::Project => cv::case(ctx, "project", None),
            Self::Active => cv::case(ctx, "active", None),
            Self::Stale(value) => cv::case(ctx, "stale", Some(value.into_js(ctx)?)),
            Self::FellBack(value) => cv::case(ctx, "fell-back", Some(value.into_js(ctx)?)),
        }
    }
}

impl<'js> IntoJs<'js> for wit::plugins::PermissionLine {
    fn into_js(self, ctx: &Ctx<'js>) -> rquickjs::Result<Value<'js>> {
        let object = Object::new(ctx.clone())?;
        object.set("text", self.text.into_js(ctx)?)?;
        object.set("granted", self.granted.into_js(ctx)?)?;
        object.set("new", self.new.into_js(ctx)?)?;
        object.set("dangerous", self.dangerous.into_js(ctx)?)?;
        Ok(object.into_value())
    }
}

impl<'js> IntoJs<'js> for wit::plugins::PluginSummary {
    fn into_js(self, ctx: &Ctx<'js>) -> rquickjs::Result<Value<'js>> {
        let object = Object::new(ctx.clone())?;
        object.set("id", self.id.into_js(ctx)?)?;
        object.set("name", self.name.into_js(ctx)?)?;
        if let value @ Some(_) = self.author {
            object.set(
                "author",
                cv::from_option(ctx, value, |ctx, value| value.into_js(ctx))?,
            )?;
        }
        if let value @ Some(_) = self.version {
            object.set(
                "version",
                cv::from_option(ctx, value, |ctx, value| value.into_js(ctx))?,
            )?;
        }
        object.set("origin", self.origin.into_js(ctx)?)?;
        object.set("state", self.state.into_js(ctx)?)?;
        object.set("frozen", self.frozen.into_js(ctx)?)?;
        object.set("draftDiffers", self.draft_differs.into_js(ctx)?)?;
        if let value @ Some(_) = self.folder {
            object.set(
                "folder",
                cv::from_option(ctx, value, |ctx, value| value.into_js(ctx))?,
            )?;
        }
        if let value @ Some(_) = self.owner {
            object.set(
                "owner",
                cv::from_option(ctx, value, |ctx, value| value.into_js(ctx))?,
            )?;
        }
        object.set(
            "problems",
            cv::from_list(ctx, self.problems, |ctx, value| value.into_js(ctx))?,
        )?;
        object.set(
            "permissions",
            cv::from_list(ctx, self.permissions, |ctx, value| value.into_js(ctx))?,
        )?;
        object.set("asking", self.asking.into_js(ctx)?)?;
        object.set("account", self.account.into_js(ctx)?)?;
        if let value @ Some(_) = self.recording {
            object.set(
                "recording",
                cv::from_option(ctx, value, |ctx, value| value.into_js(ctx))?,
            )?;
        }
        object.set("port", self.port.into_js(ctx)?)?;
        Ok(object.into_value())
    }
}

impl<'js> IntoJs<'js> for wit::plugins::ConsoleLevel {
    fn into_js(self, ctx: &Ctx<'js>) -> rquickjs::Result<Value<'js>> {
        let case = match self {
            Self::Debug => "debug",
            Self::Info => "info",
            Self::Warn => "warn",
            Self::Error => "error",
        };
        case.into_js(ctx)
    }
}

impl<'js> IntoJs<'js> for wit::plugins::ConsoleEntry {
    fn into_js(self, ctx: &Ctx<'js>) -> rquickjs::Result<Value<'js>> {
        let object = Object::new(ctx.clone())?;
        object.set("level", self.level.into_js(ctx)?)?;
        object.set("text", self.text.into_js(ctx)?)?;
        Ok(object.into_value())
    }
}

/// From values of JavaScript; errors name the place in the value. Every type has one, also the ones
/// that only the host gives.
#[allow(dead_code)]
pub mod from_js {
    use super::*;

    pub fn text_position<'js>(ctx: &Ctx<'js>, value: Value<'js>) -> Conv<wit::text::Position> {
        let object = cv::object(ctx, value)?;
        Ok(wit::text::Position {
            line: cv::field(ctx, &object, "line", |ctx, value| {
                cv::to_int::<u32>(ctx, value)
            })?,
            character: cv::field(ctx, &object, "character", |ctx, value| {
                cv::to_int::<u32>(ctx, value)
            })?,
        })
    }

    /// From `start` up to and not including `end`, which is not before `start`.
    pub fn text_range<'js>(ctx: &Ctx<'js>, value: Value<'js>) -> Conv<wit::text::Range> {
        let object = cv::object(ctx, value)?;
        Ok(wit::text::Range {
            start: cv::field(ctx, &object, "start", |ctx, value| {
                from_js::text_position(ctx, value)
            })?,
            end: cv::field(ctx, &object, "end", |ctx, value| {
                from_js::text_position(ctx, value)
            })?,
        })
    }

    /// A replacement of a range; an empty range is an insertion, an empty text a deletion. Where the core
    /// makes an edit, the line breaks of the new text, whatever they are, become the ones of the file.
    pub fn text_text_edit<'js>(ctx: &Ctx<'js>, value: Value<'js>) -> Conv<wit::text::TextEdit> {
        let object = cv::object(ctx, value)?;
        Ok(wit::text::TextEdit {
            range: cv::field(ctx, &object, "range", |ctx, value| {
                from_js::text_range(ctx, value)
            })?,
            new_text: cv::field(ctx, &object, "newText", |ctx, value| {
                cv::to_string(ctx, value)
            })?,
        })
    }

    /// A part of a text of one line, such as a label: UTF-16 code units from the start of it, up to and
    /// not including `end`.
    pub fn text_span<'js>(ctx: &Ctx<'js>, value: Value<'js>) -> Conv<wit::text::Span> {
        let object = cv::object(ctx, value)?;
        Ok(wit::text::Span {
            start: cv::field(ctx, &object, "start", |ctx, value| {
                cv::to_int::<u32>(ctx, value)
            })?,
            end: cv::field(ctx, &object, "end", |ctx, value| {
                cv::to_int::<u32>(ctx, value)
            })?,
        })
    }

    /// A place in a file of a plugin.
    pub fn errors_source_place<'js>(
        ctx: &Ctx<'js>,
        value: Value<'js>,
    ) -> Conv<wit::errors::SourcePlace> {
        let object = cv::object(ctx, value)?;
        Ok(wit::errors::SourcePlace {
            path: cv::field(ctx, &object, "path", |ctx, value| cv::to_string(ctx, value))?,
            position: cv::field(ctx, &object, "position", |ctx, value| {
                from_js::text_position(ctx, value)
            })?,
        })
    }

    /// An error that a person or an agent can act on. The texts are English diagnostics, not
    /// texts of the interface.
    pub fn errors_api_error<'js>(ctx: &Ctx<'js>, value: Value<'js>) -> Conv<wit::errors::ApiError> {
        let object = cv::object(ctx, value)?;
        Ok(wit::errors::ApiError {
            code: cv::field(ctx, &object, "code", |ctx, value| cv::to_string(ctx, value))?,
            place: cv::field(ctx, &object, "place", |ctx, value| {
                cv::to_string(ctx, value)
            })?,
            message: cv::field(ctx, &object, "message", |ctx, value| {
                cv::to_string(ctx, value)
            })?,
            expected: cv::field(ctx, &object, "expected", |ctx, value| {
                cv::to_string(ctx, value)
            })?,
            fix: cv::field(ctx, &object, "fix", |ctx, value| cv::to_string(ctx, value))?,
            source: cv::field(ctx, &object, "source", |ctx, value| {
                cv::to_option(ctx, value, |ctx, value| {
                    from_js::errors_source_place(ctx, value)
                })
            })?,
        })
    }

    /// The type of a setting or of a command argument.
    pub fn values_value_kind<'js>(
        ctx: &Ctx<'js>,
        value: Value<'js>,
    ) -> Conv<wit::values::ValueKind> {
        let case = cv::enum_case(ctx, value)?;
        match case.as_str() {
            "boolean" => Ok(wit::values::ValueKind::Boolean),
            "integer" => Ok(wit::values::ValueKind::Integer),
            "number" => Ok(wit::values::ValueKind::Number),
            "text" => Ok(wit::values::ValueKind::Text),
            "texts" => Ok(wit::values::ValueKind::Texts),
            other => Err(cv::unknown_case(
                "",
                other,
                &["boolean", "integer", "number", "text", "texts"],
            )),
        }
    }

    /// The value of a setting or of a command argument.
    pub fn values_value<'js>(ctx: &Ctx<'js>, value: Value<'js>) -> Conv<wit::values::Value> {
        let (tag, value) = cv::variant(ctx, value)?;
        match tag.as_str() {
            "boolean" => Ok(wit::values::Value::Boolean(cv::payload(
                ctx,
                value,
                |ctx, value| cv::to_bool(ctx, value),
            )?)),
            "integer" => Ok(wit::values::Value::Integer(cv::payload(
                ctx,
                value,
                |ctx, value| cv::to_s64(ctx, value),
            )?)),
            "number" => Ok(wit::values::Value::Number(cv::payload(
                ctx,
                value,
                |ctx, value| cv::to_f64(ctx, value),
            )?)),
            "text" => Ok(wit::values::Value::Text(cv::payload(
                ctx,
                value,
                |ctx, value| cv::to_string(ctx, value),
            )?)),
            "texts" => Ok(wit::values::Value::Texts(cv::payload(
                ctx,
                value,
                |ctx, value| cv::to_list(ctx, value, |ctx, value| cv::to_string(ctx, value)),
            )?)),
            other => Err(cv::unknown_case(
                "tag",
                other,
                &["boolean", "integer", "number", "text", "texts"],
            )),
        }
    }

    pub fn texts_message_argument<'js>(
        ctx: &Ctx<'js>,
        value: Value<'js>,
    ) -> Conv<wit::texts::MessageArgument> {
        let object = cv::object(ctx, value)?;
        Ok(wit::texts::MessageArgument {
            name: cv::field(ctx, &object, "name", |ctx, value| cv::to_string(ctx, value))?,
            value: cv::field(ctx, &object, "value", |ctx, value| {
                cv::to_string(ctx, value)
            })?,
        })
    }

    /// A text of the plugin's string resources. `%{name}` in it is replaced with the value of the
    /// argument `name`. The values are data, such as the name of a file or a version: they are shown as
    /// they are.
    pub fn texts_message<'js>(ctx: &Ctx<'js>, value: Value<'js>) -> Conv<wit::texts::Message> {
        let object = cv::object(ctx, value)?;
        Ok(wit::texts::Message {
            key: cv::field(ctx, &object, "key", |ctx, value| cv::to_string(ctx, value))?,
            arguments: cv::field(ctx, &object, "arguments", |ctx, value| {
                cv::to_list(ctx, value, |ctx, value| {
                    from_js::texts_message_argument(ctx, value)
                })
            })?,
        })
    }

    /// What a node of a tree, an item of a list, a cell of a table or a choice says.
    pub fn texts_label<'js>(ctx: &Ctx<'js>, value: Value<'js>) -> Conv<wit::texts::Label> {
        let (tag, value) = cv::variant(ctx, value)?;
        match tag.as_str() {
            "message" => Ok(wit::texts::Label::Message(cv::payload(
                ctx,
                value,
                |ctx, value| from_js::texts_message(ctx, value),
            )?)),
            "data" => Ok(wit::texts::Label::Data(cv::payload(
                ctx,
                value,
                |ctx, value| cv::to_string(ctx, value),
            )?)),
            other => Err(cv::unknown_case("tag", other, &["message", "data"])),
        }
    }

    pub fn documents_indentation<'js>(
        ctx: &Ctx<'js>,
        value: Value<'js>,
    ) -> Conv<wit::documents::Indentation> {
        let object = cv::object(ctx, value)?;
        Ok(wit::documents::Indentation {
            size: cv::field(ctx, &object, "size", |ctx, value| {
                cv::to_int::<u32>(ctx, value)
            })?,
            tabs: cv::field(ctx, &object, "tabs", |ctx, value| cv::to_bool(ctx, value))?,
        })
    }

    /// An open file.
    pub fn documents_document<'js>(
        ctx: &Ctx<'js>,
        value: Value<'js>,
    ) -> Conv<wit::documents::Document> {
        let object = cv::object(ctx, value)?;
        Ok(wit::documents::Document {
            path: cv::field(ctx, &object, "path", |ctx, value| cv::to_string(ctx, value))?,
            language: cv::field(ctx, &object, "language", |ctx, value| {
                cv::to_string(ctx, value)
            })?,
            version: cv::field(ctx, &object, "version", |ctx, value| {
                cv::to_int::<u32>(ctx, value)
            })?,
            indentation: cv::field(ctx, &object, "indentation", |ctx, value| {
                from_js::documents_indentation(ctx, value)
            })?,
        })
    }

    pub fn documents_document_text<'js>(
        ctx: &Ctx<'js>,
        value: Value<'js>,
    ) -> Conv<wit::documents::DocumentText> {
        let object = cv::object(ctx, value)?;
        Ok(wit::documents::DocumentText {
            version: cv::field(ctx, &object, "version", |ctx, value| {
                cv::to_int::<u32>(ctx, value)
            })?,
            text: cv::field(ctx, &object, "text", |ctx, value| cv::to_string(ctx, value))?,
        })
    }

    /// The change of a text from one version to another. Changes are joined while the plugin handles an
    /// earlier event, so the versions may be more than one apart.
    ///
    /// A plugin with a copy of the text compares the versions. `version` not newer than its copy: it has
    /// the change already, because `text` gave it. `previous-version` other than the one of its copy: it
    /// missed something and takes the text anew.
    pub fn documents_document_change<'js>(
        ctx: &Ctx<'js>,
        value: Value<'js>,
    ) -> Conv<wit::documents::DocumentChange> {
        let object = cv::object(ctx, value)?;
        Ok(wit::documents::DocumentChange {
            path: cv::field(ctx, &object, "path", |ctx, value| cv::to_string(ctx, value))?,
            previous_version: cv::field(ctx, &object, "previousVersion", |ctx, value| {
                cv::to_int::<u32>(ctx, value)
            })?,
            version: cv::field(ctx, &object, "version", |ctx, value| {
                cv::to_int::<u32>(ctx, value)
            })?,
            edits: cv::field(ctx, &object, "edits", |ctx, value| {
                cv::to_option(ctx, value, |ctx, value| {
                    cv::to_list(ctx, value, |ctx, value| from_js::text_text_edit(ctx, value))
                })
            })?,
        })
    }

    /// The edits of one file. All ranges are in the same text, the one before the edits; the edits do not
    /// overlap. Insertions at the same position are made in the order of the list, and before a replacement
    /// that starts there.
    pub fn documents_document_edits<'js>(
        ctx: &Ctx<'js>,
        value: Value<'js>,
    ) -> Conv<wit::documents::DocumentEdits> {
        let object = cv::object(ctx, value)?;
        Ok(wit::documents::DocumentEdits {
            path: cv::field(ctx, &object, "path", |ctx, value| cv::to_string(ctx, value))?,
            version: cv::field(ctx, &object, "version", |ctx, value| {
                cv::to_option(ctx, value, |ctx, value| cv::to_int::<u32>(ctx, value))
            })?,
            edits: cv::field(ctx, &object, "edits", |ctx, value| {
                cv::to_list(ctx, value, |ctx, value| from_js::text_text_edit(ctx, value))
            })?,
        })
    }

    /// Where the user is.
    pub fn documents_active_editor<'js>(
        ctx: &Ctx<'js>,
        value: Value<'js>,
    ) -> Conv<wit::documents::ActiveEditor> {
        let object = cv::object(ctx, value)?;
        Ok(wit::documents::ActiveEditor {
            path: cv::field(ctx, &object, "path", |ctx, value| cv::to_string(ctx, value))?,
            version: cv::field(ctx, &object, "version", |ctx, value| {
                cv::to_int::<u32>(ctx, value)
            })?,
            selection: cv::field(ctx, &object, "selection", |ctx, value| {
                from_js::text_range(ctx, value)
            })?,
            caret: cv::field(ctx, &object, "caret", |ctx, value| {
                from_js::text_position(ctx, value)
            })?,
        })
    }

    /// Something that happened to an open document, see `document-handler.event`.
    ///
    /// When its file gets another name on the disk, the document is closed and opened with that name; when
    /// the file is deleted, the document stays open, with changes that are not saved.
    pub fn documents_document_event<'js>(
        ctx: &Ctx<'js>,
        value: Value<'js>,
    ) -> Conv<wit::documents::DocumentEvent> {
        let (tag, value) = cv::variant(ctx, value)?;
        match tag.as_str() {
            "opened" => Ok(wit::documents::DocumentEvent::Opened(cv::payload(
                ctx,
                value,
                |ctx, value| from_js::documents_document(ctx, value),
            )?)),
            "changed" => Ok(wit::documents::DocumentEvent::Changed(cv::payload(
                ctx,
                value,
                |ctx, value| from_js::documents_document_change(ctx, value),
            )?)),
            "indentation-changed" => Ok(wit::documents::DocumentEvent::IndentationChanged(
                cv::payload(ctx, value, |ctx, value| {
                    from_js::documents_document(ctx, value)
                })?,
            )),
            "saved" => Ok(wit::documents::DocumentEvent::Saved(cv::payload(
                ctx,
                value,
                |ctx, value| from_js::documents_document(ctx, value),
            )?)),
            "closed" => Ok(wit::documents::DocumentEvent::Closed(cv::payload(
                ctx,
                value,
                |ctx, value| cv::to_string(ctx, value),
            )?)),
            "lost" => Ok(wit::documents::DocumentEvent::Lost),
            "selection-changed" => Ok(wit::documents::DocumentEvent::SelectionChanged(
                cv::payload(ctx, value, |ctx, value| {
                    from_js::documents_active_editor(ctx, value)
                })?,
            )),
            other => Err(cv::unknown_case(
                "tag",
                other,
                &[
                    "opened",
                    "changed",
                    "indentation-changed",
                    "saved",
                    "closed",
                    "lost",
                    "selection-changed",
                ],
            )),
        }
    }

    /// An opening and a closing part, each not empty.
    pub fn languages_delimiters<'js>(
        ctx: &Ctx<'js>,
        value: Value<'js>,
    ) -> Conv<wit::languages::Delimiters> {
        let object = cv::object(ctx, value)?;
        Ok(wit::languages::Delimiters {
            open: cv::field(ctx, &object, "open", |ctx, value| cv::to_string(ctx, value))?,
            close: cv::field(ctx, &object, "close", |ctx, value| {
                cv::to_string(ctx, value)
            })?,
        })
    }

    /// A grammar of tree-sitter and its queries in the folder of the plugin; paths relative to the folder, `/`
    /// between the names, without `.` and `..` (`languages.invalid-grammar`). The host runs it in WASM with the
    /// limits of a plugin: no code of a plugin runs natively.
    pub fn languages_grammar<'js>(
        ctx: &Ctx<'js>,
        value: Value<'js>,
    ) -> Conv<wit::languages::Grammar> {
        let object = cv::object(ctx, value)?;
        Ok(wit::languages::Grammar {
            module: cv::field(ctx, &object, "module", |ctx, value| {
                cv::to_string(ctx, value)
            })?,
            highlights: cv::field(ctx, &object, "highlights", |ctx, value| {
                cv::to_string(ctx, value)
            })?,
            folds: cv::field(ctx, &object, "folds", |ctx, value| {
                cv::to_option(ctx, value, |ctx, value| cv::to_string(ctx, value))
            })?,
            structure: cv::field(ctx, &object, "structure", |ctx, value| {
                cv::to_option(ctx, value, |ctx, value| cv::to_string(ctx, value))
            })?,
            injections: cv::field(ctx, &object, "injections", |ctx, value| {
                cv::to_option(ctx, value, |ctx, value| cv::to_string(ctx, value))
            })?,
        })
    }

    /// A language of documents that the core does not have, such as TOML. A file gets it by its name,
    /// see `documents.language-of`; the editor colors it with the grammar, the language servers of it and the
    /// listeners to it are told about it.
    pub fn languages_language<'js>(
        ctx: &Ctx<'js>,
        value: Value<'js>,
    ) -> Conv<wit::languages::Language> {
        let object = cv::object(ctx, value)?;
        Ok(wit::languages::Language {
            id: cv::field(ctx, &object, "id", |ctx, value| cv::to_string(ctx, value))?,
            name_key: cv::field(ctx, &object, "nameKey", |ctx, value| {
                cv::to_string(ctx, value)
            })?,
            extensions: cv::field(ctx, &object, "extensions", |ctx, value| {
                cv::to_list(ctx, value, |ctx, value| cv::to_string(ctx, value))
            })?,
            file_names: cv::field(ctx, &object, "fileNames", |ctx, value| {
                cv::to_list(ctx, value, |ctx, value| cv::to_string(ctx, value))
            })?,
            comment: cv::field(ctx, &object, "comment", |ctx, value| {
                cv::to_option(ctx, value, |ctx, value| cv::to_string(ctx, value))
            })?,
            block_comment: cv::field(ctx, &object, "blockComment", |ctx, value| {
                cv::to_option(ctx, value, |ctx, value| {
                    from_js::languages_delimiters(ctx, value)
                })
            })?,
            brackets: cv::field(ctx, &object, "brackets", |ctx, value| {
                cv::to_list(ctx, value, |ctx, value| {
                    from_js::languages_delimiters(ctx, value)
                })
            })?,
            auto_closing: cv::field(ctx, &object, "autoClosing", |ctx, value| {
                cv::to_list(ctx, value, |ctx, value| {
                    from_js::languages_delimiters(ctx, value)
                })
            })?,
            grammar: cv::field(ctx, &object, "grammar", |ctx, value| {
                cv::to_option(ctx, value, |ctx, value| {
                    from_js::languages_grammar(ctx, value)
                })
            })?,
        })
    }

    /// What a provider can be asked, a function of `language-handler` each.
    pub fn languages_feature<'js>(
        ctx: &Ctx<'js>,
        value: Value<'js>,
    ) -> Conv<wit::languages::Feature> {
        let case = cv::enum_case(ctx, value)?;
        match case.as_str() {
            "completion" => Ok(wit::languages::Feature::Completion),
            "hover" => Ok(wit::languages::Feature::Hover),
            "signatures" => Ok(wit::languages::Feature::Signatures),
            "declaration" => Ok(wit::languages::Feature::Declaration),
            "implementation" => Ok(wit::languages::Feature::Implementation),
            "type-definition" => Ok(wit::languages::Feature::TypeDefinition),
            "usages" => Ok(wit::languages::Feature::Usages),
            "rename" => Ok(wit::languages::Feature::Rename),
            "code-actions" => Ok(wit::languages::Feature::CodeActions),
            "formatting" => Ok(wit::languages::Feature::Formatting),
            "document-symbols" => Ok(wit::languages::Feature::DocumentSymbols),
            "line-marks" => Ok(wit::languages::Feature::LineMarks),
            "document-highlights" => Ok(wit::languages::Feature::DocumentHighlights),
            "completion-stops" => Ok(wit::languages::Feature::CompletionStops),
            "inlay-hints" => Ok(wit::languages::Feature::InlayHints),
            "call-hierarchy" => Ok(wit::languages::Feature::CallHierarchy),
            "type-hierarchy" => Ok(wit::languages::Feature::TypeHierarchy),
            "code-action-previews" => Ok(wit::languages::Feature::CodeActionPreviews),
            "members" => Ok(wit::languages::Feature::Members),
            "source-definitions" => Ok(wit::languages::Feature::SourceDefinitions),
            other => Err(cv::unknown_case(
                "",
                other,
                &[
                    "completion",
                    "hover",
                    "signatures",
                    "declaration",
                    "implementation",
                    "type-definition",
                    "usages",
                    "rename",
                    "code-actions",
                    "formatting",
                    "document-symbols",
                    "line-marks",
                    "document-highlights",
                    "completion-stops",
                    "inlay-hints",
                    "call-hierarchy",
                    "type-hierarchy",
                    "code-action-previews",
                    "members",
                    "source-definitions",
                ],
            )),
        }
    }

    /// What a plugin knows about the code in some languages; the core asks it with the functions of
    /// `language-handler` that its features name. A provider of a third-party plugin has no feature or only
    /// `code-actions`: it publishes diagnostics (`diagnostics.publish`) as the id of the provider and gives the quick
    /// fixes of them; completions, navigation and the rest come from language servers (`language-server`).
    pub fn languages_language_provider<'js>(
        ctx: &Ctx<'js>,
        value: Value<'js>,
    ) -> Conv<wit::languages::LanguageProvider> {
        let object = cv::object(ctx, value)?;
        Ok(wit::languages::LanguageProvider {
            id: cv::field(ctx, &object, "id", |ctx, value| cv::to_string(ctx, value))?,
            languages: cv::field(ctx, &object, "languages", |ctx, value| {
                cv::to_list(ctx, value, |ctx, value| cv::to_string(ctx, value))
            })?,
            features: cv::field(ctx, &object, "features", |ctx, value| {
                cv::to_list(ctx, value, |ctx, value| {
                    from_js::languages_feature(ctx, value)
                })
            })?,
            completion_triggers: cv::field(ctx, &object, "completionTriggers", |ctx, value| {
                cv::to_list(ctx, value, |ctx, value| cv::to_string(ctx, value))
            })?,
            signature_triggers: cv::field(ctx, &object, "signatureTriggers", |ctx, value| {
                cv::to_list(ctx, value, |ctx, value| cv::to_string(ctx, value))
            })?,
        })
    }

    /// What the user asks about.
    pub fn languages_place<'js>(ctx: &Ctx<'js>, value: Value<'js>) -> Conv<wit::languages::Place> {
        let object = cv::object(ctx, value)?;
        Ok(wit::languages::Place {
            document: cv::field(ctx, &object, "document", |ctx, value| {
                from_js::documents_document(ctx, value)
            })?,
            position: cv::field(ctx, &object, "position", |ctx, value| {
                from_js::text_position(ctx, value)
            })?,
        })
    }

    pub fn languages_location<'js>(
        ctx: &Ctx<'js>,
        value: Value<'js>,
    ) -> Conv<wit::languages::Location> {
        let object = cv::object(ctx, value)?;
        Ok(wit::languages::Location {
            path: cv::field(ctx, &object, "path", |ctx, value| cv::to_string(ctx, value))?,
            range: cv::field(ctx, &object, "range", |ctx, value| {
                from_js::text_range(ctx, value)
            })?,
        })
    }

    /// The user decides with the key how much of what is there already is replaced. Both ranges start at
    /// the same position and contain the caret.
    pub fn languages_completion_edit<'js>(
        ctx: &Ctx<'js>,
        value: Value<'js>,
    ) -> Conv<wit::languages::CompletionEdit> {
        let object = cv::object(ctx, value)?;
        Ok(wit::languages::CompletionEdit {
            new_text: cv::field(ctx, &object, "newText", |ctx, value| {
                cv::to_string(ctx, value)
            })?,
            insert: cv::field(ctx, &object, "insert", |ctx, value| {
                from_js::text_range(ctx, value)
            })?,
            replace: cv::field(ctx, &object, "replace", |ctx, value| {
                from_js::text_range(ctx, value)
            })?,
        })
    }

    /// What is needed only for one item of the list.
    pub fn languages_completion_details<'js>(
        ctx: &Ctx<'js>,
        value: Value<'js>,
    ) -> Conv<wit::languages::CompletionDetails> {
        let object = cv::object(ctx, value)?;
        Ok(wit::languages::CompletionDetails {
            detail: cv::field(ctx, &object, "detail", |ctx, value| {
                cv::to_option(ctx, value, |ctx, value| cv::to_string(ctx, value))
            })?,
            documentation: cv::field(ctx, &object, "documentation", |ctx, value| {
                cv::to_option(ctx, value, |ctx, value| cv::to_string(ctx, value))
            })?,
            additional_edits: cv::field(ctx, &object, "additionalEdits", |ctx, value| {
                cv::to_list(ctx, value, |ctx, value| from_js::text_text_edit(ctx, value))
            })?,
        })
    }

    pub fn languages_hover_text<'js>(
        ctx: &Ctx<'js>,
        value: Value<'js>,
    ) -> Conv<wit::languages::HoverText> {
        let object = cv::object(ctx, value)?;
        Ok(wit::languages::HoverText {
            contents: cv::field(ctx, &object, "contents", |ctx, value| {
                cv::to_string(ctx, value)
            })?,
            range: cv::field(ctx, &object, "range", |ctx, value| {
                cv::to_option(ctx, value, |ctx, value| from_js::text_range(ctx, value))
            })?,
        })
    }

    pub fn languages_signature_parameter<'js>(
        ctx: &Ctx<'js>,
        value: Value<'js>,
    ) -> Conv<wit::languages::SignatureParameter> {
        let object = cv::object(ctx, value)?;
        Ok(wit::languages::SignatureParameter {
            label: cv::field(ctx, &object, "label", |ctx, value| {
                from_js::text_span(ctx, value)
            })?,
            documentation: cv::field(ctx, &object, "documentation", |ctx, value| {
                cv::to_option(ctx, value, |ctx, value| cv::to_string(ctx, value))
            })?,
        })
    }

    pub fn languages_signature<'js>(
        ctx: &Ctx<'js>,
        value: Value<'js>,
    ) -> Conv<wit::languages::Signature> {
        let object = cv::object(ctx, value)?;
        Ok(wit::languages::Signature {
            label: cv::field(ctx, &object, "label", |ctx, value| {
                cv::to_string(ctx, value)
            })?,
            documentation: cv::field(ctx, &object, "documentation", |ctx, value| {
                cv::to_option(ctx, value, |ctx, value| cv::to_string(ctx, value))
            })?,
            parameters: cv::field(ctx, &object, "parameters", |ctx, value| {
                cv::to_list(ctx, value, |ctx, value| {
                    from_js::languages_signature_parameter(ctx, value)
                })
            })?,
        })
    }

    pub fn languages_signature_help<'js>(
        ctx: &Ctx<'js>,
        value: Value<'js>,
    ) -> Conv<wit::languages::SignatureHelp> {
        let object = cv::object(ctx, value)?;
        Ok(wit::languages::SignatureHelp {
            signatures: cv::field(ctx, &object, "signatures", |ctx, value| {
                cv::to_list(ctx, value, |ctx, value| {
                    from_js::languages_signature(ctx, value)
                })
            })?,
            active_signature: cv::field(ctx, &object, "activeSignature", |ctx, value| {
                cv::to_int::<u32>(ctx, value)
            })?,
            active_parameter: cv::field(ctx, &object, "activeParameter", |ctx, value| {
                cv::to_option(ctx, value, |ctx, value| cv::to_int::<u32>(ctx, value))
            })?,
        })
    }

    /// Why the signature is asked for.
    pub fn languages_signature_reason<'js>(
        ctx: &Ctx<'js>,
        value: Value<'js>,
    ) -> Conv<wit::languages::SignatureReason> {
        let (tag, value) = cv::variant(ctx, value)?;
        match tag.as_str() {
            "asked" => Ok(wit::languages::SignatureReason::Asked),
            "typed" => Ok(wit::languages::SignatureReason::Typed(cv::payload(
                ctx,
                value,
                |ctx, value| cv::to_string(ctx, value),
            )?)),
            "moved" => Ok(wit::languages::SignatureReason::Moved),
            other => Err(cv::unknown_case("tag", other, &["asked", "typed", "moved"])),
        }
    }

    /// What `locate` looks for.
    pub fn languages_target<'js>(
        ctx: &Ctx<'js>,
        value: Value<'js>,
    ) -> Conv<wit::languages::Target> {
        let case = cv::enum_case(ctx, value)?;
        match case.as_str() {
            "declaration" => Ok(wit::languages::Target::Declaration),
            "implementation" => Ok(wit::languages::Target::Implementation),
            "type-definition" => Ok(wit::languages::Target::TypeDefinition),
            "usages" => Ok(wit::languages::Target::Usages),
            other => Err(cv::unknown_case(
                "",
                other,
                &["declaration", "implementation", "type-definition", "usages"],
            )),
        }
    }

    pub fn languages_rename_target<'js>(
        ctx: &Ctx<'js>,
        value: Value<'js>,
    ) -> Conv<wit::languages::RenameTarget> {
        let object = cv::object(ctx, value)?;
        Ok(wit::languages::RenameTarget {
            range: cv::field(ctx, &object, "range", |ctx, value| {
                from_js::text_range(ctx, value)
            })?,
            placeholder: cv::field(ctx, &object, "placeholder", |ctx, value| {
                cv::to_string(ctx, value)
            })?,
        })
    }

    /// What `prepare-rename` says. What the user reads is a text of the plugin's string resources.
    pub fn languages_rename_check<'js>(
        ctx: &Ctx<'js>,
        value: Value<'js>,
    ) -> Conv<wit::languages::RenameCheck> {
        let (tag, value) = cv::variant(ctx, value)?;
        match tag.as_str() {
            "possible" => Ok(wit::languages::RenameCheck::Possible(cv::payload(
                ctx,
                value,
                |ctx, value| from_js::languages_rename_target(ctx, value),
            )?)),
            "refused" => Ok(wit::languages::RenameCheck::Refused(cv::payload(
                ctx,
                value,
                |ctx, value| from_js::texts_message(ctx, value),
            )?)),
            other => Err(cv::unknown_case("tag", other, &["possible", "refused"])),
        }
    }

    /// What `rename` says.
    pub fn languages_rename_answer<'js>(
        ctx: &Ctx<'js>,
        value: Value<'js>,
    ) -> Conv<wit::languages::RenameAnswer> {
        let (tag, value) = cv::variant(ctx, value)?;
        match tag.as_str() {
            "edits" => Ok(wit::languages::RenameAnswer::Edits(cv::payload(
                ctx,
                value,
                |ctx, value| {
                    cv::to_list(ctx, value, |ctx, value| {
                        from_js::documents_document_edits(ctx, value)
                    })
                },
            )?)),
            "refused" => Ok(wit::languages::RenameAnswer::Refused(cv::payload(
                ctx,
                value,
                |ctx, value| from_js::texts_message(ctx, value),
            )?)),
            other => Err(cv::unknown_case("tag", other, &["edits", "refused"])),
        }
    }

    pub fn languages_code_action_kind<'js>(
        ctx: &Ctx<'js>,
        value: Value<'js>,
    ) -> Conv<wit::languages::CodeActionKind> {
        let case = cv::enum_case(ctx, value)?;
        match case.as_str() {
            "quick-fix" => Ok(wit::languages::CodeActionKind::QuickFix),
            "refactoring" => Ok(wit::languages::CodeActionKind::Refactoring),
            "organize-imports" => Ok(wit::languages::CodeActionKind::OrganizeImports),
            "source" => Ok(wit::languages::CodeActionKind::Source),
            other => Err(cv::unknown_case(
                "",
                other,
                &["quick-fix", "refactoring", "organize-imports", "source"],
            )),
        }
    }

    pub fn languages_code_action<'js>(
        ctx: &Ctx<'js>,
        value: Value<'js>,
    ) -> Conv<wit::languages::CodeAction> {
        let object = cv::object(ctx, value)?;
        Ok(wit::languages::CodeAction {
            title: cv::field(ctx, &object, "title", |ctx, value| {
                cv::to_string(ctx, value)
            })?,
            kind: cv::field(ctx, &object, "kind", |ctx, value| {
                from_js::languages_code_action_kind(ctx, value)
            })?,
            preferred: cv::field(ctx, &object, "preferred", |ctx, value| {
                cv::to_bool(ctx, value)
            })?,
            data: cv::field(ctx, &object, "data", |ctx, value| cv::to_string(ctx, value))?,
        })
    }

    /// What a mark before the number of a line says about the declaration whose name is on the line.
    /// The ones below lead to `locate` with `implementation` at the name, the ones above to their targets.
    pub fn languages_line_mark_kind<'js>(
        ctx: &Ctx<'js>,
        value: Value<'js>,
    ) -> Conv<wit::languages::LineMarkKind> {
        let case = cv::enum_case(ctx, value)?;
        match case.as_str() {
            "implemented" => Ok(wit::languages::LineMarkKind::Implemented),
            "overridden" => Ok(wit::languages::LineMarkKind::Overridden),
            "implements" => Ok(wit::languages::LineMarkKind::Implements),
            "overrides" => Ok(wit::languages::LineMarkKind::Overrides),
            other => Err(cv::unknown_case(
                "",
                other,
                &["implemented", "overridden", "implements", "overrides"],
            )),
        }
    }

    pub fn languages_line_mark<'js>(
        ctx: &Ctx<'js>,
        value: Value<'js>,
    ) -> Conv<wit::languages::LineMark> {
        let object = cv::object(ctx, value)?;
        Ok(wit::languages::LineMark {
            name: cv::field(ctx, &object, "name", |ctx, value| {
                from_js::text_range(ctx, value)
            })?,
            kind: cv::field(ctx, &object, "kind", |ctx, value| {
                from_js::languages_line_mark_kind(ctx, value)
            })?,
            tooltip: cv::field(ctx, &object, "tooltip", |ctx, value| {
                from_js::texts_message(ctx, value)
            })?,
            targets: cv::field(ctx, &object, "targets", |ctx, value| {
                cv::to_list(ctx, value, |ctx, value| {
                    from_js::languages_location(ctx, value)
                })
            })?,
        })
    }

    /// What a name stands for. It decides the icon.
    pub fn languages_symbol_kind<'js>(
        ctx: &Ctx<'js>,
        value: Value<'js>,
    ) -> Conv<wit::languages::SymbolKind> {
        let case = cv::enum_case(ctx, value)?;
        match case.as_str() {
            "file" => Ok(wit::languages::SymbolKind::File),
            "directory" => Ok(wit::languages::SymbolKind::Directory),
            "module" => Ok(wit::languages::SymbolKind::Module),
            "class" => Ok(wit::languages::SymbolKind::Class),
            "interface" => Ok(wit::languages::SymbolKind::Interface),
            "type-alias" => Ok(wit::languages::SymbolKind::TypeAlias),
            "enum" => Ok(wit::languages::SymbolKind::Enum),
            "enum-member" => Ok(wit::languages::SymbolKind::EnumMember),
            "function" => Ok(wit::languages::SymbolKind::Function),
            "method" => Ok(wit::languages::SymbolKind::Method),
            "constructor" => Ok(wit::languages::SymbolKind::Constructor),
            "property" => Ok(wit::languages::SymbolKind::Property),
            "variable" => Ok(wit::languages::SymbolKind::Variable),
            "constant" => Ok(wit::languages::SymbolKind::Constant),
            "type-parameter" => Ok(wit::languages::SymbolKind::TypeParameter),
            "keyword" => Ok(wit::languages::SymbolKind::Keyword),
            "text" => Ok(wit::languages::SymbolKind::Text),
            other => Err(cv::unknown_case(
                "",
                other,
                &[
                    "file",
                    "directory",
                    "module",
                    "class",
                    "interface",
                    "type-alias",
                    "enum",
                    "enum-member",
                    "function",
                    "method",
                    "constructor",
                    "property",
                    "variable",
                    "constant",
                    "type-parameter",
                    "keyword",
                    "text",
                ],
            )),
        }
    }

    pub fn languages_completion_item<'js>(
        ctx: &Ctx<'js>,
        value: Value<'js>,
    ) -> Conv<wit::languages::CompletionItem> {
        let object = cv::object(ctx, value)?;
        Ok(wit::languages::CompletionItem {
            label: cv::field(ctx, &object, "label", |ctx, value| {
                cv::to_string(ctx, value)
            })?,
            kind: cv::field(ctx, &object, "kind", |ctx, value| {
                from_js::languages_symbol_kind(ctx, value)
            })?,
            detail: cv::field(ctx, &object, "detail", |ctx, value| {
                cv::to_option(ctx, value, |ctx, value| cv::to_string(ctx, value))
            })?,
            origin: cv::field(ctx, &object, "origin", |ctx, value| {
                cv::to_option(ctx, value, |ctx, value| cv::to_string(ctx, value))
            })?,
            filter_text: cv::field(ctx, &object, "filterText", |ctx, value| {
                cv::to_option(ctx, value, |ctx, value| cv::to_string(ctx, value))
            })?,
            sort_text: cv::field(ctx, &object, "sortText", |ctx, value| {
                cv::to_option(ctx, value, |ctx, value| cv::to_string(ctx, value))
            })?,
            edit: cv::field(ctx, &object, "edit", |ctx, value| {
                cv::to_option(ctx, value, |ctx, value| {
                    from_js::languages_completion_edit(ctx, value)
                })
            })?,
            preselected: cv::field(ctx, &object, "preselected", |ctx, value| {
                cv::to_bool(ctx, value)
            })?,
            deprecated: cv::field(ctx, &object, "deprecated", |ctx, value| {
                cv::to_bool(ctx, value)
            })?,
            data: cv::field(ctx, &object, "data", |ctx, value| cv::to_string(ctx, value))?,
        })
    }

    pub fn languages_completion_list<'js>(
        ctx: &Ctx<'js>,
        value: Value<'js>,
    ) -> Conv<wit::languages::CompletionList> {
        let object = cv::object(ctx, value)?;
        Ok(wit::languages::CompletionList {
            items: cv::field(ctx, &object, "items", |ctx, value| {
                cv::to_list(ctx, value, |ctx, value| {
                    from_js::languages_completion_item(ctx, value)
                })
            })?,
            incomplete: cv::field(ctx, &object, "incomplete", |ctx, value| {
                cv::to_bool(ctx, value)
            })?,
        })
    }

    /// The symbols are listed before the ones inside them.
    pub fn languages_document_symbol<'js>(
        ctx: &Ctx<'js>,
        value: Value<'js>,
    ) -> Conv<wit::languages::DocumentSymbol> {
        let object = cv::object(ctx, value)?;
        Ok(wit::languages::DocumentSymbol {
            name: cv::field(ctx, &object, "name", |ctx, value| cv::to_string(ctx, value))?,
            detail: cv::field(ctx, &object, "detail", |ctx, value| {
                cv::to_option(ctx, value, |ctx, value| cv::to_string(ctx, value))
            })?,
            kind: cv::field(ctx, &object, "kind", |ctx, value| {
                from_js::languages_symbol_kind(ctx, value)
            })?,
            depth: cv::field(ctx, &object, "depth", |ctx, value| {
                cv::to_int::<u32>(ctx, value)
            })?,
            range: cv::field(ctx, &object, "range", |ctx, value| {
                from_js::text_range(ctx, value)
            })?,
            selection: cv::field(ctx, &object, "selection", |ctx, value| {
                from_js::text_range(ctx, value)
            })?,
        })
    }

    pub fn diagnostics_related_place<'js>(
        ctx: &Ctx<'js>,
        value: Value<'js>,
    ) -> Conv<wit::diagnostics::RelatedPlace> {
        let object = cv::object(ctx, value)?;
        Ok(wit::diagnostics::RelatedPlace {
            location: cv::field(ctx, &object, "location", |ctx, value| {
                from_js::languages_location(ctx, value)
            })?,
            message: cv::field(ctx, &object, "message", |ctx, value| {
                cv::to_string(ctx, value)
            })?,
        })
    }

    pub fn diagnostics_severity<'js>(
        ctx: &Ctx<'js>,
        value: Value<'js>,
    ) -> Conv<wit::diagnostics::Severity> {
        let case = cv::enum_case(ctx, value)?;
        match case.as_str() {
            "error" => Ok(wit::diagnostics::Severity::Error),
            "warning" => Ok(wit::diagnostics::Severity::Warning),
            "information" => Ok(wit::diagnostics::Severity::Information),
            "hint" => Ok(wit::diagnostics::Severity::Hint),
            other => Err(cv::unknown_case(
                "",
                other,
                &["error", "warning", "information", "hint"],
            )),
        }
    }

    pub fn diagnostics_diagnostic_tag<'js>(
        ctx: &Ctx<'js>,
        value: Value<'js>,
    ) -> Conv<wit::diagnostics::DiagnosticTag> {
        let case = cv::enum_case(ctx, value)?;
        match case.as_str() {
            "unnecessary" => Ok(wit::diagnostics::DiagnosticTag::Unnecessary),
            "deprecated" => Ok(wit::diagnostics::DiagnosticTag::Deprecated),
            other => Err(cv::unknown_case("", other, &["unnecessary", "deprecated"])),
        }
    }

    pub fn diagnostics_diagnostic<'js>(
        ctx: &Ctx<'js>,
        value: Value<'js>,
    ) -> Conv<wit::diagnostics::Diagnostic> {
        let object = cv::object(ctx, value)?;
        Ok(wit::diagnostics::Diagnostic {
            range: cv::field(ctx, &object, "range", |ctx, value| {
                from_js::text_range(ctx, value)
            })?,
            severity: cv::field(ctx, &object, "severity", |ctx, value| {
                from_js::diagnostics_severity(ctx, value)
            })?,
            message: cv::field(ctx, &object, "message", |ctx, value| {
                cv::to_string(ctx, value)
            })?,
            code: cv::field(ctx, &object, "code", |ctx, value| {
                cv::to_option(ctx, value, |ctx, value| cv::to_string(ctx, value))
            })?,
            source: cv::field(ctx, &object, "source", |ctx, value| {
                cv::to_option(ctx, value, |ctx, value| cv::to_string(ctx, value))
            })?,
            tags: cv::field(ctx, &object, "tags", |ctx, value| {
                cv::to_list(ctx, value, |ctx, value| {
                    from_js::diagnostics_diagnostic_tag(ctx, value)
                })
            })?,
            related: cv::field(ctx, &object, "related", |ctx, value| {
                cv::to_list(ctx, value, |ctx, value| {
                    from_js::diagnostics_related_place(ctx, value)
                })
            })?,
        })
    }

    /// What a tool window or a button is for.
    pub fn icons_action_icon<'js>(
        ctx: &Ctx<'js>,
        value: Value<'js>,
    ) -> Conv<wit::icons::ActionIcon> {
        let case = cv::enum_case(ctx, value)?;
        match case.as_str() {
            "project" => Ok(wit::icons::ActionIcon::Project),
            "structure" => Ok(wit::icons::ActionIcon::Structure),
            "problems" => Ok(wit::icons::ActionIcon::Problems),
            "find" => Ok(wit::icons::ActionIcon::Find),
            "search" => Ok(wit::icons::ActionIcon::Search),
            "settings" => Ok(wit::icons::ActionIcon::Settings),
            "refresh" => Ok(wit::icons::ActionIcon::Refresh),
            "expand-all" => Ok(wit::icons::ActionIcon::ExpandAll),
            "collapse-all" => Ok(wit::icons::ActionIcon::CollapseAll),
            "previous" => Ok(wit::icons::ActionIcon::Previous),
            "next" => Ok(wit::icons::ActionIcon::Next),
            "close" => Ok(wit::icons::ActionIcon::Close),
            "run" => Ok(wit::icons::ActionIcon::Run),
            "stop" => Ok(wit::icons::ActionIcon::Stop),
            "branch" => Ok(wit::icons::ActionIcon::Branch),
            "tag" => Ok(wit::icons::ActionIcon::Tag),
            "stash" => Ok(wit::icons::ActionIcon::Stash),
            "package" => Ok(wit::icons::ActionIcon::Package),
            "script" => Ok(wit::icons::ActionIcon::Script),
            "terminal" => Ok(wit::icons::ActionIcon::Terminal),
            "commit" => Ok(wit::icons::ActionIcon::Commit),
            "history" => Ok(wit::icons::ActionIcon::History),
            "plugin" => Ok(wit::icons::ActionIcon::Plugin),
            "sleeping" => Ok(wit::icons::ActionIcon::Sleeping),
            "disabled" => Ok(wit::icons::ActionIcon::Disabled),
            "locked" => Ok(wit::icons::ActionIcon::Locked),
            "draft" => Ok(wit::icons::ActionIcon::Draft),
            "frozen" => Ok(wit::icons::ActionIcon::Frozen),
            "add" => Ok(wit::icons::ActionIcon::Add),
            "locate" => Ok(wit::icons::ActionIcon::Locate),
            other => Err(cv::unknown_case(
                "",
                other,
                &[
                    "project",
                    "structure",
                    "problems",
                    "find",
                    "search",
                    "settings",
                    "refresh",
                    "expand-all",
                    "collapse-all",
                    "previous",
                    "next",
                    "close",
                    "run",
                    "stop",
                    "branch",
                    "tag",
                    "stash",
                    "package",
                    "script",
                    "terminal",
                    "commit",
                    "history",
                    "plugin",
                    "sleeping",
                    "disabled",
                    "locked",
                    "draft",
                    "frozen",
                    "add",
                    "locate",
                ],
            )),
        }
    }

    /// What an icon stands for. Which picture it is, the core decides.
    pub fn icons_icon<'js>(ctx: &Ctx<'js>, value: Value<'js>) -> Conv<wit::icons::Icon> {
        let (tag, value) = cv::variant(ctx, value)?;
        match tag.as_str() {
            "file" => Ok(wit::icons::Icon::File(cv::payload(
                ctx,
                value,
                |ctx, value| cv::to_string(ctx, value),
            )?)),
            "directory" => Ok(wit::icons::Icon::Directory),
            "symbol" => Ok(wit::icons::Icon::Symbol(cv::payload(
                ctx,
                value,
                |ctx, value| from_js::languages_symbol_kind(ctx, value),
            )?)),
            "severity" => Ok(wit::icons::Icon::Severity(cv::payload(
                ctx,
                value,
                |ctx, value| from_js::diagnostics_severity(ctx, value),
            )?)),
            "action" => Ok(wit::icons::Icon::Action(cv::payload(
                ctx,
                value,
                |ctx, value| from_js::icons_action_icon(ctx, value),
            )?)),
            "picture" => Ok(wit::icons::Icon::Picture(cv::payload(
                ctx,
                value,
                |ctx, value| cv::to_string(ctx, value),
            )?)),
            other => Err(cv::unknown_case(
                "tag",
                other,
                &[
                    "file",
                    "directory",
                    "symbol",
                    "severity",
                    "action",
                    "picture",
                ],
            )),
        }
    }

    pub fn commands_parameter<'js>(
        ctx: &Ctx<'js>,
        value: Value<'js>,
    ) -> Conv<wit::commands::Parameter> {
        let object = cv::object(ctx, value)?;
        Ok(wit::commands::Parameter {
            name: cv::field(ctx, &object, "name", |ctx, value| cv::to_string(ctx, value))?,
            kind: cv::field(ctx, &object, "kind", |ctx, value| {
                from_js::values_value_kind(ctx, value)
            })?,
            required: cv::field(ctx, &object, "required", |ctx, value| {
                cv::to_bool(ctx, value)
            })?,
        })
    }

    pub fn commands_command<'js>(
        ctx: &Ctx<'js>,
        value: Value<'js>,
    ) -> Conv<wit::commands::Command> {
        let object = cv::object(ctx, value)?;
        Ok(wit::commands::Command {
            id: cv::field(ctx, &object, "id", |ctx, value| cv::to_string(ctx, value))?,
            title_key: cv::field(ctx, &object, "titleKey", |ctx, value| {
                cv::to_string(ctx, value)
            })?,
            condition: cv::field(ctx, &object, "condition", |ctx, value| {
                cv::to_option(ctx, value, |ctx, value| cv::to_string(ctx, value))
            })?,
            parameters: cv::field(ctx, &object, "parameters", |ctx, value| {
                cv::to_list(ctx, value, |ctx, value| {
                    from_js::commands_parameter(ctx, value)
                })
            })?,
        })
    }

    pub fn commands_argument<'js>(
        ctx: &Ctx<'js>,
        value: Value<'js>,
    ) -> Conv<wit::commands::Argument> {
        let object = cv::object(ctx, value)?;
        Ok(wit::commands::Argument {
            name: cv::field(ctx, &object, "name", |ctx, value| cv::to_string(ctx, value))?,
            value: cv::field(ctx, &object, "value", |ctx, value| {
                from_js::values_value(ctx, value)
            })?,
        })
    }

    pub fn settings_setting_choice<'js>(
        ctx: &Ctx<'js>,
        value: Value<'js>,
    ) -> Conv<wit::settings::SettingChoice> {
        let object = cv::object(ctx, value)?;
        Ok(wit::settings::SettingChoice {
            value: cv::field(ctx, &object, "value", |ctx, value| {
                from_js::values_value(ctx, value)
            })?,
            title_key: cv::field(ctx, &object, "titleKey", |ctx, value| {
                cv::to_string(ctx, value)
            })?,
        })
    }

    pub fn settings_setting<'js>(
        ctx: &Ctx<'js>,
        value: Value<'js>,
    ) -> Conv<wit::settings::Setting> {
        let object = cv::object(ctx, value)?;
        Ok(wit::settings::Setting {
            key: cv::field(ctx, &object, "key", |ctx, value| cv::to_string(ctx, value))?,
            kind: cv::field(ctx, &object, "kind", |ctx, value| {
                from_js::values_value_kind(ctx, value)
            })?,
            default: cv::field(ctx, &object, "default", |ctx, value| {
                from_js::values_value(ctx, value)
            })?,
            description_key: cv::field(ctx, &object, "descriptionKey", |ctx, value| {
                cv::to_string(ctx, value)
            })?,
            choices: cv::field(ctx, &object, "choices", |ctx, value| {
                cv::to_list(ctx, value, |ctx, value| {
                    from_js::settings_setting_choice(ctx, value)
                })
            })?,
            program: cv::field(ctx, &object, "program", |ctx, value| {
                cv::to_bool(ctx, value)
            })?,
        })
    }

    /// A button in the title of a tool window.
    pub fn tool_windows_window_action<'js>(
        ctx: &Ctx<'js>,
        value: Value<'js>,
    ) -> Conv<wit::tool_windows::WindowAction> {
        let object = cv::object(ctx, value)?;
        Ok(wit::tool_windows::WindowAction {
            command: cv::field(ctx, &object, "command", |ctx, value| {
                cv::to_string(ctx, value)
            })?,
            icon: cv::field(ctx, &object, "icon", |ctx, value| {
                from_js::icons_icon(ctx, value)
            })?,
        })
    }

    /// A side of the main window. Called `location` until 0.4.
    pub fn tool_windows_dock<'js>(
        ctx: &Ctx<'js>,
        value: Value<'js>,
    ) -> Conv<wit::tool_windows::Dock> {
        let case = cv::enum_case(ctx, value)?;
        match case.as_str() {
            "left" => Ok(wit::tool_windows::Dock::Left),
            "right" => Ok(wit::tool_windows::Dock::Right),
            "bottom" => Ok(wit::tool_windows::Dock::Bottom),
            other => Err(cv::unknown_case("", other, &["left", "right", "bottom"])),
        }
    }

    /// A window that a built-in plugin draws.
    pub fn tool_windows_native_content<'js>(
        ctx: &Ctx<'js>,
        value: Value<'js>,
    ) -> Conv<wit::tool_windows::NativeContent> {
        let object = cv::object(ctx, value)?;
        Ok(wit::tool_windows::NativeContent {
            key_context: cv::field(ctx, &object, "keyContext", |ctx, value| {
                cv::to_option(ctx, value, |ctx, value| cv::to_string(ctx, value))
            })?,
        })
    }

    pub fn tool_windows_tree_node<'js>(
        ctx: &Ctx<'js>,
        value: Value<'js>,
    ) -> Conv<wit::tool_windows::TreeNode> {
        let object = cv::object(ctx, value)?;
        Ok(wit::tool_windows::TreeNode {
            id: cv::field(ctx, &object, "id", |ctx, value| cv::to_string(ctx, value))?,
            label: cv::field(ctx, &object, "label", |ctx, value| {
                from_js::texts_label(ctx, value)
            })?,
            matches: cv::field(ctx, &object, "matches", |ctx, value| {
                cv::to_list(ctx, value, |ctx, value| from_js::text_span(ctx, value))
            })?,
            detail: cv::field(ctx, &object, "detail", |ctx, value| {
                cv::to_option(ctx, value, |ctx, value| cv::to_string(ctx, value))
            })?,
            icon: cv::field(ctx, &object, "icon", |ctx, value| {
                cv::to_option(ctx, value, |ctx, value| from_js::icons_icon(ctx, value))
            })?,
            expandable: cv::field(ctx, &object, "expandable", |ctx, value| {
                cv::to_bool(ctx, value)
            })?,
            expanded: cv::field(ctx, &object, "expanded", |ctx, value| {
                cv::to_bool(ctx, value)
            })?,
            busy: cv::field(ctx, &object, "busy", |ctx, value| cv::to_bool(ctx, value))?,
            path: cv::field(ctx, &object, "path", |ctx, value| {
                cv::to_option(ctx, value, |ctx, value| cv::to_string(ctx, value))
            })?,
            check: cv::field(ctx, &object, "check", |ctx, value| {
                cv::to_option(ctx, value, |ctx, value| cv::to_bool(ctx, value))
            })?,
        })
    }

    pub fn tool_windows_list_item<'js>(
        ctx: &Ctx<'js>,
        value: Value<'js>,
    ) -> Conv<wit::tool_windows::ListItem> {
        let object = cv::object(ctx, value)?;
        Ok(wit::tool_windows::ListItem {
            id: cv::field(ctx, &object, "id", |ctx, value| cv::to_string(ctx, value))?,
            label: cv::field(ctx, &object, "label", |ctx, value| {
                from_js::texts_label(ctx, value)
            })?,
            matches: cv::field(ctx, &object, "matches", |ctx, value| {
                cv::to_list(ctx, value, |ctx, value| from_js::text_span(ctx, value))
            })?,
            detail: cv::field(ctx, &object, "detail", |ctx, value| {
                cv::to_option(ctx, value, |ctx, value| cv::to_string(ctx, value))
            })?,
            icon: cv::field(ctx, &object, "icon", |ctx, value| {
                cv::to_option(ctx, value, |ctx, value| from_js::icons_icon(ctx, value))
            })?,
            check: cv::field(ctx, &object, "check", |ctx, value| {
                cv::to_option(ctx, value, |ctx, value| cv::to_bool(ctx, value))
            })?,
        })
    }

    /// What the cells of a column are. A cell of another kind is shown empty.
    pub fn tool_windows_cell_kind<'js>(
        ctx: &Ctx<'js>,
        value: Value<'js>,
    ) -> Conv<wit::tool_windows::CellKind> {
        let case = cv::enum_case(ctx, value)?;
        match case.as_str() {
            "text" => Ok(wit::tool_windows::CellKind::Text),
            "number" => Ok(wit::tool_windows::CellKind::Number),
            "check" => Ok(wit::tool_windows::CellKind::Check),
            "icon" => Ok(wit::tool_windows::CellKind::Icon),
            other => Err(cv::unknown_case(
                "",
                other,
                &["text", "number", "check", "icon"],
            )),
        }
    }

    pub fn tool_windows_table_column<'js>(
        ctx: &Ctx<'js>,
        value: Value<'js>,
    ) -> Conv<wit::tool_windows::TableColumn> {
        let object = cv::object(ctx, value)?;
        Ok(wit::tool_windows::TableColumn {
            id: cv::field(ctx, &object, "id", |ctx, value| cv::to_string(ctx, value))?,
            title_key: cv::field(ctx, &object, "titleKey", |ctx, value| {
                cv::to_string(ctx, value)
            })?,
            kind: cv::field(ctx, &object, "kind", |ctx, value| {
                from_js::tool_windows_cell_kind(ctx, value)
            })?,
            width: cv::field(ctx, &object, "width", |ctx, value| {
                cv::to_option(ctx, value, |ctx, value| cv::to_int::<u32>(ctx, value))
            })?,
            sortable: cv::field(ctx, &object, "sortable", |ctx, value| {
                cv::to_bool(ctx, value)
            })?,
        })
    }

    /// The columns of a table. The rows come from `tool-window-handler.table-rows` in pages, so a table of
    /// many thousands of rows costs a frame the rows in sight.
    pub fn tool_windows_table_content<'js>(
        ctx: &Ctx<'js>,
        value: Value<'js>,
    ) -> Conv<wit::tool_windows::TableContent> {
        let object = cv::object(ctx, value)?;
        Ok(wit::tool_windows::TableContent {
            columns: cv::field(ctx, &object, "columns", |ctx, value| {
                cv::to_list(ctx, value, |ctx, value| {
                    from_js::tool_windows_table_column(ctx, value)
                })
            })?,
        })
    }

    /// What the window shows and which function of `tool-window-handler` the core calls for it.
    pub fn tool_windows_content_kind<'js>(
        ctx: &Ctx<'js>,
        value: Value<'js>,
    ) -> Conv<wit::tool_windows::ContentKind> {
        let (tag, value) = cv::variant(ctx, value)?;
        match tag.as_str() {
            "tree" => Ok(wit::tool_windows::ContentKind::Tree),
            "list" => Ok(wit::tool_windows::ContentKind::List),
            "text" => Ok(wit::tool_windows::ContentKind::Text),
            "table" => Ok(wit::tool_windows::ContentKind::Table(cv::payload(
                ctx,
                value,
                |ctx, value| from_js::tool_windows_table_content(ctx, value),
            )?)),
            "form" => Ok(wit::tool_windows::ContentKind::Form),
            "native" => Ok(wit::tool_windows::ContentKind::Native(cv::payload(
                ctx,
                value,
                |ctx, value| from_js::tool_windows_native_content(ctx, value),
            )?)),
            other => Err(cv::unknown_case(
                "tag",
                other,
                &["tree", "list", "text", "table", "form", "native"],
            )),
        }
    }

    pub fn tool_windows_tool_window<'js>(
        ctx: &Ctx<'js>,
        value: Value<'js>,
    ) -> Conv<wit::tool_windows::ToolWindow> {
        let object = cv::object(ctx, value)?;
        Ok(wit::tool_windows::ToolWindow {
            id: cv::field(ctx, &object, "id", |ctx, value| cv::to_string(ctx, value))?,
            title_key: cv::field(ctx, &object, "titleKey", |ctx, value| {
                cv::to_string(ctx, value)
            })?,
            location: cv::field(ctx, &object, "location", |ctx, value| {
                from_js::tool_windows_dock(ctx, value)
            })?,
            icon: cv::field(ctx, &object, "icon", |ctx, value| {
                cv::to_option(ctx, value, |ctx, value| from_js::icons_icon(ctx, value))
            })?,
            toggle_command: cv::field(ctx, &object, "toggleCommand", |ctx, value| {
                cv::to_string(ctx, value)
            })?,
            content: cv::field(ctx, &object, "content", |ctx, value| {
                from_js::tool_windows_content_kind(ctx, value)
            })?,
            open_at_start: cv::field(ctx, &object, "openAtStart", |ctx, value| {
                cv::to_bool(ctx, value)
            })?,
            actions: cv::field(ctx, &object, "actions", |ctx, value| {
                cv::to_list(ctx, value, |ctx, value| {
                    from_js::tool_windows_window_action(ctx, value)
                })
            })?,
        })
    }

    /// An icon in a cell and what it means: the tooltip of the icon and what a screen reader says.
    pub fn tool_windows_cell_icon<'js>(
        ctx: &Ctx<'js>,
        value: Value<'js>,
    ) -> Conv<wit::tool_windows::CellIcon> {
        let object = cv::object(ctx, value)?;
        Ok(wit::tool_windows::CellIcon {
            icon: cv::field(ctx, &object, "icon", |ctx, value| {
                from_js::icons_icon(ctx, value)
            })?,
            label: cv::field(ctx, &object, "label", |ctx, value| {
                from_js::texts_label(ctx, value)
            })?,
        })
    }

    pub fn tool_windows_table_cell<'js>(
        ctx: &Ctx<'js>,
        value: Value<'js>,
    ) -> Conv<wit::tool_windows::TableCell> {
        let (tag, value) = cv::variant(ctx, value)?;
        match tag.as_str() {
            "label" => Ok(wit::tool_windows::TableCell::Label(cv::payload(
                ctx,
                value,
                |ctx, value| from_js::texts_label(ctx, value),
            )?)),
            "number" => Ok(wit::tool_windows::TableCell::Number(cv::payload(
                ctx,
                value,
                |ctx, value| cv::to_f64(ctx, value),
            )?)),
            "check" => Ok(wit::tool_windows::TableCell::Check(cv::payload(
                ctx,
                value,
                |ctx, value| cv::to_bool(ctx, value),
            )?)),
            "icon" => Ok(wit::tool_windows::TableCell::Icon(cv::payload(
                ctx,
                value,
                |ctx, value| from_js::tool_windows_cell_icon(ctx, value),
            )?)),
            other => Err(cv::unknown_case(
                "tag",
                other,
                &["label", "number", "check", "icon"],
            )),
        }
    }

    pub fn tool_windows_table_row<'js>(
        ctx: &Ctx<'js>,
        value: Value<'js>,
    ) -> Conv<wit::tool_windows::TableRow> {
        let object = cv::object(ctx, value)?;
        Ok(wit::tool_windows::TableRow {
            id: cv::field(ctx, &object, "id", |ctx, value| cv::to_string(ctx, value))?,
            cells: cv::field(ctx, &object, "cells", |ctx, value| {
                cv::to_list(ctx, value, |ctx, value| {
                    from_js::tool_windows_table_cell(ctx, value)
                })
            })?,
        })
    }

    /// The order the user chose.
    pub fn tool_windows_table_sort<'js>(
        ctx: &Ctx<'js>,
        value: Value<'js>,
    ) -> Conv<wit::tool_windows::TableSort> {
        let object = cv::object(ctx, value)?;
        Ok(wit::tool_windows::TableSort {
            by: cv::field(ctx, &object, "by", |ctx, value| cv::to_string(ctx, value))?,
            descending: cv::field(ctx, &object, "descending", |ctx, value| {
                cv::to_bool(ctx, value)
            })?,
        })
    }

    /// Some rows of a table: the ones from `first` on, at most the number that was asked for.
    pub fn tool_windows_table_page<'js>(
        ctx: &Ctx<'js>,
        value: Value<'js>,
    ) -> Conv<wit::tool_windows::TablePage> {
        let object = cv::object(ctx, value)?;
        Ok(wit::tool_windows::TablePage {
            total: cv::field(ctx, &object, "total", |ctx, value| {
                cv::to_int::<u32>(ctx, value)
            })?,
            first: cv::field(ctx, &object, "first", |ctx, value| {
                cv::to_int::<u32>(ctx, value)
            })?,
            rows: cv::field(ctx, &object, "rows", |ctx, value| {
                cv::to_list(ctx, value, |ctx, value| {
                    from_js::tool_windows_table_row(ctx, value)
                })
            })?,
        })
    }

    pub fn tool_windows_text_field<'js>(
        ctx: &Ctx<'js>,
        value: Value<'js>,
    ) -> Conv<wit::tool_windows::TextField> {
        let object = cv::object(ctx, value)?;
        Ok(wit::tool_windows::TextField {
            value: cv::field(ctx, &object, "value", |ctx, value| {
                cv::to_string(ctx, value)
            })?,
            placeholder_key: cv::field(ctx, &object, "placeholderKey", |ctx, value| {
                cv::to_option(ctx, value, |ctx, value| cv::to_string(ctx, value))
            })?,
        })
    }

    pub fn tool_windows_number_field<'js>(
        ctx: &Ctx<'js>,
        value: Value<'js>,
    ) -> Conv<wit::tool_windows::NumberField> {
        let object = cv::object(ctx, value)?;
        Ok(wit::tool_windows::NumberField {
            value: cv::field(ctx, &object, "value", |ctx, value| {
                cv::to_option(ctx, value, |ctx, value| cv::to_f64(ctx, value))
            })?,
            min: cv::field(ctx, &object, "min", |ctx, value| {
                cv::to_option(ctx, value, |ctx, value| cv::to_f64(ctx, value))
            })?,
            max: cv::field(ctx, &object, "max", |ctx, value| {
                cv::to_option(ctx, value, |ctx, value| cv::to_f64(ctx, value))
            })?,
            integer: cv::field(ctx, &object, "integer", |ctx, value| {
                cv::to_bool(ctx, value)
            })?,
        })
    }

    pub fn tool_windows_field_choice<'js>(
        ctx: &Ctx<'js>,
        value: Value<'js>,
    ) -> Conv<wit::tool_windows::FieldChoice> {
        let object = cv::object(ctx, value)?;
        Ok(wit::tool_windows::FieldChoice {
            value: cv::field(ctx, &object, "value", |ctx, value| {
                cv::to_string(ctx, value)
            })?,
            label: cv::field(ctx, &object, "label", |ctx, value| {
                from_js::texts_label(ctx, value)
            })?,
        })
    }

    pub fn tool_windows_choice_field<'js>(
        ctx: &Ctx<'js>,
        value: Value<'js>,
    ) -> Conv<wit::tool_windows::ChoiceField> {
        let object = cv::object(ctx, value)?;
        Ok(wit::tool_windows::ChoiceField {
            value: cv::field(ctx, &object, "value", |ctx, value| {
                cv::to_option(ctx, value, |ctx, value| cv::to_string(ctx, value))
            })?,
            choices: cv::field(ctx, &object, "choices", |ctx, value| {
                cv::to_list(ctx, value, |ctx, value| {
                    from_js::tool_windows_field_choice(ctx, value)
                })
            })?,
        })
    }

    /// A field and its value.
    pub fn tool_windows_field_kind<'js>(
        ctx: &Ctx<'js>,
        value: Value<'js>,
    ) -> Conv<wit::tool_windows::FieldKind> {
        let (tag, value) = cv::variant(ctx, value)?;
        match tag.as_str() {
            "text" => Ok(wit::tool_windows::FieldKind::Text(cv::payload(
                ctx,
                value,
                |ctx, value| from_js::tool_windows_text_field(ctx, value),
            )?)),
            "number" => Ok(wit::tool_windows::FieldKind::Number(cv::payload(
                ctx,
                value,
                |ctx, value| from_js::tool_windows_number_field(ctx, value),
            )?)),
            "check" => Ok(wit::tool_windows::FieldKind::Check(cv::payload(
                ctx,
                value,
                |ctx, value| cv::to_bool(ctx, value),
            )?)),
            "choice" => Ok(wit::tool_windows::FieldKind::Choice(cv::payload(
                ctx,
                value,
                |ctx, value| from_js::tool_windows_choice_field(ctx, value),
            )?)),
            other => Err(cv::unknown_case(
                "tag",
                other,
                &["text", "number", "check", "choice"],
            )),
        }
    }

    pub fn tool_windows_form_field<'js>(
        ctx: &Ctx<'js>,
        value: Value<'js>,
    ) -> Conv<wit::tool_windows::FormField> {
        let object = cv::object(ctx, value)?;
        Ok(wit::tool_windows::FormField {
            id: cv::field(ctx, &object, "id", |ctx, value| cv::to_string(ctx, value))?,
            label_key: cv::field(ctx, &object, "labelKey", |ctx, value| {
                cv::to_string(ctx, value)
            })?,
            description_key: cv::field(ctx, &object, "descriptionKey", |ctx, value| {
                cv::to_option(ctx, value, |ctx, value| cv::to_string(ctx, value))
            })?,
            required: cv::field(ctx, &object, "required", |ctx, value| {
                cv::to_bool(ctx, value)
            })?,
            kind: cv::field(ctx, &object, "kind", |ctx, value| {
                from_js::tool_windows_field_kind(ctx, value)
            })?,
            error: cv::field(ctx, &object, "error", |ctx, value| {
                cv::to_option(ctx, value, |ctx, value| from_js::texts_label(ctx, value))
            })?,
        })
    }

    pub fn tool_windows_form_submit<'js>(
        ctx: &Ctx<'js>,
        value: Value<'js>,
    ) -> Conv<wit::tool_windows::FormSubmit> {
        let object = cv::object(ctx, value)?;
        Ok(wit::tool_windows::FormSubmit {
            title_key: cv::field(ctx, &object, "titleKey", |ctx, value| {
                cv::to_string(ctx, value)
            })?,
            command: cv::field(ctx, &object, "command", |ctx, value| {
                cv::to_string(ctx, value)
            })?,
        })
    }

    /// Fields that the user fills and a button that runs a command of the plugin with them. The core
    /// checks what is required, the numbers and their limits while the user types, and calls the plugin only
    /// for the button.
    pub fn tool_windows_form_content<'js>(
        ctx: &Ctx<'js>,
        value: Value<'js>,
    ) -> Conv<wit::tool_windows::FormContent> {
        let object = cv::object(ctx, value)?;
        Ok(wit::tool_windows::FormContent {
            fields: cv::field(ctx, &object, "fields", |ctx, value| {
                cv::to_list(ctx, value, |ctx, value| {
                    from_js::tool_windows_form_field(ctx, value)
                })
            })?,
            submit: cv::field(ctx, &object, "submit", |ctx, value| {
                from_js::tool_windows_form_submit(ctx, value)
            })?,
        })
    }

    /// A check box that the user checked or cleared.
    pub fn tool_windows_check_change<'js>(
        ctx: &Ctx<'js>,
        value: Value<'js>,
    ) -> Conv<wit::tool_windows::CheckChange> {
        let object = cv::object(ctx, value)?;
        Ok(wit::tool_windows::CheckChange {
            element: cv::field(ctx, &object, "element", |ctx, value| {
                cv::to_string(ctx, value)
            })?,
            cell: cv::field(ctx, &object, "cell", |ctx, value| {
                cv::to_option(ctx, value, |ctx, value| cv::to_string(ctx, value))
            })?,
            checked: cv::field(ctx, &object, "checked", |ctx, value| {
                cv::to_bool(ctx, value)
            })?,
        })
    }

    /// What the user did in the window. The payload is the id of a tree node or a list item.
    pub fn tool_windows_tool_window_event<'js>(
        ctx: &Ctx<'js>,
        value: Value<'js>,
    ) -> Conv<wit::tool_windows::ToolWindowEvent> {
        let (tag, value) = cv::variant(ctx, value)?;
        match tag.as_str() {
            "expanded" => Ok(wit::tool_windows::ToolWindowEvent::Expanded(cv::payload(
                ctx,
                value,
                |ctx, value| cv::to_string(ctx, value),
            )?)),
            "selected" => Ok(wit::tool_windows::ToolWindowEvent::Selected(cv::payload(
                ctx,
                value,
                |ctx, value| cv::to_string(ctx, value),
            )?)),
            "activated" => Ok(wit::tool_windows::ToolWindowEvent::Activated(cv::payload(
                ctx,
                value,
                |ctx, value| cv::to_string(ctx, value),
            )?)),
            "checked" => Ok(wit::tool_windows::ToolWindowEvent::Checked(cv::payload(
                ctx,
                value,
                |ctx, value| from_js::tool_windows_check_change(ctx, value),
            )?)),
            other => Err(cv::unknown_case(
                "tag",
                other,
                &["expanded", "selected", "activated", "checked"],
            )),
        }
    }

    pub fn project_entry_kind<'js>(
        ctx: &Ctx<'js>,
        value: Value<'js>,
    ) -> Conv<wit::project::EntryKind> {
        let case = cv::enum_case(ctx, value)?;
        match case.as_str() {
            "file" => Ok(wit::project::EntryKind::File),
            "directory" => Ok(wit::project::EntryKind::Directory),
            "other" => Ok(wit::project::EntryKind::Other),
            other => Err(cv::unknown_case("", other, &["file", "directory", "other"])),
        }
    }

    pub fn project_directory_entry<'js>(
        ctx: &Ctx<'js>,
        value: Value<'js>,
    ) -> Conv<wit::project::DirectoryEntry> {
        let object = cv::object(ctx, value)?;
        Ok(wit::project::DirectoryEntry {
            name: cv::field(ctx, &object, "name", |ctx, value| cv::to_string(ctx, value))?,
            kind: cv::field(ctx, &object, "kind", |ctx, value| {
                from_js::project_entry_kind(ctx, value)
            })?,
            symbolic_link: cv::field(ctx, &object, "symbolicLink", |ctx, value| {
                cv::to_bool(ctx, value)
            })?,
        })
    }

    /// When an entry of a directory was changed.
    pub fn project_entry_time<'js>(
        ctx: &Ctx<'js>,
        value: Value<'js>,
    ) -> Conv<wit::project::EntryTime> {
        let object = cv::object(ctx, value)?;
        Ok(wit::project::EntryTime {
            name: cv::field(ctx, &object, "name", |ctx, value| cv::to_string(ctx, value))?,
            modified: cv::field(ctx, &object, "modified", |ctx, value| {
                cv::to_u64(ctx, value)
            })?,
        })
    }

    pub fn project_ended_program<'js>(
        ctx: &Ctx<'js>,
        value: Value<'js>,
    ) -> Conv<wit::project::EndedProgram> {
        let (tag, value) = cv::variant(ctx, value)?;
        match tag.as_str() {
            "process" => Ok(wit::project::EndedProgram::Process(cv::payload(
                ctx,
                value,
                |ctx, value| cv::to_int::<u32>(ctx, value),
            )?)),
            "run" => Ok(wit::project::EndedProgram::Run(cv::payload(
                ctx,
                value,
                |ctx, value| cv::to_int::<u32>(ctx, value),
            )?)),
            other => Err(cv::unknown_case("tag", other, &["process", "run"])),
        }
    }

    /// A program that is gone.
    pub fn project_program_end<'js>(
        ctx: &Ctx<'js>,
        value: Value<'js>,
    ) -> Conv<wit::project::ProgramEnd> {
        let object = cv::object(ctx, value)?;
        Ok(wit::project::ProgramEnd {
            program: cv::field(ctx, &object, "program", |ctx, value| {
                from_js::project_ended_program(ctx, value)
            })?,
            code: cv::field(ctx, &object, "code", |ctx, value| {
                cv::to_option(ctx, value, |ctx, value| cv::to_int::<i32>(ctx, value))
            })?,
        })
    }

    pub fn project_change_kind<'js>(
        ctx: &Ctx<'js>,
        value: Value<'js>,
    ) -> Conv<wit::project::ChangeKind> {
        let case = cv::enum_case(ctx, value)?;
        match case.as_str() {
            "created" => Ok(wit::project::ChangeKind::Created),
            "changed" => Ok(wit::project::ChangeKind::Changed),
            "deleted" => Ok(wit::project::ChangeKind::Deleted),
            other => Err(cv::unknown_case(
                "",
                other,
                &["created", "changed", "deleted"],
            )),
        }
    }

    pub fn project_file_change<'js>(
        ctx: &Ctx<'js>,
        value: Value<'js>,
    ) -> Conv<wit::project::FileChange> {
        let object = cv::object(ctx, value)?;
        Ok(wit::project::FileChange {
            path: cv::field(ctx, &object, "path", |ctx, value| cv::to_string(ctx, value))?,
            kind: cv::field(ctx, &object, "kind", |ctx, value| {
                from_js::project_change_kind(ctx, value)
            })?,
        })
    }

    /// Something that happened to the project, see `project-handler.event`.
    pub fn project_project_event<'js>(
        ctx: &Ctx<'js>,
        value: Value<'js>,
    ) -> Conv<wit::project::ProjectEvent> {
        let (tag, value) = cv::variant(ctx, value)?;
        match tag.as_str() {
            "trust-changed" => Ok(wit::project::ProjectEvent::TrustChanged(cv::payload(
                ctx,
                value,
                |ctx, value| cv::to_bool(ctx, value),
            )?)),
            "files-changed" => Ok(wit::project::ProjectEvent::FilesChanged(cv::payload(
                ctx,
                value,
                |ctx, value| {
                    cv::to_list(ctx, value, |ctx, value| {
                        from_js::project_file_change(ctx, value)
                    })
                },
            )?)),
            "rescan" => Ok(wit::project::ProjectEvent::Rescan(cv::payload(
                ctx,
                value,
                |ctx, value| cv::to_list(ctx, value, |ctx, value| cv::to_string(ctx, value)),
            )?)),
            "program-ended" => Ok(wit::project::ProjectEvent::ProgramEnded(cv::payload(
                ctx,
                value,
                |ctx, value| from_js::project_program_end(ctx, value),
            )?)),
            other => Err(cv::unknown_case(
                "tag",
                other,
                &["trust-changed", "files-changed", "rescan", "program-ended"],
            )),
        }
    }

    /// The tabs of Search Everywhere. Find in Files asks the sources of the kind `text`.
    pub fn search_search_kind<'js>(
        ctx: &Ctx<'js>,
        value: Value<'js>,
    ) -> Conv<wit::search::SearchKind> {
        let case = cv::enum_case(ctx, value)?;
        match case.as_str() {
            "files" => Ok(wit::search::SearchKind::Files),
            "symbols" => Ok(wit::search::SearchKind::Symbols),
            "actions" => Ok(wit::search::SearchKind::Actions),
            "text" => Ok(wit::search::SearchKind::Text),
            other => Err(cv::unknown_case(
                "",
                other,
                &["files", "symbols", "actions", "text"],
            )),
        }
    }

    pub fn search_search_source<'js>(
        ctx: &Ctx<'js>,
        value: Value<'js>,
    ) -> Conv<wit::search::SearchSource> {
        let object = cv::object(ctx, value)?;
        Ok(wit::search::SearchSource {
            id: cv::field(ctx, &object, "id", |ctx, value| cv::to_string(ctx, value))?,
            kind: cv::field(ctx, &object, "kind", |ctx, value| {
                from_js::search_search_kind(ctx, value)
            })?,
        })
    }

    /// For the kind `text`; the other ones match the way they think best.
    pub fn search_search_options<'js>(
        ctx: &Ctx<'js>,
        value: Value<'js>,
    ) -> Conv<wit::search::SearchOptions> {
        let object = cv::object(ctx, value)?;
        Ok(wit::search::SearchOptions {
            directory: cv::field(ctx, &object, "directory", |ctx, value| {
                cv::to_option(ctx, value, |ctx, value| cv::to_string(ctx, value))
            })?,
            match_case: cv::field(ctx, &object, "matchCase", |ctx, value| {
                cv::to_bool(ctx, value)
            })?,
            whole_word: cv::field(ctx, &object, "wholeWord", |ctx, value| {
                cv::to_bool(ctx, value)
            })?,
            regular_expression: cv::field(ctx, &object, "regularExpression", |ctx, value| {
                cv::to_bool(ctx, value)
            })?,
            files: cv::field(ctx, &object, "files", |ctx, value| {
                cv::to_list(ctx, value, |ctx, value| cv::to_string(ctx, value))
            })?,
        })
    }

    pub fn search_search_query<'js>(
        ctx: &Ctx<'js>,
        value: Value<'js>,
    ) -> Conv<wit::search::SearchQuery> {
        let object = cv::object(ctx, value)?;
        Ok(wit::search::SearchQuery {
            run: cv::field(ctx, &object, "run", |ctx, value| {
                cv::to_int::<u32>(ctx, value)
            })?,
            text: cv::field(ctx, &object, "text", |ctx, value| cv::to_string(ctx, value))?,
            limit: cv::field(ctx, &object, "limit", |ctx, value| {
                cv::to_int::<u32>(ctx, value)
            })?,
            options: cv::field(ctx, &object, "options", |ctx, value| {
                from_js::search_search_options(ctx, value)
            })?,
        })
    }

    pub fn search_command_target<'js>(
        ctx: &Ctx<'js>,
        value: Value<'js>,
    ) -> Conv<wit::search::CommandTarget> {
        let object = cv::object(ctx, value)?;
        Ok(wit::search::CommandTarget {
            command: cv::field(ctx, &object, "command", |ctx, value| {
                cv::to_string(ctx, value)
            })?,
            arguments: cv::field(ctx, &object, "arguments", |ctx, value| {
                cv::to_list(ctx, value, |ctx, value| {
                    from_js::commands_argument(ctx, value)
                })
            })?,
        })
    }

    /// What choosing a result does.
    pub fn search_search_target<'js>(
        ctx: &Ctx<'js>,
        value: Value<'js>,
    ) -> Conv<wit::search::SearchTarget> {
        let (tag, value) = cv::variant(ctx, value)?;
        match tag.as_str() {
            "file" => Ok(wit::search::SearchTarget::File(cv::payload(
                ctx,
                value,
                |ctx, value| cv::to_string(ctx, value),
            )?)),
            "location" => Ok(wit::search::SearchTarget::Location(cv::payload(
                ctx,
                value,
                |ctx, value| from_js::languages_location(ctx, value),
            )?)),
            "command" => Ok(wit::search::SearchTarget::Command(cv::payload(
                ctx,
                value,
                |ctx, value| from_js::search_command_target(ctx, value),
            )?)),
            other => Err(cv::unknown_case(
                "tag",
                other,
                &["file", "location", "command"],
            )),
        }
    }

    pub fn search_search_result<'js>(
        ctx: &Ctx<'js>,
        value: Value<'js>,
    ) -> Conv<wit::search::SearchResult> {
        let object = cv::object(ctx, value)?;
        Ok(wit::search::SearchResult {
            label: cv::field(ctx, &object, "label", |ctx, value| {
                cv::to_string(ctx, value)
            })?,
            matches: cv::field(ctx, &object, "matches", |ctx, value| {
                cv::to_list(ctx, value, |ctx, value| from_js::text_span(ctx, value))
            })?,
            detail: cv::field(ctx, &object, "detail", |ctx, value| {
                cv::to_option(ctx, value, |ctx, value| cv::to_string(ctx, value))
            })?,
            icon: cv::field(ctx, &object, "icon", |ctx, value| {
                cv::to_option(ctx, value, |ctx, value| from_js::icons_icon(ctx, value))
            })?,
            rank: cv::field(ctx, &object, "rank", |ctx, value| {
                cv::to_int::<i32>(ctx, value)
            })?,
            target: cv::field(ctx, &object, "target", |ctx, value| {
                from_js::search_search_target(ctx, value)
            })?,
        })
    }

    pub fn status_bar_side<'js>(ctx: &Ctx<'js>, value: Value<'js>) -> Conv<wit::status_bar::Side> {
        let case = cv::enum_case(ctx, value)?;
        match case.as_str() {
            "left" => Ok(wit::status_bar::Side::Left),
            "right" => Ok(wit::status_bar::Side::Right),
            other => Err(cv::unknown_case("", other, &["left", "right"])),
        }
    }

    pub fn status_bar_status_level<'js>(
        ctx: &Ctx<'js>,
        value: Value<'js>,
    ) -> Conv<wit::status_bar::StatusLevel> {
        let case = cv::enum_case(ctx, value)?;
        match case.as_str() {
            "normal" => Ok(wit::status_bar::StatusLevel::Normal),
            "busy" => Ok(wit::status_bar::StatusLevel::Busy),
            "warning" => Ok(wit::status_bar::StatusLevel::Warning),
            "error" => Ok(wit::status_bar::StatusLevel::Error),
            other => Err(cv::unknown_case(
                "",
                other,
                &["normal", "busy", "warning", "error"],
            )),
        }
    }

    pub fn status_bar_status<'js>(
        ctx: &Ctx<'js>,
        value: Value<'js>,
    ) -> Conv<wit::status_bar::Status> {
        let object = cv::object(ctx, value)?;
        Ok(wit::status_bar::Status {
            text: cv::field(ctx, &object, "text", |ctx, value| {
                from_js::texts_message(ctx, value)
            })?,
            tooltip: cv::field(ctx, &object, "tooltip", |ctx, value| {
                cv::to_option(ctx, value, |ctx, value| from_js::texts_message(ctx, value))
            })?,
            level: cv::field(ctx, &object, "level", |ctx, value| {
                from_js::status_bar_status_level(ctx, value)
            })?,
            command: cv::field(ctx, &object, "command", |ctx, value| {
                cv::to_option(ctx, value, |ctx, value| cv::to_string(ctx, value))
            })?,
            icon: cv::field(ctx, &object, "icon", |ctx, value| {
                cv::to_option(ctx, value, |ctx, value| from_js::icons_icon(ctx, value))
            })?,
        })
    }

    pub fn status_bar_status_item<'js>(
        ctx: &Ctx<'js>,
        value: Value<'js>,
    ) -> Conv<wit::status_bar::StatusItem> {
        let object = cv::object(ctx, value)?;
        Ok(wit::status_bar::StatusItem {
            id: cv::field(ctx, &object, "id", |ctx, value| cv::to_string(ctx, value))?,
            side: cv::field(ctx, &object, "side", |ctx, value| {
                from_js::status_bar_side(ctx, value)
            })?,
            order: cv::field(ctx, &object, "order", |ctx, value| {
                cv::to_int::<i32>(ctx, value)
            })?,
            initial: cv::field(ctx, &object, "initial", |ctx, value| {
                cv::to_option(ctx, value, |ctx, value| {
                    from_js::status_bar_status(ctx, value)
                })
            })?,
        })
    }

    /// How far the call of the plugin whose code runs has come (added in 0.4.1): the indicator of operations at the
    /// right of the status bar and its list show it. The plugin gives data, the core draws.
    pub fn status_bar_progress_report<'js>(
        ctx: &Ctx<'js>,
        value: Value<'js>,
    ) -> Conv<wit::status_bar::ProgressReport> {
        let object = cv::object(ctx, value)?;
        Ok(wit::status_bar::ProgressReport {
            title: cv::field(ctx, &object, "title", |ctx, value| {
                cv::to_option(ctx, value, |ctx, value| from_js::texts_label(ctx, value))
            })?,
            detail: cv::field(ctx, &object, "detail", |ctx, value| {
                cv::to_option(ctx, value, |ctx, value| from_js::texts_label(ctx, value))
            })?,
            fraction: cv::field(ctx, &object, "fraction", |ctx, value| {
                cv::to_option(ctx, value, |ctx, value| cv::to_f64(ctx, value))
            })?,
            stoppable: cv::field(ctx, &object, "stoppable", |ctx, value| {
                cv::to_bool(ctx, value)
            })?,
        })
    }

    pub fn notifications_notification_action<'js>(
        ctx: &Ctx<'js>,
        value: Value<'js>,
    ) -> Conv<wit::notifications::NotificationAction> {
        let object = cv::object(ctx, value)?;
        Ok(wit::notifications::NotificationAction {
            title_key: cv::field(ctx, &object, "titleKey", |ctx, value| {
                cv::to_string(ctx, value)
            })?,
            command: cv::field(ctx, &object, "command", |ctx, value| {
                cv::to_string(ctx, value)
            })?,
        })
    }

    pub fn notifications_notification<'js>(
        ctx: &Ctx<'js>,
        value: Value<'js>,
    ) -> Conv<wit::notifications::Notification> {
        let object = cv::object(ctx, value)?;
        Ok(wit::notifications::Notification {
            id: cv::field(ctx, &object, "id", |ctx, value| cv::to_string(ctx, value))?,
            severity: cv::field(ctx, &object, "severity", |ctx, value| {
                from_js::diagnostics_severity(ctx, value)
            })?,
            text_key: cv::field(ctx, &object, "textKey", |ctx, value| {
                cv::to_string(ctx, value)
            })?,
            actions: cv::field(ctx, &object, "actions", |ctx, value| {
                cv::to_list(ctx, value, |ctx, value| {
                    from_js::notifications_notification_action(ctx, value)
                })
            })?,
        })
    }

    pub fn background_background_task<'js>(
        ctx: &Ctx<'js>,
        value: Value<'js>,
    ) -> Conv<wit::background::BackgroundTask> {
        let object = cv::object(ctx, value)?;
        Ok(wit::background::BackgroundTask {
            id: cv::field(ctx, &object, "id", |ctx, value| cv::to_string(ctx, value))?,
            at_start: cv::field(ctx, &object, "atStart", |ctx, value| {
                cv::to_bool(ctx, value)
            })?,
        })
    }

    pub fn processes_process<'js>(
        ctx: &Ctx<'js>,
        value: Value<'js>,
    ) -> Conv<wit::processes::Process> {
        let object = cv::object(ctx, value)?;
        Ok(wit::processes::Process {
            id: cv::field(ctx, &object, "id", |ctx, value| cv::to_string(ctx, value))?,
        })
    }

    pub fn processes_environment_variable<'js>(
        ctx: &Ctx<'js>,
        value: Value<'js>,
    ) -> Conv<wit::processes::EnvironmentVariable> {
        let object = cv::object(ctx, value)?;
        Ok(wit::processes::EnvironmentVariable {
            name: cv::field(ctx, &object, "name", |ctx, value| cv::to_string(ctx, value))?,
            value: cv::field(ctx, &object, "value", |ctx, value| {
                cv::to_option(ctx, value, |ctx, value| cv::to_string(ctx, value))
            })?,
        })
    }

    /// The size of a pseudoterminal in cells.
    pub fn processes_terminal_size<'js>(
        ctx: &Ctx<'js>,
        value: Value<'js>,
    ) -> Conv<wit::processes::TerminalSize> {
        let object = cv::object(ctx, value)?;
        Ok(wit::processes::TerminalSize {
            columns: cv::field(ctx, &object, "columns", |ctx, value| {
                cv::to_int::<u16>(ctx, value)
            })?,
            rows: cv::field(ctx, &object, "rows", |ctx, value| {
                cv::to_int::<u16>(ctx, value)
            })?,
        })
    }

    pub fn processes_process_command<'js>(
        ctx: &Ctx<'js>,
        value: Value<'js>,
    ) -> Conv<wit::processes::ProcessCommand> {
        let object = cv::object(ctx, value)?;
        Ok(wit::processes::ProcessCommand {
            program: cv::field(ctx, &object, "program", |ctx, value| {
                cv::to_string(ctx, value)
            })?,
            arguments: cv::field(ctx, &object, "arguments", |ctx, value| {
                cv::to_list(ctx, value, |ctx, value| cv::to_string(ctx, value))
            })?,
            directory: cv::field(ctx, &object, "directory", |ctx, value| {
                cv::to_option(ctx, value, |ctx, value| cv::to_string(ctx, value))
            })?,
            environment: cv::field(ctx, &object, "environment", |ctx, value| {
                cv::to_list(ctx, value, |ctx, value| {
                    from_js::processes_environment_variable(ctx, value)
                })
            })?,
            argv0: cv::field(ctx, &object, "argv0", |ctx, value| {
                cv::to_option(ctx, value, |ctx, value| cv::to_string(ctx, value))
            })?,
            terminal: cv::field(ctx, &object, "terminal", |ctx, value| {
                cv::to_option(ctx, value, |ctx, value| {
                    from_js::processes_terminal_size(ctx, value)
                })
            })?,
        })
    }

    /// Who has the pseudoterminal of a process now.
    pub fn processes_foreground_group<'js>(
        ctx: &Ctx<'js>,
        value: Value<'js>,
    ) -> Conv<wit::processes::ForegroundGroup> {
        let object = cv::object(ctx, value)?;
        Ok(wit::processes::ForegroundGroup {
            program: cv::field(ctx, &object, "program", |ctx, value| {
                cv::to_string(ctx, value)
            })?,
            directory: cv::field(ctx, &object, "directory", |ctx, value| {
                cv::to_option(ctx, value, |ctx, value| cv::to_string(ctx, value))
            })?,
            leader: cv::field(ctx, &object, "leader", |ctx, value| cv::to_bool(ctx, value))?,
        })
    }

    pub fn processes_process_output<'js>(
        ctx: &Ctx<'js>,
        value: Value<'js>,
    ) -> Conv<wit::processes::ProcessOutput> {
        let (tag, value) = cv::variant(ctx, value)?;
        match tag.as_str() {
            "standard" => Ok(wit::processes::ProcessOutput::Standard(cv::payload(
                ctx,
                value,
                |ctx, value| cv::to_bytes(ctx, value),
            )?)),
            "error" => Ok(wit::processes::ProcessOutput::Error(cv::payload(
                ctx,
                value,
                |ctx, value| cv::to_bytes(ctx, value),
            )?)),
            "exited" => Ok(wit::processes::ProcessOutput::Exited(cv::payload(
                ctx,
                value,
                |ctx, value| cv::to_option(ctx, value, |ctx, value| cv::to_int::<i32>(ctx, value)),
            )?)),
            other => Err(cv::unknown_case(
                "tag",
                other,
                &["standard", "error", "exited"],
            )),
        }
    }

    pub fn downloads_download_content<'js>(
        ctx: &Ctx<'js>,
        value: Value<'js>,
    ) -> Conv<wit::downloads::DownloadContent> {
        let case = cv::enum_case(ctx, value)?;
        match case.as_str() {
            "file" => Ok(wit::downloads::DownloadContent::File),
            "tar-gz" => Ok(wit::downloads::DownloadContent::TarGz),
            other => Err(cv::unknown_case("", other, &["file", "tar-gz"])),
        }
    }

    pub fn downloads_download<'js>(
        ctx: &Ctx<'js>,
        value: Value<'js>,
    ) -> Conv<wit::downloads::Download> {
        let object = cv::object(ctx, value)?;
        Ok(wit::downloads::Download {
            id: cv::field(ctx, &object, "id", |ctx, value| cv::to_string(ctx, value))?,
            url: cv::field(ctx, &object, "url", |ctx, value| cv::to_string(ctx, value))?,
            sha512: cv::field(ctx, &object, "sha512", |ctx, value| {
                cv::to_string(ctx, value)
            })?,
            content: cv::field(ctx, &object, "content", |ctx, value| {
                from_js::downloads_download_content(ctx, value)
            })?,
        })
    }

    pub fn native_views_editor_view<'js>(
        ctx: &Ctx<'js>,
        value: Value<'js>,
    ) -> Conv<wit::native_views::EditorView> {
        let object = cv::object(ctx, value)?;
        Ok(wit::native_views::EditorView {
            id: cv::field(ctx, &object, "id", |ctx, value| cv::to_string(ctx, value))?,
        })
    }

    pub fn vcs_vcs_provider<'js>(ctx: &Ctx<'js>, value: Value<'js>) -> Conv<wit::vcs::VcsProvider> {
        let object = cv::object(ctx, value)?;
        Ok(wit::vcs::VcsProvider {
            id: cv::field(ctx, &object, "id", |ctx, value| cv::to_string(ctx, value))?,
            annotation_command: cv::field(ctx, &object, "annotationCommand", |ctx, value| {
                cv::to_option(ctx, value, |ctx, value| cv::to_string(ctx, value))
            })?,
            diff_command: cv::field(ctx, &object, "diffCommand", |ctx, value| {
                cv::to_option(ctx, value, |ctx, value| cv::to_string(ctx, value))
            })?,
            ignored: cv::field(ctx, &object, "ignored", |ctx, value| {
                cv::to_list(ctx, value, |ctx, value| cv::to_string(ctx, value))
            })?,
        })
    }

    /// What happened to a file, as one color: the one of the theme role `vcs-<state>`.
    pub fn vcs_file_state<'js>(ctx: &Ctx<'js>, value: Value<'js>) -> Conv<wit::vcs::FileState> {
        let case = cv::enum_case(ctx, value)?;
        match case.as_str() {
            "added" => Ok(wit::vcs::FileState::Added),
            "modified" => Ok(wit::vcs::FileState::Modified),
            "deleted" => Ok(wit::vcs::FileState::Deleted),
            "renamed" => Ok(wit::vcs::FileState::Renamed),
            "untracked" => Ok(wit::vcs::FileState::Untracked),
            "ignored" => Ok(wit::vcs::FileState::Ignored),
            "conflicted" => Ok(wit::vcs::FileState::Conflicted),
            other => Err(cv::unknown_case(
                "",
                other,
                &[
                    "added",
                    "modified",
                    "deleted",
                    "renamed",
                    "untracked",
                    "ignored",
                    "conflicted",
                ],
            )),
        }
    }

    pub fn vcs_file_status<'js>(ctx: &Ctx<'js>, value: Value<'js>) -> Conv<wit::vcs::FileStatus> {
        let object = cv::object(ctx, value)?;
        Ok(wit::vcs::FileStatus {
            path: cv::field(ctx, &object, "path", |ctx, value| cv::to_string(ctx, value))?,
            state: cv::field(ctx, &object, "state", |ctx, value| {
                from_js::vcs_file_state(ctx, value)
            })?,
        })
    }

    /// What a file was before its changes: what the marks on the margin are against.
    pub fn vcs_file_base<'js>(ctx: &Ctx<'js>, value: Value<'js>) -> Conv<wit::vcs::FileBase> {
        let object = cv::object(ctx, value)?;
        Ok(wit::vcs::FileBase {
            content: cv::field(ctx, &object, "content", |ctx, value| {
                cv::to_bytes(ctx, value)
            })?,
            revision: cv::field(ctx, &object, "revision", |ctx, value| {
                cv::to_string(ctx, value)
            })?,
        })
    }

    /// Who last changed some lines of a file.
    pub fn vcs_annotation<'js>(ctx: &Ctx<'js>, value: Value<'js>) -> Conv<wit::vcs::Annotation> {
        let object = cv::object(ctx, value)?;
        Ok(wit::vcs::Annotation {
            lines: cv::field(ctx, &object, "lines", |ctx, value| {
                from_js::text_range(ctx, value)
            })?,
            revision: cv::field(ctx, &object, "revision", |ctx, value| {
                cv::to_string(ctx, value)
            })?,
            author: cv::field(ctx, &object, "author", |ctx, value| {
                cv::to_string(ctx, value)
            })?,
            time: cv::field(ctx, &object, "time", |ctx, value| cv::to_s64(ctx, value))?,
            summary: cv::field(ctx, &object, "summary", |ctx, value| {
                cv::to_string(ctx, value)
            })?,
        })
    }

    pub fn vcs_directory_change<'js>(
        ctx: &Ctx<'js>,
        value: Value<'js>,
    ) -> Conv<wit::vcs::DirectoryChange> {
        let object = cv::object(ctx, value)?;
        Ok(wit::vcs::DirectoryChange {
            directory: cv::field(ctx, &object, "directory", |ctx, value| {
                cv::to_string(ctx, value)
            })?,
            paths: cv::field(ctx, &object, "paths", |ctx, value| {
                cv::to_list(ctx, value, |ctx, value| cv::to_string(ctx, value))
            })?,
        })
    }

    /// What changed in the watched directories, see `vcs-handler.event`. Changes are joined while the
    /// plugin handles an earlier event and for 50 ms after the first one, as `project-event` joins them.
    pub fn vcs_vcs_event<'js>(ctx: &Ctx<'js>, value: Value<'js>) -> Conv<wit::vcs::VcsEvent> {
        let (tag, value) = cv::variant(ctx, value)?;
        match tag.as_str() {
            "changed" => Ok(wit::vcs::VcsEvent::Changed(cv::payload(
                ctx,
                value,
                |ctx, value| {
                    cv::to_list(ctx, value, |ctx, value| {
                        from_js::vcs_directory_change(ctx, value)
                    })
                },
            )?)),
            "rescan" => Ok(wit::vcs::VcsEvent::Rescan(cv::payload(
                ctx,
                value,
                |ctx, value| cv::to_list(ctx, value, |ctx, value| cv::to_string(ctx, value)),
            )?)),
            other => Err(cv::unknown_case("tag", other, &["changed", "rescan"])),
        }
    }

    pub fn pick_lists_pick_list<'js>(
        ctx: &Ctx<'js>,
        value: Value<'js>,
    ) -> Conv<wit::pick_lists::PickList> {
        let object = cv::object(ctx, value)?;
        Ok(wit::pick_lists::PickList {
            id: cv::field(ctx, &object, "id", |ctx, value| cv::to_string(ctx, value))?,
            title_key: cv::field(ctx, &object, "titleKey", |ctx, value| {
                cv::to_string(ctx, value)
            })?,
            placeholder_key: cv::field(ctx, &object, "placeholderKey", |ctx, value| {
                cv::to_option(ctx, value, |ctx, value| cv::to_string(ctx, value))
            })?,
        })
    }

    pub fn pick_lists_pick_item<'js>(
        ctx: &Ctx<'js>,
        value: Value<'js>,
    ) -> Conv<wit::pick_lists::PickItem> {
        let object = cv::object(ctx, value)?;
        Ok(wit::pick_lists::PickItem {
            label: cv::field(ctx, &object, "label", |ctx, value| {
                from_js::texts_label(ctx, value)
            })?,
            detail: cv::field(ctx, &object, "detail", |ctx, value| {
                cv::to_option(ctx, value, |ctx, value| cv::to_string(ctx, value))
            })?,
            icon: cv::field(ctx, &object, "icon", |ctx, value| {
                cv::to_option(ctx, value, |ctx, value| from_js::icons_icon(ctx, value))
            })?,
            group_key: cv::field(ctx, &object, "groupKey", |ctx, value| {
                cv::to_option(ctx, value, |ctx, value| cv::to_string(ctx, value))
            })?,
            pinned: cv::field(ctx, &object, "pinned", |ctx, value| cv::to_bool(ctx, value))?,
            command: cv::field(ctx, &object, "command", |ctx, value| {
                from_js::search_command_target(ctx, value)
            })?,
        })
    }

    /// Where the list is shown.
    pub fn pick_lists_pick_anchor<'js>(
        ctx: &Ctx<'js>,
        value: Value<'js>,
    ) -> Conv<wit::pick_lists::PickAnchor> {
        let (tag, value) = cv::variant(ctx, value)?;
        match tag.as_str() {
            "center" => Ok(wit::pick_lists::PickAnchor::Center),
            "status-item" => Ok(wit::pick_lists::PickAnchor::StatusItem(cv::payload(
                ctx,
                value,
                |ctx, value| cv::to_string(ctx, value),
            )?)),
            other => Err(cv::unknown_case("tag", other, &["center", "status-item"])),
        }
    }

    /// A field where the user types one line, such as the name of a new branch: `ask-text` shows it, and Enter
    /// runs a command of the plugin with what the user typed. The core writes the name of the plugin in the
    /// dialog.
    pub fn dialogs_text_prompt<'js>(
        ctx: &Ctx<'js>,
        value: Value<'js>,
    ) -> Conv<wit::dialogs::TextPrompt> {
        let object = cv::object(ctx, value)?;
        Ok(wit::dialogs::TextPrompt {
            id: cv::field(ctx, &object, "id", |ctx, value| cv::to_string(ctx, value))?,
            title_key: cv::field(ctx, &object, "titleKey", |ctx, value| {
                cv::to_string(ctx, value)
            })?,
            placeholder_key: cv::field(ctx, &object, "placeholderKey", |ctx, value| {
                cv::to_option(ctx, value, |ctx, value| cv::to_string(ctx, value))
            })?,
            command: cv::field(ctx, &object, "command", |ctx, value| {
                cv::to_string(ctx, value)
            })?,
        })
    }

    /// A question whether to do something that cannot be undone, such as deleting a stash: `confirm` shows it,
    /// and its button runs a command of the plugin. The core writes the name of the plugin in the dialog. Added
    /// in 0.4.
    pub fn dialogs_confirmation<'js>(
        ctx: &Ctx<'js>,
        value: Value<'js>,
    ) -> Conv<wit::dialogs::Confirmation> {
        let object = cv::object(ctx, value)?;
        Ok(wit::dialogs::Confirmation {
            id: cv::field(ctx, &object, "id", |ctx, value| cv::to_string(ctx, value))?,
            title_key: cv::field(ctx, &object, "titleKey", |ctx, value| {
                cv::to_string(ctx, value)
            })?,
            text_key: cv::field(ctx, &object, "textKey", |ctx, value| {
                cv::to_string(ctx, value)
            })?,
            confirm_key: cv::field(ctx, &object, "confirmKey", |ctx, value| {
                cv::to_string(ctx, value)
            })?,
            command: cv::field(ctx, &object, "command", |ctx, value| {
                cv::to_string(ctx, value)
            })?,
        })
    }

    pub fn terminals_terminal_provider<'js>(
        ctx: &Ctx<'js>,
        value: Value<'js>,
    ) -> Conv<wit::terminals::TerminalProvider> {
        let object = cv::object(ctx, value)?;
        Ok(wit::terminals::TerminalProvider {
            id: cv::field(ctx, &object, "id", |ctx, value| cv::to_string(ctx, value))?,
        })
    }

    /// Which store of the plugin.
    pub fn storage_store<'js>(ctx: &Ctx<'js>, value: Value<'js>) -> Conv<wit::storage::Store> {
        let case = cv::enum_case(ctx, value)?;
        match case.as_str() {
            "global" => Ok(wit::storage::Store::Global),
            "project" => Ok(wit::storage::Store::Project),
            other => Err(cv::unknown_case("", other, &["global", "project"])),
        }
    }

    pub fn themes_appearance<'js>(
        ctx: &Ctx<'js>,
        value: Value<'js>,
    ) -> Conv<wit::themes::Appearance> {
        let case = cv::enum_case(ctx, value)?;
        match case.as_str() {
            "light" => Ok(wit::themes::Appearance::Light),
            "dark" => Ok(wit::themes::Appearance::Dark),
            other => Err(cv::unknown_case("", other, &["light", "dark"])),
        }
    }

    pub fn themes_color<'js>(ctx: &Ctx<'js>, value: Value<'js>) -> Conv<wit::themes::Color> {
        let object = cv::object(ctx, value)?;
        Ok(wit::themes::Color {
            red: cv::field(ctx, &object, "red", |ctx, value| {
                cv::to_int::<u8>(ctx, value)
            })?,
            green: cv::field(ctx, &object, "green", |ctx, value| {
                cv::to_int::<u8>(ctx, value)
            })?,
            blue: cv::field(ctx, &object, "blue", |ctx, value| {
                cv::to_int::<u8>(ctx, value)
            })?,
            alpha: cv::field(ctx, &object, "alpha", |ctx, value| {
                cv::to_int::<u8>(ctx, value)
            })?,
        })
    }

    /// What a color is used for.
    pub fn themes_color_role<'js>(
        ctx: &Ctx<'js>,
        value: Value<'js>,
    ) -> Conv<wit::themes::ColorRole> {
        let case = cv::enum_case(ctx, value)?;
        match case.as_str() {
            "background" => Ok(wit::themes::ColorRole::Background),
            "foreground" => Ok(wit::themes::ColorRole::Foreground),
            "muted-foreground" => Ok(wit::themes::ColorRole::MutedForeground),
            "border" => Ok(wit::themes::ColorRole::Border),
            "accent" => Ok(wit::themes::ColorRole::Accent),
            "accent-foreground" => Ok(wit::themes::ColorRole::AccentForeground),
            "focus-border" => Ok(wit::themes::ColorRole::FocusBorder),
            "selection" => Ok(wit::themes::ColorRole::Selection),
            "caret" => Ok(wit::themes::ColorRole::Caret),
            "link" => Ok(wit::themes::ColorRole::Link),
            "panel-background" => Ok(wit::themes::ColorRole::PanelBackground),
            "panel-foreground" => Ok(wit::themes::ColorRole::PanelForeground),
            "title-bar-background" => Ok(wit::themes::ColorRole::TitleBarBackground),
            "status-bar-background" => Ok(wit::themes::ColorRole::StatusBarBackground),
            "tab-bar-background" => Ok(wit::themes::ColorRole::TabBarBackground),
            "tab-active-background" => Ok(wit::themes::ColorRole::TabActiveBackground),
            "tab-active-foreground" => Ok(wit::themes::ColorRole::TabActiveForeground),
            "row-hover-background" => Ok(wit::themes::ColorRole::RowHoverBackground),
            "row-selected-background" => Ok(wit::themes::ColorRole::RowSelectedBackground),
            "popup-background" => Ok(wit::themes::ColorRole::PopupBackground),
            "popup-foreground" => Ok(wit::themes::ColorRole::PopupForeground),
            "input-border" => Ok(wit::themes::ColorRole::InputBorder),
            "scrollbar" => Ok(wit::themes::ColorRole::Scrollbar),
            "error" => Ok(wit::themes::ColorRole::Error),
            "warning" => Ok(wit::themes::ColorRole::Warning),
            "success" => Ok(wit::themes::ColorRole::Success),
            "info" => Ok(wit::themes::ColorRole::Info),
            "muted-background" => Ok(wit::themes::ColorRole::MutedBackground),
            "vcs-added" => Ok(wit::themes::ColorRole::VcsAdded),
            "vcs-modified" => Ok(wit::themes::ColorRole::VcsModified),
            "vcs-deleted" => Ok(wit::themes::ColorRole::VcsDeleted),
            "vcs-renamed" => Ok(wit::themes::ColorRole::VcsRenamed),
            "vcs-untracked" => Ok(wit::themes::ColorRole::VcsUntracked),
            "vcs-ignored" => Ok(wit::themes::ColorRole::VcsIgnored),
            "vcs-conflicted" => Ok(wit::themes::ColorRole::VcsConflicted),
            "graph1" => Ok(wit::themes::ColorRole::Graph1),
            "graph2" => Ok(wit::themes::ColorRole::Graph2),
            "graph3" => Ok(wit::themes::ColorRole::Graph3),
            "graph4" => Ok(wit::themes::ColorRole::Graph4),
            "graph5" => Ok(wit::themes::ColorRole::Graph5),
            "graph6" => Ok(wit::themes::ColorRole::Graph6),
            "graph7" => Ok(wit::themes::ColorRole::Graph7),
            "graph8" => Ok(wit::themes::ColorRole::Graph8),
            "terminal-foreground" => Ok(wit::themes::ColorRole::TerminalForeground),
            "terminal-background" => Ok(wit::themes::ColorRole::TerminalBackground),
            "terminal-cursor" => Ok(wit::themes::ColorRole::TerminalCursor),
            "terminal-selection" => Ok(wit::themes::ColorRole::TerminalSelection),
            "ansi-black" => Ok(wit::themes::ColorRole::AnsiBlack),
            "ansi-red" => Ok(wit::themes::ColorRole::AnsiRed),
            "ansi-green" => Ok(wit::themes::ColorRole::AnsiGreen),
            "ansi-yellow" => Ok(wit::themes::ColorRole::AnsiYellow),
            "ansi-blue" => Ok(wit::themes::ColorRole::AnsiBlue),
            "ansi-magenta" => Ok(wit::themes::ColorRole::AnsiMagenta),
            "ansi-cyan" => Ok(wit::themes::ColorRole::AnsiCyan),
            "ansi-white" => Ok(wit::themes::ColorRole::AnsiWhite),
            "ansi-bright-black" => Ok(wit::themes::ColorRole::AnsiBrightBlack),
            "ansi-bright-red" => Ok(wit::themes::ColorRole::AnsiBrightRed),
            "ansi-bright-green" => Ok(wit::themes::ColorRole::AnsiBrightGreen),
            "ansi-bright-yellow" => Ok(wit::themes::ColorRole::AnsiBrightYellow),
            "ansi-bright-blue" => Ok(wit::themes::ColorRole::AnsiBrightBlue),
            "ansi-bright-magenta" => Ok(wit::themes::ColorRole::AnsiBrightMagenta),
            "ansi-bright-cyan" => Ok(wit::themes::ColorRole::AnsiBrightCyan),
            "ansi-bright-white" => Ok(wit::themes::ColorRole::AnsiBrightWhite),
            other => Err(cv::unknown_case(
                "",
                other,
                &[
                    "background",
                    "foreground",
                    "muted-foreground",
                    "border",
                    "accent",
                    "accent-foreground",
                    "focus-border",
                    "selection",
                    "caret",
                    "link",
                    "panel-background",
                    "panel-foreground",
                    "title-bar-background",
                    "status-bar-background",
                    "tab-bar-background",
                    "tab-active-background",
                    "tab-active-foreground",
                    "row-hover-background",
                    "row-selected-background",
                    "popup-background",
                    "popup-foreground",
                    "input-border",
                    "scrollbar",
                    "error",
                    "warning",
                    "success",
                    "info",
                    "muted-background",
                    "vcs-added",
                    "vcs-modified",
                    "vcs-deleted",
                    "vcs-renamed",
                    "vcs-untracked",
                    "vcs-ignored",
                    "vcs-conflicted",
                    "graph1",
                    "graph2",
                    "graph3",
                    "graph4",
                    "graph5",
                    "graph6",
                    "graph7",
                    "graph8",
                    "terminal-foreground",
                    "terminal-background",
                    "terminal-cursor",
                    "terminal-selection",
                    "ansi-black",
                    "ansi-red",
                    "ansi-green",
                    "ansi-yellow",
                    "ansi-blue",
                    "ansi-magenta",
                    "ansi-cyan",
                    "ansi-white",
                    "ansi-bright-black",
                    "ansi-bright-red",
                    "ansi-bright-green",
                    "ansi-bright-yellow",
                    "ansi-bright-blue",
                    "ansi-bright-magenta",
                    "ansi-bright-cyan",
                    "ansi-bright-white",
                ],
            )),
        }
    }

    pub fn themes_theme_color<'js>(
        ctx: &Ctx<'js>,
        value: Value<'js>,
    ) -> Conv<wit::themes::ThemeColor> {
        let object = cv::object(ctx, value)?;
        Ok(wit::themes::ThemeColor {
            role: cv::field(ctx, &object, "role", |ctx, value| {
                from_js::themes_color_role(ctx, value)
            })?,
            color: cv::field(ctx, &object, "color", |ctx, value| {
                from_js::themes_color(ctx, value)
            })?,
        })
    }

    pub fn themes_theme<'js>(ctx: &Ctx<'js>, value: Value<'js>) -> Conv<wit::themes::Theme> {
        let object = cv::object(ctx, value)?;
        Ok(wit::themes::Theme {
            id: cv::field(ctx, &object, "id", |ctx, value| cv::to_string(ctx, value))?,
            name_key: cv::field(ctx, &object, "nameKey", |ctx, value| {
                cv::to_string(ctx, value)
            })?,
            appearance: cv::field(ctx, &object, "appearance", |ctx, value| {
                from_js::themes_appearance(ctx, value)
            })?,
            colors: cv::field(ctx, &object, "colors", |ctx, value| {
                cv::to_list(ctx, value, |ctx, value| {
                    from_js::themes_theme_color(ctx, value)
                })
            })?,
        })
    }

    pub fn decorations_decoration_source<'js>(
        ctx: &Ctx<'js>,
        value: Value<'js>,
    ) -> Conv<wit::decorations::DecorationSource> {
        let object = cv::object(ctx, value)?;
        Ok(wit::decorations::DecorationSource {
            id: cv::field(ctx, &object, "id", |ctx, value| cv::to_string(ctx, value))?,
        })
    }

    pub fn decorations_underline<'js>(
        ctx: &Ctx<'js>,
        value: Value<'js>,
    ) -> Conv<wit::decorations::Underline> {
        let object = cv::object(ctx, value)?;
        Ok(wit::decorations::Underline {
            wavy: cv::field(ctx, &object, "wavy", |ctx, value| cv::to_bool(ctx, value))?,
            color: cv::field(ctx, &object, "color", |ctx, value| {
                from_js::themes_color_role(ctx, value)
            })?,
        })
    }

    pub fn decorations_gutter_icon<'js>(
        ctx: &Ctx<'js>,
        value: Value<'js>,
    ) -> Conv<wit::decorations::GutterIcon> {
        let object = cv::object(ctx, value)?;
        Ok(wit::decorations::GutterIcon {
            icon: cv::field(ctx, &object, "icon", |ctx, value| {
                from_js::icons_icon(ctx, value)
            })?,
            tooltip: cv::field(ctx, &object, "tooltip", |ctx, value| {
                cv::to_option(ctx, value, |ctx, value| from_js::texts_message(ctx, value))
            })?,
            command: cv::field(ctx, &object, "command", |ctx, value| {
                cv::to_option(ctx, value, |ctx, value| {
                    from_js::search_command_target(ctx, value)
                })
            })?,
        })
    }

    pub fn decorations_decoration_kind<'js>(
        ctx: &Ctx<'js>,
        value: Value<'js>,
    ) -> Conv<wit::decorations::DecorationKind> {
        let (tag, value) = cv::variant(ctx, value)?;
        match tag.as_str() {
            "underline" => Ok(wit::decorations::DecorationKind::Underline(cv::payload(
                ctx,
                value,
                |ctx, value| from_js::decorations_underline(ctx, value),
            )?)),
            "strikethrough" => Ok(wit::decorations::DecorationKind::Strikethrough),
            "faded" => Ok(wit::decorations::DecorationKind::Faded),
            "text-color" => Ok(wit::decorations::DecorationKind::TextColor(cv::payload(
                ctx,
                value,
                |ctx, value| from_js::themes_color_role(ctx, value),
            )?)),
            "background" => Ok(wit::decorations::DecorationKind::Background(cv::payload(
                ctx,
                value,
                |ctx, value| from_js::themes_color_role(ctx, value),
            )?)),
            "gutter-icon" => Ok(wit::decorations::DecorationKind::GutterIcon(cv::payload(
                ctx,
                value,
                |ctx, value| from_js::decorations_gutter_icon(ctx, value),
            )?)),
            "ruler" => Ok(wit::decorations::DecorationKind::Ruler(cv::payload(
                ctx,
                value,
                |ctx, value| from_js::themes_color_role(ctx, value),
            )?)),
            other => Err(cv::unknown_case(
                "tag",
                other,
                &[
                    "underline",
                    "strikethrough",
                    "faded",
                    "text-color",
                    "background",
                    "gutter-icon",
                    "ruler",
                ],
            )),
        }
    }

    pub fn decorations_decoration<'js>(
        ctx: &Ctx<'js>,
        value: Value<'js>,
    ) -> Conv<wit::decorations::Decoration> {
        let object = cv::object(ctx, value)?;
        Ok(wit::decorations::Decoration {
            range: cv::field(ctx, &object, "range", |ctx, value| {
                from_js::text_range(ctx, value)
            })?,
            kind: cv::field(ctx, &object, "kind", |ctx, value| {
                from_js::decorations_decoration_kind(ctx, value)
            })?,
        })
    }

    /// Where a plugin comes from.
    pub fn plugins_plugin_origin<'js>(
        ctx: &Ctx<'js>,
        value: Value<'js>,
    ) -> Conv<wit::plugins::PluginOrigin> {
        let case = cv::enum_case(ctx, value)?;
        match case.as_str() {
            "built-in" => Ok(wit::plugins::PluginOrigin::BuiltIn),
            "global" => Ok(wit::plugins::PluginOrigin::Global),
            "project" => Ok(wit::plugins::PluginOrigin::Project),
            other => Err(cv::unknown_case(
                "",
                other,
                &["built-in", "global", "project"],
            )),
        }
    }

    /// Where a plugin is in its life.
    pub fn plugins_plugin_state<'js>(
        ctx: &Ctx<'js>,
        value: Value<'js>,
    ) -> Conv<wit::plugins::PluginState> {
        let (tag, value) = cv::variant(ctx, value)?;
        match tag.as_str() {
            "found" => Ok(wit::plugins::PluginState::Found),
            "sleeping" => Ok(wit::plugins::PluginState::Sleeping),
            "waits-for-window" => Ok(wit::plugins::PluginState::WaitsForWindow),
            "running" => Ok(wit::plugins::PluginState::Running),
            "waits-for-permissions" => Ok(wit::plugins::PluginState::WaitsForPermissions),
            "failed" => Ok(wit::plugins::PluginState::Failed(cv::payload(
                ctx,
                value,
                |ctx, value| from_js::errors_api_error(ctx, value),
            )?)),
            "disabled" => Ok(wit::plugins::PluginState::Disabled),
            "safe-mode" => Ok(wit::plugins::PluginState::SafeMode),
            "untrusted-project" => Ok(wit::plugins::PluginState::UntrustedProject),
            other => Err(cv::unknown_case(
                "tag",
                other,
                &[
                    "found",
                    "sleeping",
                    "waits-for-window",
                    "running",
                    "waits-for-permissions",
                    "failed",
                    "disabled",
                    "safe-mode",
                    "untrusted-project",
                ],
            )),
        }
    }

    /// What the calls of the handlers of a plugin cost, since it was registered in the project.
    pub fn plugins_plugin_account<'js>(
        ctx: &Ctx<'js>,
        value: Value<'js>,
    ) -> Conv<wit::plugins::PluginAccount> {
        let object = cv::object(ctx, value)?;
        Ok(wit::plugins::PluginAccount {
            calls: cv::field(ctx, &object, "calls", |ctx, value| cv::to_u64(ctx, value))?,
            errors: cv::field(ctx, &object, "errors", |ctx, value| cv::to_u64(ctx, value))?,
            total_microseconds: cv::field(ctx, &object, "totalMicroseconds", |ctx, value| {
                cv::to_u64(ctx, value)
            })?,
            worst_microseconds: cv::field(ctx, &object, "worstMicroseconds", |ctx, value| {
                cv::to_u64(ctx, value)
            })?,
            memory_bytes: cv::field(ctx, &object, "memoryBytes", |ctx, value| {
                cv::to_option(ctx, value, |ctx, value| cv::to_u64(ctx, value))
            })?,
            reloads: cv::field(ctx, &object, "reloads", |ctx, value| cv::to_u64(ctx, value))?,
            last_error: cv::field(ctx, &object, "lastError", |ctx, value| {
                cv::to_option(ctx, value, |ctx, value| {
                    from_js::errors_api_error(ctx, value)
                })
            })?,
            code_microseconds: cv::field(ctx, &object, "codeMicroseconds", |ctx, value| {
                cv::to_option(ctx, value, |ctx, value| cv::to_u64(ctx, value))
            })?,
            busiest_code_microseconds: cv::field(
                ctx,
                &object,
                "busiestCodeMicroseconds",
                |ctx, value| cv::to_option(ctx, value, |ctx, value| cv::to_u64(ctx, value)),
            )?,
        })
    }

    /// What became of the version in Rust of a third-party plugin (its port): a faster form of the same plugin,
    /// built from the sources in `rust/` of its folder and turned on only when it replays every recording of the
    /// plugin the way its frozen TypeScript did. The TypeScript stays the specification and the version to go back to.
    /// Added in 0.4 with step 2 of stage 6.
    pub fn plugins_port_state<'js>(
        ctx: &Ctx<'js>,
        value: Value<'js>,
    ) -> Conv<wit::plugins::PortState> {
        let (tag, value) = cv::variant(ctx, value)?;
        match tag.as_str() {
            "none" => Ok(wit::plugins::PortState::None),
            "suggested" => Ok(wit::plugins::PortState::Suggested),
            "project" => Ok(wit::plugins::PortState::Project),
            "active" => Ok(wit::plugins::PortState::Active),
            "stale" => Ok(wit::plugins::PortState::Stale(cv::payload(
                ctx,
                value,
                |ctx, value| from_js::errors_api_error(ctx, value),
            )?)),
            "fell-back" => Ok(wit::plugins::PortState::FellBack(cv::payload(
                ctx,
                value,
                |ctx, value| from_js::errors_api_error(ctx, value),
            )?)),
            other => Err(cv::unknown_case(
                "tag",
                other,
                &[
                    "none",
                    "suggested",
                    "project",
                    "active",
                    "stale",
                    "fell-back",
                ],
            )),
        }
    }

    /// One thing a third-party plugin asks to be allowed, as the question of the application says it.
    pub fn plugins_permission_line<'js>(
        ctx: &Ctx<'js>,
        value: Value<'js>,
    ) -> Conv<wit::plugins::PermissionLine> {
        let object = cv::object(ctx, value)?;
        Ok(wit::plugins::PermissionLine {
            text: cv::field(ctx, &object, "text", |ctx, value| cv::to_string(ctx, value))?,
            granted: cv::field(ctx, &object, "granted", |ctx, value| {
                cv::to_bool(ctx, value)
            })?,
            new: cv::field(ctx, &object, "new", |ctx, value| cv::to_bool(ctx, value))?,
            dangerous: cv::field(ctx, &object, "dangerous", |ctx, value| {
                cv::to_bool(ctx, value)
            })?,
        })
    }

    /// A plugin of the project.
    pub fn plugins_plugin_summary<'js>(
        ctx: &Ctx<'js>,
        value: Value<'js>,
    ) -> Conv<wit::plugins::PluginSummary> {
        let object = cv::object(ctx, value)?;
        Ok(wit::plugins::PluginSummary {
            id: cv::field(ctx, &object, "id", |ctx, value| cv::to_string(ctx, value))?,
            name: cv::field(ctx, &object, "name", |ctx, value| cv::to_string(ctx, value))?,
            author: cv::field(ctx, &object, "author", |ctx, value| {
                cv::to_option(ctx, value, |ctx, value| cv::to_string(ctx, value))
            })?,
            version: cv::field(ctx, &object, "version", |ctx, value| {
                cv::to_option(ctx, value, |ctx, value| cv::to_string(ctx, value))
            })?,
            origin: cv::field(ctx, &object, "origin", |ctx, value| {
                from_js::plugins_plugin_origin(ctx, value)
            })?,
            state: cv::field(ctx, &object, "state", |ctx, value| {
                from_js::plugins_plugin_state(ctx, value)
            })?,
            frozen: cv::field(ctx, &object, "frozen", |ctx, value| cv::to_bool(ctx, value))?,
            draft_differs: cv::field(ctx, &object, "draftDiffers", |ctx, value| {
                cv::to_bool(ctx, value)
            })?,
            folder: cv::field(ctx, &object, "folder", |ctx, value| {
                cv::to_option(ctx, value, |ctx, value| cv::to_string(ctx, value))
            })?,
            owner: cv::field(ctx, &object, "owner", |ctx, value| {
                cv::to_option(ctx, value, |ctx, value| cv::to_string(ctx, value))
            })?,
            problems: cv::field(ctx, &object, "problems", |ctx, value| {
                cv::to_list(ctx, value, |ctx, value| {
                    from_js::errors_api_error(ctx, value)
                })
            })?,
            permissions: cv::field(ctx, &object, "permissions", |ctx, value| {
                cv::to_list(ctx, value, |ctx, value| {
                    from_js::plugins_permission_line(ctx, value)
                })
            })?,
            asking: cv::field(ctx, &object, "asking", |ctx, value| cv::to_bool(ctx, value))?,
            account: cv::field(ctx, &object, "account", |ctx, value| {
                from_js::plugins_plugin_account(ctx, value)
            })?,
            recording: cv::field(ctx, &object, "recording", |ctx, value| {
                cv::to_option(ctx, value, |ctx, value| cv::to_string(ctx, value))
            })?,
            port: cv::field(ctx, &object, "port", |ctx, value| {
                from_js::plugins_port_state(ctx, value)
            })?,
        })
    }

    /// How much a line of `console` says.
    pub fn plugins_console_level<'js>(
        ctx: &Ctx<'js>,
        value: Value<'js>,
    ) -> Conv<wit::plugins::ConsoleLevel> {
        let case = cv::enum_case(ctx, value)?;
        match case.as_str() {
            "debug" => Ok(wit::plugins::ConsoleLevel::Debug),
            "info" => Ok(wit::plugins::ConsoleLevel::Info),
            "warn" => Ok(wit::plugins::ConsoleLevel::Warn),
            "error" => Ok(wit::plugins::ConsoleLevel::Error),
            other => Err(cv::unknown_case(
                "",
                other,
                &["debug", "info", "warn", "error"],
            )),
        }
    }

    /// A line that a third-party plugin wrote with `console`, or an exception it did not catch.
    pub fn plugins_console_entry<'js>(
        ctx: &Ctx<'js>,
        value: Value<'js>,
    ) -> Conv<wit::plugins::ConsoleEntry> {
        let object = cv::object(ctx, value)?;
        Ok(wit::plugins::ConsoleEntry {
            level: cv::field(ctx, &object, "level", |ctx, value| {
                from_js::plugins_console_level(ctx, value)
            })?,
            text: cv::field(ctx, &object, "text", |ctx, value| cv::to_string(ctx, value))?,
        })
    }
}

/// What the module `webcyclone:plugin` exports besides `ApiError` and `apiVersion`.
pub const SERVICES: &[&str] = &[
    "documents",
    "diagnostics",
    "commands",
    "settings",
    "toolWindows",
    "project",
    "search",
    "statusBar",
    "notifications",
    "background",
    "processes",
    "downloads",
    "nativeViews",
    "vcs",
    "pickLists",
    "dialogs",
    "terminals",
    "system",
    "storage",
    "clipboard",
    "secrets",
    "leaving",
    "decorations",
    "plugins",
];

/// The objects of the services, one per interface of the world that has functions.
pub fn services<'js>(
    ctx: &Ctx<'js>,
    exports: &rquickjs::module::Exports<'js>,
) -> rquickjs::Result<()> {
    {
        let object = Object::new(ctx.clone())?;
        object.set(
            "openDocuments",
            Function::new(
                ctx.clone(),
                |ctx: Ctx<'js>, _args: Rest<Value<'js>>| -> rquickjs::Result<Value<'js>> {
                    let ctx = &ctx;
                    let result = wit::documents::open_documents();
                    cv::from_list(ctx, result, |ctx, value| value.into_js(ctx))
                },
            )?
            .with_name("openDocuments")?,
        )?;
        object.set(
            "active",
            Function::new(
                ctx.clone(),
                |ctx: Ctx<'js>, _args: Rest<Value<'js>>| -> rquickjs::Result<Value<'js>> {
                    let ctx = &ctx;
                    let result = wit::documents::active();
                    cv::from_option(ctx, result, |ctx, value| value.into_js(ctx))
                },
            )?
            .with_name("active")?,
        )?;
        object.set(
            "languageOf",
            Function::new(
                ctx.clone(),
                |ctx: Ctx<'js>, args: Rest<Value<'js>>| -> rquickjs::Result<Value<'js>> {
                    let ctx = &ctx;
                    let budget = cv::Budget::start();
                    let a_path = cv::arg(
                        ctx,
                        &args,
                        "documents.languageOf",
                        0,
                        "path",
                        |ctx, value| cv::to_string(ctx, value),
                    )?;
                    drop(budget);
                    let result = wit::documents::language_of(a_path.pass());
                    result.into_js(ctx)
                },
            )?
            .with_name("languageOf")?,
        )?;
        object.set(
            "text",
            Function::new(
                ctx.clone(),
                |ctx: Ctx<'js>, args: Rest<Value<'js>>| -> rquickjs::Result<Value<'js>> {
                    let ctx = &ctx;
                    let budget = cv::Budget::start();
                    let a_path = cv::arg(ctx, &args, "documents.text", 0, "path", |ctx, value| {
                        cv::to_string(ctx, value)
                    })?;
                    drop(budget);
                    let result = wit::documents::text(a_path.pass());
                    cv::from_option(ctx, result, |ctx, value| value.into_js(ctx))
                },
            )?
            .with_name("text")?,
        )?;
        object.set(
            "read",
            Function::new(
                ctx.clone(),
                |ctx: Ctx<'js>, args: Rest<Value<'js>>| -> rquickjs::Result<Value<'js>> {
                    let ctx = &ctx;
                    let budget = cv::Budget::start();
                    let a_path = cv::arg(ctx, &args, "documents.read", 0, "path", |ctx, value| {
                        cv::to_string(ctx, value)
                    })?;
                    drop(budget);
                    crate::calls::import(ctx, async move {
                        let result = wit::documents::read(a_path).await;
                        crate::calls::Settle::new(move |ctx| match result {
                            Ok(value) => Ok(Ok(value.into_js(ctx)?)),
                            Err(error) => Ok(Err(cv::api_error(ctx, error)?)),
                        })
                    })
                },
            )?
            .with_name("read")?,
        )?;
        object.set(
            "apply",
            Function::new(
                ctx.clone(),
                |ctx: Ctx<'js>, args: Rest<Value<'js>>| -> rquickjs::Result<Value<'js>> {
                    let ctx = &ctx;
                    let budget = cv::Budget::start();
                    let a_edits =
                        cv::arg(ctx, &args, "documents.apply", 0, "edits", |ctx, value| {
                            cv::to_list(ctx, value, |ctx, value| {
                                from_js::documents_document_edits(ctx, value)
                            })
                        })?;
                    drop(budget);
                    crate::calls::import(ctx, async move {
                        let result = wit::documents::apply(a_edits).await;
                        crate::calls::Settle::new(move |ctx| match result {
                            Ok(()) => Ok(Ok(Value::new_undefined(ctx.clone()))),
                            Err(error) => Ok(Err(cv::api_error(ctx, error)?)),
                        })
                    })
                },
            )?
            .with_name("apply")?,
        )?;
        object.set(
            "save",
            Function::new(
                ctx.clone(),
                |ctx: Ctx<'js>, args: Rest<Value<'js>>| -> rquickjs::Result<Value<'js>> {
                    let ctx = &ctx;
                    let budget = cv::Budget::start();
                    let a_paths =
                        cv::arg(ctx, &args, "documents.save", 0, "paths", |ctx, value| {
                            cv::to_list(ctx, value, |ctx, value| cv::to_string(ctx, value))
                        })?;
                    drop(budget);
                    crate::calls::import(ctx, async move {
                        let result = wit::documents::save(a_paths).await;
                        crate::calls::Settle::new(move |ctx| match result {
                            Ok(()) => Ok(Ok(Value::new_undefined(ctx.clone()))),
                            Err(error) => Ok(Err(cv::api_error(ctx, error)?)),
                        })
                    })
                },
            )?
            .with_name("save")?,
        )?;
        exports.export("documents", object)?;
    }
    {
        let object = Object::new(ctx.clone())?;
        object.set(
            "publish",
            Function::new(
                ctx.clone(),
                |ctx: Ctx<'js>, args: Rest<Value<'js>>| -> rquickjs::Result<Value<'js>> {
                    let ctx = &ctx;
                    let budget = cv::Budget::start();
                    let a_provider = cv::arg(
                        ctx,
                        &args,
                        "diagnostics.publish",
                        0,
                        "provider",
                        |ctx, value| cv::to_string(ctx, value),
                    )?;
                    let a_path = cv::arg(
                        ctx,
                        &args,
                        "diagnostics.publish",
                        1,
                        "path",
                        |ctx, value| cv::to_string(ctx, value),
                    )?;
                    let a_version = cv::arg(
                        ctx,
                        &args,
                        "diagnostics.publish",
                        2,
                        "version",
                        |ctx, value| {
                            cv::to_option(ctx, value, |ctx, value| cv::to_int::<u32>(ctx, value))
                        },
                    )?;
                    let a_diagnostics = cv::arg(
                        ctx,
                        &args,
                        "diagnostics.publish",
                        3,
                        "diagnostics",
                        |ctx, value| {
                            cv::to_list(ctx, value, |ctx, value| {
                                from_js::diagnostics_diagnostic(ctx, value)
                            })
                        },
                    )?;
                    drop(budget);
                    match wit::diagnostics::publish(
                        a_provider.pass(),
                        a_path.pass(),
                        a_version.pass(),
                        a_diagnostics.pass(),
                    ) {
                        Ok(()) => Ok(Value::new_undefined(ctx.clone())),
                        Err(error) => Err(cv::throw_api_error(ctx, error)),
                    }
                },
            )?
            .with_name("publish")?,
        )?;
        exports.export("diagnostics", object)?;
    }
    {
        let object = Object::new(ctx.clone())?;
        object.set(
            "execute",
            Function::new(
                ctx.clone(),
                |ctx: Ctx<'js>, args: Rest<Value<'js>>| -> rquickjs::Result<Value<'js>> {
                    let ctx = &ctx;
                    let budget = cv::Budget::start();
                    let a_command = cv::arg(
                        ctx,
                        &args,
                        "commands.execute",
                        0,
                        "command",
                        |ctx, value| cv::to_string(ctx, value),
                    )?;
                    let a_args =
                        cv::arg(ctx, &args, "commands.execute", 1, "args", |ctx, value| {
                            cv::to_list(ctx, value, |ctx, value| {
                                from_js::commands_argument(ctx, value)
                            })
                        })?;
                    drop(budget);
                    match wit::commands::execute(a_command.pass(), a_args.pass()) {
                        Ok(()) => Ok(Value::new_undefined(ctx.clone())),
                        Err(error) => Err(cv::throw_api_error(ctx, error)),
                    }
                },
            )?
            .with_name("execute")?,
        )?;
        exports.export("commands", object)?;
    }
    {
        let object = Object::new(ctx.clone())?;
        object.set(
            "get",
            Function::new(
                ctx.clone(),
                |ctx: Ctx<'js>, args: Rest<Value<'js>>| -> rquickjs::Result<Value<'js>> {
                    let ctx = &ctx;
                    let budget = cv::Budget::start();
                    let a_key = cv::arg(ctx, &args, "settings.get", 0, "key", |ctx, value| {
                        cv::to_string(ctx, value)
                    })?;
                    drop(budget);
                    match wit::settings::get(a_key.pass()) {
                        Ok(value) => value.into_js(ctx),
                        Err(error) => Err(cv::throw_api_error(ctx, error)),
                    }
                },
            )?
            .with_name("get")?,
        )?;
        exports.export("settings", object)?;
    }
    {
        let object = Object::new(ctx.clone())?;
        object.set(
            "refresh",
            Function::new(
                ctx.clone(),
                |ctx: Ctx<'js>, args: Rest<Value<'js>>| -> rquickjs::Result<Value<'js>> {
                    let ctx = &ctx;
                    let budget = cv::Budget::start();
                    let a_window = cv::arg(
                        ctx,
                        &args,
                        "toolWindows.refresh",
                        0,
                        "window",
                        |ctx, value| cv::to_string(ctx, value),
                    )?;
                    let a_parent = cv::arg(
                        ctx,
                        &args,
                        "toolWindows.refresh",
                        1,
                        "parent",
                        |ctx, value| {
                            cv::to_option(ctx, value, |ctx, value| cv::to_string(ctx, value))
                        },
                    )?;
                    drop(budget);
                    match wit::tool_windows::refresh(a_window.pass(), a_parent.pass()) {
                        Ok(()) => Ok(Value::new_undefined(ctx.clone())),
                        Err(error) => Err(cv::throw_api_error(ctx, error)),
                    }
                },
            )?
            .with_name("refresh")?,
        )?;
        object.set(
            "show",
            Function::new(
                ctx.clone(),
                |ctx: Ctx<'js>, args: Rest<Value<'js>>| -> rquickjs::Result<Value<'js>> {
                    let ctx = &ctx;
                    let budget = cv::Budget::start();
                    let a_window =
                        cv::arg(ctx, &args, "toolWindows.show", 0, "window", |ctx, value| {
                            cv::to_string(ctx, value)
                        })?;
                    let a_focus =
                        cv::arg(ctx, &args, "toolWindows.show", 1, "focus", |ctx, value| {
                            cv::to_bool(ctx, value)
                        })?;
                    drop(budget);
                    match wit::tool_windows::show(a_window.pass(), a_focus.pass()) {
                        Ok(()) => Ok(Value::new_undefined(ctx.clone())),
                        Err(error) => Err(cv::throw_api_error(ctx, error)),
                    }
                },
            )?
            .with_name("show")?,
        )?;
        object.set(
            "toggle",
            Function::new(
                ctx.clone(),
                |ctx: Ctx<'js>, args: Rest<Value<'js>>| -> rquickjs::Result<Value<'js>> {
                    let ctx = &ctx;
                    let budget = cv::Budget::start();
                    let a_window = cv::arg(
                        ctx,
                        &args,
                        "toolWindows.toggle",
                        0,
                        "window",
                        |ctx, value| cv::to_string(ctx, value),
                    )?;
                    drop(budget);
                    match wit::tool_windows::toggle(a_window.pass()) {
                        Ok(()) => Ok(Value::new_undefined(ctx.clone())),
                        Err(error) => Err(cv::throw_api_error(ctx, error)),
                    }
                },
            )?
            .with_name("toggle")?,
        )?;
        object.set(
            "select",
            Function::new(
                ctx.clone(),
                |ctx: Ctx<'js>, args: Rest<Value<'js>>| -> rquickjs::Result<Value<'js>> {
                    let ctx = &ctx;
                    let budget = cv::Budget::start();
                    let a_window = cv::arg(
                        ctx,
                        &args,
                        "toolWindows.select",
                        0,
                        "window",
                        |ctx, value| cv::to_string(ctx, value),
                    )?;
                    let a_node =
                        cv::arg(ctx, &args, "toolWindows.select", 1, "node", |ctx, value| {
                            cv::to_string(ctx, value)
                        })?;
                    drop(budget);
                    match wit::tool_windows::select(a_window.pass(), a_node.pass()) {
                        Ok(()) => Ok(Value::new_undefined(ctx.clone())),
                        Err(error) => Err(cv::throw_api_error(ctx, error)),
                    }
                },
            )?
            .with_name("select")?,
        )?;
        exports.export("toolWindows", object)?;
    }
    {
        let object = Object::new(ctx.clone())?;
        object.set(
            "root",
            Function::new(
                ctx.clone(),
                |ctx: Ctx<'js>, _args: Rest<Value<'js>>| -> rquickjs::Result<Value<'js>> {
                    let ctx = &ctx;
                    crate::calls::import(ctx, async move {
                        let result = wit::project::root().await;
                        crate::calls::Settle::new(move |ctx| Ok(Ok(result.into_js(ctx)?)))
                    })
                },
            )?
            .with_name("root")?,
        )?;
        object.set(
            "readDirectory",
            Function::new(
                ctx.clone(),
                |ctx: Ctx<'js>, args: Rest<Value<'js>>| -> rquickjs::Result<Value<'js>> {
                    let ctx = &ctx;
                    let budget = cv::Budget::start();
                    let a_path = cv::arg(
                        ctx,
                        &args,
                        "project.readDirectory",
                        0,
                        "path",
                        |ctx, value| cv::to_string(ctx, value),
                    )?;
                    drop(budget);
                    crate::calls::import(ctx, async move {
                        let result = wit::project::read_directory(a_path).await;
                        crate::calls::Settle::new(move |ctx| match result {
                            Ok(value) => Ok(Ok(cv::from_list(ctx, value, |ctx, value| {
                                value.into_js(ctx)
                            })?)),
                            Err(error) => Ok(Err(cv::api_error(ctx, error)?)),
                        })
                    })
                },
            )?
            .with_name("readDirectory")?,
        )?;
        object.set(
            "readTimes",
            Function::new(
                ctx.clone(),
                |ctx: Ctx<'js>, args: Rest<Value<'js>>| -> rquickjs::Result<Value<'js>> {
                    let ctx = &ctx;
                    let budget = cv::Budget::start();
                    let a_path =
                        cv::arg(ctx, &args, "project.readTimes", 0, "path", |ctx, value| {
                            cv::to_string(ctx, value)
                        })?;
                    drop(budget);
                    crate::calls::import(ctx, async move {
                        let result = wit::project::read_times(a_path).await;
                        crate::calls::Settle::new(move |ctx| match result {
                            Ok(value) => Ok(Ok(cv::from_list(ctx, value, |ctx, value| {
                                value.into_js(ctx)
                            })?)),
                            Err(error) => Ok(Err(cv::api_error(ctx, error)?)),
                        })
                    })
                },
            )?
            .with_name("readTimes")?,
        )?;
        object.set(
            "absolutePath",
            Function::new(
                ctx.clone(),
                |ctx: Ctx<'js>, args: Rest<Value<'js>>| -> rquickjs::Result<Value<'js>> {
                    let ctx = &ctx;
                    let budget = cv::Budget::start();
                    let a_path = cv::arg(
                        ctx,
                        &args,
                        "project.absolutePath",
                        0,
                        "path",
                        |ctx, value| cv::to_string(ctx, value),
                    )?;
                    drop(budget);
                    match wit::project::absolute_path(a_path.pass()) {
                        Ok(value) => value.into_js(ctx),
                        Err(error) => Err(cv::throw_api_error(ctx, error)),
                    }
                },
            )?
            .with_name("absolutePath")?,
        )?;
        object.set(
            "isTrusted",
            Function::new(
                ctx.clone(),
                |ctx: Ctx<'js>, _args: Rest<Value<'js>>| -> rquickjs::Result<Value<'js>> {
                    let ctx = &ctx;
                    let result = wit::project::is_trusted();
                    result.into_js(ctx)
                },
            )?
            .with_name("isTrusted")?,
        )?;
        exports.export("project", object)?;
    }
    {
        let object = Object::new(ctx.clone())?;
        object.set(
            "add",
            Function::new(
                ctx.clone(),
                |ctx: Ctx<'js>, args: Rest<Value<'js>>| -> rquickjs::Result<Value<'js>> {
                    let ctx = &ctx;
                    let budget = cv::Budget::start();
                    let a_run = cv::arg(ctx, &args, "search.add", 0, "run", |ctx, value| {
                        cv::to_int::<u32>(ctx, value)
                    })?;
                    let a_results =
                        cv::arg(ctx, &args, "search.add", 1, "results", |ctx, value| {
                            cv::to_list(ctx, value, |ctx, value| {
                                from_js::search_search_result(ctx, value)
                            })
                        })?;
                    drop(budget);
                    match wit::search::add(a_run.pass(), a_results.pass()) {
                        Ok(value) => value.into_js(ctx),
                        Err(error) => Err(cv::throw_api_error(ctx, error)),
                    }
                },
            )?
            .with_name("add")?,
        )?;
        exports.export("search", object)?;
    }
    {
        let object = Object::new(ctx.clone())?;
        object.set(
            "update",
            Function::new(
                ctx.clone(),
                |ctx: Ctx<'js>, args: Rest<Value<'js>>| -> rquickjs::Result<Value<'js>> {
                    let ctx = &ctx;
                    let budget = cv::Budget::start();
                    let a_item =
                        cv::arg(ctx, &args, "statusBar.update", 0, "item", |ctx, value| {
                            cv::to_string(ctx, value)
                        })?;
                    let a_status =
                        cv::arg(ctx, &args, "statusBar.update", 1, "status", |ctx, value| {
                            cv::to_option(ctx, value, |ctx, value| {
                                from_js::status_bar_status(ctx, value)
                            })
                        })?;
                    drop(budget);
                    match wit::status_bar::update(a_item.pass(), a_status.pass()) {
                        Ok(()) => Ok(Value::new_undefined(ctx.clone())),
                        Err(error) => Err(cv::throw_api_error(ctx, error)),
                    }
                },
            )?
            .with_name("update")?,
        )?;
        object.set(
            "progress",
            Function::new(
                ctx.clone(),
                |ctx: Ctx<'js>, args: Rest<Value<'js>>| -> rquickjs::Result<Value<'js>> {
                    let ctx = &ctx;
                    let budget = cv::Budget::start();
                    let a_report = cv::arg(
                        ctx,
                        &args,
                        "statusBar.progress",
                        0,
                        "report",
                        |ctx, value| {
                            cv::to_option(ctx, value, |ctx, value| {
                                from_js::status_bar_progress_report(ctx, value)
                            })
                        },
                    )?;
                    drop(budget);
                    match wit::status_bar::progress(a_report.pass()) {
                        Ok(()) => Ok(Value::new_undefined(ctx.clone())),
                        Err(error) => Err(cv::throw_api_error(ctx, error)),
                    }
                },
            )?
            .with_name("progress")?,
        )?;
        exports.export("statusBar", object)?;
    }
    {
        let object = Object::new(ctx.clone())?;
        object.set(
            "show",
            Function::new(
                ctx.clone(),
                |ctx: Ctx<'js>, args: Rest<Value<'js>>| -> rquickjs::Result<Value<'js>> {
                    let ctx = &ctx;
                    let budget = cv::Budget::start();
                    let a_notification = cv::arg(
                        ctx,
                        &args,
                        "notifications.show",
                        0,
                        "notification",
                        |ctx, value| cv::to_string(ctx, value),
                    )?;
                    let a_arguments = cv::arg(
                        ctx,
                        &args,
                        "notifications.show",
                        1,
                        "arguments",
                        |ctx, value| {
                            cv::to_list(ctx, value, |ctx, value| {
                                from_js::texts_message_argument(ctx, value)
                            })
                        },
                    )?;
                    drop(budget);
                    match wit::notifications::show(a_notification.pass(), a_arguments.pass()) {
                        Ok(()) => Ok(Value::new_undefined(ctx.clone())),
                        Err(error) => Err(cv::throw_api_error(ctx, error)),
                    }
                },
            )?
            .with_name("show")?,
        )?;
        object.set(
            "hide",
            Function::new(
                ctx.clone(),
                |ctx: Ctx<'js>, args: Rest<Value<'js>>| -> rquickjs::Result<Value<'js>> {
                    let ctx = &ctx;
                    let budget = cv::Budget::start();
                    let a_notification = cv::arg(
                        ctx,
                        &args,
                        "notifications.hide",
                        0,
                        "notification",
                        |ctx, value| cv::to_string(ctx, value),
                    )?;
                    drop(budget);
                    match wit::notifications::hide(a_notification.pass()) {
                        Ok(()) => Ok(Value::new_undefined(ctx.clone())),
                        Err(error) => Err(cv::throw_api_error(ctx, error)),
                    }
                },
            )?
            .with_name("hide")?,
        )?;
        exports.export("notifications", object)?;
    }
    {
        let object = Object::new(ctx.clone())?;
        object.set(
            "start",
            Function::new(
                ctx.clone(),
                |ctx: Ctx<'js>, args: Rest<Value<'js>>| -> rquickjs::Result<Value<'js>> {
                    let ctx = &ctx;
                    let budget = cv::Budget::start();
                    let a_task =
                        cv::arg(ctx, &args, "background.start", 0, "task", |ctx, value| {
                            cv::to_string(ctx, value)
                        })?;
                    drop(budget);
                    match wit::background::start(a_task.pass()) {
                        Ok(()) => Ok(Value::new_undefined(ctx.clone())),
                        Err(error) => Err(cv::throw_api_error(ctx, error)),
                    }
                },
            )?
            .with_name("start")?,
        )?;
        object.set(
            "sleep",
            Function::new(
                ctx.clone(),
                |ctx: Ctx<'js>, args: Rest<Value<'js>>| -> rquickjs::Result<Value<'js>> {
                    let ctx = &ctx;
                    let budget = cv::Budget::start();
                    let a_milliseconds = cv::arg(
                        ctx,
                        &args,
                        "background.sleep",
                        0,
                        "milliseconds",
                        |ctx, value| cv::to_int::<u32>(ctx, value),
                    )?;
                    drop(budget);
                    crate::calls::import(ctx, async move {
                        let result = wit::background::sleep(a_milliseconds).await;
                        crate::calls::Settle::new(move |ctx| {
                            let () = result;
                            Ok(Ok(Value::new_undefined(ctx.clone())))
                        })
                    })
                },
            )?
            .with_name("sleep")?,
        )?;
        object.set(
            "finishBeforeLeaving",
            Function::new(
                ctx.clone(),
                |ctx: Ctx<'js>, args: Rest<Value<'js>>| -> rquickjs::Result<Value<'js>> {
                    let ctx = &ctx;
                    let budget = cv::Budget::start();
                    let a_task = cv::arg(
                        ctx,
                        &args,
                        "background.finishBeforeLeaving",
                        0,
                        "task",
                        |ctx, value| cv::to_string(ctx, value),
                    )?;
                    let a_doing = cv::arg(
                        ctx,
                        &args,
                        "background.finishBeforeLeaving",
                        1,
                        "doing",
                        |ctx, value| {
                            cv::to_option(ctx, value, |ctx, value| {
                                from_js::texts_message(ctx, value)
                            })
                        },
                    )?;
                    drop(budget);
                    match wit::background::finish_before_leaving(a_task.pass(), a_doing.pass()) {
                        Ok(()) => Ok(Value::new_undefined(ctx.clone())),
                        Err(error) => Err(cv::throw_api_error(ctx, error)),
                    }
                },
            )?
            .with_name("finishBeforeLeaving")?,
        )?;
        object.set(
            "takeTurn",
            Function::new(
                ctx.clone(),
                |ctx: Ctx<'js>, args: Rest<Value<'js>>| -> rquickjs::Result<Value<'js>> {
                    let ctx = &ctx;
                    let budget = cv::Budget::start();
                    let a_task = cv::arg(
                        ctx,
                        &args,
                        "background.takeTurn",
                        0,
                        "task",
                        |ctx, value| cv::to_string(ctx, value),
                    )?;
                    drop(budget);
                    crate::calls::import(ctx, async move {
                        let result = wit::background::take_turn(a_task).await;
                        crate::calls::Settle::new(move |ctx| match result {
                            Ok(()) => Ok(Ok(Value::new_undefined(ctx.clone()))),
                            Err(error) => Ok(Err(cv::api_error(ctx, error)?)),
                        })
                    })
                },
            )?
            .with_name("takeTurn")?,
        )?;
        object.set(
            "endTurn",
            Function::new(
                ctx.clone(),
                |ctx: Ctx<'js>, args: Rest<Value<'js>>| -> rquickjs::Result<Value<'js>> {
                    let ctx = &ctx;
                    let budget = cv::Budget::start();
                    let a_task =
                        cv::arg(ctx, &args, "background.endTurn", 0, "task", |ctx, value| {
                            cv::to_string(ctx, value)
                        })?;
                    drop(budget);
                    match wit::background::end_turn(a_task.pass()) {
                        Ok(()) => Ok(Value::new_undefined(ctx.clone())),
                        Err(error) => Err(cv::throw_api_error(ctx, error)),
                    }
                },
            )?
            .with_name("endTurn")?,
        )?;
        object.set(
            "wantTurn",
            Function::new(
                ctx.clone(),
                |ctx: Ctx<'js>, args: Rest<Value<'js>>| -> rquickjs::Result<Value<'js>> {
                    let ctx = &ctx;
                    let budget = cv::Budget::start();
                    let a_task = cv::arg(
                        ctx,
                        &args,
                        "background.wantTurn",
                        0,
                        "task",
                        |ctx, value| cv::to_string(ctx, value),
                    )?;
                    drop(budget);
                    match wit::background::want_turn(a_task.pass()) {
                        Ok(()) => Ok(Value::new_undefined(ctx.clone())),
                        Err(error) => Err(cv::throw_api_error(ctx, error)),
                    }
                },
            )?
            .with_name("wantTurn")?,
        )?;
        exports.export("background", object)?;
    }
    {
        let object = Object::new(ctx.clone())?;
        object.set(
            "start",
            Function::new(
                ctx.clone(),
                |ctx: Ctx<'js>, args: Rest<Value<'js>>| -> rquickjs::Result<Value<'js>> {
                    let ctx = &ctx;
                    let budget = cv::Budget::start();
                    let a_process =
                        cv::arg(ctx, &args, "processes.start", 0, "process", |ctx, value| {
                            cv::to_string(ctx, value)
                        })?;
                    let a_command =
                        cv::arg(ctx, &args, "processes.start", 1, "command", |ctx, value| {
                            from_js::processes_process_command(ctx, value)
                        })?;
                    drop(budget);
                    crate::calls::import(ctx, async move {
                        let result = wit::processes::start(a_process, a_command).await;
                        crate::calls::Settle::new(move |ctx| match result {
                            Ok(value) => Ok(Ok(value.into_js(ctx)?)),
                            Err(error) => Ok(Err(cv::api_error(ctx, error)?)),
                        })
                    })
                },
            )?
            .with_name("start")?,
        )?;
        object.set(
            "write",
            Function::new(
                ctx.clone(),
                |ctx: Ctx<'js>, args: Rest<Value<'js>>| -> rquickjs::Result<Value<'js>> {
                    let ctx = &ctx;
                    let budget = cv::Budget::start();
                    let a_process =
                        cv::arg(ctx, &args, "processes.write", 0, "process", |ctx, value| {
                            cv::to_int::<u32>(ctx, value)
                        })?;
                    let a_data =
                        cv::arg(ctx, &args, "processes.write", 1, "data", |ctx, value| {
                            cv::to_bytes(ctx, value)
                        })?;
                    drop(budget);
                    match wit::processes::write(a_process.pass(), a_data.pass()) {
                        Ok(()) => Ok(Value::new_undefined(ctx.clone())),
                        Err(error) => Err(cv::throw_api_error(ctx, error)),
                    }
                },
            )?
            .with_name("write")?,
        )?;
        object.set(
            "closeInput",
            Function::new(
                ctx.clone(),
                |ctx: Ctx<'js>, args: Rest<Value<'js>>| -> rquickjs::Result<Value<'js>> {
                    let ctx = &ctx;
                    let budget = cv::Budget::start();
                    let a_process = cv::arg(
                        ctx,
                        &args,
                        "processes.closeInput",
                        0,
                        "process",
                        |ctx, value| cv::to_int::<u32>(ctx, value),
                    )?;
                    drop(budget);
                    match wit::processes::close_input(a_process.pass()) {
                        Ok(()) => Ok(Value::new_undefined(ctx.clone())),
                        Err(error) => Err(cv::throw_api_error(ctx, error)),
                    }
                },
            )?
            .with_name("closeInput")?,
        )?;
        object.set(
            "read",
            Function::new(
                ctx.clone(),
                |ctx: Ctx<'js>, args: Rest<Value<'js>>| -> rquickjs::Result<Value<'js>> {
                    let ctx = &ctx;
                    let budget = cv::Budget::start();
                    let a_process =
                        cv::arg(ctx, &args, "processes.read", 0, "process", |ctx, value| {
                            cv::to_int::<u32>(ctx, value)
                        })?;
                    drop(budget);
                    crate::calls::import(ctx, async move {
                        let result = wit::processes::read(a_process).await;
                        crate::calls::Settle::new(move |ctx| match result {
                            Ok(value) => Ok(Ok(value.into_js(ctx)?)),
                            Err(error) => Ok(Err(cv::api_error(ctx, error)?)),
                        })
                    })
                },
            )?
            .with_name("read")?,
        )?;
        object.set(
            "kill",
            Function::new(
                ctx.clone(),
                |ctx: Ctx<'js>, args: Rest<Value<'js>>| -> rquickjs::Result<Value<'js>> {
                    let ctx = &ctx;
                    let budget = cv::Budget::start();
                    let a_process =
                        cv::arg(ctx, &args, "processes.kill", 0, "process", |ctx, value| {
                            cv::to_int::<u32>(ctx, value)
                        })?;
                    drop(budget);
                    match wit::processes::kill(a_process.pass()) {
                        Ok(()) => Ok(Value::new_undefined(ctx.clone())),
                        Err(error) => Err(cv::throw_api_error(ctx, error)),
                    }
                },
            )?
            .with_name("kill")?,
        )?;
        object.set(
            "finishBeforeLeaving",
            Function::new(
                ctx.clone(),
                |ctx: Ctx<'js>, args: Rest<Value<'js>>| -> rquickjs::Result<Value<'js>> {
                    let ctx = &ctx;
                    let budget = cv::Budget::start();
                    let a_process = cv::arg(
                        ctx,
                        &args,
                        "processes.finishBeforeLeaving",
                        0,
                        "process",
                        |ctx, value| cv::to_int::<u32>(ctx, value),
                    )?;
                    let a_doing = cv::arg(
                        ctx,
                        &args,
                        "processes.finishBeforeLeaving",
                        1,
                        "doing",
                        |ctx, value| from_js::texts_message(ctx, value),
                    )?;
                    drop(budget);
                    match wit::processes::finish_before_leaving(a_process.pass(), a_doing.pass()) {
                        Ok(()) => Ok(Value::new_undefined(ctx.clone())),
                        Err(error) => Err(cv::throw_api_error(ctx, error)),
                    }
                },
            )?
            .with_name("finishBeforeLeaving")?,
        )?;
        object.set(
            "resize",
            Function::new(
                ctx.clone(),
                |ctx: Ctx<'js>, args: Rest<Value<'js>>| -> rquickjs::Result<Value<'js>> {
                    let ctx = &ctx;
                    let budget = cv::Budget::start();
                    let a_process = cv::arg(
                        ctx,
                        &args,
                        "processes.resize",
                        0,
                        "process",
                        |ctx, value| cv::to_int::<u32>(ctx, value),
                    )?;
                    let a_size =
                        cv::arg(ctx, &args, "processes.resize", 1, "size", |ctx, value| {
                            from_js::processes_terminal_size(ctx, value)
                        })?;
                    drop(budget);
                    match wit::processes::resize(a_process.pass(), a_size.pass()) {
                        Ok(()) => Ok(Value::new_undefined(ctx.clone())),
                        Err(error) => Err(cv::throw_api_error(ctx, error)),
                    }
                },
            )?
            .with_name("resize")?,
        )?;
        object.set(
            "foreground",
            Function::new(
                ctx.clone(),
                |ctx: Ctx<'js>, args: Rest<Value<'js>>| -> rquickjs::Result<Value<'js>> {
                    let ctx = &ctx;
                    let budget = cv::Budget::start();
                    let a_process = cv::arg(
                        ctx,
                        &args,
                        "processes.foreground",
                        0,
                        "process",
                        |ctx, value| cv::to_int::<u32>(ctx, value),
                    )?;
                    drop(budget);
                    match wit::processes::foreground(a_process.pass()) {
                        Ok(value) => cv::from_option(ctx, value, |ctx, value| value.into_js(ctx)),
                        Err(error) => Err(cv::throw_api_error(ctx, error)),
                    }
                },
            )?
            .with_name("foreground")?,
        )?;
        exports.export("processes", object)?;
    }
    {
        let object = Object::new(ctx.clone())?;
        object.set(
            "fetch",
            Function::new(
                ctx.clone(),
                |ctx: Ctx<'js>, args: Rest<Value<'js>>| -> rquickjs::Result<Value<'js>> {
                    let ctx = &ctx;
                    let budget = cv::Budget::start();
                    let a_download = cv::arg(
                        ctx,
                        &args,
                        "downloads.fetch",
                        0,
                        "download",
                        |ctx, value| cv::to_string(ctx, value),
                    )?;
                    drop(budget);
                    crate::calls::import(ctx, async move {
                        let result = wit::downloads::fetch(a_download).await;
                        crate::calls::Settle::new(move |ctx| match result {
                            Ok(value) => Ok(Ok(value.into_js(ctx)?)),
                            Err(error) => Ok(Err(cv::api_error(ctx, error)?)),
                        })
                    })
                },
            )?
            .with_name("fetch")?,
        )?;
        object.set(
            "find",
            Function::new(
                ctx.clone(),
                |ctx: Ctx<'js>, args: Rest<Value<'js>>| -> rquickjs::Result<Value<'js>> {
                    let ctx = &ctx;
                    let budget = cv::Budget::start();
                    let a_download =
                        cv::arg(ctx, &args, "downloads.find", 0, "download", |ctx, value| {
                            cv::to_string(ctx, value)
                        })?;
                    drop(budget);
                    crate::calls::import(ctx, async move {
                        let result = wit::downloads::find(a_download).await;
                        crate::calls::Settle::new(move |ctx| match result {
                            Ok(value) => Ok(Ok(cv::from_option(ctx, value, |ctx, value| {
                                value.into_js(ctx)
                            })?)),
                            Err(error) => Ok(Err(cv::api_error(ctx, error)?)),
                        })
                    })
                },
            )?
            .with_name("find")?,
        )?;
        exports.export("downloads", object)?;
    }
    {
        let object = Object::new(ctx.clone())?;
        object.set(
            "open",
            Function::new(
                ctx.clone(),
                |ctx: Ctx<'js>, args: Rest<Value<'js>>| -> rquickjs::Result<Value<'js>> {
                    let ctx = &ctx;
                    let budget = cv::Budget::start();
                    let a_view =
                        cv::arg(ctx, &args, "nativeViews.open", 0, "view", |ctx, value| {
                            cv::to_string(ctx, value)
                        })?;
                    let a_key = cv::arg(ctx, &args, "nativeViews.open", 1, "key", |ctx, value| {
                        cv::to_string(ctx, value)
                    })?;
                    let a_focus =
                        cv::arg(ctx, &args, "nativeViews.open", 2, "focus", |ctx, value| {
                            cv::to_bool(ctx, value)
                        })?;
                    drop(budget);
                    match wit::native_views::open(a_view.pass(), a_key.pass(), a_focus.pass()) {
                        Ok(()) => Ok(Value::new_undefined(ctx.clone())),
                        Err(error) => Err(cv::throw_api_error(ctx, error)),
                    }
                },
            )?
            .with_name("open")?,
        )?;
        object.set(
            "close",
            Function::new(
                ctx.clone(),
                |ctx: Ctx<'js>, args: Rest<Value<'js>>| -> rquickjs::Result<Value<'js>> {
                    let ctx = &ctx;
                    let budget = cv::Budget::start();
                    let a_view =
                        cv::arg(ctx, &args, "nativeViews.close", 0, "view", |ctx, value| {
                            cv::to_string(ctx, value)
                        })?;
                    let a_key =
                        cv::arg(ctx, &args, "nativeViews.close", 1, "key", |ctx, value| {
                            cv::to_string(ctx, value)
                        })?;
                    drop(budget);
                    match wit::native_views::close(a_view.pass(), a_key.pass()) {
                        Ok(()) => Ok(Value::new_undefined(ctx.clone())),
                        Err(error) => Err(cv::throw_api_error(ctx, error)),
                    }
                },
            )?
            .with_name("close")?,
        )?;
        exports.export("nativeViews", object)?;
    }
    {
        let object = Object::new(ctx.clone())?;
        object.set(
            "setStatuses",
            Function::new(
                ctx.clone(),
                |ctx: Ctx<'js>, args: Rest<Value<'js>>| -> rquickjs::Result<Value<'js>> {
                    let ctx = &ctx;
                    let budget = cv::Budget::start();
                    let a_provider = cv::arg(
                        ctx,
                        &args,
                        "vcs.setStatuses",
                        0,
                        "provider",
                        |ctx, value| cv::to_string(ctx, value),
                    )?;
                    let a_statuses = cv::arg(
                        ctx,
                        &args,
                        "vcs.setStatuses",
                        1,
                        "statuses",
                        |ctx, value| {
                            cv::to_list(ctx, value, |ctx, value| {
                                from_js::vcs_file_status(ctx, value)
                            })
                        },
                    )?;
                    drop(budget);
                    match wit::vcs::set_statuses(a_provider.pass(), a_statuses.pass()) {
                        Ok(()) => Ok(Value::new_undefined(ctx.clone())),
                        Err(error) => Err(cv::throw_api_error(ctx, error)),
                    }
                },
            )?
            .with_name("setStatuses")?,
        )?;
        object.set(
            "basesChanged",
            Function::new(
                ctx.clone(),
                |ctx: Ctx<'js>, args: Rest<Value<'js>>| -> rquickjs::Result<Value<'js>> {
                    let ctx = &ctx;
                    let budget = cv::Budget::start();
                    let a_provider = cv::arg(
                        ctx,
                        &args,
                        "vcs.basesChanged",
                        0,
                        "provider",
                        |ctx, value| cv::to_string(ctx, value),
                    )?;
                    let a_paths =
                        cv::arg(ctx, &args, "vcs.basesChanged", 1, "paths", |ctx, value| {
                            cv::to_option(ctx, value, |ctx, value| {
                                cv::to_list(ctx, value, |ctx, value| cv::to_string(ctx, value))
                            })
                        })?;
                    drop(budget);
                    match wit::vcs::bases_changed(a_provider.pass(), a_paths.pass()) {
                        Ok(()) => Ok(Value::new_undefined(ctx.clone())),
                        Err(error) => Err(cv::throw_api_error(ctx, error)),
                    }
                },
            )?
            .with_name("basesChanged")?,
        )?;
        object.set(
            "watch",
            Function::new(
                ctx.clone(),
                |ctx: Ctx<'js>, args: Rest<Value<'js>>| -> rquickjs::Result<Value<'js>> {
                    let ctx = &ctx;
                    let budget = cv::Budget::start();
                    let a_provider =
                        cv::arg(ctx, &args, "vcs.watch", 0, "provider", |ctx, value| {
                            cv::to_string(ctx, value)
                        })?;
                    let a_directories =
                        cv::arg(ctx, &args, "vcs.watch", 1, "directories", |ctx, value| {
                            cv::to_list(ctx, value, |ctx, value| cv::to_string(ctx, value))
                        })?;
                    drop(budget);
                    match wit::vcs::watch(a_provider.pass(), a_directories.pass()) {
                        Ok(()) => Ok(Value::new_undefined(ctx.clone())),
                        Err(error) => Err(cv::throw_api_error(ctx, error)),
                    }
                },
            )?
            .with_name("watch")?,
        )?;
        exports.export("vcs", object)?;
    }
    {
        let object = Object::new(ctx.clone())?;
        object.set(
            "show",
            Function::new(
                ctx.clone(),
                |ctx: Ctx<'js>, args: Rest<Value<'js>>| -> rquickjs::Result<Value<'js>> {
                    let ctx = &ctx;
                    let budget = cv::Budget::start();
                    let a_list = cv::arg(ctx, &args, "pickLists.show", 0, "list", |ctx, value| {
                        cv::to_string(ctx, value)
                    })?;
                    let a_context =
                        cv::arg(ctx, &args, "pickLists.show", 1, "context", |ctx, value| {
                            cv::to_option(ctx, value, |ctx, value| cv::to_string(ctx, value))
                        })?;
                    let a_anchor =
                        cv::arg(ctx, &args, "pickLists.show", 2, "anchor", |ctx, value| {
                            from_js::pick_lists_pick_anchor(ctx, value)
                        })?;
                    drop(budget);
                    match wit::pick_lists::show(a_list.pass(), a_context.pass(), a_anchor.pass()) {
                        Ok(()) => Ok(Value::new_undefined(ctx.clone())),
                        Err(error) => Err(cv::throw_api_error(ctx, error)),
                    }
                },
            )?
            .with_name("show")?,
        )?;
        exports.export("pickLists", object)?;
    }
    {
        let object = Object::new(ctx.clone())?;
        object.set(
            "askText",
            Function::new(
                ctx.clone(),
                |ctx: Ctx<'js>, args: Rest<Value<'js>>| -> rquickjs::Result<Value<'js>> {
                    let ctx = &ctx;
                    let budget = cv::Budget::start();
                    let a_prompt =
                        cv::arg(ctx, &args, "dialogs.askText", 0, "prompt", |ctx, value| {
                            cv::to_string(ctx, value)
                        })?;
                    let a_initial =
                        cv::arg(ctx, &args, "dialogs.askText", 1, "initial", |ctx, value| {
                            cv::to_string(ctx, value)
                        })?;
                    let a_error =
                        cv::arg(ctx, &args, "dialogs.askText", 2, "error", |ctx, value| {
                            cv::to_option(ctx, value, |ctx, value| {
                                from_js::texts_message(ctx, value)
                            })
                        })?;
                    let a_arguments = cv::arg(
                        ctx,
                        &args,
                        "dialogs.askText",
                        3,
                        "arguments",
                        |ctx, value| {
                            cv::to_list(ctx, value, |ctx, value| {
                                from_js::commands_argument(ctx, value)
                            })
                        },
                    )?;
                    drop(budget);
                    match wit::dialogs::ask_text(
                        a_prompt.pass(),
                        a_initial.pass(),
                        a_error.pass(),
                        a_arguments.pass(),
                    ) {
                        Ok(()) => Ok(Value::new_undefined(ctx.clone())),
                        Err(error) => Err(cv::throw_api_error(ctx, error)),
                    }
                },
            )?
            .with_name("askText")?,
        )?;
        object.set(
            "confirm",
            Function::new(
                ctx.clone(),
                |ctx: Ctx<'js>, args: Rest<Value<'js>>| -> rquickjs::Result<Value<'js>> {
                    let ctx = &ctx;
                    let budget = cv::Budget::start();
                    let a_confirmation = cv::arg(
                        ctx,
                        &args,
                        "dialogs.confirm",
                        0,
                        "confirmation",
                        |ctx, value| cv::to_string(ctx, value),
                    )?;
                    let a_texts =
                        cv::arg(ctx, &args, "dialogs.confirm", 1, "texts", |ctx, value| {
                            cv::to_list(ctx, value, |ctx, value| {
                                from_js::texts_message_argument(ctx, value)
                            })
                        })?;
                    let a_arguments = cv::arg(
                        ctx,
                        &args,
                        "dialogs.confirm",
                        2,
                        "arguments",
                        |ctx, value| {
                            cv::to_list(ctx, value, |ctx, value| {
                                from_js::commands_argument(ctx, value)
                            })
                        },
                    )?;
                    drop(budget);
                    match wit::dialogs::confirm(
                        a_confirmation.pass(),
                        a_texts.pass(),
                        a_arguments.pass(),
                    ) {
                        Ok(()) => Ok(Value::new_undefined(ctx.clone())),
                        Err(error) => Err(cv::throw_api_error(ctx, error)),
                    }
                },
            )?
            .with_name("confirm")?,
        )?;
        exports.export("dialogs", object)?;
    }
    {
        let object = Object::new(ctx.clone())?;
        object.set(
            "run",
            Function::new(
                ctx.clone(),
                |ctx: Ctx<'js>, args: Rest<Value<'js>>| -> rquickjs::Result<Value<'js>> {
                    let ctx = &ctx;
                    let budget = cv::Budget::start();
                    let a_title =
                        cv::arg(ctx, &args, "terminals.run", 0, "title", |ctx, value| {
                            cv::to_string(ctx, value)
                        })?;
                    let a_command =
                        cv::arg(ctx, &args, "terminals.run", 1, "command", |ctx, value| {
                            from_js::processes_process_command(ctx, value)
                        })?;
                    drop(budget);
                    crate::calls::import(ctx, async move {
                        let result = wit::terminals::run(a_title, a_command).await;
                        crate::calls::Settle::new(move |ctx| match result {
                            Ok(value) => Ok(Ok(value.into_js(ctx)?)),
                            Err(error) => Ok(Err(cv::api_error(ctx, error)?)),
                        })
                    })
                },
            )?
            .with_name("run")?,
        )?;
        object.set(
            "wait",
            Function::new(
                ctx.clone(),
                |ctx: Ctx<'js>, args: Rest<Value<'js>>| -> rquickjs::Result<Value<'js>> {
                    let ctx = &ctx;
                    let budget = cv::Budget::start();
                    let a_run = cv::arg(ctx, &args, "terminals.wait", 0, "run", |ctx, value| {
                        cv::to_int::<u32>(ctx, value)
                    })?;
                    drop(budget);
                    crate::calls::import(ctx, async move {
                        let result = wit::terminals::wait(a_run).await;
                        crate::calls::Settle::new(move |ctx| match result {
                            Ok(value) => Ok(Ok(cv::from_option(ctx, value, |ctx, value| {
                                value.into_js(ctx)
                            })?)),
                            Err(error) => Ok(Err(cv::api_error(ctx, error)?)),
                        })
                    })
                },
            )?
            .with_name("wait")?,
        )?;
        object.set(
            "stop",
            Function::new(
                ctx.clone(),
                |ctx: Ctx<'js>, args: Rest<Value<'js>>| -> rquickjs::Result<Value<'js>> {
                    let ctx = &ctx;
                    let budget = cv::Budget::start();
                    let a_run = cv::arg(ctx, &args, "terminals.stop", 0, "run", |ctx, value| {
                        cv::to_int::<u32>(ctx, value)
                    })?;
                    drop(budget);
                    match wit::terminals::stop(a_run.pass()) {
                        Ok(()) => Ok(Value::new_undefined(ctx.clone())),
                        Err(error) => Err(cv::throw_api_error(ctx, error)),
                    }
                },
            )?
            .with_name("stop")?,
        )?;
        object.set(
            "ended",
            Function::new(
                ctx.clone(),
                |ctx: Ctx<'js>, args: Rest<Value<'js>>| -> rquickjs::Result<Value<'js>> {
                    let ctx = &ctx;
                    let budget = cv::Budget::start();
                    let a_provider = cv::arg(
                        ctx,
                        &args,
                        "terminals.ended",
                        0,
                        "provider",
                        |ctx, value| cv::to_string(ctx, value),
                    )?;
                    let a_run = cv::arg(ctx, &args, "terminals.ended", 1, "run", |ctx, value| {
                        cv::to_int::<u32>(ctx, value)
                    })?;
                    let a_code =
                        cv::arg(ctx, &args, "terminals.ended", 2, "code", |ctx, value| {
                            cv::to_option(ctx, value, |ctx, value| cv::to_int::<i32>(ctx, value))
                        })?;
                    drop(budget);
                    match wit::terminals::ended(a_provider.pass(), a_run.pass(), a_code.pass()) {
                        Ok(()) => Ok(Value::new_undefined(ctx.clone())),
                        Err(error) => Err(cv::throw_api_error(ctx, error)),
                    }
                },
            )?
            .with_name("ended")?,
        )?;
        exports.export("terminals", object)?;
    }
    {
        let object = Object::new(ctx.clone())?;
        object.set(
            "openUrl",
            Function::new(
                ctx.clone(),
                |ctx: Ctx<'js>, args: Rest<Value<'js>>| -> rquickjs::Result<Value<'js>> {
                    let ctx = &ctx;
                    let budget = cv::Budget::start();
                    let a_url = cv::arg(ctx, &args, "system.openUrl", 0, "url", |ctx, value| {
                        cv::to_string(ctx, value)
                    })?;
                    drop(budget);
                    crate::calls::import(ctx, async move {
                        let result = wit::system::open_url(a_url).await;
                        crate::calls::Settle::new(move |ctx| match result {
                            Ok(()) => Ok(Ok(Value::new_undefined(ctx.clone()))),
                            Err(error) => Ok(Err(cv::api_error(ctx, error)?)),
                        })
                    })
                },
            )?
            .with_name("openUrl")?,
        )?;
        exports.export("system", object)?;
    }
    {
        let object = Object::new(ctx.clone())?;
        object.set(
            "get",
            Function::new(
                ctx.clone(),
                |ctx: Ctx<'js>, args: Rest<Value<'js>>| -> rquickjs::Result<Value<'js>> {
                    let ctx = &ctx;
                    let budget = cv::Budget::start();
                    let a_store = cv::arg(ctx, &args, "storage.get", 0, "store", |ctx, value| {
                        from_js::storage_store(ctx, value)
                    })?;
                    let a_key = cv::arg(ctx, &args, "storage.get", 1, "key", |ctx, value| {
                        cv::to_string(ctx, value)
                    })?;
                    drop(budget);
                    match wit::storage::get(a_store.pass(), a_key.pass()) {
                        Ok(value) => cv::from_option(ctx, value, |ctx, value| value.into_js(ctx)),
                        Err(error) => Err(cv::throw_api_error(ctx, error)),
                    }
                },
            )?
            .with_name("get")?,
        )?;
        object.set(
            "keys",
            Function::new(
                ctx.clone(),
                |ctx: Ctx<'js>, args: Rest<Value<'js>>| -> rquickjs::Result<Value<'js>> {
                    let ctx = &ctx;
                    let budget = cv::Budget::start();
                    let a_store = cv::arg(ctx, &args, "storage.keys", 0, "store", |ctx, value| {
                        from_js::storage_store(ctx, value)
                    })?;
                    let a_prefix =
                        cv::arg(ctx, &args, "storage.keys", 1, "prefix", |ctx, value| {
                            cv::to_string(ctx, value)
                        })?;
                    drop(budget);
                    match wit::storage::keys(a_store.pass(), a_prefix.pass()) {
                        Ok(value) => cv::from_list(ctx, value, |ctx, value| value.into_js(ctx)),
                        Err(error) => Err(cv::throw_api_error(ctx, error)),
                    }
                },
            )?
            .with_name("keys")?,
        )?;
        object.set(
            "set",
            Function::new(
                ctx.clone(),
                |ctx: Ctx<'js>, args: Rest<Value<'js>>| -> rquickjs::Result<Value<'js>> {
                    let ctx = &ctx;
                    let budget = cv::Budget::start();
                    let a_store = cv::arg(ctx, &args, "storage.set", 0, "store", |ctx, value| {
                        from_js::storage_store(ctx, value)
                    })?;
                    let a_key = cv::arg(ctx, &args, "storage.set", 1, "key", |ctx, value| {
                        cv::to_string(ctx, value)
                    })?;
                    let a_value = cv::arg(ctx, &args, "storage.set", 2, "value", |ctx, value| {
                        cv::to_option(ctx, value, |ctx, value| cv::to_string(ctx, value))
                    })?;
                    drop(budget);
                    match wit::storage::set(a_store.pass(), a_key.pass(), a_value.pass()) {
                        Ok(()) => Ok(Value::new_undefined(ctx.clone())),
                        Err(error) => Err(cv::throw_api_error(ctx, error)),
                    }
                },
            )?
            .with_name("set")?,
        )?;
        object.set(
            "flush",
            Function::new(
                ctx.clone(),
                |ctx: Ctx<'js>, args: Rest<Value<'js>>| -> rquickjs::Result<Value<'js>> {
                    let ctx = &ctx;
                    let budget = cv::Budget::start();
                    let a_store =
                        cv::arg(ctx, &args, "storage.flush", 0, "store", |ctx, value| {
                            from_js::storage_store(ctx, value)
                        })?;
                    drop(budget);
                    crate::calls::import(ctx, async move {
                        let result = wit::storage::flush(a_store).await;
                        crate::calls::Settle::new(move |ctx| match result {
                            Ok(()) => Ok(Ok(Value::new_undefined(ctx.clone()))),
                            Err(error) => Ok(Err(cv::api_error(ctx, error)?)),
                        })
                    })
                },
            )?
            .with_name("flush")?,
        )?;
        exports.export("storage", object)?;
    }
    {
        let object = Object::new(ctx.clone())?;
        object.set(
            "readText",
            Function::new(
                ctx.clone(),
                |ctx: Ctx<'js>, _args: Rest<Value<'js>>| -> rquickjs::Result<Value<'js>> {
                    let ctx = &ctx;
                    crate::calls::import(ctx, async move {
                        let result = wit::clipboard::read_text().await;
                        crate::calls::Settle::new(move |ctx| match result {
                            Ok(value) => Ok(Ok(cv::from_option(ctx, value, |ctx, value| {
                                value.into_js(ctx)
                            })?)),
                            Err(error) => Ok(Err(cv::api_error(ctx, error)?)),
                        })
                    })
                },
            )?
            .with_name("readText")?,
        )?;
        object.set(
            "writeText",
            Function::new(
                ctx.clone(),
                |ctx: Ctx<'js>, args: Rest<Value<'js>>| -> rquickjs::Result<Value<'js>> {
                    let ctx = &ctx;
                    let budget = cv::Budget::start();
                    let a_text = cv::arg(
                        ctx,
                        &args,
                        "clipboard.writeText",
                        0,
                        "text",
                        |ctx, value| cv::to_string(ctx, value),
                    )?;
                    drop(budget);
                    crate::calls::import(ctx, async move {
                        let result = wit::clipboard::write_text(a_text).await;
                        crate::calls::Settle::new(move |ctx| match result {
                            Ok(()) => Ok(Ok(Value::new_undefined(ctx.clone()))),
                            Err(error) => Ok(Err(cv::api_error(ctx, error)?)),
                        })
                    })
                },
            )?
            .with_name("writeText")?,
        )?;
        exports.export("clipboard", object)?;
    }
    {
        let object = Object::new(ctx.clone())?;
        object.set(
            "get",
            Function::new(
                ctx.clone(),
                |ctx: Ctx<'js>, args: Rest<Value<'js>>| -> rquickjs::Result<Value<'js>> {
                    let ctx = &ctx;
                    let budget = cv::Budget::start();
                    let a_name = cv::arg(ctx, &args, "secrets.get", 0, "name", |ctx, value| {
                        cv::to_string(ctx, value)
                    })?;
                    drop(budget);
                    crate::calls::import(ctx, async move {
                        let result = wit::secrets::get(a_name).await;
                        crate::calls::Settle::new(move |ctx| match result {
                            Ok(value) => Ok(Ok(cv::from_option(ctx, value, |ctx, value| {
                                value.into_js(ctx)
                            })?)),
                            Err(error) => Ok(Err(cv::api_error(ctx, error)?)),
                        })
                    })
                },
            )?
            .with_name("get")?,
        )?;
        object.set(
            "set",
            Function::new(
                ctx.clone(),
                |ctx: Ctx<'js>, args: Rest<Value<'js>>| -> rquickjs::Result<Value<'js>> {
                    let ctx = &ctx;
                    let budget = cv::Budget::start();
                    let a_name = cv::arg(ctx, &args, "secrets.set", 0, "name", |ctx, value| {
                        cv::to_string(ctx, value)
                    })?;
                    let a_value = cv::arg(ctx, &args, "secrets.set", 1, "value", |ctx, value| {
                        cv::to_string(ctx, value)
                    })?;
                    drop(budget);
                    crate::calls::import(ctx, async move {
                        let result = wit::secrets::set(a_name, a_value).await;
                        crate::calls::Settle::new(move |ctx| match result {
                            Ok(()) => Ok(Ok(Value::new_undefined(ctx.clone()))),
                            Err(error) => Ok(Err(cv::api_error(ctx, error)?)),
                        })
                    })
                },
            )?
            .with_name("set")?,
        )?;
        object.set(
            "delete",
            Function::new(
                ctx.clone(),
                |ctx: Ctx<'js>, args: Rest<Value<'js>>| -> rquickjs::Result<Value<'js>> {
                    let ctx = &ctx;
                    let budget = cv::Budget::start();
                    let a_name = cv::arg(ctx, &args, "secrets.delete", 0, "name", |ctx, value| {
                        cv::to_string(ctx, value)
                    })?;
                    drop(budget);
                    crate::calls::import(ctx, async move {
                        let result = wit::secrets::delete(a_name).await;
                        crate::calls::Settle::new(move |ctx| match result {
                            Ok(()) => Ok(Ok(Value::new_undefined(ctx.clone()))),
                            Err(error) => Ok(Err(cv::api_error(ctx, error)?)),
                        })
                    })
                },
            )?
            .with_name("delete")?,
        )?;
        exports.export("secrets", object)?;
    }
    {
        let object = Object::new(ctx.clone())?;
        object.set(
            "mark",
            Function::new(
                ctx.clone(),
                |ctx: Ctx<'js>, args: Rest<Value<'js>>| -> rquickjs::Result<Value<'js>> {
                    let ctx = &ctx;
                    let budget = cv::Budget::start();
                    let a_doing = cv::arg(ctx, &args, "leaving.mark", 0, "doing", |ctx, value| {
                        cv::to_option(ctx, value, |ctx, value| from_js::texts_message(ctx, value))
                    })?;
                    drop(budget);
                    match wit::leaving::mark(a_doing.pass()) {
                        Ok(()) => Ok(Value::new_undefined(ctx.clone())),
                        Err(error) => Err(cv::throw_api_error(ctx, error)),
                    }
                },
            )?
            .with_name("mark")?,
        )?;
        exports.export("leaving", object)?;
    }
    {
        let object = Object::new(ctx.clone())?;
        object.set(
            "set",
            Function::new(
                ctx.clone(),
                |ctx: Ctx<'js>, args: Rest<Value<'js>>| -> rquickjs::Result<Value<'js>> {
                    let ctx = &ctx;
                    let budget = cv::Budget::start();
                    let a_source =
                        cv::arg(ctx, &args, "decorations.set", 0, "source", |ctx, value| {
                            cv::to_string(ctx, value)
                        })?;
                    let a_path =
                        cv::arg(ctx, &args, "decorations.set", 1, "path", |ctx, value| {
                            cv::to_string(ctx, value)
                        })?;
                    let a_version =
                        cv::arg(ctx, &args, "decorations.set", 2, "version", |ctx, value| {
                            cv::to_option(ctx, value, |ctx, value| cv::to_int::<u32>(ctx, value))
                        })?;
                    let a_decorations = cv::arg(
                        ctx,
                        &args,
                        "decorations.set",
                        3,
                        "decorations",
                        |ctx, value| {
                            cv::to_list(ctx, value, |ctx, value| {
                                from_js::decorations_decoration(ctx, value)
                            })
                        },
                    )?;
                    drop(budget);
                    match wit::decorations::set(
                        a_source.pass(),
                        a_path.pass(),
                        a_version.pass(),
                        a_decorations.pass(),
                    ) {
                        Ok(()) => Ok(Value::new_undefined(ctx.clone())),
                        Err(error) => Err(cv::throw_api_error(ctx, error)),
                    }
                },
            )?
            .with_name("set")?,
        )?;
        exports.export("decorations", object)?;
    }
    {
        let object = Object::new(ctx.clone())?;
        object.set(
            "all",
            Function::new(
                ctx.clone(),
                |ctx: Ctx<'js>, _args: Rest<Value<'js>>| -> rquickjs::Result<Value<'js>> {
                    let ctx = &ctx;
                    match wit::plugins::all() {
                        Ok(value) => cv::from_list(ctx, value, |ctx, value| value.into_js(ctx)),
                        Err(error) => Err(cv::throw_api_error(ctx, error)),
                    }
                },
            )?
            .with_name("all")?,
        )?;
        object.set(
            "console",
            Function::new(
                ctx.clone(),
                |ctx: Ctx<'js>, args: Rest<Value<'js>>| -> rquickjs::Result<Value<'js>> {
                    let ctx = &ctx;
                    let budget = cv::Budget::start();
                    let a_plugin =
                        cv::arg(ctx, &args, "plugins.console", 0, "plugin", |ctx, value| {
                            cv::to_string(ctx, value)
                        })?;
                    let a_count =
                        cv::arg(ctx, &args, "plugins.console", 1, "count", |ctx, value| {
                            cv::to_int::<u32>(ctx, value)
                        })?;
                    drop(budget);
                    match wit::plugins::console(a_plugin.pass(), a_count.pass()) {
                        Ok(value) => cv::from_list(ctx, value, |ctx, value| value.into_js(ctx)),
                        Err(error) => Err(cv::throw_api_error(ctx, error)),
                    }
                },
            )?
            .with_name("console")?,
        )?;
        object.set(
            "changed",
            Function::new(
                ctx.clone(),
                |ctx: Ctx<'js>, args: Rest<Value<'js>>| -> rquickjs::Result<Value<'js>> {
                    let ctx = &ctx;
                    let budget = cv::Budget::start();
                    let a_after =
                        cv::arg(ctx, &args, "plugins.changed", 0, "after", |ctx, value| {
                            cv::to_u64(ctx, value)
                        })?;
                    drop(budget);
                    crate::calls::import(ctx, async move {
                        let result = wit::plugins::changed(a_after).await;
                        crate::calls::Settle::new(move |ctx| match result {
                            Ok(value) => Ok(Ok(cv::from_u64(ctx, value)?)),
                            Err(error) => Ok(Err(cv::api_error(ctx, error)?)),
                        })
                    })
                },
            )?
            .with_name("changed")?,
        )?;
        object.set(
            "reload",
            Function::new(
                ctx.clone(),
                |ctx: Ctx<'js>, args: Rest<Value<'js>>| -> rquickjs::Result<Value<'js>> {
                    let ctx = &ctx;
                    let budget = cv::Budget::start();
                    let a_plugin =
                        cv::arg(ctx, &args, "plugins.reload", 0, "plugin", |ctx, value| {
                            cv::to_string(ctx, value)
                        })?;
                    drop(budget);
                    crate::calls::import(ctx, async move {
                        let result = wit::plugins::reload(a_plugin).await;
                        crate::calls::Settle::new(move |ctx| match result {
                            Ok(()) => Ok(Ok(Value::new_undefined(ctx.clone()))),
                            Err(error) => Ok(Err(cv::api_error(ctx, error)?)),
                        })
                    })
                },
            )?
            .with_name("reload")?,
        )?;
        object.set(
            "setEnabled",
            Function::new(
                ctx.clone(),
                |ctx: Ctx<'js>, args: Rest<Value<'js>>| -> rquickjs::Result<Value<'js>> {
                    let ctx = &ctx;
                    let budget = cv::Budget::start();
                    let a_plugin = cv::arg(
                        ctx,
                        &args,
                        "plugins.setEnabled",
                        0,
                        "plugin",
                        |ctx, value| cv::to_string(ctx, value),
                    )?;
                    let a_enabled = cv::arg(
                        ctx,
                        &args,
                        "plugins.setEnabled",
                        1,
                        "enabled",
                        |ctx, value| cv::to_bool(ctx, value),
                    )?;
                    drop(budget);
                    crate::calls::import(ctx, async move {
                        let result = wit::plugins::set_enabled(a_plugin, a_enabled).await;
                        crate::calls::Settle::new(move |ctx| match result {
                            Ok(()) => Ok(Ok(Value::new_undefined(ctx.clone()))),
                            Err(error) => Ok(Err(cv::api_error(ctx, error)?)),
                        })
                    })
                },
            )?
            .with_name("setEnabled")?,
        )?;
        object.set(
            "freeze",
            Function::new(
                ctx.clone(),
                |ctx: Ctx<'js>, args: Rest<Value<'js>>| -> rquickjs::Result<Value<'js>> {
                    let ctx = &ctx;
                    let budget = cv::Budget::start();
                    let a_plugin =
                        cv::arg(ctx, &args, "plugins.freeze", 0, "plugin", |ctx, value| {
                            cv::to_string(ctx, value)
                        })?;
                    drop(budget);
                    crate::calls::import(ctx, async move {
                        let result = wit::plugins::freeze(a_plugin).await;
                        crate::calls::Settle::new(move |ctx| match result {
                            Ok(()) => Ok(Ok(Value::new_undefined(ctx.clone()))),
                            Err(error) => Ok(Err(cv::api_error(ctx, error)?)),
                        })
                    })
                },
            )?
            .with_name("freeze")?,
        )?;
        object.set(
            "unfreeze",
            Function::new(
                ctx.clone(),
                |ctx: Ctx<'js>, args: Rest<Value<'js>>| -> rquickjs::Result<Value<'js>> {
                    let ctx = &ctx;
                    let budget = cv::Budget::start();
                    let a_plugin =
                        cv::arg(ctx, &args, "plugins.unfreeze", 0, "plugin", |ctx, value| {
                            cv::to_string(ctx, value)
                        })?;
                    drop(budget);
                    crate::calls::import(ctx, async move {
                        let result = wit::plugins::unfreeze(a_plugin).await;
                        crate::calls::Settle::new(move |ctx| match result {
                            Ok(()) => Ok(Ok(Value::new_undefined(ctx.clone()))),
                            Err(error) => Ok(Err(cv::api_error(ctx, error)?)),
                        })
                    })
                },
            )?
            .with_name("unfreeze")?,
        )?;
        object.set(
            "showFolder",
            Function::new(
                ctx.clone(),
                |ctx: Ctx<'js>, args: Rest<Value<'js>>| -> rquickjs::Result<Value<'js>> {
                    let ctx = &ctx;
                    let budget = cv::Budget::start();
                    let a_plugin = cv::arg(
                        ctx,
                        &args,
                        "plugins.showFolder",
                        0,
                        "plugin",
                        |ctx, value| cv::to_string(ctx, value),
                    )?;
                    drop(budget);
                    crate::calls::import(ctx, async move {
                        let result = wit::plugins::show_folder(a_plugin).await;
                        crate::calls::Settle::new(move |ctx| match result {
                            Ok(()) => Ok(Ok(Value::new_undefined(ctx.clone()))),
                            Err(error) => Ok(Err(cv::api_error(ctx, error)?)),
                        })
                    })
                },
            )?
            .with_name("showFolder")?,
        )?;
        object.set(
            "startRecording",
            Function::new(
                ctx.clone(),
                |ctx: Ctx<'js>, args: Rest<Value<'js>>| -> rquickjs::Result<Value<'js>> {
                    let ctx = &ctx;
                    let budget = cv::Budget::start();
                    let a_plugin = cv::arg(
                        ctx,
                        &args,
                        "plugins.startRecording",
                        0,
                        "plugin",
                        |ctx, value| cv::to_string(ctx, value),
                    )?;
                    drop(budget);
                    crate::calls::import(ctx, async move {
                        let result = wit::plugins::start_recording(a_plugin).await;
                        crate::calls::Settle::new(move |ctx| match result {
                            Ok(value) => Ok(Ok(value.into_js(ctx)?)),
                            Err(error) => Ok(Err(cv::api_error(ctx, error)?)),
                        })
                    })
                },
            )?
            .with_name("startRecording")?,
        )?;
        object.set(
            "stopRecording",
            Function::new(
                ctx.clone(),
                |ctx: Ctx<'js>, args: Rest<Value<'js>>| -> rquickjs::Result<Value<'js>> {
                    let ctx = &ctx;
                    let budget = cv::Budget::start();
                    let a_plugin = cv::arg(
                        ctx,
                        &args,
                        "plugins.stopRecording",
                        0,
                        "plugin",
                        |ctx, value| cv::to_string(ctx, value),
                    )?;
                    drop(budget);
                    crate::calls::import(ctx, async move {
                        let result = wit::plugins::stop_recording(a_plugin).await;
                        crate::calls::Settle::new(move |ctx| match result {
                            Ok(value) => Ok(Ok(value.into_js(ctx)?)),
                            Err(error) => Ok(Err(cv::api_error(ctx, error)?)),
                        })
                    })
                },
            )?
            .with_name("stopRecording")?,
        )?;
        object.set(
            "agentSession",
            Function::new(
                ctx.clone(),
                |ctx: Ctx<'js>, args: Rest<Value<'js>>| -> rquickjs::Result<Value<'js>> {
                    let ctx = &ctx;
                    let budget = cv::Budget::start();
                    let a_agent = cv::arg(
                        ctx,
                        &args,
                        "plugins.agentSession",
                        0,
                        "agent",
                        |ctx, value| cv::to_string(ctx, value),
                    )?;
                    let a_program = cv::arg(
                        ctx,
                        &args,
                        "plugins.agentSession",
                        1,
                        "program",
                        |ctx, value| cv::to_string(ctx, value),
                    )?;
                    let a_arguments = cv::arg(
                        ctx,
                        &args,
                        "plugins.agentSession",
                        2,
                        "arguments",
                        |ctx, value| {
                            cv::to_list(ctx, value, |ctx, value| cv::to_string(ctx, value))
                        },
                    )?;
                    drop(budget);
                    crate::calls::import(ctx, async move {
                        let result =
                            wit::plugins::agent_session(a_agent, a_program, a_arguments).await;
                        crate::calls::Settle::new(move |ctx| match result {
                            Ok(value) => Ok(Ok(value.into_js(ctx)?)),
                            Err(error) => Ok(Err(cv::api_error(ctx, error)?)),
                        })
                    })
                },
            )?
            .with_name("agentSession")?,
        )?;
        exports.export("plugins", object)?;
    }
    Ok(())
}

impl handlers::command_handler::Guest for crate::Engine {
    async fn run(
        command: String,
        args: Vec<wit::commands::Argument>,
    ) -> Result<(), wit::errors::ApiError> {
        crate::calls::handle(
            "commandHandler",
            "run",
            move |ctx| {
                Ok(vec![
                    command.into_js(ctx)?,
                    cv::from_list(ctx, args, |ctx, value| value.into_js(ctx))?,
                ])
            },
            |ctx, value| {
                let _ = (ctx, value);
                Ok(())
            },
        )
        .await
    }
}

impl handlers::settings_handler::Guest for crate::Engine {
    async fn changed(key: String, value: wit::values::Value) -> Result<(), wit::errors::ApiError> {
        crate::calls::event(
            "settingsHandler",
            "changed",
            move |ctx| Ok(vec![key.into_js(ctx)?, value.into_js(ctx)?]),
            |ctx, value| {
                let _ = (ctx, value);
                Ok(())
            },
        )
        .await
    }
}

impl handlers::tool_window_handler::Guest for crate::Engine {
    async fn tree_children(
        window: String,
        parent: Option<String>,
    ) -> Result<Vec<wit::tool_windows::TreeNode>, wit::errors::ApiError> {
        crate::calls::handle(
            "toolWindowHandler",
            "treeChildren",
            move |ctx| {
                Ok(vec![
                    window.into_js(ctx)?,
                    cv::from_option(ctx, parent, |ctx, value| value.into_js(ctx))?,
                ])
            },
            |ctx, value| {
                cv::to_list(ctx, value, |ctx, value| {
                    from_js::tool_windows_tree_node(ctx, value)
                })
            },
        )
        .await
    }
    async fn list_items(
        window: String,
    ) -> Result<Vec<wit::tool_windows::ListItem>, wit::errors::ApiError> {
        crate::calls::handle(
            "toolWindowHandler",
            "listItems",
            move |ctx| Ok(vec![window.into_js(ctx)?]),
            |ctx, value| {
                cv::to_list(ctx, value, |ctx, value| {
                    from_js::tool_windows_list_item(ctx, value)
                })
            },
        )
        .await
    }
    async fn text(window: String) -> Result<String, wit::errors::ApiError> {
        crate::calls::handle(
            "toolWindowHandler",
            "text",
            move |ctx| Ok(vec![window.into_js(ctx)?]),
            |ctx, value| cv::to_string(ctx, value),
        )
        .await
    }
    async fn table_rows(
        window: String,
        sort: Option<wit::tool_windows::TableSort>,
        first: u32,
        count: u32,
    ) -> Result<wit::tool_windows::TablePage, wit::errors::ApiError> {
        crate::calls::handle(
            "toolWindowHandler",
            "tableRows",
            move |ctx| {
                Ok(vec![
                    window.into_js(ctx)?,
                    cv::from_option(ctx, sort, |ctx, value| value.into_js(ctx))?,
                    first.into_js(ctx)?,
                    count.into_js(ctx)?,
                ])
            },
            |ctx, value| from_js::tool_windows_table_page(ctx, value),
        )
        .await
    }
    async fn form(window: String) -> Result<wit::tool_windows::FormContent, wit::errors::ApiError> {
        crate::calls::handle(
            "toolWindowHandler",
            "form",
            move |ctx| Ok(vec![window.into_js(ctx)?]),
            |ctx, value| from_js::tool_windows_form_content(ctx, value),
        )
        .await
    }
    async fn event(
        window: String,
        event: wit::tool_windows::ToolWindowEvent,
    ) -> Result<(), wit::errors::ApiError> {
        crate::calls::event(
            "toolWindowHandler",
            "event",
            move |ctx| Ok(vec![window.into_js(ctx)?, event.into_js(ctx)?]),
            |ctx, value| {
                let _ = (ctx, value);
                Ok(())
            },
        )
        .await
    }
}

impl handlers::document_handler::Guest for crate::Engine {
    async fn event(event: wit::documents::DocumentEvent) -> Result<(), wit::errors::ApiError> {
        crate::calls::event(
            "documentHandler",
            "event",
            move |ctx| Ok(vec![event.into_js(ctx)?]),
            |ctx, value| {
                let _ = (ctx, value);
                Ok(())
            },
        )
        .await
    }
}

impl handlers::project_handler::Guest for crate::Engine {
    async fn event(event: wit::project::ProjectEvent) -> Result<(), wit::errors::ApiError> {
        crate::calls::event(
            "projectHandler",
            "event",
            move |ctx| Ok(vec![event.into_js(ctx)?]),
            |ctx, value| {
                let _ = (ctx, value);
                Ok(())
            },
        )
        .await
    }
}

impl handlers::language_handler::Guest for crate::Engine {
    async fn complete(
        provider: String,
        place: wit::languages::Place,
        trigger: Option<String>,
    ) -> Result<wit::languages::CompletionList, wit::errors::ApiError> {
        crate::calls::handle(
            "languageHandler",
            "complete",
            move |ctx| {
                Ok(vec![
                    provider.into_js(ctx)?,
                    place.into_js(ctx)?,
                    cv::from_option(ctx, trigger, |ctx, value| value.into_js(ctx))?,
                ])
            },
            |ctx, value| from_js::languages_completion_list(ctx, value),
        )
        .await
    }
    async fn resolve_completion(
        provider: String,
        document: wit::documents::Document,
        data: String,
    ) -> Result<wit::languages::CompletionDetails, wit::errors::ApiError> {
        crate::calls::handle(
            "languageHandler",
            "resolveCompletion",
            move |ctx| {
                Ok(vec![
                    provider.into_js(ctx)?,
                    document.into_js(ctx)?,
                    data.into_js(ctx)?,
                ])
            },
            |ctx, value| from_js::languages_completion_details(ctx, value),
        )
        .await
    }
    async fn hover(
        provider: String,
        place: wit::languages::Place,
    ) -> Result<Option<wit::languages::HoverText>, wit::errors::ApiError> {
        crate::calls::handle(
            "languageHandler",
            "hover",
            move |ctx| Ok(vec![provider.into_js(ctx)?, place.into_js(ctx)?]),
            |ctx, value| {
                cv::to_option(ctx, value, |ctx, value| {
                    from_js::languages_hover_text(ctx, value)
                })
            },
        )
        .await
    }
    async fn signatures(
        provider: String,
        place: wit::languages::Place,
        reason: wit::languages::SignatureReason,
    ) -> Result<Option<wit::languages::SignatureHelp>, wit::errors::ApiError> {
        crate::calls::handle(
            "languageHandler",
            "signatures",
            move |ctx| {
                Ok(vec![
                    provider.into_js(ctx)?,
                    place.into_js(ctx)?,
                    reason.into_js(ctx)?,
                ])
            },
            |ctx, value| {
                cv::to_option(ctx, value, |ctx, value| {
                    from_js::languages_signature_help(ctx, value)
                })
            },
        )
        .await
    }
    async fn locate(
        provider: String,
        place: wit::languages::Place,
        target: wit::languages::Target,
    ) -> Result<Vec<wit::languages::Location>, wit::errors::ApiError> {
        crate::calls::handle(
            "languageHandler",
            "locate",
            move |ctx| {
                Ok(vec![
                    provider.into_js(ctx)?,
                    place.into_js(ctx)?,
                    target.into_js(ctx)?,
                ])
            },
            |ctx, value| {
                cv::to_list(ctx, value, |ctx, value| {
                    from_js::languages_location(ctx, value)
                })
            },
        )
        .await
    }
    async fn prepare_rename(
        provider: String,
        place: wit::languages::Place,
    ) -> Result<Option<wit::languages::RenameCheck>, wit::errors::ApiError> {
        crate::calls::handle(
            "languageHandler",
            "prepareRename",
            move |ctx| Ok(vec![provider.into_js(ctx)?, place.into_js(ctx)?]),
            |ctx, value| {
                cv::to_option(ctx, value, |ctx, value| {
                    from_js::languages_rename_check(ctx, value)
                })
            },
        )
        .await
    }
    async fn rename(
        provider: String,
        place: wit::languages::Place,
        new_name: String,
    ) -> Result<wit::languages::RenameAnswer, wit::errors::ApiError> {
        crate::calls::handle(
            "languageHandler",
            "rename",
            move |ctx| {
                Ok(vec![
                    provider.into_js(ctx)?,
                    place.into_js(ctx)?,
                    new_name.into_js(ctx)?,
                ])
            },
            |ctx, value| from_js::languages_rename_answer(ctx, value),
        )
        .await
    }
    async fn code_actions(
        provider: String,
        document: wit::documents::Document,
        range: wit::text::Range,
        kind: Option<wit::languages::CodeActionKind>,
    ) -> Result<Vec<wit::languages::CodeAction>, wit::errors::ApiError> {
        crate::calls::handle(
            "languageHandler",
            "codeActions",
            move |ctx| {
                Ok(vec![
                    provider.into_js(ctx)?,
                    document.into_js(ctx)?,
                    range.into_js(ctx)?,
                    cv::from_option(ctx, kind, |ctx, value| value.into_js(ctx))?,
                ])
            },
            |ctx, value| {
                cv::to_list(ctx, value, |ctx, value| {
                    from_js::languages_code_action(ctx, value)
                })
            },
        )
        .await
    }
    async fn resolve_code_action(
        provider: String,
        document: wit::documents::Document,
        data: String,
    ) -> Result<Vec<wit::documents::DocumentEdits>, wit::errors::ApiError> {
        crate::calls::handle(
            "languageHandler",
            "resolveCodeAction",
            move |ctx| {
                Ok(vec![
                    provider.into_js(ctx)?,
                    document.into_js(ctx)?,
                    data.into_js(ctx)?,
                ])
            },
            |ctx, value| {
                cv::to_list(ctx, value, |ctx, value| {
                    from_js::documents_document_edits(ctx, value)
                })
            },
        )
        .await
    }
    async fn format(
        provider: String,
        document: wit::documents::Document,
        range: Option<wit::text::Range>,
    ) -> Result<Option<Vec<wit::text::TextEdit>>, wit::errors::ApiError> {
        crate::calls::handle(
            "languageHandler",
            "format",
            move |ctx| {
                Ok(vec![
                    provider.into_js(ctx)?,
                    document.into_js(ctx)?,
                    cv::from_option(ctx, range, |ctx, value| value.into_js(ctx))?,
                ])
            },
            |ctx, value| {
                cv::to_option(ctx, value, |ctx, value| {
                    cv::to_list(ctx, value, |ctx, value| from_js::text_text_edit(ctx, value))
                })
            },
        )
        .await
    }
    async fn document_symbols(
        provider: String,
        document: wit::documents::Document,
    ) -> Result<Vec<wit::languages::DocumentSymbol>, wit::errors::ApiError> {
        crate::calls::handle(
            "languageHandler",
            "documentSymbols",
            move |ctx| Ok(vec![provider.into_js(ctx)?, document.into_js(ctx)?]),
            |ctx, value| {
                cv::to_list(ctx, value, |ctx, value| {
                    from_js::languages_document_symbol(ctx, value)
                })
            },
        )
        .await
    }
    async fn line_marks(
        provider: String,
        document: wit::documents::Document,
        lines: wit::text::Range,
    ) -> Result<Vec<wit::languages::LineMark>, wit::errors::ApiError> {
        crate::calls::handle(
            "languageHandler",
            "lineMarks",
            move |ctx| {
                Ok(vec![
                    provider.into_js(ctx)?,
                    document.into_js(ctx)?,
                    lines.into_js(ctx)?,
                ])
            },
            |ctx, value| {
                cv::to_list(ctx, value, |ctx, value| {
                    from_js::languages_line_mark(ctx, value)
                })
            },
        )
        .await
    }
}

impl handlers::search_handler::Guest for crate::Engine {
    async fn search(
        source: String,
        query: wit::search::SearchQuery,
    ) -> Result<(), wit::errors::ApiError> {
        crate::calls::handle(
            "searchHandler",
            "search",
            move |ctx| Ok(vec![source.into_js(ctx)?, query.into_js(ctx)?]),
            |ctx, value| {
                let _ = (ctx, value);
                Ok(())
            },
        )
        .await
    }
}

impl handlers::background_handler::Guest for crate::Engine {
    async fn run(task: String) -> Result<(), wit::errors::ApiError> {
        crate::calls::handle(
            "backgroundHandler",
            "run",
            move |ctx| Ok(vec![task.into_js(ctx)?]),
            |ctx, value| {
                let _ = (ctx, value);
                Ok(())
            },
        )
        .await
    }
}

impl handlers::vcs_handler::Guest for crate::Engine {
    async fn base(
        provider: String,
        path: String,
    ) -> Result<Option<wit::vcs::FileBase>, wit::errors::ApiError> {
        crate::calls::handle(
            "vcsHandler",
            "base",
            move |ctx| Ok(vec![provider.into_js(ctx)?, path.into_js(ctx)?]),
            |ctx, value| cv::to_option(ctx, value, |ctx, value| from_js::vcs_file_base(ctx, value)),
        )
        .await
    }
    async fn annotations(
        provider: String,
        path: String,
    ) -> Result<Vec<wit::vcs::Annotation>, wit::errors::ApiError> {
        crate::calls::handle(
            "vcsHandler",
            "annotations",
            move |ctx| Ok(vec![provider.into_js(ctx)?, path.into_js(ctx)?]),
            |ctx, value| cv::to_list(ctx, value, |ctx, value| from_js::vcs_annotation(ctx, value)),
        )
        .await
    }
    async fn event(
        provider: String,
        event: wit::vcs::VcsEvent,
    ) -> Result<(), wit::errors::ApiError> {
        crate::calls::event(
            "vcsHandler",
            "event",
            move |ctx| Ok(vec![provider.into_js(ctx)?, event.into_js(ctx)?]),
            |ctx, value| {
                let _ = (ctx, value);
                Ok(())
            },
        )
        .await
    }
}

impl handlers::pick_list_handler::Guest for crate::Engine {
    async fn items(
        list: String,
        context: Option<String>,
    ) -> Result<Vec<wit::pick_lists::PickItem>, wit::errors::ApiError> {
        crate::calls::handle(
            "pickListHandler",
            "items",
            move |ctx| {
                Ok(vec![
                    list.into_js(ctx)?,
                    cv::from_option(ctx, context, |ctx, value| value.into_js(ctx))?,
                ])
            },
            |ctx, value| {
                cv::to_list(ctx, value, |ctx, value| {
                    from_js::pick_lists_pick_item(ctx, value)
                })
            },
        )
        .await
    }
}

impl handlers::terminal_handler::Guest for crate::Engine {
    async fn run(
        provider: String,
        run: u32,
        title: String,
        command: wit::processes::ProcessCommand,
    ) -> Result<(), wit::errors::ApiError> {
        crate::calls::handle(
            "terminalHandler",
            "run",
            move |ctx| {
                Ok(vec![
                    provider.into_js(ctx)?,
                    run.into_js(ctx)?,
                    title.into_js(ctx)?,
                    command.into_js(ctx)?,
                ])
            },
            |ctx, value| {
                let _ = (ctx, value);
                Ok(())
            },
        )
        .await
    }
    async fn stop(provider: String, run: u32) -> Result<(), wit::errors::ApiError> {
        crate::calls::handle(
            "terminalHandler",
            "stop",
            move |ctx| Ok(vec![provider.into_js(ctx)?, run.into_js(ctx)?]),
            |ctx, value| {
                let _ = (ctx, value);
                Ok(())
            },
        )
        .await
    }
}
