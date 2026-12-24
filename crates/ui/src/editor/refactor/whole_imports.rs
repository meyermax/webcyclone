//! `import * as a` becomes the names that are used, and back (N48, NV-153, docs/decisions/0187). Only the text in front
//! changes.

use super::{
    code::{Code, Draft, Refused, as_a_variable, free_of},
    file_names::name_in,
    placed::placed,
};
use crate::editor::syntax::{Id, Kind, Role};

/// The command.
pub const CONVERT_IMPORT: &str = "editor.convert-import";

/// The line of `import` at a place, written the other way.
pub fn converted(code: &Code, caret: usize) -> Result<Draft, Refused> {
    let syntax = &code.syntax;
    let mut touching = syntax.touching(caret).into_iter();
    let import = touching.find(|id| syntax.kind(*id) == Kind::Import);
    let import = import.ok_or(Refused::NotAnImport)?;
    let items: Vec<Id> = syntax.all(import, Role::Item).collect();
    let all = items
        .iter()
        .find(|id| syntax.kind(**id) == Kind::ImportedAll);
    if let Some(all) = all {
        return to_names(code, import, *all);
    }
    let named = items.into_iter();
    let named: Vec<Id> = named
        .filter(|id| syntax.kind(*id) == Kind::Imported)
        .collect();
    match named.is_empty() {
        true => Err(Refused::NotAnImport),
        false => to_a_whole(code, import, &named),
    }
}

/// A name that the text takes from the module.
struct Taken<'a> {
    word: &'a str,
    /// The name it gets here.
    local: String,
    is_a_type: bool,
}

fn to_names(code: &Code, import: Id, all: Id) -> Result<Draft, Refused> {
    let (syntax, names) = (&code.syntax, &code.names);
    let binding = syntax.child(all, Role::Name).ok_or(Refused::NotAnImport)?;
    let whole = code.of(binding);
    let usages = names.declared(binding).map(|of| names.usages(of));
    let usages = usages.unwrap_or_default();
    if usages.is_empty() {
        return Err(Refused::HasNoUsages(whole.to_owned()));
    }
    let mut taken = names.taken(syntax, &code.text, syntax.root());
    let mut found: Vec<Taken> = Vec::new();
    let mut draft = Draft::default();
    for usage in usages {
        let key = code.key_behind(*usage);
        let key = key.ok_or_else(|| {
            let line = code.line_of(*usage);
            Refused::IsUsedAsAWhole(whole.to_owned(), line)
        })?;
        let word = code.of(key);
        let is_a_type = syntax.kind(*usage) == Kind::TypeReference;
        let at = found.iter().position(|it| it.word == word);
        let at = at.unwrap_or_else(|| {
            let local = match word {
                // Nothing says the name of the whole any more.
                "default" => whole.to_owned(),
                word => free_of(word, &taken),
            };
            taken.insert(local.clone());
            found.push(Taken {
                word,
                local,
                is_a_type: true,
            });
            found.len() - 1
        });
        found[at].is_a_type &= is_a_type;
        let local = &found[at].local;
        let around = syntax.parent(*usage);
        let is_a_tag = around.is_some_and(|around| {
            matches!(syntax.role(around), Role::Tag | Role::ClosingTag)
                && syntax.kind(around) == Kind::Member
        });
        if is_a_tag && local.starts_with(char::is_lowercase) {
            // `<a.b />` is a component, `<b />` is not.
            return Err(Refused::IsAnotherThere(word.to_owned()));
        }
        let range = syntax.range(*usage).start..syntax.range(key).end;
        draft.put(range, local.as_str());
    }
    let is_type = syntax.has_word(&code.text, import, "type");
    let says_types = code.is_typed && !is_type && marks_the_types(code);
    let entries = found.iter().map(|taken| {
        let word = if says_types && taken.is_a_type {
            "type "
        } else {
            ""
        };
        match taken.word == taken.local {
            true => format!("{word}{}", taken.word),
            false => format!("{word}{} as {}", taken.word, taken.local),
        }
    });
    let entries: Vec<String> = entries.collect();
    draft.put(syntax.range(all), format!("{{ {} }}", entries.join(", ")));
    Ok(draft)
}

/// Whether the text says of its imports which ones are types.
fn marks_the_types(code: &Code) -> bool {
    let syntax = &code.syntax;
    let mut all = syntax.inside(syntax.root());
    all.any(|id| {
        matches!(syntax.kind(id), Kind::Import | Kind::Imported)
            && syntax.has_word(&code.text, id, "type")
    })
}

