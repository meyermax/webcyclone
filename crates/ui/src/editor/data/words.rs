//! What is wrong in a file of data, in words (L3).

use rust_i18n::t;
use webcyclone_core::{
    api::diagnostics::Severity,
    data_files::{Wrong, pipelines::Fault, schema::What, store::Reason},
};

pub fn severity_of(wrong: &Wrong) -> Severity {
    match wrong {
        Wrong::SameKey(_) => Severity::Warning,
        _ => Severity::Error,
    }
}

/// The same mistake has other words in the languages.
pub fn of(wrong: &Wrong, language: &str) -> String {
    let in_yaml = language == "yaml";
    match wrong {
        Wrong::NoColon if language == "dotenv" => t!("editor.data.wrong.no_equals"),
        Wrong::SameKey(key) if language == "dotenv" => {
            t!("editor.data.wrong.same_variable", key = key)
        }
        Wrong::NoColon if in_yaml => t!("editor.data.wrong.no_colon_in_yaml"),
        Wrong::Unexpected(':') if in_yaml => t!("editor.data.wrong.second_colon"),
        Wrong::Unexpected('-') if in_yaml => t!("editor.data.wrong.dash"),
        Wrong::AfterTheEnd if in_yaml => t!("editor.data.wrong.behind_the_value"),
        Wrong::Indent => t!("editor.data.wrong.indent"),
        Wrong::Tab => t!("editor.data.wrong.tab"),
        Wrong::UnknownAlias(name) => t!("editor.data.wrong.unknown_alias", name = name),
        Wrong::NoValue => t!("editor.data.wrong.no_value"),
        Wrong::NoKey => t!("editor.data.wrong.no_key"),
        Wrong::NoColon => t!("editor.data.wrong.no_colon"),
        Wrong::NoComma => t!("editor.data.wrong.no_comma"),
        Wrong::NotClosed(sign) => t!("editor.data.wrong.not_closed", sign = sign),
        Wrong::Unexpected(sign) => t!("editor.data.wrong.unexpected", sign = sign),
        Wrong::NoQuote => t!("editor.data.wrong.no_quote"),
        Wrong::WrongQuotes => t!("editor.data.wrong.wrong_quotes"),
        Wrong::BadEscape => t!("editor.data.wrong.bad_escape"),
        Wrong::BadNumber => t!("editor.data.wrong.bad_number"),
        Wrong::UnknownWord(word) => t!("editor.data.wrong.unknown_word", word = word),
        Wrong::LastComma => t!("editor.data.wrong.last_comma"),
        Wrong::Comment => t!("editor.data.wrong.comment"),
        Wrong::SameKey(key) => t!("editor.data.wrong.same_key", key = key),
        Wrong::AfterTheEnd => t!("editor.data.wrong.after_the_end"),
    }
    .into_owned()
}

pub fn of_a_flaw(what: &What) -> String {
    match what {
        What::Type(types) => t!("editor.data.flaw.type", types = types.join(", ")),
        What::OneOf(values) => {
            const MOST: usize = 12;
            let more = if values.len() > MOST { ", …" } else { "" };
            let shown = values.iter().take(MOST).cloned().collect::<Vec<_>>();
            let values = format!("{}{more}", shown.join(", "));
            t!("editor.data.flaw.one_of", values = values)
        }
        What::Unknown(key) => t!("editor.data.flaw.unknown", key = key),
        What::Missing(key) => t!("editor.data.flaw.missing", key = key),
        What::Pattern(pattern) => t!("editor.data.flaw.pattern", pattern = pattern),
        What::TooShort(least) => t!("editor.data.flaw.too_short", number = least),
        What::TooLong(most) => t!("editor.data.flaw.too_long", number = most),
        What::TooSmall(least) => t!("editor.data.flaw.too_small", number = least),
        What::TooBig(most) => t!("editor.data.flaw.too_big", number = most),
        What::NotMultiple(of) => t!("editor.data.flaw.not_multiple", number = of),
        What::TooFew(least) => t!("editor.data.flaw.too_few", number = least),
        What::TooMany(most) => t!("editor.data.flaw.too_many", number = most),
        What::NotUnique => t!("editor.data.flaw.not_unique"),
        What::Forbidden => t!("editor.data.flaw.forbidden"),
        What::Deprecated(None) => t!("editor.data.flaw.deprecated"),
        What::Deprecated(Some(words)) => t!("editor.data.flaw.deprecated_because", words = words),
    }
    .into_owned()
}

/// What is wrong with a name of a pipeline (G53).
pub fn of_a_fault(fault: &Fault) -> String {
    match fault {
        Fault::NoStage(name) => t!("editor.data.pipeline.no_stage", name = name),
        Fault::NoJob(name) => t!("editor.data.pipeline.no_job", name = name),
        Fault::LaterStage(name) => t!("editor.data.pipeline.later_stage", name = name),
        Fault::Circle(names) => t!("editor.data.pipeline.circle", names = names),
        Fault::NoScript(name) => t!("editor.data.pipeline.no_script", name = name),
        Fault::NoRunner(name) => t!("editor.data.pipeline.no_runner", name = name),
        Fault::NotNeeded(name) => t!("editor.data.pipeline.not_needed", name = name),
        Fault::NoStep(name) => t!("editor.data.pipeline.no_step", name = name),
        Fault::SameStep(name) => t!("editor.data.pipeline.same_step", name = name),
        Fault::NoValueOfTheMatrix(name) => t!("editor.data.pipeline.no_matrix", name = name),
        Fault::NoInput(name) => t!("editor.data.pipeline.no_input", name = name),
    }
    .into_owned()
}

/// Why a schema did not come.
pub fn of_a_reason(reason: &Reason) -> String {
    match reason {
        Reason::NotHttps => t!("editor.data.schema.not_https"),
        Reason::Status(status) => t!("editor.data.schema.status", status = status),
        Reason::NotASchema => t!("editor.data.schema.not_a_schema"),
        Reason::Other(words) => t!("editor.data.schema.other", words = words),
    }
    .into_owned()
}
