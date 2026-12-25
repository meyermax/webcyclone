//! The members of the types (docs/decisions/0194): who may use them, what they are declared as, the ones a type has from
//! the types above it, and what a type of a tree does with a method. TypeScript 7.0.2 says none of it: its symbols have
//! names and places, the rest is read in the text of the declarations, and the types above are found as the marks of
//! inheritance find them (`marks.rs`).

use std::collections::HashSet;

use webcyclone_plugin_api::{
    code_insight::{Member, TypeMethod, Visibility},
    documents::Document,
    errors::ApiError,
    languages::{Location, Place},
};

use crate::{
    Lsp,
    conversation::{position, range},
    marks::{CONSTRUCTOR, Found, INTERFACE, MEMBERS, Symbol, Text},
    navigation::symbol_kind,
};

impl Found {
    /// The members the type declares itself, in the order of the text.
    fn declared(&self) -> impl Iterator<Item = (usize, &Symbol)> {
        let all = self.symbols().all();
        let children = all[self.index()].children().iter();
        let children = children.map(move |child| (*child, &all[*child]));
        children
            .filter(|(_, symbol)| symbol.kind() == CONSTRUCTOR || MEMBERS.contains(&symbol.kind()))
    }

    fn member_of(&self, symbol: &Symbol) -> Member {
        let (of_type, _, path, _) = self.named();
        let text = self.text();
        let modifiers = text.modifiers(symbol);
        let is_private = modifiers.is_private || symbol.name().starts_with('#');
        Member {
            name: symbol.name().to_owned(),
            kind: symbol_kind(symbol.kind()),
            location: Location {
                path: path.to_owned(),
                range: symbol.selection(),
            },
            of_type: of_type.to_owned(),
            visibility: match (is_private, modifiers.is_protected) {
                (true, _) => Visibility::Private,
                (false, true) => Visibility::Protected,
                (false, false) => Visibility::Public,
            },
            is_static: modifiers.is_static,
            is_abstract: modifiers.is_abstract,
            signature: signature(text, symbol),
        }
    }

    /// What the type does with a method that is not static.
    fn method(&self, name: &str) -> TypeMethod {
        let all = self.symbols().all();
        let own = self.member(name, false).map(|index| &all[index]);
        let is_interface = all[self.index()].kind() == INTERFACE;
        let text = self.text();
        let has_body = |member: &Symbol| {
            // A method of a class that is not abstract has one, also where a `.d.ts` leaves it out.
            !is_interface
                && !text.modifiers(member).is_abstract
                && (member.kind() == METHOD || has_value(text, member))
        };
        TypeMethod {
            has_body: own.is_some_and(has_body),
            location: own.map(|member| Location {
                path: self.named().2.to_owned(),
                range: member.selection(),
            }),
            is_concrete: !is_interface && !text.modifiers(&all[self.index()]).is_abstract,
        }
    }
}

/// `SymbolKind` of the protocol.
const METHOD: u64 = 6;

/// Where the head of a declaration ends, from the end of its name: before its body, its value or its `;`.
fn head(rest: &str) -> &str {
    let mut around: Vec<char> = Vec::new();
    // What stands before the character, without blanks.
    let mut before = ' ';
    let mut characters = rest.char_indices().peekable();
    while let Some((at, character)) = characters.next() {
        let next = characters.peek().map(|(_, next)| *next);
        match character {
            '"' | '\'' | '`' => {
                while let Some((_, inside)) = characters.next() {
                    match inside {
                        '\\' => drop(characters.next()),
                        _ if inside == character => break,
                        _ => {}
                    }
                }
            }
            '/' if next == Some('/') => {
                while characters.next_if(|(_, next)| *next != '\n').is_some() {}
                continue;
            }
            '/' if next == Some('*') => {
                characters.next();
                let mut star = false;
                for (_, inside) in characters.by_ref() {
                    if star && inside == '/' {
                        break;
                    }
                    star = inside == '*';
                }
                continue;
            }
            // The type of a function: `=> void`.
            '=' if next == Some('>') => {
                characters.next();
            }
            '=' | ';' if around.is_empty() => return &rest[..at],
            // After these a brace is a type: `: { a: string }`, `| { … }`, `() => { … }`.
            '{' if around.is_empty() && !matches!(before, ':' | '|' | '&' | '=') => {
                return &rest[..at];
            }
            '(' | '[' | '{' | '<' => around.push(character),
            ')' | ']' | '}' | '>' => {
                let opens = match character {
                    ')' => '(',
                    ']' => '[',
                    '}' => '{',
                    _ => '<',
                };
                // `<` of a comparison in a value is closed by nothing.
                if let Some(place) = around.iter().rposition(|open| *open == opens) {
                    around.truncate(place);
                }
            }
            _ => {}
        }
        if !character.is_whitespace() {
            before = character;
        }
    }
    rest
}

