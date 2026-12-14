//! The pages of the SDK in Rust for agents (AG-7, AG-12; docs/decisions/0132): `docs/agent/rust-sdk.md` — how a
//! version in Rust of a plugin is written, made of the texts of `crates/plugin_sdk/src/lib.rs` and of the handlers of
//! the SDK — and `docs/agent/rust-api.md` — every service a third-party plugin calls, with its types, as the
//! bindings of the SDK declare them.
//!
//! Both are made from what the SDK is, not written again by hand: the items of `lib.rs` with their texts, the handlers
//! as `sdk.rs` makes them from the WIT, the functions and types of the bindings as `wit-bindgen` writes them — read
//! from its text, so that a signature on the page is the one the compiler takes. An agent without the sources of
//! WebCyclone and without the data directory, where the set of the build is laid out, writes a port from these pages.

use std::fmt::Write as _;

use crate::{points::summary, sdk::Handler, typescript};

/// An item of a file of Rust at one depth: its texts, its attributes, its first lines and, for one with a body of
/// braces, the lines of the body.
#[derive(Debug, Default)]
pub(crate) struct Item {
    docs: Vec<String>,
    attributes: Vec<String>,
    head: Vec<String>,
    body: Vec<String>,
}

impl Item {
    fn is_hidden(&self) -> bool {
        self.attributes
            .iter()
            .any(|attribute| attribute.contains("doc(hidden)"))
    }

    /// The first line of the head without the indentation.
    fn first(&self) -> &str {
        self.head.first().map_or("", |line| line.trim_start())
    }

    /// The head on one line, without the `{` that opens the body: `pub fn log(message: &str)`.
    fn signature(&self) -> String {
        let joined = self
            .head
            .iter()
            .map(|line| line.trim())
            .collect::<Vec<_>>()
            .join(" ");
        let joined = joined.trim_end_matches('{').trim_end();
        joined
            .replace("( ", "(")
            .replace(", )", ")")
            .replace(" )", ")")
    }

    /// The name of a `fn`, `trait`, `struct`, `enum`, `type` or `const`.
    fn name(&self) -> String {
        let first = self.first();
        let after = [
            "pub async fn ",
            "pub fn ",
            "pub trait ",
            "pub struct ",
            "pub enum ",
            "pub type ",
            "pub const ",
        ]
        .iter()
        .find_map(|start| first.strip_prefix(start))
        .unwrap_or(first);
        after
            .split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
            .next()
            .unwrap_or_default()
            .to_owned()
    }
}

/// The items of `lines` at the indentation `indent`: each with the `///` texts and the attributes right above it.
fn items(lines: &[&str], indent: &str) -> Vec<Item> {
    let mut found = Vec::new();
    let mut current = Item::default();
    let mut index = 0;
    while index < lines.len() {
        let line = lines[index];
        index += 1;
        let Some(rest) = line.strip_prefix(indent) else {
            if line.trim().is_empty() {
                current = Item::default();
            }
            continue;
        };
        if rest.is_empty() || rest.starts_with(' ') || rest.starts_with('}') {
            if rest.trim().is_empty() {
                current = Item::default();
            }
            continue;
        }
        if let Some(doc) = rest.strip_prefix("///") {
            current
                .docs
                .push(doc.strip_prefix(' ').unwrap_or(doc).to_owned());
            continue;
        }
        if rest.starts_with("//") {
            continue;
        }
        if rest.starts_with("#[") {
            let mut attribute = rest.to_owned();
            while !attribute.trim_end().ends_with(']') && index < lines.len() {
                attribute.push_str(lines[index].trim());
                index += 1;
            }
            current.attributes.push(attribute);
            continue;
        }
        // The head, up to the line that opens a body or ends the item.
        let mut head = vec![line.to_owned()];
        let mut last = line;
        while !(last.trim_end().ends_with('{') || last.trim_end().ends_with(';'))
            && index < lines.len()
        {
            last = lines[index];
            head.push(last.to_owned());
            index += 1;
        }
        current.head = head;
        if last.trim_end().ends_with('{') {
            let close = format!("{indent}}}");
            while index < lines.len() {
                let line = lines[index];
                index += 1;
                if line == close || line.starts_with(&format!("{close};")) {
                    break;
                }
                current.body.push(line.to_owned());
            }
        }
        found.push(std::mem::take(&mut current));
    }
    found
}

