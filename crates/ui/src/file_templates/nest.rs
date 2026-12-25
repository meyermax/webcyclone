//! The parts of an application of NestJS (L19, LG-042, docs/decisions/0210): templates of WebCyclone's own for a module, a
//! controller, a service and all three, in the projects that have `@nestjs/common`, and the line of the nearest module that
//! makes the new class a part of the application.

use std::{
    fs,
    ops::Range,
    path::{Path, PathBuf},
};

use super::store::{Template, TemplateFile};
use crate::editor::syntax::{Id, Kind, Role, Syntax};

const PACKAGE: &str = "@nestjs/common";
const MODULE: &str = ".module.ts";

/// A template with what of it goes into the nearest module: the list of `@Module`, and the ends of the names of the class
/// and of its file.
struct Own {
    name: &'static str,
    files: &'static [(&'static str, &'static str)],
    list: &'static str,
    class: &'static str,
    file: &'static str,
}

const MODULE_FILE: &str = "${NAME_KEBAB}/${NAME_KEBAB}.module.ts";
const CONTROLLER_FILE: &str = "${NAME_KEBAB}/${NAME_KEBAB}.controller.ts";
const SERVICE_FILE: &str = "${NAME_KEBAB}/${NAME_KEBAB}.service.ts";
const A_SERVICE: &str = "import { Injectable } from '@nestjs/common';\n\n@Injectable()\nexport class ${NAME_PASCAL}Service {}\n";

const OWN: [Own; 4] = [
    Own {
        name: "NestJS Module",
        files: &[(
            MODULE_FILE,
            "import { Module } from '@nestjs/common';\n\n@Module({})\nexport class ${NAME_PASCAL}Module {}\n",
        )],
        list: "imports",
        class: "Module",
        file: ".module",
    },
    Own {
        name: "NestJS Controller",
        files: &[(
            CONTROLLER_FILE,
            "import { Controller } from '@nestjs/common';\n\n@Controller('${NAME_KEBAB}')\nexport class ${NAME_PASCAL}Controller {}\n",
        )],
        list: "controllers",
        class: "Controller",
        file: ".controller",
    },
    Own {
        name: "NestJS Service",
        files: &[(SERVICE_FILE, A_SERVICE)],
        list: "providers",
        class: "Service",
        file: ".service",
    },
    Own {
        name: "NestJS Resource",
        files: &[
            (
                MODULE_FILE,
                "import { Module } from '@nestjs/common';\n\n\
                 import { ${NAME_PASCAL}Controller } from './${NAME_KEBAB}.controller';\n\
                 import { ${NAME_PASCAL}Service } from './${NAME_KEBAB}.service';\n\n\
                 @Module({\n  controllers: [${NAME_PASCAL}Controller],\n  providers: [${NAME_PASCAL}Service],\n})\n\
                 export class ${NAME_PASCAL}Module {}\n",
            ),
            (
                CONTROLLER_FILE,
                "import { Controller } from '@nestjs/common';\n\n\
                 import { ${NAME_PASCAL}Service } from './${NAME_KEBAB}.service';\n\n\
                 @Controller('${NAME_KEBAB}')\nexport class ${NAME_PASCAL}Controller {\n  \
                 constructor(private readonly ${NAME_CAMEL}Service: ${NAME_PASCAL}Service) {}\n}\n",
            ),
            (SERVICE_FILE, A_SERVICE),
        ],
        list: "imports",
        class: "Module",
        file: ".module",
    },
];

/// The templates for a directory: none in a project without NestJS. Reads the disk.
pub fn templates(directory: &Path, root: &Path) -> Vec<Template> {
    let mut above = directory.ancestors().take_while(|up| up.starts_with(root));
    let manifest = above.find_map(|up| fs::read_to_string(up.join("package.json")).ok());
    let has_nest = manifest.is_some_and(|manifest| manifest.contains(&format!("\"{PACKAGE}\"")));
    if !has_nest {
        return Vec::new();
    }
    let own = OWN.iter().map(|own| Template {
        name: own.name.into(),
        is_of_the_project: false,
        files: own
            .files
            .iter()
            .map(|(makes, text)| TemplateFile {
                makes: (*makes).into(),
                file: PathBuf::new(),
                text: Some(*text),
            })
            .collect(),
    });
    own.collect()
}

/// A class that becomes a part of a module.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Part {
    list: &'static str,
    class: String,
    /// The file of the class without its extension, from the root of the project.
    file: String,
}

/// What a template of ours made: `pascal` and `kebab` are the name in the words of the files, `made` their paths.
pub fn part_of(template: &str, pascal: &str, kebab: &str, made: &[String]) -> Option<Part> {
    let own = OWN.iter().find(|own| own.name == template)?;
    let file = format!("{kebab}{}.ts", own.file);
    let file = made.iter().find(|path| path.ends_with(&file))?;
    Some(Part {
        list: own.list,
        class: format!("{pascal}{}", own.class),
        file: file.strip_suffix(".ts")?.to_owned(),
    })
}