/// Whether a property has a value in the text.
fn has_value(text: &Text, symbol: &Symbol) -> bool {
    let rest = text.after_name(symbol);
    rest[head(rest).len()..].starts_with('=')
}

/// The declaration in one line: its modifiers, its name and what is after it up to its body or its value.
fn signature(text: &Text, symbol: &Symbol) -> String {
    let modifiers = text.words_before(symbol).join(" ");
    let mut line = modifiers;
    if !line.is_empty() {
        line.push(' ');
    }
    line.push_str(symbol.name());
    line.push_str(&in_one_line(head(text.after_name(symbol))));
    line
}

/// The text without line breaks and comments: `(\n  a: string,\n)` is `(a: string)`.
fn in_one_line(text: &str) -> String {
    let mut line = String::with_capacity(text.len());
    let mut characters = text.chars().peekable();
    let mut has_blank = false;
    while let Some(character) = characters.next() {
        match character {
            _ if character.is_whitespace() => {
                has_blank = true;
                continue;
            }
            '/' if characters.peek() == Some(&'/') => {
                while characters.next_if(|next| *next != '\n').is_some() {}
                continue;
            }
            '/' if characters.peek() == Some(&'*') => {
                characters.next();
                let mut star = false;
                for inside in characters.by_ref() {
                    if star && inside == '/' {
                        break;
                    }
                    star = inside == '*';
                }
                has_blank = true;
                continue;
            }
            _ => {}
        }
        let closes = matches!(character, ')' | ']');
        if closes && line.ends_with(',') {
            line.pop();
        }
        if std::mem::take(&mut has_blank) && !closes && !line.ends_with(['(', '[']) {
            line.push(' ');
        }
        line.push(character);
        if matches!(character, '"' | '\'' | '`') {
            while let Some(inside) = characters.next() {
                line.push(inside);
                match inside {
                    '\\' => line.extend(characters.next()),
                    _ if inside == character => break,
                    _ => {}
                }
            }
        }
    }
    line
}

impl Lsp {
    /// The members of every class and interface of a document, in the order of the text.
    pub(crate) async fn members_of(&self, document: &Document) -> Result<Vec<Member>, ApiError> {
        // A server that is starting answers when it is there.
        self.server(false).await?;
        let asked = self.asked(Some(document))?;
        let mut members = Vec::new();
        for of in self.types_in(&asked, &document.path).await? {
            members.extend(of.declared().map(|(_, member)| of.member_of(member)));
        }
        members.sort_by_key(|member| member.location.range.start);
        Ok(members)
    }