/// Whether a text in parentheses names what a reader of the documentation does not see: a requirement of the
/// specification (`AG-12`) or a record of the decisions of WebCyclone.
fn is_of_the_sources(group: &str) -> bool {
    let requirement = group
        .split(|c: char| !(c.is_ascii_alphanumeric() || c == '-'))
        .any(|word| {
            word.split_once('-').is_some_and(|(letters, number)| {
                (2..=4).contains(&letters.len())
                    && letters.chars().all(|c| c.is_ascii_uppercase())
                    && !number.is_empty()
                    && number.chars().all(|c| c.is_ascii_digit())
            })
        });
    requirement || group.contains("docs/decisions")
}

/// A line of the texts of the SDK without the parentheses that name requirements or decisions: the sources speak to
/// the people who make WebCyclone, the page to an agent.
fn without_sources(line: &str) -> String {
    // A group at the start of a line that wraps a sentence is as one after a space.
    let spaced = format!(" {line}");
    let mut out = String::new();
    let mut rest = spaced.as_str();
    while let Some(open) = rest.find(" (") {
        let Some(close) = rest[open..].find(')') else {
            break;
        };
        let group = &rest[open + 2..open + close];
        out.push_str(&rest[..open]);
        if !is_of_the_sources(group) {
            out.push_str(&rest[open..=open + close]);
        }
        rest = &rest[open + close + 1..];
    }
    out.push_str(rest);
    // The indentation of the line stays: a line of a block of code keeps its place.
    let indent = &line[..line.len() - line.trim_start().len()];
    format!("{indent}{}", out.trim_start())
}

/// The texts of a crate in Markdown: `[`X`]` links of rustdoc as plain code, `ignore` blocks as Rust, its headings one
/// level down, nothing of the sources.
fn markdown(lines: &[String]) -> String {
    let mut text = String::new();
    let mut in_code = false;
    for line in lines {
        if line.trim_start().starts_with("```") {
            in_code = !in_code;
            text.push_str(&line.replace("```ignore", "```rust"));
            text.push('\n');
            continue;
        }
        if in_code {
            text.push_str(line);
            text.push('\n');
            continue;
        }
        let line = without_sources(line).replace("[`", "`").replace("`]", "`");
        let line = match line.strip_prefix('#') {
            Some(rest) if rest.starts_with(' ') || rest.starts_with('#') => format!("##{rest}"),
            _ => line,
        };
        text.push_str(&line);
        text.push('\n');
    }
    text
}

/// What a page says of itself first.
fn made(what: &str) -> String {
    format!("<!-- Made from the SDK of this WebCyclone{what}; do not edit. -->\n\n")
}

