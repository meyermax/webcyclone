//! Where a text names another file (N17, docs/decisions/0187): the imports of a script, the addresses of a page and of a
//! style, the paths of a configuration, the links of a page of Markdown. The place is the name itself, without its quotes.

use std::ops::Range;

use crate::editor::structure::{Kind, Structure};

/// How a file is named at a place, which says how the name is read and written again.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Called {
    /// By an import: the end of the name may be left out or be the one of the compiled file, a directory is its `index`.
    Module,
    /// By `@import`, `@use`, `@forward` of a style: `.scss` and the `_` before the name may be left out.
    Style,
    /// By an address: the whole name of the file, from the directory of the text or, with a `/`, from the root.
    Address,
    /// By a path of a configuration: from its directory, also without `./`.
    Path,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Specifier {
    pub range: Range<usize>,
    pub called: Called,
}

/// The language a file is read in to look for the names in it: the frameworks have their scripts in a kind of HTML.
pub fn reads_as<'a>(name: &str, language: &'a str) -> &'a str {
    let end = name.rsplit_once('.').map_or("", |(_, end)| end);
    match end {
        "vue" | "svelte" | "astro" => "html",
        _ => language,
    }
}

/// Whether the file is a configuration whose texts are paths of the project.
pub fn is_configuration(name: &str) -> bool {
    let name = name.rsplit('/').next().unwrap_or(name);
    let is_of = |stem: &str| name.starts_with(stem) && name.ends_with(".json");
    name == "package.json" || is_of("tsconfig") || is_of("jsconfig")
}

/// Every name of another file in a text, in their order.
pub fn specifiers(name: &str, structure: &Structure, text: &str) -> Vec<Specifier> {
    if structure.nodes().is_empty() {
        return links(text);
    }
    let mut found = Vec::new();
    for (index, node) in structure.nodes().iter().enumerate() {
        let has_no_code = || {
            let mut rest = structure.nodes()[index + 1..].iter();
            rest.next()
                .is_none_or(|next| next.range().start >= node.range().end)
        };
        let called = match node.kind {
            Kind::String => named_by(name, structure, text, node.range()),
            Kind::Template if has_no_code() => named_by(name, structure, text, node.range()),
            // `url(./a.png)`.
            Kind::Parentheses if has_no_code() => {
                let is_style = matches!(structure.language_at(node.range().start), "css" | "scss");
                let is_url = word_before(text, node.range().start) == "url";
                (is_style && is_url).then_some(Called::Address)
            }
            _ => None,
        };
        let Some(called) = called else {
            continue;
        };
        let inside = &text[node.inside()];
        let mut start = node.inside().start + (inside.len() - inside.trim_start().len());
        let mut named = inside.trim();
        // `url('./a.png')`: the structure has no string there.
        let quoted = ['\'', '"'].iter().find_map(|quote| {
            let inside = named.strip_prefix(*quote)?;
            inside.strip_suffix(*quote)
        });
        if let Some(quoted) = quoted.filter(|_| node.kind == Kind::Parentheses) {
            (start, named) = (start + 1, quoted);
        }
        let range = start..start + named.len();
        if !range.is_empty() {
            found.push(Specifier { range, called });
        }
    }
    found
}

/// How a string names a file; `None`: it does not.
fn named_by(name: &str, structure: &Structure, text: &str, string: Range<usize>) -> Option<Called> {
    let before = text[..string.start].trim_end();
    let language = structure.language_at(string.start);
    match language {
        "json" | "jsonc" => {
            let is_a_key = text[string.end..].trim_start().starts_with(':');
            (is_configuration(name) && !is_a_key).then_some(Called::Path)
        }
        "css" | "scss" => {
            let word = word_before(text, before.len());
            let at = before.len() - word.len();
            let is_a_rule = before[..at].ends_with('@');
            match word {
                "import" | "use" | "forward" if is_a_rule => Some(Called::Style),
                "from" => Some(Called::Address),
                _ => {
                    let call = before.strip_suffix('(')?;
                    (word_before(call, call.len()) == "url").then_some(Called::Address)
                }
            }
        }
        "html" => {
            let attribute = before.strip_suffix('=')?.trim_end();
            let attribute = word_before(attribute, attribute.len());
            matches!(attribute, "src" | "href" | "poster").then_some(Called::Address)
        }
        _ => named_by_code(text, before, string),
    }
}

/// The same in a script.
fn named_by_code(text: &str, before: &str, string: Range<usize>) -> Option<Called> {
    let word = word_before(text, before.len());
    if matches!(word, "from" | "import" | "module") {
        return Some(Called::Module);
    }
    let call = without_types(before.strip_suffix('(')?.trim_end())?;
    let called = call
        .rfind(|letter: char| !is_of_a_word(letter) && letter != '.')
        .map_or(0, |at| {
            at + call[at..].chars().next().map_or(1, char::len_utf8)
        });
    let called = &call[called..];
    let is_a_module = matches!(called, "import" | "require" | "require.resolve")
        || called == "import.meta.resolve"
        || called.starts_with("jest.")
        || called.starts_with("vi.");
    if is_a_module {
        return Some(Called::Module);
    }
    // `new URL('./worker.ts', import.meta.url)`.
    let next = text[string.end..].trim_start().strip_prefix(',')?;
    let is_of_the_module = next.trim_start().starts_with("import.meta.url");
    (called == "URL" && is_of_the_module).then_some(Called::Address)
}