    /// What the type whose name is at a place has from above it, the nearest types first.
    pub(crate) async fn inherited_at(&self, place: &Place) -> Result<Vec<Member>, ApiError> {
        self.server(true).await?;
        let Place { document, position } = place;
        let asked = self.asked(Some(document))?;
        let types = self.types_in(&asked, &document.path).await?;
        let is_there = |of: &&Found| {
            let name = of.named().3;
            name.start <= *position && *position <= name.end
        };
        let Some(of) = types.iter().find(is_there) else {
            return Ok(Vec::new());
        };
        let is_static = |of: &Found, member: &Symbol| of.text().modifiers(member).is_static;
        let own = of.declared();
        let mut known: HashSet<(String, bool)> = own
            .map(|(_, member)| (member.name().to_owned(), is_static(of, member)))
            .collect();
        let mut members = Vec::new();
        for level in self.above(&asked, of).await?.iter() {
            // Two types of one level may have the same member: both are there.
            let mut of_the_level = Vec::new();
            for above in level {
                for (index, member) in above.declared() {
                    let key = (member.name().to_owned(), is_static(above, member));
                    // The one that stands for its name: not each of its signatures, and not a private one.
                    if above.member(&key.0, key.1) == Some(index) && !known.contains(&key) {
                        members.push(above.member_of(member));
                        of_the_level.push(key);
                    }
                }
            }
            known.extend(of_the_level);
        }
        Ok(members)
    }

    /// What a type of a tree does with a method; `data` is the one of the item.
    pub(crate) async fn method_of(&self, data: &str, name: &str) -> Result<TypeMethod, ApiError> {
        let item = self.data(data)?;
        self.server(true).await?;
        let place = match self.described() {
            None => item["path"]
                .as_str()
                .map(str::to_owned)
                .zip(position(&item["name"])),
            Some(_) => {
                let path = item["uri"].as_str();
                let path = path.and_then(|uri| self.state().api_path(uri));
                path.zip(range(&item["selectionRange"]).map(|range| range.start))
            }
        };
        let (path, at) = place.ok_or_else(|| self.unexpected("hierarchy data"))?;
        let asked = self.asked(None)?;
        let found = self.type_at(&asked, path, at).await?;
        // None: the file was edited since.
        Ok(found.map_or(
            TypeMethod {
                location: None,
                has_body: false,
                is_concrete: false,
            },
            |found| found.method(name),
        ))
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use serde_json::{Value, json};

    use super::*;
    use crate::marks::Symbols;

    const SHOP: &str = "\
abstract class Shop extends Base {
  #count = 0;
  static readonly limit: number = 10;
  protected items: { name: string }[] = [];
  handler?: (event: Event) => void;
  private constructor(
    /* who */ owner: string,
    size = \"a, b\",
  ) {
    super();
  }
  abstract open(): Promise<void>;
  @log('private')
  protected async close<T extends object>(at: Date): Promise<{ done: T }> {
    return {};
  }
  get title(): string { return ''; }
  run = async () => {};
  find(id: string): () => { id: string } {
    return () => ({ id });
  }
}
interface Shelf {
  add(item: string): { ok: boolean }
  size: number;
}
class Small extends Shop {
  open(): Promise<void>;
  open(): Promise<void> {}
  late!: () => void;
}
";

    /// A symbol of the server whose declaration is from `start` to `end` and whose name is the first one on the line `at`.
    fn symbol(name: &str, kind: u64, start: u32, at: u32, end: u32, children: Value) -> Value {
        let line = |line: u32| SHOP.lines().nth(line as usize).unwrap();
        let character = line(at).find(name).unwrap() as u32;
        let first = line(start).len() - line(start).trim_start().len();
        let place = |line: u32, character: u32| json!({"line": line, "character": character});
        let selection = match name {
            // The server selects the whole constructor.
            "constructor" => {
                json!({"start": place(start, first as u32), "end": place(end, line(end).len() as u32)})
            }
            name => {
                json!({"start": place(at, character), "end": place(at, character + name.len() as u32)})
            }
        };
        json!({
            "name": name, "kind": kind, "children": children, "selectionRange": selection,
            "range": {"start": place(start, first as u32), "end": place(end, line(end).len() as u32)},
        })
    }

