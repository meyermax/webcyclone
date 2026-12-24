//! Copy of a file or a directory under a new name (N50, NV-151, docs/decisions/0187): the dialog with the name and the
//! directory, and what is another one in the copy: the names of other files, and the class that has the name of the file.

use rust_i18n::t;
use webcyclone_core::api::{
    commands::Argument, documents::Documents as _, errors::ApiError, values::Value,
};

use super::{
    asked::{REFERENCES, join, run, why},
    candidates::CODE,
    code::Code,
    file_names::declared_in,
    form::{self, Field, Form, Look, Next, Tick},
    moving::{ANY_NAME, Services, Wanted},
    paths::{Move, directory, from_directory, last},
    plan::{self, Change, Plan},
};
use crate::editor::{
    Editor,
    files::{self, COPY_FILE, Found, TO},
    plugin::PATH,
    syntax::{Kind, Role, names::Declares},
};

/// Copy File To…: the dialog about the file or the directory `path`, or about the document in front.
pub const COPY_TO: &str = "editor.copy-to";
/// The argument of `editor.copy-file` that opens the copy.
pub const OPENS: &str = "open";

/// The check box that opens the copy.
pub const OPENS_ID: &str = "refactor-open-the-copy";

impl Services {
    /// Changes the names in a copy.
    pub async fn name_the_copy(&self, change: &Move) -> Result<(), ApiError> {
        let plan = self.copied(change).await?;
        let file_of = |name: &str| self.file_of(name);
        plan::apply(&self.documents, file_of, &plan, str::to_owned).await?;
        Ok(())
    }

    /// What changes in the copy that is there already: `change` says where it was copied from and to.
    async fn copied(&self, change: &Move) -> Result<Plan, ApiError> {
        let names: Vec<String> = match change.is_directory {
            true => {
                let candidates = self.candidates();
                let found = candidates.with(ANY_NAME, &CODE, Some(&change.from)).await?;
                found.into_iter().collect()
            }
            false => vec![change.from.clone()],
        };
        let wanted = Wanted {
            references: true,
            mentions: false,
        };
        let mut plan = Plan::default();
        for name in names {
            let copy = change.after(&name);
            let Ok(text) = self.documents.read(copy.clone()).await else {
                continue; // a file that is no text
            };
            // Many files wait for their turn: another task of the core comes in between.
            futures_lite::future::yield_now().await;
            let language = self.documents.language_of(copy.clone());
            let mut changes = self.changes_of(&name, &language, &text, change, wanted);
            if !change.is_directory {
                let (from, to) = (last(&change.from), last(&change.to));
                changes.extend(renamed_inside(&language, &text, from, to));
            }
            plan.add(copy, text.into(), changes);
        }
        Ok(plan)
    }
}

/// What the file declares with its own name has the new one: `CartService` of `cart.service.ts`.
fn renamed_inside(language: &str, text: &str, from: &str, to: &str) -> Vec<Change> {
    let Some(code) = Code::read(language, text.into()) else {
        return Vec::new();
    };
    let (syntax, names) = (&code.syntax, &code.names);
    let mut changes = Vec::new();
    for (of, declaration) in names.declarations() {
        let is_its_own =
            declaration.scope == syntax.root() && declaration.declares != Declares::Import;
        let old = code.of(declaration.name);
        let Some(new) = declared_in(from, to, old).filter(|_| is_its_own) else {
            continue;
        };
        if code.free_name(&new, syntax.root()) != new {
            continue;
        }
        changes.push(Change::code(syntax.range(declaration.name), new.clone()));
        changes.extend(names.usages(of).iter().map(|usage| {
            let is_short = syntax.role(*usage) == Role::Value
                && syntax.parent(*usage).map(|around| syntax.kind(around)) == Some(Kind::Shorthand);
            // The key of an object is not the name of the class.
            let said = match is_short {
                true => format!("{old}: {new}"),
                false => new.clone(),
            };
            Change::code(syntax.range(*usage), said)
        }));
    }
    changes
}

