//! The class around the caret, with its members and the places where new ones go (N15, N20, N51, docs/decisions/0183).

use std::ops::Range;

use crate::editor::{
    structure::{Kind, Structure},
    templates::{
        member::{self, Member, Parent, members, parents},
        scan,
    },
    typing::change::{Edit, line_end},
};

/// How a file writes its code: the generated code is written the same way.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Style {
    pub quote: char,
    /// A semicolon, or nothing.
    pub end: &'static str,
}

impl Style {
    pub fn of(text: &str) -> Self {
        let count = |quote: char| text.matches(quote).count();
        let mut lines = text.lines().map(str::trim_end);
        let is_code =
            |line: &&str| line.ends_with(|end: char| end == ')' || end == '\'' || end == '"');
        let has_semicolons = lines.clone().any(|line| line.ends_with(';'));
        Self {
            quote: if count('"') > count('\'') { '"' } else { '\'' },
            end: if has_semicolons || !lines.any(|line| is_code(&line)) {
                ";"
            } else {
                ""
            },
        }
    }
}

/// A class or an interface with its body.
#[derive(Clone, Debug)]
pub struct Class<'a> {
    text: &'a str,
    pub name: &'a str,
    /// Where its decorators start.
    start: usize,
    /// Where the word `class` or `interface` is.
    head: usize,
    /// Its braces.
    pub open: usize,
    pub close: usize,
    pub parents: Vec<Parent>,
    pub is_interface: bool,
    pub is_decorated: bool,
    pub members: Vec<Member<'a>>,
}

/// Where new members go.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    /// At the caret when it is between two members, else after the one it is in; at the end when it is outside.
    Caret(usize),
    /// After the last field, as a field or as a constructor.
    AfterFields,
    End,
}

impl<'a> Class<'a> {
    /// The innermost class a place is in: in its body, or in its header.
    pub fn at(text: &'a str, language: &str, at: usize) -> Option<Self> {
        let structure = Structure::of(language, text);
        let mut around = structure.around(&(at..at));
        while let Some(node) = around {
            let class = Self::of_node(text, &structure, node);
            if class.is_some() {
                return class;
            }
            around = structure.parent(node);
        }
        let after = structure
            .nodes()
            .partition_point(|node| node.range().start < at);
        let class = (after..structure.nodes().len())
            .find_map(|node| Self::of_node(text, &structure, node))?;
        (text[..at].trim_end().len() >= class.start).then_some(class)
    }

    /// The class or the interface whose name is at a place.
    pub fn named(text: &'a str, language: &str, name: usize) -> Option<Self> {
        let structure = Structure::of(language, text);
        let after = structure
            .nodes()
            .partition_point(|node| node.range().start < name);
        let class = (after..structure.nodes().len())
            .find_map(|node| Self::of_node(text, &structure, node))?;
        let at = class.name.as_ptr() as usize - text.as_ptr() as usize;
        (at == name).then_some(class)
    }

    fn of_node(text: &'a str, structure: &Structure, node: usize) -> Option<Self> {
        let node = &structure.nodes()[node];
        if node.kind != Kind::Braces {
            return None;
        }
        let (open, close) = (node.range().start, node.inside().end);
        let before = text[..open].rfind([';', '}', '{']).map_or(0, |at| at + 1);
        let header = &text[before..open];
        let word = |name: &str| Some((member::word(header, name)?, name.len()));
        let (at, length) = word("class").or_else(|| word("interface"))?;
        let named = scan::trimmed(text, before + at + length);
        let name = &text[named..scan::name_end(text, named)];
        let mut parents = parents(&text[named..open]);
        for parent in &mut parents {
            parent.name = named + parent.name.start..named + parent.name.end;
        }
        let above = header[..at].trim_start();
        let start = scan::trimmed(text, before).min(before + at);
        Some(Self {
            text,
            name,
            start,
            head: before + at,
            open,
            close,
            parents,
            is_interface: length == "interface".len(),
            is_decorated: above.starts_with(['@', ')']),
            members: members(text, open + 1, close),
        })
    }

    /// One step of the indentation, as its members have it.
    pub fn unit(&self) -> Option<String> {
        let first = self.members.first()?;
        let unit =
            scan::indent(self.text, first.at).strip_prefix(scan::indent(self.text, self.head))?;
        let is_alone = self.text[self.open..first.range.start].contains('\n');
        (is_alone && !unit.is_empty()).then(|| unit.to_owned())
    }