    /// The types of [`SHOP`], as the client keeps them.
    fn types() -> Vec<Found> {
        let one =
            |name: &str, kind: u64, line: u32| symbol(name, kind, line, line, line, json!([]));
        let answer = json!([
            symbol(
                "Shop",
                5,
                0,
                0,
                21,
                json!([
                    one("#count", 7, 1),
                    one("limit", 7, 2),
                    one("items", 7, 3),
                    one("handler", 7, 4),
                    symbol("constructor", 9, 5, 5, 10, json!([])),
                    one("open", 6, 11),
                    symbol("close", 6, 12, 13, 15, json!([one("done", 13, 13)])),
                    one("title", 7, 16),
                    one("run", 7, 17),
                    symbol("find", 6, 18, 18, 20, json!([])),
                ])
            ),
            symbol(
                "Shelf",
                11,
                22,
                22,
                25,
                json!([one("add", 6, 23), one("size", 7, 24)])
            ),
            symbol(
                "Small",
                5,
                26,
                26,
                30,
                json!([one("open", 6, 27), one("open", 6, 28), one("late", 7, 29),])
            ),
        ]);
        let (symbols, text) = (
            Arc::new(Symbols::of(&answer)),
            Arc::new(Text::new(SHOP.into())),
        );
        let types = (0..symbols.all().len()).filter(|index| symbols.is_type(*index, &text));
        let types =
            types.map(|index| Found::new("shop.ts".into(), symbols.clone(), text.clone(), index));
        types.collect()
    }

    /// N37: who may use a member, whether it is of the type itself, and what it is declared as in one line, without the
    /// decorator, the comments, the body and the value.
    #[test]
    fn api2_n37_the_members_of_a_type() {
        let [shop, shelf, _] = &types()[..] else {
            panic!("three types")
        };
        let said = |of: &Found| -> Vec<String> {
            let members = of.declared().map(|(_, member)| of.member_of(member));
            let said = members.map(|member| {
                let words = [
                    format!("{:?}", member.visibility).to_lowercase(),
                    if member.is_static { "static" } else { "" }.into(),
                    if member.is_abstract { "abstract" } else { "" }.into(),
                    format!("{}| {}", member.of_type, member.signature),
                ];
                let words = words.into_iter().filter(|word| !word.is_empty());
                words.collect::<Vec<_>>().join(" ")
            });
            said.collect()
        };
        assert_eq!(
            said(shop),
            [
                "private Shop| #count",
                "public static Shop| static readonly limit: number",
                "protected Shop| protected items: { name: string }[]",
                "public Shop| handler?: (event: Event) => void",
                "private Shop| private constructor(owner: string, size = \"a, b\")",
                "public abstract Shop| abstract open(): Promise<void>",
                "protected Shop| protected async close<T extends object>(at: Date): Promise<{ done: T }>",
                "public Shop| get title(): string",
                "public Shop| run",
                "public Shop| find(id: string): () => { id: string }",
            ]
        );
        assert_eq!(
            said(shelf),
            [
                "public Shelf| add(item: string): { ok: boolean }",
                "public Shelf| size: number",
            ]
        );
    }

    /// N28, NV-40: a method with a body, one without, one that is not there; of its signatures the last one counts. A value
    /// is a body, a type is none. Who needs a body: a class that is not abstract.
    #[test]
    fn api2_n28_what_a_type_does_with_a_method() {
        let [shop, shelf, small] = &types()[..] else {
            panic!("three types")
        };
        let said = |of: &Found, name: &str| {
            let method = of.method(name);
            let line = method.location.map(|location| location.range.start.line);
            (line, method.has_body, method.is_concrete)
        };
        assert_eq!(said(shop, "open"), (Some(11), false, false));
        assert_eq!(said(shop, "close"), (Some(13), true, false));
        assert_eq!(said(shop, "run"), (Some(17), true, false));
        assert_eq!(said(shop, "handler"), (Some(4), false, false));
        assert_eq!(said(shop, "limit"), (None, false, false), "a static one");
        assert_eq!(said(shelf, "add"), (Some(23), false, false));
        assert_eq!(said(small, "open"), (Some(28), true, true));
        assert_eq!(said(small, "late"), (Some(29), false, true));
        assert_eq!(said(small, "close"), (None, false, true));
    }
}