/// `docs/agent/rust-sdk.md`: the crate of the SDK, its items and the handlers, from `lib.rs` (`lib_rs`), the handlers
/// as `sdk.rs` makes them and the version of the contract.
pub fn sdk_page(lib_rs: &str, handlers: &[Handler], contract: &str) -> String {
    let lines: Vec<&str> = lib_rs.lines().collect();
    let crate_docs: Vec<String> = lines
        .iter()
        .take_while(|line| line.starts_with("//!"))
        .map(|line| {
            let doc = line.trim_start_matches("//!");
            doc.strip_prefix(' ').unwrap_or(doc).to_owned()
        })
        .collect();
    let version = lines
        .iter()
        .find_map(|line| line.strip_prefix("pub const VERSION: &str = \""))
        .and_then(|rest| rest.strip_suffix("\";"))
        .expect("the SDK says its version");
    let mut page = String::from("# The SDK of a plugin in Rust\n\n");
    page.push_str(
        "How the version in Rust of a plugin is written: the crate `webcyclone_plugin_sdk`, the plugin and its \
         handlers, the errors, the log, the limits, and what differs from TypeScript. The services it calls are \
         [rust-api.md](rust-api.md); the order of a port and its rules are [port.md](port.md).\n\n",
    );
    page.push_str(&made(&format!(
        " (`webcyclone_plugin_sdk` {version}, the contract of plugins {contract})"
    )));
    // The first paragraph of the crate is its title, which the page has already.
    let body: Vec<String> = crate_docs
        .iter()
        .skip_while(|line| !line.trim().is_empty())
        .skip(1)
        .cloned()
        .collect();
    page.push_str(&markdown(&body));
    page.push_str("\n## The items of the crate\n\n");
    for item in items(&lines, "") {
        // What `export!` names: not for the code of a plugin.
        if item.first().starts_with("pub struct Exports") {
            continue;
        }
        let first = item.first();
        let is_macro = first.starts_with("macro_rules!")
            && item
                .attributes
                .iter()
                .any(|attribute| attribute.contains("macro_export"));
        let public = first.starts_with("pub ")
            && !first.starts_with("pub mod")
            && !first.starts_with("pub(");
        if item.is_hidden() || !(public || is_macro) {
            continue;
        }
        let (title, code) = if is_macro {
            (
                "`export!`".to_owned(),
                "webcyclone_plugin_sdk::export!(MyPlugin);".to_owned(),
            )
        } else if let Some(rest) = first.strip_prefix("pub use ") {
            let shown = rest.trim_end_matches(';');
            let named = shown.rsplit(' ').next().unwrap_or(shown).to_owned();
            match shown.contains('{') {
                // The handlers and their version: their own section below.
                true => continue,
                false => (format!("`{named}`"), format!("pub use {shown};")),
            }
        } else if first.starts_with("pub trait ") {
            let mut code = item.signature();
            code.push_str(" {\n");
            for line in &item.body {
                code.push_str(line);
                code.push('\n');
            }
            code.push('}');
            (format!("`{}`", item.name()), code)
        } else {
            let mut code = item.signature();
            if first.starts_with("pub fn ") {
                code.push(';');
            }
            (format!("`{}`", item.name()), code)
        };
        let _ = writeln!(page, "### {title}\n\n```rust\n{code}\n```\n");
        page.push_str(&markdown(&item.docs));
        page.push('\n');
    }
    page.push_str(
        "## The handlers\n\n\
         `Handlers::new()` and one method a handler give the handlers of a plugin: \
         `Handlers::new().command_run(run).tool_window_list_items(items)`. A handler is a function of the arguments of \
         the contract that returns a future of `Result<T, ApiError>` — an `async fn` like the one in the table. The \
         host calls only the handlers the contributions of `plugin.toml` need; one they need and the plugin does not \
         give ends with `plugin.missing-handler`, and an event the plugin does not listen to is nothing. `api` in the \
         table is `webcyclone_plugin_sdk::api`.\n\n\
         | In `export default` of TypeScript | The method of `Handlers` | The handler in Rust | Without it | What it is |\n\
         | --- | --- | --- | --- | --- |\n",
    );
    for handler in handlers {
        let params: Vec<String> = handler
            .params
            .iter()
            .map(|(name, ty)| format!("{name}: {ty}"))
            .collect();
        let without = match handler.is_event {
            true => "the plugin does not listen",
            false => "`plugin.missing-handler`",
        };
        let _ = writeln!(
            page,
            "| `{}` | `{}` | `async fn {}({}) -> Result<{}, ApiError>` | {without} | {} |",
            handler.method,
            handler.builder,
            handler.builder,
            params.join(", "),
            handler.ok,
            handler.summary.replace('|', "\\|"),
        );
    }
    page
}

/// The types of the bindings as a crate of a plugin names them. A type of another interface is named by its alias in
/// the module (`pub type Position = super::…`), which the page says once per interface: [`aliases`].
fn clean(text: &str) -> String {
    text.replace("_rt::String", "String")
        .replace("_rt::Vec", "Vec")
        .replace("::core::option::Option", "Option")
        .replace("::core::result::Result", "Result")
}

