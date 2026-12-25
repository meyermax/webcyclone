//! The languages that are written in tags: HTML, XML and the components of Vue, Svelte and Astro.

/// The elements of HTML that have nothing inside and no closing tag.
const EMPTY: [&str; 14] = [
    "area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "param", "source",
    "track", "wbr",
];

/// Whether the texts of a language are elements with tags. The ones of JSX are in a code.
pub fn is_markup(language: &str) -> bool {
    matches!(language, "html" | "vue" | "svelte" | "astro" | "xml")
}

/// Whether an element of this name never has a closing tag. In a component `<Link>` is a component and `<link>` is not;
/// in XML every element has an end.
pub fn is_empty(language: &str, name: &str) -> bool {
    match language {
        "xml" => false,
        "html" => EMPTY.iter().any(|empty| empty.eq_ignore_ascii_case(name)),
        _ => EMPTY.contains(&name),
    }
}

/// The language of a script or of a style by its tag, `<script lang="ts">`; `None` for any other element.
pub fn language_in(tag: &str) -> Option<&'static str> {
    let inside = tag.strip_prefix('<')?;
    let name = inside.split(|sign: char| !sign.is_ascii_alphanumeric());
    let name = name.into_iter().next()?;
    let is_script = name.eq_ignore_ascii_case("script");
    if !is_script && !name.eq_ignore_ascii_case("style") {
        return None;
    }
    let own = inside.split_once("lang=").map_or("", |(_, value)| {
        let value = value.trim_start_matches(['"', '\'']);
        let end = value.find(|sign: char| !sign.is_ascii_alphanumeric());
        &value[..end.unwrap_or(value.len())]
    });
    Some(match (is_script, own) {
        (true, "ts" | "typescript") => "typescript",
        (true, "tsx") => "typescriptreact",
        (true, _) => "javascript",
        (false, "scss") => "scss",
        (false, "less") => "less",
        (false, _) => "css",
    })
}

/// The code between the lines `---` that a component of Astro begins with, as far as the text has it.
pub fn code_first(language: &str, text: &str) -> Option<std::ops::Range<usize>> {
    let rest = (language == "astro")
        .then(|| text.strip_prefix("---"))
        .flatten()?;
    let from = text.len() - rest.len();
    let end = rest.find("\n---").map_or(text.len(), |end| from + end + 1);
    Some(from..end)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn l1_the_tag_says_the_language_of_what_is_in_it() {
        for (tag, language) in [
            ("<script>", Some("javascript")),
            ("<script setup lang=\"ts\">", Some("typescript")),
            ("<script lang='tsx'>", Some("typescriptreact")),
            ("<style scoped lang=scss>", Some("scss")),
            ("<STYLE lang=\"less\">", Some("less")),
            ("<style>", Some("css")),
            ("<template lang=\"pug\">", None),
            ("<scripts>", None),
            ("<div>", None),
        ] {
            assert_eq!(language_in(tag), language, "{tag}");
        }
    }

    #[test]
    fn l1_a_component_may_have_the_name_of_an_empty_element() {
        assert!(is_empty("html", "BR") && is_empty("vue", "input"));
        assert!(!is_empty("vue", "Link") && !is_empty("xml", "link"));
        assert_eq!(code_first("astro", "---\nlet a;\n---\n<p>"), Some(3..11));
        assert_eq!(code_first("astro", "---\nlet a;"), Some(3..10));
        assert_eq!(code_first("astro", "<p>"), None);
        assert_eq!(code_first("vue", "---\n---"), None);
    }
}