/// What is called, without the arguments of its types: `vi.importActual<typeof import('./a')>`.
fn without_types(call: &str) -> Option<&str> {
    if !call.ends_with('>') {
        return Some(call);
    }
    let mut depth = 0;
    for (at, letter) in call.char_indices().rev() {
        match letter {
            '>' => depth += 1,
            '<' => depth -= 1,
            _ => {}
        }
        if depth == 0 {
            return Some(call[..at].trim_end());
        }
    }
    None
}

/// The addresses of the links of Markdown: `[text](./a.md)`.
fn links(text: &str) -> Vec<Specifier> {
    let mut found = Vec::new();
    for (at, _) in text.match_indices("](") {
        let start = at + 2;
        let rest = &text[start..];
        let end = rest.find([')', ' ', '\n']).unwrap_or(rest.len());
        if end > 0 {
            found.push(Specifier {
                range: start..start + end,
                called: Called::Address,
            });
        }
    }
    found
}

fn is_of_a_word(letter: char) -> bool {
    letter.is_alphanumeric() || letter == '_' || letter == '$'
}

/// The word that ends at `to`.
fn word_before(text: &str, to: usize) -> &str {
    let before = &text[..to];
    let start = before
        .char_indices()
        .rev()
        .take_while(|(_, letter)| is_of_a_word(*letter))
        .last();
    start.map_or("", |(at, _)| &before[at..])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(name: &str, language: &str, text: &str) -> Vec<(String, Called)> {
        let structure = Structure::of(reads_as(name, language), text);
        let found = specifiers(name, &structure, text).into_iter();
        found
            .map(|found| (text[found.range].to_owned(), found.called))
            .collect()
    }

    fn names(name: &str, language: &str, text: &str, called: Called) -> Vec<String> {
        let found = found(name, language, text).into_iter();
        found
            .map(|(name, by)| {
                assert_eq!(by, called, "{name}");
                name
            })
            .collect()
    }

    #[test]
    fn n17_every_way_a_script_names_a_module() {
        let text = "import a, { b } from './a';\nimport './b';\nimport type { C } from \"../c.js\";\n\
                    export * from './d';\nexport { e } from './e';\nconst f = require('./f');\n\
                    const g = await import('./g');\nconst h = import(`./h`);\nlet i: import('./i').I;\n\
                    require.resolve('./j');\njest.mock('./k', () => ({}));\n\
                    vi.importActual<typeof import('./l')>('./m');\ndeclare module './n' {}\n\
                    import.meta.resolve('./o');\nimport {\n  p,\n} from './p';\n";
        let expected = [
            "./a", "./b", "../c.js", "./d", "./e", "./f", "./g", "./h", "./i", "./j", "./k", "./l",
            "./m", "./n", "./o", "./p",
        ];
        assert_eq!(
            names("x.ts", "typescript", text, Called::Module),
            expected.map(String::from)
        );
    }

    #[test]
    fn n17_a_string_that_is_no_name_of_a_file_is_left_alone() {
        let text = "const a = './a';\nlog('./b');\n// from './c'\nconst d = import(`./${d}`);\n\
                    const e = <img src=\"./e.png\" />;\n";
        assert_eq!(found("x.tsx", "typescriptreact", text), []);
    }

    #[test]
    fn n17_the_address_of_a_worker() {
        let text = "new Worker(new URL('./w.ts', import.meta.url));\nnew URL('./x', base);\n";
        assert_eq!(
            names("x.ts", "typescript", text, Called::Address),
            ["./w.ts"]
        );
    }

    #[test]
    fn n17_the_names_in_styles_pages_and_configurations() {
        let style = "@use './a';\n@import \"b\";\n.c { background: url(./c.png); }\n\
                     .d { background: url('./d.png'); content: './e'; }\n";
        assert_eq!(
            found("x.scss", "scss", style),
            [
                ("./a".to_owned(), Called::Style),
                ("b".to_owned(), Called::Style),
                ("./c.png".to_owned(), Called::Address),
                ("./d.png".to_owned(), Called::Address),
            ]
        );
        let page = "<link href=\"./a.css\"><p title=\"./b\"></p>\n<script src='c.js'></script>\n";
        assert_eq!(
            names("x.html", "html", page, Called::Address),
            ["./a.css", "c.js"]
        );
        let config = "{ \"main\": \"./src/a.ts\", \"exports\": { \"./b\": \"./src/b.ts\" } }";
        assert_eq!(
            names("package.json", "json", config, Called::Path),
            ["./src/a.ts", "./src/b.ts"]
        );
        assert_eq!(found("data.json", "json", config), []);
        let links = "See [a](./a.md) and [b](../b.ts \"title\").\n";
        assert_eq!(
            names("x.md", "markdown", links, Called::Address),
            ["./a.md", "../b.ts"]
        );
    }

    #[test]
    fn n17_the_script_of_a_component_has_its_imports() {
        let text = "<template>\n  <A />\n</template>\n<script setup lang=\"ts\">\nimport A from './A.vue';\n\
                    </script>\n";
        assert_eq!(
            names("x.vue", "plaintext", text, Called::Module),
            ["./A.vue"]
        );
    }
}