/// The interface modules of `webcyclone:plugin` in the bindings, by their names in Rust, each with its lines.
fn interfaces(bindings: &str) -> Vec<(String, Vec<&str>)> {
    let lines: Vec<&str> = bindings.lines().collect();
    let start = lines
        .iter()
        .position(|line| *line == "    pub mod plugin {")
        .expect("the bindings have the services of the contract");
    let mut found = Vec::new();
    let mut index = start + 1;
    while index < lines.len() && lines[index] != "    }" {
        if let Some(name) = lines[index]
            .strip_prefix("        pub mod ")
            .and_then(|rest| rest.strip_suffix(" {"))
        {
            let from = index + 1;
            while lines[index] != "        }" {
                index += 1;
            }
            found.push((name.to_owned(), lines[from..index].to_vec()));
        }
        index += 1;
    }
    found
}

/// The types of other interfaces a module names by aliases of its own (`pub type Icon =
/// super::super::super::webcyclone::plugin::icons::Icon;`): each with the module it is of, `Icon` and `api::icons::Icon`.
fn aliases(items: &[Item]) -> Vec<(String, String)> {
    const OF: &str = "super::super::super::webcyclone::plugin::";
    items
        .iter()
        .filter_map(|item| {
            let first = item.first();
            let rest = first.strip_prefix("pub type ")?;
            let (name, target) = rest.split_once(" = ")?;
            let target = target.strip_prefix(OF)?.strip_suffix(';')?;
            Some((name.to_owned(), format!("api::{target}")))
        })
        .collect()
}

