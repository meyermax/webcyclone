//! Values of the world and values of JavaScript, question 10 (a): the code that a generator would write
//! from the WIT files, one `impl` per type. The shapes are the ones of `jco` (the TypeScript types of the
//! SDK come from the same convention):
//!
//! - a record is an object with the fields in lower camel case: `newText`, `previousVersion`;
//! - a variant is `{ tag: "changed", val: … }`, a case without a payload has no `val`;
//! - an enum is the name of the case: `"text"`;
//! - `option<T>` is the value or `undefined`, `list<T>` is an array;
//! - `result<T, api-error>` of a handler is what it returns, or what it throws.
//!
//! Four kinds from the contract are here: a record with `option` and `list` (`document-change`), a
//! variant (`value`, `document-event`), `result<_, api-error>` (the handlers) and nested records
//! (`text-edit` → `range` → `position`, `document` → `indentation`).

use rquickjs::{Array, Ctx, FromJs, IntoJs, Object, Result, Value};

use crate::wit::{
    commands::Argument,
    documents::{Document, DocumentChange, DocumentEvent, Indentation},
    errors::ApiError,
    text::{Position, Range, TextEdit},
    values::Value as WitValue,
};

fn variant<'js>(ctx: &Ctx<'js>, tag: &str, val: Option<Value<'js>>) -> Result<Value<'js>> {
    let object = Object::new(ctx.clone())?;
    object.set("tag", tag)?;
    if let Some(val) = val {
        object.set("val", val)?;
    }
    Ok(object.into_value())
}

impl<'js> IntoJs<'js> for WitValue {
    fn into_js(self, ctx: &Ctx<'js>) -> Result<Value<'js>> {
        match self {
            WitValue::Boolean(v) => variant(ctx, "boolean", Some(v.into_js(ctx)?)),
            // s64 becomes a number: exact up to 2^53, like `jco` without BigInt.
            WitValue::Integer(v) => variant(ctx, "integer", Some((v as f64).into_js(ctx)?)),
            WitValue::Number(v) => variant(ctx, "number", Some(v.into_js(ctx)?)),
            WitValue::Text(v) => variant(ctx, "text", Some(v.into_js(ctx)?)),
            WitValue::Texts(v) => variant(ctx, "texts", Some(v.into_js(ctx)?)),
        }
    }
}

impl<'js> IntoJs<'js> for Argument {
    fn into_js(self, ctx: &Ctx<'js>) -> Result<Value<'js>> {
        let object = Object::new(ctx.clone())?;
        object.set("name", self.name)?;
        object.set("value", self.value)?;
        Ok(object.into_value())
    }
}

impl<'js> IntoJs<'js> for Position {
    fn into_js(self, ctx: &Ctx<'js>) -> Result<Value<'js>> {
        let object = Object::new(ctx.clone())?;
        object.set("line", self.line)?;
        object.set("character", self.character)?;
        Ok(object.into_value())
    }
}

impl<'js> IntoJs<'js> for Range {
    fn into_js(self, ctx: &Ctx<'js>) -> Result<Value<'js>> {
        let object = Object::new(ctx.clone())?;
        object.set("start", self.start)?;
        object.set("end", self.end)?;
        Ok(object.into_value())
    }
}

impl<'js> IntoJs<'js> for TextEdit {
    fn into_js(self, ctx: &Ctx<'js>) -> Result<Value<'js>> {
        let object = Object::new(ctx.clone())?;
        object.set("range", self.range)?;
        object.set("newText", self.new_text)?;
        Ok(object.into_value())
    }
}

impl<'js> IntoJs<'js> for Indentation {
    fn into_js(self, ctx: &Ctx<'js>) -> Result<Value<'js>> {
        let object = Object::new(ctx.clone())?;
        object.set("size", self.size)?;
        object.set("tabs", self.tabs)?;
        Ok(object.into_value())
    }
}

impl<'js> IntoJs<'js> for Document {
    fn into_js(self, ctx: &Ctx<'js>) -> Result<Value<'js>> {
        let object = Object::new(ctx.clone())?;
        object.set("path", self.path)?;
        object.set("language", self.language)?;
        object.set("version", self.version)?;
        object.set("indentation", self.indentation)?;
        Ok(object.into_value())
    }
}

impl<'js> IntoJs<'js> for DocumentChange {
    fn into_js(self, ctx: &Ctx<'js>) -> Result<Value<'js>> {
        let object = Object::new(ctx.clone())?;
        object.set("path", self.path)?;
        object.set("previousVersion", self.previous_version)?;
        object.set("version", self.version)?;
        // `option<list<text-edit>>`: absent is `undefined`, not `null`.
        if let Some(edits) = self.edits {
            let array = Array::new(ctx.clone())?;
            for (index, edit) in edits.into_iter().enumerate() {
                array.set(index, edit)?;
            }
            object.set("edits", array)?;
        }
        Ok(object.into_value())
    }
}

impl<'js> IntoJs<'js> for DocumentEvent {
    fn into_js(self, ctx: &Ctx<'js>) -> Result<Value<'js>> {
        match self {
            DocumentEvent::Opened(v) => variant(ctx, "opened", Some(v.into_js(ctx)?)),
            DocumentEvent::Changed(v) => variant(ctx, "changed", Some(v.into_js(ctx)?)),
            DocumentEvent::IndentationChanged(v) => {
                variant(ctx, "indentation-changed", Some(v.into_js(ctx)?))
            }
            DocumentEvent::Saved(v) => variant(ctx, "saved", Some(v.into_js(ctx)?)),
            DocumentEvent::Closed(v) => variant(ctx, "closed", Some(v.into_js(ctx)?)),
            DocumentEvent::Lost => variant(ctx, "lost", None),
        }
    }
}

/// `api-error` thrown by a plugin as a plain object with the same fields; `place`, `expected` and
/// `fix` may be absent.
impl<'js> FromJs<'js> for ApiError {
    fn from_js(_ctx: &Ctx<'js>, value: Value<'js>) -> Result<Self> {
        let object = Object::from_value(value)?;
        let text = |name: &str| -> Result<String> {
            Ok(object.get::<_, Option<String>>(name)?.unwrap_or_default())
        };
        Ok(ApiError {
            code: object.get("code")?,
            place: text("place")?,
            message: text("message")?,
            expected: text("expected")?,
            fix: text("fix")?,
        })
    }
}
