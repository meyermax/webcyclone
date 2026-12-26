//! The style that TypeScript writes code in: its quotes and its semicolons, given to the server as the preferences it knows;
//! and the same with the indent as ESLint of the project wants them (L46, LG-104, docs/decisions/0209). A person asks for it, and
//! it goes into the settings of the project, where the others who work on it have it too.

use serde_json::{Value as Json, json};
use webcyclone_plugin_api::{
    Host,
    commands::Argument,
    errors::ApiError,
    manifest::Contribution,
    settings::{Setting, SettingChoice},
    values::{Value, ValueKind},
};

use crate::{Lsp, eslint, live, status::argument};

/// The quotes of the imports and of the completions; a file that has quotes says it itself.
pub const QUOTES: &str = "lsp.quotes";
/// Whether a format adds the semicolons at the ends of the statements or takes them out.
pub const SEMICOLONS: &str = "lsp.semicolons";

/// Takes the indent, the quotes and the semicolons from the rules of ESLint.
pub const TAKE: &str = "lsp.eslint-code-style";
pub(crate) const TAKEN: &str = "lsp.code-style-taken";
pub(crate) const NOTHING_SAID: &str = "lsp.no-code-style";
pub(crate) const NO_ESLINT: &str = "lsp.no-eslint";
/// The command of the editor that writes them into the settings of the project, and its parameters.
const WRITE: &str = "editor.take-code-style";
const FROM: &str = "from";
const INDENT_SIZE: &str = "indent-size";
const INDENT_WITH_TABS: &str = "indent-with-tabs";
const OF_QUOTES: &str = "quotes";
const OF_SEMICOLONS: &str = "semicolons";

/// The setting, its description and its values with their titles, in the words of the server; the first one is what it is
/// without a word of the person.
type Choice = (
    &'static str,
    &'static str,
    [(&'static str, &'static str); 3],
);
const CHOICES: [Choice; 2] = [
    (
        QUOTES,
        "settings.quotes",
        [
            ("auto", "choices.quotes.auto"),
            ("single", "choices.quotes.single"),
            ("double", "choices.quotes.double"),
        ],
    ),
    (
        SEMICOLONS,
        "settings.semicolons",
        [
            ("ignore", "choices.semicolons.ignore"),
            ("insert", "choices.semicolons.insert"),
            ("remove", "choices.semicolons.remove"),
        ],
    ),
];

pub(crate) fn contributions() -> impl Iterator<Item = Contribution> {
    CHOICES.into_iter().map(|(key, description, values)| {
        let choices = values.map(|(value, title)| SettingChoice {
            value: Value::Text(value.into()),
            title_key: title.into(),
        });
        Setting {
            key: key.into(),
            kind: ValueKind::Text,
            default: Value::Text(values[0].0.into()),
            description_key: description.into(),
            choices: choices.into(),
            program: false,
        }
        .into()
    })
}

/// What the settings say.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Style {
    pub(crate) quotes: String,
    pub(crate) semicolons: String,
}

impl Style {
    pub(crate) fn of(host: &Host) -> Self {
        let [quotes, semicolons] =
            CHOICES.map(|(key, _, values)| match host.settings.get(key.into()) {
                Ok(Value::Text(text)) => text,
                _ => values[0].0.to_owned(),
            });
        Self { quotes, semicolons }
    }
}

/// What the rules say, in the words of the settings.
#[derive(Debug, Default, PartialEq, Eq)]
struct Said {
    /// Its size; none with tabs.
    indent: Option<(Option<u32>, bool)>,
    quotes: Option<String>,
    semicolons: Option<String>,
}

impl Said {
    fn of(answer: &Json) -> Self {
        let among = |name: &str, known: &[&str]| {
            let text = answer[name].as_str()?;
            known.contains(&text).then(|| text.to_owned())
        };
        let size = answer["indent"].as_u64();
        let size = size.and_then(|size| u32::try_from(size).ok());
        let size = size.filter(|size| (1..=16).contains(size));
        let tabs = answer["tabs"].as_bool() == Some(true);
        Self {
            indent: (tabs || size.is_some()).then_some((size, tabs)),
            quotes: among("quotes", &["single", "double"]),
            semicolons: among("semicolons", &["insert", "remove"]),
        }
    }