/// The module that a part goes into: the nearest one above its file, which is none of the made ones. The path from the root
/// of the project. Reads the disk.
pub fn module_above(part: &Part, made: &[String], root: &Path) -> Option<String> {
    let mut directory = part.file.rsplit_once('/').map_or("", |(above, _)| above);
    loop {
        let entries = fs::read_dir(root.join(directory)).into_iter().flatten();
        let names = entries.filter_map(|entry| entry.ok()?.file_name().into_string().ok());
        let mut paths: Vec<String> = names
            .filter(|name| name.ends_with(MODULE))
            .map(|name| match directory {
                "" => name,
                _ => format!("{directory}/{name}"),
            })
            .filter(|path| !made.contains(path))
            .collect();
        paths.sort();
        let of_the_directory = directory.rsplit('/').next().unwrap_or_default();
        let is_the_one = |path: &String| {
            [of_the_directory, "app"].iter().any(|name| {
                path.rsplit('/')
                    .next()
                    .is_some_and(|last| last == format!("{name}{MODULE}"))
            })
        };
        match &paths[..] {
            [] => {}
            [only] => return Some(only.clone()),
            // Of several nobody knows which one is meant.
            several => return several.iter().find(|path| is_the_one(path)).cloned(),
        }
        if directory.is_empty() {
            return None;
        }
        directory = directory.rsplit_once('/').map_or("", |(above, _)| above);
    }
}

/// The edits of the text of a module, at `module` from the root of the project, that make a class its part; `None`: it is
/// one already, or the text has no `@Module` that can be read.
pub fn with_a_part(text: &str, module: &str, part: &Part) -> Option<Vec<(Range<usize>, String)>> {
    let syntax = Syntax::of("typescript", text)?;
    let all: Vec<Id> = syntax.inside(syntax.root()).collect();
    let is_known = all
        .iter()
        .any(|id| syntax.kind(*id) == Kind::Name && syntax.text(text, *id) == part.class);
    if is_known {
        return None;
    }
    let decorator = all.iter().find(|id| {
        syntax.kind(**id) == Kind::Decorator && syntax.text(text, **id).starts_with("@Module")
    })?;
    let range = syntax.range(*decorator);
    let object = syntax
        .inside(*decorator)
        .filter(|id| syntax.kind(*id) == Kind::Object)
        .min_by_key(|id| syntax.range(*id).start);
    let list = match object {
        Some(object) => into_the_list(text, &syntax, object, part),
        // `@Module()`.
        None => {
            let open = range.start + text[range.clone()].find('(')? + 1;
            (
                open..open,
                format!("{{\n  {}: [{}],\n}}", part.list, part.class),
            )
        }
    };
    let imports = all.iter().filter(|id| syntax.kind(**id) == Kind::Import);
    let last = imports.max_by_key(|id| syntax.range(**id).end);
    let style = last.map(|id| syntax.text(text, *id)).unwrap_or("';");
    let quote = if style.contains('"') { '"' } else { '\'' };
    let end = if style.trim_end().ends_with(';') {
        ";"
    } else {
        ""
    };
    let from = relative(module, &part.file);
    let line = format!("import {{ {} }} from {quote}{from}{quote}{end}", part.class);
    let import = match last {
        Some(last) => {
            let at = syntax.range(*last).end;
            (at..at, format!("\n{line}"))
        }
        None => (0..0, format!("{line}\n")),
    };
    Some(vec![import, list])
}

/// The class goes to the end of the list of the object, or the object gets the list.
fn into_the_list(text: &str, syntax: &Syntax, object: Id, part: &Part) -> (Range<usize>, String) {
    let properties: Vec<Id> = syntax.all(object, Role::Item).collect();
    let array = properties.iter().find_map(|property| {
        let key = syntax.child(*property, Role::Key)?;
        let value = syntax.child(*property, Role::Value)?;
        let is_the_list = syntax.text(text, key) == part.list && syntax.kind(value) == Kind::Array;
        is_the_list.then_some(value)
    });
    let class = &part.class;
    if let Some(array) = array {
        let range = syntax.range(array);
        let last = syntax.all(array, Role::Item).last();
        return match last {
            None => (range.start + 1..range.end - 1, class.clone()),
            Some(last) => {
                let last = syntax.range(last);
                let between = match text[range.start..last.start].contains('\n') {
                    true => format!("\n{}", indentation(text, last.start)),
                    false => " ".to_owned(),
                };
                (last.end..last.end, format!(",{between}{class}"))
            }
        };
    }
    let open = syntax.range(object).start + 1;
    let list = format!("{}: [{class}],", part.list);
    match properties.first() {
        None => (open..syntax.range(object).end - 1, format!("\n  {list}\n")),
        Some(first) => {
            let first = syntax.range(*first).start;
            let between = match text[open..first].contains('\n') {
                true => format!("\n{}", indentation(text, first)),
                false => " ".to_owned(),
            };
            (first..first, format!("{list}{between}"))
        }
    }
}