fn to_a_whole(code: &Code, import: Id, named: &[Id]) -> Result<Draft, Refused> {
    let (syntax, names) = (&code.syntax, &code.names);
    let source = syntax.child(import, Role::Source);
    let source = source.map_or("", |source| code.of(source));
    let source = source.trim_matches(['\'', '"']);
    let whole = match source {
        // As everybody calls it.
        "react" => "React".to_owned(),
        source => as_a_variable(&name_in(source)),
    };
    let whole = code.free_name(&whole, syntax.root());
    let mut draft = Draft::default();
    for item in named {
        let name = syntax.child(*item, Role::Name);
        let name = name.ok_or(Refused::NotUnderstood)?;
        let word = code.of(syntax.child(*item, Role::Key).unwrap_or(name));
        if word.starts_with(['\'', '"']) {
            return Err(Refused::NotUnderstood);
        }
        let usages = names.declared(name).map(|of| names.usages(of));
        for usage in usages.unwrap_or_default() {
            let around = syntax.parent(*usage).map(|around| syntax.kind(around));
            if around == Some(Kind::Exported) {
                return Err(Refused::IsExported(code.of(name).to_owned()));
            }
            let text = placed(code, *usage, None, format!("{whole}.{word}"));
            draft.put(syntax.range(*usage), text);
        }
    }
    let (first, last) = (syntax.range(named[0]), syntax.range(named[named.len() - 1]));
    let open = code.text[..first.start].rfind('{');
    let close = code.text[last.end..].find('}');
    let (open, close) = open.zip(close).ok_or(Refused::NotUnderstood)?;
    draft.put(open..last.end + close + 1, format!("* as {whole}"));
    Ok(draft)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(marked: &str) -> Result<String, Refused> {
        let caret = marked.find('‸').expect("a caret");
        let text = marked.replace('‸', "");
        let code = Code::read("typescriptreact", text.as_str().into()).unwrap();
        let draft = converted(&code, caret)?;
        Ok(draft.applied(&text))
    }

    #[test]
    fn n48_nv153_the_whole_module_becomes_its_names() {
        for (before, after) in [
            (
                "import * as ‸a from './a';\na.b(a.c, a.b);\n",
                "import { b, c } from './a';\nb(c, b);\n",
            ),
            // The name is something else here.
            (
                "import * as ‸a from './a';\nconst b = a.b;\n",
                "import { b as b1 } from './a';\nconst b = b1;\n",
            ),
            (
                "import d, * as a‸ from './a';\na.default(d);\n",
                "import d, { default as a } from './a';\na(d);\n",
            ),
            (
                "import * as ‸a from './a';\nlet b: a.B<a.C.D>;\nconst e = <a.E x={a.f}></a.E>;\n",
                "import { B, C, E, f } from './a';\nlet b: B<C.D>;\nconst e = <E x={f}></E>;\n",
            ),
            (
                "import type { X } from './x';\nimport * as ‸a from './a';\nlet b: a.B = a.c;\n",
                "import type { X } from './x';\nimport { type B, c } from './a';\nlet b: B = c;\n",
            ),
        ] {
            assert_eq!(read(before).as_deref(), Ok(after), "{before}");
        }
        let whole = "import * as ‸a from './a';\na.b();\nc(a);\n";
        assert_eq!(read(whole), Err(Refused::IsUsedAsAWhole("a".into(), 3)));
        let none = "import * as ‸a from './a';\n";
        assert_eq!(read(none), Err(Refused::HasNoUsages("a".into())));
        assert_eq!(read("f(‸a);\n"), Err(Refused::NotAnImport));
    }

    #[test]
    fn n48_nv153_the_names_become_the_whole_module() {
        for (before, after) in [
            (
                "import { ‸a, b as c } from '../my-lib';\na(c, { a });\n",
                "import * as myLib from '../my-lib';\nmyLib.a(myLib.b, { a: myLib.a });\n",
            ),
            (
                "import d, {\n  ‸A,\n} from 'react';\nconst b: A = <A></A>;\n",
                "import d, * as React from 'react';\nconst b: React.A = <React.A></React.A>;\n",
            ),
        ] {
            assert_eq!(read(before).as_deref(), Ok(after), "{before}");
        }
        let exported = "import { ‸a } from './a';\nexport { a };\n";
        assert_eq!(read(exported), Err(Refused::IsExported("a".into())));
        assert_eq!(read("import ‸a from './a';\n"), Err(Refused::NotAnImport));
    }
}