/// The dialog: a new name and the directory. It closes when the copy can be made there.
pub(super) fn ask(editor: &mut Editor, found: Found, to: Option<String>) {
    let to = to.unwrap_or_else(|| found.name.clone());
    let own = last(&found.name).to_owned();
    let words = match found.is_directory {
        true => t!("editor.refactor.copy.directory", name = own),
        false => t!("editor.refactor.copy.file", name = own),
    };
    let is_directory = found.is_directory;
    let from = found.name;
    let mut form = Form::new(
        t!("editor.refactor.copy.title").into_owned(),
        words.into_owned(),
        t!("editor.refactor.copy.title").into_owned(),
        move |editor, answer| {
            let [name, directory] = &answer.fields[..] else {
                return Ok(Next::Done);
            };
            if name.is_empty() {
                return Err(t!("editor.refactor.dialog.no_name").into_owned());
            }
            if matches!(name.as_str(), "." | "..") || name.contains(['/', '\\']) {
                return Err(t!("editor.refactor.dialog.not_a_name").into_owned());
            }
            let directory = from_directory("", directory.trim_start_matches('/'))
                .ok_or_else(|| t!("editor.refactor.dialog.outside").into_owned())?;
            let to = join(&directory, name);
            let opens = answer.ticks.first().copied().unwrap_or_default();
            let Some(link) = &editor.link else {
                return Ok(Next::Done);
            };
            let paths = link.paths.clone();
            let args = vec![
                Argument::new(PATH, from.as_str()),
                Argument::new(TO, to.as_str()),
                Argument::new(REFERENCES, Value::Boolean(true)),
                Argument::new(OPENS, Value::Boolean(opens)),
            ];
            let from = from.clone();
            Ok(Next::Look(Look {
                at: Box::new(move || match from == to {
                    true => Err(t!("editor.refactor.dialog.taken").into_owned()),
                    false => {
                        let looked = files::may_be_copied(&paths, &from, &to);
                        looked.map_err(|error| why(&error))
                    }
                }),
                then: Box::new(move |editor| run(editor, COPY_FILE, args)),
            }))
        },
    );
    let mut name = Field::new(t!("editor.refactor.symbol.name").into_owned(), last(&to));
    if !is_directory {
        // The name without its end: what is typed keeps the kind of the file.
        let end = last(&to).rfind('.').filter(|at| *at > 0);
        name.edit.set_selection(0, end.unwrap_or(last(&to).len()));
    }
    let place = Field::new(
        t!("editor.refactor.copy.directory_field").into_owned(),
        directory(&to),
    );
    form.fields = vec![name, place];
    if !is_directory {
        form.ticks.push(Tick {
            key: OPENS_ID.to_owned(),
            label: t!("editor.refactor.copy.open").into_owned(),
            is_on: true,
        });
    }
    form::open(editor, form);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn n50_nv151_the_class_has_the_name_of_the_copy() {
        let after = |text: &str, from: &str, to: &str| {
            let mut after = text.to_owned();
            let mut changes = renamed_inside("typescript", text, from, to);
            changes.sort_by_key(|change| change.range.start);
            for change in changes.iter().rev() {
                after.replace_range(change.range.clone(), &change.new);
            }
            after
        };
        assert_eq!(
            after(
                "export class CartService {\n  a = CartService.b;\n}\nexport default { CartService };\n",
                "cart.service.ts",
                "wish-list.service.ts"
            ),
            "export class WishListService {\n  a = WishListService.b;\n}\nexport default { CartService: WishListService };\n"
        );
        assert_eq!(
            after("export const useCart = 1;\n", "useCart.ts", "useWish.ts"),
            "export const useWish = 1;\n"
        );
        for (text, from, to) in [
            // Another name than the one of the file, one that is taken, and one that is no name.
            ("class Cart {}\n", "store.ts", "wish.ts"),
            ("class Cart {}\nclass Wish {}\n", "cart.ts", "wish.ts"),
            ("class Cart {}\n", "cart.ts", "2.ts"),
        ] {
            assert_eq!(after(text, from, to), text);
        }
    }
}