    /// The fields that the parameters of its constructor declare.
    pub fn parameters(&self) -> Vec<&'a str> {
        let constructor = self.members.iter().find(|it| it.name == "constructor");
        let parameters = constructor.and_then(|it| Some(it.method?.1));
        let declare = ["public", "protected", "private", "readonly", "override"];
        let mut names = Vec::new();
        for parameter in parameters.into_iter().flat_map(member::parts) {
            let of_it = parameter.split([':', '=', '?']).next();
            let mut words = of_it.unwrap_or_default().split_whitespace().rev();
            let name = words.next();
            if words.any(|word| declare.contains(&word)) {
                names.extend(name);
            }
        }
        names
    }

    pub fn extends(&self) -> Option<&Parent> {
        self.parents.iter().find(|parent| !parent.is_implemented)
    }

    /// The edit that puts new members into the class, a blank line between them, and where each of them is in the new
    /// text. `is_tight`: fields, one under the other.
    pub fn put(
        &self,
        pieces: &[String],
        unit: &str,
        place: Place,
        is_tight: bool,
    ) -> (Edit, Vec<Range<usize>>) {
        let text = self.text;
        let is_field = |member: &Member<'_>| member.method.is_none();
        let last = |is: &dyn Fn(&Member<'_>) -> bool| self.members.iter().rposition(is);
        let after = match place {
            Place::Caret(at) if (self.open + 1..=self.close).contains(&at) => {
                last(&|member| member.range.start < at)
            }
            Place::AfterFields => last(&is_field),
            Place::Caret(_) | Place::End => last(&|_| true),
        };
        let after = after.map(|at| &self.members[at]);
        let mut from = after.map_or(self.open + 1, |member| member.range.end);
        // The comment behind it is of it.
        let line = line_end(text, from);
        let behind = text[from..line].trim();
        if behind.starts_with("//") {
            from = line;
        }
        let rest = &text[from..self.close.max(from)];
        let mut to = from + rest.len() - rest.trim_start().len();
        let base = scan::indent(text, self.head);
        let indentation = format!("{base}{unit}");
        let after_a_field = after.is_some_and(is_field);
        let gap = if is_tight { "\n" } else { "\n\n" };
        let before = match after {
            None => "\n",
            Some(_) if after_a_field => gap,
            Some(_) => "\n\n",
        };
        let behind = if to == self.close {
            format!("\n{base}")
        } else if is_tight && after_a_field {
            to = from;
            String::new()
        } else {
            format!("\n\n{indentation}")
        };
        let mut new = before.to_owned();
        let mut places = Vec::with_capacity(pieces.len());
        for (nth, piece) in pieces.iter().enumerate() {
            if nth > 0 {
                new.push_str(gap);
            }
            let start = from + new.len() + indentation.len();
            new.push_str(&indented(piece, &indentation));
            places.push(start..from + new.len());
        }
        new.push_str(&behind);
        ((from..to, new), places)
    }
}

/// The lines of a piece of code with an indentation before each of them.
pub fn indented(piece: &str, indentation: &str) -> String {
    let lines = piece.lines().map(|line| match line.is_empty() {
        true => String::new(),
        false => format!("{indentation}{line}"),
    });
    lines.collect::<Vec<_>>().join("\n")
}