    fn arguments(&self) -> Vec<Argument> {
        let mut arguments = Vec::new();
        if let Some((size, tabs)) = self.indent {
            arguments.push(Argument::new(INDENT_WITH_TABS, tabs));
            // The setting of the editor is a number.
            arguments.extend(size.map(|size| Argument::new(INDENT_SIZE, f64::from(size))));
        }
        let quotes = self.quotes.iter();
        arguments.extend(quotes.map(|it| Argument::new(OF_QUOTES, it.clone())));
        let semicolons = self.semicolons.iter();
        arguments.extend(semicolons.map(|it| Argument::new(OF_SEMICOLONS, it.clone())));
        arguments
    }
}

impl Lsp {
    /// The command [`TAKE`], for the file in front: a monorepo may have a style for each package.
    pub(crate) async fn take_the_style(&self) -> Result<(), ApiError> {
        let open = self.host.documents.open_documents().into_iter();
        let active = self.host.documents.active().map(|active| active.path);
        let mut ours: Vec<_> = open.filter(|it| self.serves(&it.language)).collect();
        ours.sort_by_key(|document| Some(&document.path) != active.as_ref());
        let path = ours.first().map(|document| document.path.clone());
        // Without one the configuration of the root counts, as for a file beside it.
        let path = path.unwrap_or_else(|| "index.ts".to_owned());
        let tell = |what: &str| self.host.notifications.show(what.into(), Vec::new());
        let Some(package) = self.package("eslint", &path, Some(live::PACKAGE)).await else {
            return tell(NO_ESLINT);
        };
        let config = match self.text_setting(live::CONFIG) {
            Some(config) => Some(self.absolute(&config).await),
            None => None,
        };
        let answer = self.ask_the_service(json!({
            "tool": "style", "file": self.absolute(&path).await, "package": package, "config": config,
        }));
        let answer = answer.await?;
        match (answer["code"].as_str(), answer["error"].as_str()) {
            (Some("no-package" | "no-config"), _) => return tell(NO_ESLINT),
            (_, Some(why)) => {
                let expected = "a configuration that ESLint can read";
                return Err(eslint::not_inspected(why.to_owned(), expected));
            }
            _ => {}
        }
        let said = Said::of(&answer);
        if said == Said::default() {
            return tell(NOTHING_SAID);
        }
        let mut arguments = said.arguments();
        arguments.push(Argument::new(FROM, "ESLint"));
        self.host.commands.execute(WRITE.into(), arguments)?;
        // The words of the rules, as the configuration writes them.
        let of_the_rule = |name: &str| answer["said"][name].as_str().unwrap_or("—").to_owned();
        let words = ["indent", "quotes", "semi"];
        let words = words.map(|name| argument(name, &of_the_rule(name)));
        self.host.notifications.show(TAKEN.into(), words.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// L46: what the rules say is what the settings can hold; the rest is left out.
    #[test]
    fn l46_the_words_of_the_rules_are_settings() {
        let all = json!({"indent": 2, "tabs": false, "quotes": "single", "semicolons": "remove"});
        let names = |answer: &Json| -> Vec<(String, Value)> {
            let arguments = Said::of(answer).arguments().into_iter();
            arguments.map(|it| (it.name, it.value)).collect()
        };
        let text = |text: &str| Value::Text(text.into());
        let expected = [
            (INDENT_WITH_TABS.to_owned(), Value::Boolean(false)),
            (INDENT_SIZE.to_owned(), Value::Number(2.)),
            (OF_QUOTES.to_owned(), text("single")),
            (OF_SEMICOLONS.to_owned(), text("remove")),
        ];
        assert_eq!(names(&all), expected);
        let tabs = json!({"tabs": true, "quotes": "backtick"});
        assert_eq!(
            names(&tabs),
            [(INDENT_WITH_TABS.to_owned(), Value::Boolean(true))]
        );
        assert_eq!(Said::of(&json!({"indent": 0})), Said::default());
    }
}