/// `docs/agent/rust-api.md`: every interface of the contract a third-party plugin calls or whose types it uses — its
/// functions open to it, with their signatures, and its types — as the bindings of the SDK (`bindings`) declare them.
/// `has_point` says whether the documentation has a page of the point of an interface (by its name in the contract).
pub fn api_page(bindings: &str, contract: &str, has_point: impl Fn(&str) -> bool) -> String {
    let mut page = String::from("# The services of plugins in Rust\n\n");
    page.push_str(
        "Every service a third-party plugin calls and every type it gives and takes, in Rust, as the crate of a port \
         names them: `webcyclone_plugin_sdk::api::<interface>::<function>`. The texts are the ones of the contract, \
         the first sentence of each; the whole text of a service, with its permissions, is the page of its point in \
         TypeScript, linked from its heading.\n\n",
    );
    page.push_str(&made(&format!(" (the contract of plugins {contract})")));
    page.push_str(
        "## How the names and the values are in Rust\n\n\
         - An interface of the contract is a module: `tool-windows` is `api::tool_windows`; a function and a field \
         are in snake case (`read-directory` is `read_directory`); a type is in upper camel case (`list-item` is \
         `ListItem`), a case of a variant or an enum too (`files-changed` is `FilesChanged`).\n\
         - `string` is `String`, `list<T>` is `Vec<T>`, `option<T>` is `Option<T>`, `result<T, api-error>` is \
         `Result<T, ApiError>`; numbers are `u32`, `s64` is `i64`, `f64` is `f64`.\n\
         - A function that is `async` in the contract is an `async fn`: `.await` it. One that is not answers at once.\n\
         - A function that is `async` takes its strings and lists owned (`String`, `Vec<T>`); one that answers at once \
         borrows them (`&str`, `&[T]`, `Option<&T>`).\n\
         - A service that may fail returns `Result<_, ApiError>`: pass its error on with `?`, as the TypeScript lets it \
         throw.\n\n",
    );
    for (name, lines) in interfaces(bindings) {
        let wit = name.replace('_', "-");
        let all = items(&lines, "            ");
        let functions: Vec<&Item> = all
            .iter()
            .filter(|item| {
                let first = item.first();
                (first.starts_with("pub fn ") || first.starts_with("pub async fn "))
                    && typescript::is_open(&wit, &item.name().replace('_', "-"))
            })
            .collect();
        let has_functions = all.iter().any(|item| {
            let first = item.first();
            first.starts_with("pub fn ") || first.starts_with("pub async fn ")
        });
        // A service that only built-in plugins call is not one of a port.
        if has_functions && functions.is_empty() {
            continue;
        }
        let types: Vec<&Item> = all
            .iter()
            .filter(|item| {
                let first = item.first();
                first.starts_with("pub struct ")
                    || first.starts_with("pub enum ")
                    || (first.starts_with("pub type ") && !first.contains("super::"))
            })
            .collect();
        if functions.is_empty() && types.is_empty() {
            continue;
        }
        let title = match has_point(&wit) {
            true => format!("## `api::{name}` — [`{wit}`](points/{wit}.md)\n\n"),
            false => format!("## `api::{name}`\n\n"),
        };
        page.push_str(&title);
        let others = aliases(&all);
        if !others.is_empty() {
            let named: Vec<String> = others
                .iter()
                .map(|(name, of)| format!("`{name}` is `{of}`"))
                .collect();
            let _ = writeln!(
                page,
                "Types of other interfaces, which this module names as well (`api::{name}::{}` works): {}.\n",
                others[0].0,
                named.join(", ")
            );
        }
        for function in functions {
            let text = summary(&function.docs.join(" "));
            let _ = writeln!(
                page,
                "```rust\n{};\n```\n\n{text}\n",
                clean(&function.signature())
            );
        }
        if !types.is_empty() {
            page.push_str("```rust\n");
            for (index, ty) in types.iter().enumerate() {
                if index > 0 {
                    page.push('\n');
                }
                let text = summary(&ty.docs.join(" "));
                if !text.is_empty() {
                    let _ = writeln!(page, "/// {text}");
                }
                // What a port may do with a value: clone it, compare it, copy it.
                for attribute in &ty.attributes {
                    if attribute.starts_with("#[derive") {
                        let _ = writeln!(page, "{attribute}");
                    }
                }
                let _ = writeln!(page, "{}", clean(ty.head.join("\n").trim()));
                for line in &ty.body {
                    let line = line.strip_prefix("            ").unwrap_or(line);
                    let _ = writeln!(page, "{}", clean(line));
                }
                if !ty.body.is_empty() {
                    page.push_str("}\n");
                }
            }
            page.push_str("```\n\n");
        }
    }
    page
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A text of the SDK loses the parentheses about the sources and keeps the others.
    #[test]
    fn ag7_the_texts_of_the_sdk_name_nothing_of_the_sources() {
        assert_eq!(
            without_sources("The SDK in Rust (AG-12…AG-14, docs/decisions/0124, 0126)."),
            "The SDK in Rust."
        );
        assert_eq!(
            without_sources("is placed (docs/decisions/0101, 0109) — and again"),
            "is placed — and again"
        );
        assert_eq!(
            without_sources("(docs/decisions/0101, 0109) — and again at every poll"),
            "— and again at every poll"
        );
        assert_eq!(
            without_sources("ends with `call.timeout` (a soft stop) here"),
            "ends with `call.timeout` (a soft stop) here"
        );
        assert_eq!(
            without_sources("  the list goes on (AG-7) here"),
            "  the list goes on here"
        );
    }

    /// A block of code keeps its indentation and its lines as they are; a heading outside goes one level down.
    #[test]
    fn ag7_a_block_of_code_of_the_sdk_keeps_its_lines() {
        let lines: Vec<String> = [
            "# Handlers",
            "```ignore",
            "impl Plugin for Hello {",
            "# fn hidden() {}",
            "    let x = [`y`]; // (AG-7)",
            "    async fn activate() -> Result<Handlers, ApiError> {",
            "```",
            "See [`Plugin`] (AG-12).",
        ]
        .iter()
        .map(|line| (*line).to_owned())
        .collect();
        assert_eq!(
            markdown(&lines),
            "## Handlers\n```rust\nimpl Plugin for Hello {\n# fn hidden() {}\n    let x = [`y`]; // (AG-7)\n    async fn \
             activate() -> Result<Handlers, ApiError> {\n```\nSee `Plugin`.\n"
        );
    }
}
