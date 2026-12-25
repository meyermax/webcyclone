//! What folds, by language: each region as its lines from zero, its kind and what is seen in its place.

use super::{Kind, Region, placeholder, regions};

/// The regions as `first-last` with the first line as it looks folded.
fn folded(language: &str, text: &str) -> Vec<(usize, usize, String)> {
    let line_of = |region: &Region| {
        let start = text[..region.hidden.start]
            .rfind('\n')
            .map_or(0, |at| at + 1);
        let end = text[region.hidden.end..].find('\n');
        let end = end.map_or(text.len(), |at| region.hidden.end + at);
        let (before, after) = (
            &text[start..region.hidden.start],
            &text[region.hidden.end..end],
        );
        format!("{before}{}{after}", placeholder(region, text))
    };
    let found = regions(language, text);
    found
        .iter()
        .map(|region| (region.first, region.last, line_of(region)))
        .collect()
}

fn lines(language: &str, text: &str) -> Vec<(usize, usize)> {
    let found = regions(language, text);
    found.iter().map(|r| (r.first, r.last)).collect()
}

/// The source of the tests of folding of `main`.
const SOURCE: &str = "\
function a() {
  // ракета 🚀
  function b() {
    if (x) {
      y();
    }
  }
  if (z) {
    w();
  }
}
class C {
  m() {
    return 1;
  }
}
";

/// ED-4, E35: the blocks of TypeScript fold as the syntax tree of `main` had them.
#[test]
fn e35_ed4_the_blocks_fold_as_in_main() {
    let expected = [(0, 10), (2, 6), (3, 5), (7, 9), (11, 15), (12, 14)];
    assert_eq!(lines("typescript", SOURCE), expected);
    assert_eq!(folded("typescript", SOURCE)[0].2, "function a() {...}");
}

/// E35: a list, an object in a call and what follows on the last line stay readable.
#[test]
fn e35_lists_and_objects_fold_with_what_is_around_them() {
    let text = "const a = [\n  1,\n];\ncall({\n  b: 1,\n}, 2);\n";
    assert_eq!(
        folded("typescript", text),
        [
            (0, 2, "const a = [...];".to_owned()),
            (3, 5, "call({...}, 2);".to_owned()),
        ]
    );
}

/// E35: brackets in strings, templates, comments and regular expressions are not brackets; the code in a template is.
#[test]
fn e35_brackets_in_strings_and_comments_fold_nothing() {
    let text = "\
if (a) {
  b('{', \"}\", `}${ c({
    d: `{`,
  }) }`);
  // }
  /* } */
  e = /[/}]{2}\\//g;
  f = g / h; i = '}' / 2;
}
j();
";
    assert_eq!(lines("typescript", text), [(0, 8), (1, 3)]);
}

/// E35: a text that is being typed: a string without an end ends with its line, a bracket without a pair folds nothing.
#[test]
fn e35_a_bracket_without_a_pair_leaves_the_others() {
    let text = "a('b {\nfunction c() {\n  d([;\n}\n";
    assert_eq!(lines("typescript", text), [(1, 3)]);
    assert_eq!(lines("typescript", "}\n{\n}\n"), [(1, 2)]);
}

/// E35: the imports of a module fold together, after the word `import`; one import alone does not.
#[test]
fn e35_the_imports_fold_together() {
    let text = "\
'use strict';
import a from 'a';
import {
  b,
} from \"b\"
// between
import * as c from 'c'
import d = require('d');

const e = import('e');
import.meta.env;
";
    let found = regions("typescript", text);
    let imports: Vec<_> = found.iter().filter(|r| r.kind == Kind::Imports).collect();
    assert_eq!(imports.len(), 1);
    assert_eq!((imports[0].first, imports[0].last), (1, 7));
    let last = "require('d');";
    assert_eq!(imports[0].hidden.end, text.find(last).unwrap() + last.len());
    assert_eq!(folded("typescript", text)[0].2, "import ...");
    let one = "import {\n  a,\n} from 'a';\nb();\n";
    assert_eq!(
        folded("typescript", one),
        [(0, 2, "import {...} from 'a';".to_owned())]
    );
    // The last line of a file may have no end.
    assert_eq!(lines("typescript", "import 'a'\nimport 'b'"), [(0, 1)]);
}

/// E35: a comment of several lines folds; one of documentation keeps its first words.
#[test]
fn e35_comments_fold_with_their_first_words() {
    let text = "/*\n one\n*/\n/**\n * Двигатель.\n * More.\n */\n/** Short. */\n/**\n */\n";
    let seen: Vec<_> = folded("typescript", text)
        .into_iter()
        .map(|r| r.2)
        .collect();
    assert_eq!(seen, ["/*...*/", "/** Двигатель. ...*/", "/**...*/"]);
}

/// E35, ED-81: the regions a person marks have the name the person gave them.
#[test]
fn e35_the_marked_regions_fold_with_their_names() {
    let text = "\
//#region Outer part
a();
// region
b();
// endregion
//#endregion
// regional
// endregion
";
    assert_eq!(
        folded("typescript", text),
        [(0, 5, "Outer part".to_owned()), (2, 4, "...".to_owned()),]
    );
    let html = "<!-- region Head -->\n<p>\n<!-- endregion -->\n";
    assert_eq!(folded("html", html)[0].2, "Head");
}

/// E35: the elements of JSX fold but for their names; a comparison and the parameters of a type are not elements.
#[test]
fn e35_the_elements_of_jsx_fold() {
    let text = "\
const pick = <T,>(a: T) => a;
const other = <T extends object>(a: T) => a < b;
const third = <T>(a: T): T => {
  return a;
};
function View() {
  return (
    <Menu.List
      items={[
        1,
      ]}
      name=\"don't\"
    >
      Don't {name} <br/>
      <>
        {on && <Item a={() => 1} />}
      </>
      <Item
      />
    </Menu.List>
  );
}
after({
});
";
    let expected = [
        (2, 4, "const third = <T>(a: T): T => {...};"),
        (5, 21, "function View() {...}"),
        (7, 19, "    <Menu.List...>"),
        (8, 10, "      items={[...]}"),
        (14, 16, "      <...>"),
        (17, 18, "      <Item...>"),
        (22, 23, "after({...});"),
    ];
    let expected = expected.map(|(first, last, seen)| (first, last, seen.to_owned()));
    assert_eq!(folded("typescriptreact", text), expected);
}

/// E35: the elements of HTML, with the ones that have no end, and the code of scripts and styles in it.
#[test]
fn e35_html_folds_with_its_scripts_and_styles() {
    let text = "\
<!DOCTYPE html>
<body class=\"a
b\">
  <p>One
  <br>
  <img src='a>b'>
  <SCRIPT>
    if (a </b/.c) {
      '</p>';
    }
  </script>
  <style>
    a {
      b: c;
    }
  </style>
  <!-- <div>
  -->
</body>
";
    let expected = [
        (1, 18, "<body...>"),
        (6, 10, "  <SCRIPT...>"),
        (7, 9, "    if (a </b/.c) {...}"),
        (11, 15, "  <style...>"),
        (12, 14, "    a {...}"),
        (16, 17, "  <!--...-->"),
    ];
    let expected = expected.map(|(first, last, seen)| (first, last, seen.to_owned()));
    assert_eq!(folded("html", text), expected);
}

/// E35: JSON and styles have brackets and comments; an address without quotes hides nothing.
#[test]
fn e35_json_and_styles_fold() {
    let json = "{\n  \"a\": [\n    \"}\"\n  ],\n  // }\n  \"b\": {}\n}\n";
    assert_eq!(lines("jsonc", json), [(0, 6), (1, 3)]);
    let scss = "a { b: url(http://c.d); }\n// {\n.e {\n  &:hover {\n    /* } */ f: '}';\n  }\n}\n";
    assert_eq!(lines("scss", scss), [(2, 6), (3, 5)]);
    // `//` is no comment in CSS.
    assert_eq!(lines("css", "a { // }\n}\nb {\n}\n"), [(2, 3)]);
}