/// The blanks at the start of the line of a place.
fn indentation(text: &str, at: usize) -> &str {
    let start = text[..at].rfind('\n').map_or(0, |feed| feed + 1);
    let line = &text[start..at];
    &line[..line.len() - line.trim_start().len()]
}

/// The path of a file from another one, as an import writes it.
fn relative(from: &str, to: &str) -> String {
    let above: Vec<&str> = from.split('/').collect();
    let above = &above[..above.len() - 1];
    let to: Vec<&str> = to.split('/').collect();
    let same = above
        .iter()
        .zip(&to)
        .take_while(|(one, other)| one == other);
    let same = same.count();
    let up = "../".repeat(above.len() - same);
    let start = if up.is_empty() { "./" } else { &up };
    format!("{start}{}", to[same..].join("/"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn service() -> Part {
        let made = ["src/shop/shop.service.ts".to_owned()];
        part_of("NestJS Service", "Shop", "shop", &made).unwrap()
    }

    fn wired(text: &str, part: &Part) -> Option<String> {
        let mut edits = with_a_part(text, "src/app.module.ts", part)?;
        edits.sort_by_key(|(range, _)| std::cmp::Reverse(range.start));
        let mut text = text.to_owned();
        for (range, new) in edits {
            text.replace_range(range, &new);
        }
        Some(text)
    }

    /// LG-042: the class goes into its list as the list is written, a list that is missing comes, the import has the quotes
    /// and the end of the others; a class that is there already stays once.
    #[test]
    fn l19_lg042_a_class_becomes_a_part_of_a_module() {
        let import = "import { Module } from '@nestjs/common';\n";
        let added = "import { ShopService } from './shop/shop.service';\n";
        for (before, after) in [
            (
                "@Module({ providers: [A] })",
                "@Module({ providers: [A, ShopService] })",
            ),
            (
                "@Module({ providers: [] })",
                "@Module({ providers: [ShopService] })",
            ),
            (
                "@Module({\n  providers: [\n    A,\n  ],\n})",
                "@Module({\n  providers: [\n    A,\n    ShopService,\n  ],\n})",
            ),
            (
                "@Module({\n  imports: [B],\n})",
                "@Module({\n  providers: [ShopService],\n  imports: [B],\n})",
            ),
            ("@Module({})", "@Module({\n  providers: [ShopService],\n})"),
            ("@Module()", "@Module({\n  providers: [ShopService],\n})"),
        ] {
            let text = format!("{import}\n{before}\nexport class AppModule {{}}\n");
            let expected = format!("{import}{added}\n{after}\nexport class AppModule {{}}\n");
            let wired = wired(&text, &service()).unwrap();
            assert_eq!(wired, expected, "{before}");
            assert_eq!(with_a_part(&wired, "src/app.module.ts", &service()), None);
        }
        let other = "import { Module } from \"@nestjs/common\"\n@Module({})\nclass A {}";
        let wired = wired(other, &service()).unwrap();
        assert!(
            wired.contains("\nimport { ShopService } from \"./shop/shop.service\"\n"),
            "{wired}"
        );
        assert_eq!(with_a_part("class A {}", "a.module.ts", &service()), None);
    }

    /// LG-042: the way from a module to a file.
    #[test]
    fn l19_lg042_the_path_of_an_import() {
        assert_eq!(relative("src/app.module.ts", "src/shop/a"), "./shop/a");
        assert_eq!(relative("app.module.ts", "a"), "./a");
        assert_eq!(relative("src/shop/shop.module.ts", "src/lib/a"), "../lib/a");
    }

    /// LG-042: the nearest module above the new file, not the new one; of several the one of the directory or of the
    /// application.
    #[test]
    fn l19_lg042_the_module_above_a_file() {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let write = |path: &str| {
            let file = root.join(path);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, "").unwrap();
        };
        let above = |made: &[&str]| {
            let made: Vec<String> = made.iter().map(|path| (*path).to_owned()).collect();
            module_above(&service(), &made, root)
        };
        assert_eq!(above(&[]), None);
        write("src/app.module.ts");
        assert_eq!(above(&[]).as_deref(), Some("src/app.module.ts"));
        write("src/other.module.ts");
        assert_eq!(above(&[]).as_deref(), Some("src/app.module.ts"));
        write("src/shop/shop.module.ts");
        assert_eq!(above(&[]).as_deref(), Some("src/shop/shop.module.ts"));
        let made = above(&["src/shop/shop.module.ts"]);
        assert_eq!(made.as_deref(), Some("src/app.module.ts"));
        write("src/shop/one.module.ts");
        write("src/shop/two.module.ts");
        assert_eq!(
            above(&["src/shop/shop.module.ts"]),
            None,
            "nobody knows which"
        );
    }
}