/// Takes ranges out of a text, each with its line when nothing else is on it, and with the blank line behind it when one
/// is before it too.
pub fn removed(text: &str, ranges: &[Range<usize>]) -> Vec<Edit> {
    let whole = |range: &Range<usize>| {
        let start = text[..range.start].rfind('\n').map_or(0, |at| at + 1);
        let end = line_end(text, range.end);
        let is_alone =
            text[start..range.start].trim().is_empty() && text[range.end..end].trim().is_empty();
        match is_alone {
            true => start..(end + 1).min(text.len()),
            false => range.clone(),
        }
    };
    ranges
        .iter()
        .map(|range| (whole(range), String::new()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::editor::typing::change::edited;

    const SHOP: &str = "import a;\n\n@Injectable()\nexport class Shop<T> extends Base<T> implements Open {\n  private a: string; // the a\n  b = 1;\n\n  go(): void {\n    this.b();\n  }\n\n  stop() {}\n}\n\nclass Empty {}\n";

    fn shop(at: &str) -> Class<'static> {
        Class::at(SHOP, "typescript", SHOP.find(at).unwrap()).expect(at)
    }

    #[test]
    fn n51_the_class_around_the_caret_is_found() {
        for at in ["this.b", "b = 1", "Shop<T>", "Injectable"] {
            let class = shop(at);
            assert_eq!(class.name, "Shop", "{at}");
            assert!(class.is_decorated && !class.is_interface);
            let names: Vec<&str> = class.members.iter().map(|member| member.name).collect();
            assert_eq!(names, ["a", "b", "go", "stop"]);
            let parents = class.parents.iter();
            let parents: Vec<(&str, bool)> = parents
                .map(|it| (&SHOP[it.name.clone()], it.is_implemented))
                .collect();
            assert_eq!(parents, [("Base", false), ("Open", true)]);
        }
        assert!(
            Class::at(SHOP, "typescript", 3).is_none(),
            "before every class"
        );
        assert_eq!(shop("Empty").name, "Empty");
        let inner = "class A {\n  b = class {\n    c = 1;\n  };\n}";
        assert_eq!(
            Class::at(inner, "typescript", inner.find("c =").unwrap())
                .unwrap()
                .members[0]
                .name,
            "c"
        );
        let named = |name: &str| Class::named(SHOP, "typescript", SHOP.find(name).unwrap());
        assert_eq!(named("Shop").unwrap().members.len(), 4);
        assert_eq!(named("Shop").unwrap().unit().as_deref(), Some("  "));
        assert_eq!(named("Empty").unwrap().unit(), None);
        assert!(named("go").is_none());
    }

    /// N20: a field that a parameter of the constructor declares is a field of the class.
    #[test]
    fn n20_the_parameters_of_the_constructor_are_fields() {
        let text = "class A {\n  constructor(@In(B) private readonly b: B, public c = 1, protected d?: D, e: E) {}\n}";
        let class = Class::at(text, "typescript", text.len() - 1).unwrap();
        assert_eq!(class.parameters(), ["b", "c", "d"]);
        let none = Class::at("class A {\n  b: B;\n}", "typescript", 12).unwrap();
        assert!(none.parameters().is_empty());
    }

    #[test]
    fn n20_new_members_go_where_the_caret_is() {
        let put = |class: &Class<'_>, text: &str, place, is_tight| {
            let pieces = ["one() {\n  x;\n}".to_owned(), "two() {}".to_owned()];
            let (edit, places) = class.put(&pieces, "  ", place, is_tight);
            let after = edited(text, &[edit]);
            assert!(
                after[places[0].clone()].starts_with("one()")
                    && after[places[0].clone()].ends_with('}')
            );
            assert_eq!(&after[places[1].clone()], "two() {}");
            after
        };
        let one = "  one() {\n    x;\n  }\n\n  two() {}";
        let class = shop("this.b");
        let after_go = SHOP.replace("  stop() {}", &format!("{one}\n\n  stop() {{}}"));
        assert_eq!(
            put(
                &class,
                SHOP,
                Place::Caret(SHOP.find("this.b").unwrap()),
                false
            ),
            after_go
        );
        let between = SHOP.find("\n  stop").unwrap();
        assert_eq!(put(&class, SHOP, Place::Caret(between), false), after_go);
        let at_the_end = SHOP.replace("  stop() {}", &format!("  stop() {{}}\n\n{one}"));
        assert_eq!(put(&class, SHOP, Place::Caret(0), false), at_the_end);
        assert_eq!(put(&class, SHOP, Place::End, false), at_the_end);
        let after_fields = SHOP.replace("  b = 1;", &format!("  b = 1;\n\n{one}"));
        assert_eq!(put(&class, SHOP, Place::AfterFields, false), after_fields);
        let empty = shop("Empty");
        assert_eq!(
            put(&empty, SHOP, Place::End, false),
            SHOP.replace("Empty {}", &format!("Empty {{\n{one}\n}}"))
        );

        // Fields stand one under the other, the comment behind a field stays with it.
        let fields = ["c: string;".to_owned()];
        let of = |text: &'static str| {
            let class = Class::at(text, "typescript", text.len() - 1).unwrap();
            let (edit, _) = class.put(&fields, "  ", Place::AfterFields, true);
            edited(text, &[edit])
        };
        assert_eq!(
            of("class A {\n  a = 1; // a\n\n  go() {}\n}"),
            "class A {\n  a = 1; // a\n  c: string;\n\n  go() {}\n}"
        );
        assert_eq!(
            of("class A {\n  go() {}\n}"),
            "class A {\n  c: string;\n\n  go() {}\n}"
        );
        assert_eq!(of("class A {\n}"), "class A {\n  c: string;\n}");
    }

    #[test]
    fn n51_the_code_is_written_as_the_file_writes_it() {
        let style = |text| {
            let style = Style::of(text);
            (style.quote, style.end)
        };
        assert_eq!(style("import a from \"a\";\n"), ('"', ";"));
        assert_eq!(style("import a from 'a'\nb()\n"), ('\'', ""));
        assert_eq!(style("class A {\n}\n"), ('\'', ";"));
    }
}