/// E35: a heading of Markdown folds with everything under it up to the next one of its level, and a fence.
#[test]
fn e35_markdown_folds_by_its_headings() {
    let text = "\
# One
text
## Two
```sh
# not a heading
```

## Three

# Four
#hashtag
";
    assert_eq!(lines("markdown", text), [(0, 7), (2, 5), (3, 5), (9, 10)]);
    assert_eq!(folded("markdown", text)[0].2, "# One...");
}

/// E35: a language of a plugin folds by its indentation, a plain text does not fold.
#[test]
fn e35_another_language_folds_by_its_indentation() {
    let text = "a:\n  b:\n    - c\n\n  d: 1\ne: 2\nf:\n  g\n";
    assert_eq!(lines("yaml", text), [(0, 4), (1, 2), (6, 7)]);
    assert!(regions("plaintext", text).is_empty());
}

/// E35, NFR-1: the text is read once: a file of 200 000 lines takes a thread of the core a moment, and what looks like an
/// element without an end does not make it read the rest again and again.
#[test]
fn e35_nfr1_a_long_text_is_read_once() {
    let text = crate::editor::sample::typescript(200_000);
    let began = std::time::Instant::now();
    let found = regions("typescript", &text);
    let took = began.elapsed();
    assert!(found.len() > 20_000, "{}", found.len());
    let generics = "const a = <T>(b: T) => b;\n".repeat(20_000);
    let began = std::time::Instant::now();
    assert!(regions("typescriptreact", &generics).is_empty());
    let again = began.elapsed();
    // A debug build on a loaded machine; a reader that goes back takes minutes.
    let limit = std::time::Duration::from_secs(10);
    assert!(took < limit && again < limit, "{took:?}, {again:?}");
}

/// L1: the styles of Less fold by their brackets, a component by its elements and by the code in them, a file of
/// Astro by the code it begins with too, and XML by its elements, also where HTML has none with an end.
#[test]
fn l1_the_files_beside_the_code_fold() {
    let less = "// {\n.a {\n  .b {\n    c: d;\n  }\n}\n";
    assert_eq!(lines("less", less), [(1, 5), (2, 4)]);
    let vue = "<template>\n  <Link>\n    a\n  </Link>\n</template>\n<script lang=\"ts\">\nlet a = {\n  b: 1,\n};\n</script>\n";
    assert_eq!(lines("vue", vue), [(0, 4), (1, 3), (5, 9), (6, 8)]);
    let astro = "---\nconst a = {\n  b: 1,\n};\n---\n<p>\n  a\n</p>\n";
    assert_eq!(lines("astro", astro), [(1, 3), (5, 7)]);
    let xml = "<rss>\n  <link>\n    a\n  </link>\n</rss>\n";
    assert_eq!(lines("xml", xml), [(0, 4), (1, 3)]);
    let yaml = "a:\n  b:\n    c: 1\n  d: 2\n";
    assert_eq!(lines("yaml", yaml), [(0, 3), (1, 2)]);
}
