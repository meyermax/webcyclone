//! Generate, Implement Members and Override Methods in the window (N20, N51).

use std::sync::Arc;

use rune::{Key, Runtime};
use webcyclone_core::api::{
    languages::{Location, Target},
    text::Range,
};
use webcyclone_view_api::CHECKED;

use crate::{
    editor::{
        language::{
            sample::{Answers, SampleLanguage},
            tests::{answered, caret, press, put_caret, text, typed, window_of},
        },
        source::generate::choose::{AS_PARAMETERS, CARD, WITH_DOC, WRITE, row_key},
    },
    testing::{TestProject, click, element, press_keys, settle, wait_until},
    window::State,
};

const SHAPE: &str = "import { Size } from './size';
import type { Named } from './named';

export interface Shape<T> extends Named {
  readonly size: Size;
  area(scale: T, unit?: string): Promise<Size>;
  draw?(): void;
}
";

const BASE: &str = "import { Named } from './named';

export abstract class Base<T> extends Root implements Named {
  name = '';
  protected area(scale = 1, ...rest: T[]): Promise<T> { return load(); }
  stop(): void {}
  static make() {}
  private hidden() {}
  abstract go(at: T): void;
}

class Root {
  start(): string { return ''; }
}
";

struct Desk {
    _project: TestProject,
    rt: Runtime<State>,
    language: Arc<SampleLanguage>,
}

impl Desk {
    /// `src/a.ts` in front with the caret at `|`, its parents in the files beside it.
    fn new(settings: &str, marked: &str) -> Self {
        let project = TestProject::new()
            .file("src/shape.ts", SHAPE)
            .file(
                "src/named.ts",
                "export interface Named {\n  name: string;\n}\n",
            )
            .file("src/size.ts", "export interface Size {}\n")
            .file("src/base.ts", BASE)
            .settings(&format!("[editor]\nindent-size = 2\n{settings}\n"));
        let at = marked.find('|').expect("the caret");
        let text = marked.replacen('|', "", 1);
        let (project, mut rt, language) = window_of(project, &text, Answers::default());
        put_caret(&mut rt, at);
        Self {
            _project: project,
            rt,
            language,
        }
    }

    fn press(&mut self, keys: &str) {
        press_keys(&mut self.rt, keys);
        answered(&mut self.rt);
        settle(&mut self.rt, 2);
    }

    /// The text with the caret as `|`.
    fn marked(&self) -> String {
        let mut text = text(&self.rt);
        text.insert(caret(&self.rt), '|');
        text
    }

    fn is_open(&self) -> bool {
        self.rt.find(CARD).is_some()
    }

    fn title(&self) -> String {
        element(&self.rt, CARD).label.expect("a title").to_string()
    }

    fn is_on(&self, key: &str) -> bool {
        element(&self.rt, key).test_id.as_deref() == Some(CHECKED)
    }

    /// The members of the window with whether they are chosen.
    fn rows(&self) -> Vec<(String, bool)> {
        let keys = (0..).map(row_key);
        let keys = keys.take_while(|key| self.rt.find(key).is_some());
        let rows = keys.map(|key| {
            let label = element(&self.rt, &key).label.expect("its words");
            (label.to_string(), self.is_on(&key))
        });
        rows.collect()
    }

    /// The lines of the list at the caret.
    fn listed(&self) -> Vec<String> {
        let pick = self.rt.state.editor.language.tools.pick();
        let rows = pick.map(|pick| pick.rows.clone()).unwrap_or_default();
        rows.into_iter().map(|(row, _)| row).collect()
    }

    fn choose(&mut self, item: &str) {
        self.press("cmd-n");
        let listed = self.listed();
        let at = listed.iter().position(|row| row == item).expect(item);
        for _ in 0..at {
            press(&mut self.rt, Key::Down);
        }
        press(&mut self.rt, Key::Enter);
        answered(&mut self.rt);
        settle(&mut self.rt, 2);
    }

    fn note(&self) -> Option<&str> {
        self.rt.state.editor.language.tools.note()
    }
}

fn rows(rows: &[(&str, bool)]) -> Vec<(String, bool)> {
    let rows = rows.iter();
    rows.map(|(row, is_on)| ((*row).to_owned(), *is_on))
        .collect()
}

const CIRCLE: &str = "import { Shape } from './shape';

export class Circle implements Shape<number> {
  name = 'a';|
}
";

/// N20: what the interface and its parent ask for and the class has not, the optional ones not checked; the types come with
/// their imports, everything in one step of undo.
#[test]
fn n20_implement_members_writes_what_the_class_has_to_have() {
    let mut desk = Desk::new("", CIRCLE);
    let before = text(&desk.rt);
    desk.press("ctrl-i");
    assert_eq!(desk.title(), "Implement Members: Circle");
    let expected = rows(&[
        ("size: Size, Shape", true),
        (
            "area(scale: number, unit?: string): Promise<Size>, Shape",
            true,
        ),
        ("draw(): void, Shape", false),
    ]);
    assert_eq!(desk.rows(), expected);
    press(&mut desk.rt, Key::Enter);
    settle(&mut desk.rt, 2);
    assert!(!desk.is_open());
    let expected = "import { Shape } from './shape';
import { Size } from './size';

export class Circle implements Shape<number> {
  name = 'a';

  readonly size: Size;

  area(scale: number, unit?: string): Promise<Size> {
    |throw new Error('Method not implemented.');
  }
}
";
    assert_eq!(desk.marked(), expected);
    press_keys(&mut desk.rt, "cmd-z");
    assert_eq!(text(&desk.rt), before, "one step");
}

/// N20: the keys of the window: the arrows and the space bar, all of them at once; with JSDoc; Escape writes nothing.
#[test]
fn n20_the_window_is_worked_with_the_keys() {
    let mut desk = Desk::new("", CIRCLE);
    let before = desk.marked();
    desk.press("ctrl-i");
    let on = |desk: &Desk| -> Vec<bool> { desk.rows().iter().map(|(_, on)| *on).collect() };
    press(&mut desk.rt, Key::Text(" ".into()));
    press(&mut desk.rt, Key::Up);
    press(&mut desk.rt, Key::Text(" ".into()));
    settle(&mut desk.rt, 1);
    assert_eq!(on(&desk), [false, true, true]);
    press_keys(&mut desk.rt, "cmd-a");
    settle(&mut desk.rt, 1);
    assert_eq!(on(&desk), [true; 3]);
    press_keys(&mut desk.rt, "cmd-a");
    settle(&mut desk.rt, 1);
    assert_eq!(on(&desk), [false; 3]);
    press(&mut desk.rt, Key::Escape);
    settle(&mut desk.rt, 30);
    assert!(!desk.is_open());
    assert_eq!(desk.marked(), before);

    // Without a checked line the current one is meant.
    desk.press("ctrl-i");
    press_keys(&mut desk.rt, "cmd-a");
    press_keys(&mut desk.rt, "cmd-a");
    press(&mut desk.rt, Key::Down);
    press(&mut desk.rt, Key::Down);
    click(&mut desk.rt, WITH_DOC);
    settle(&mut desk.rt, 1);
    assert!(desk.is_on(WITH_DOC));
    click(&mut desk.rt, WRITE);
    settle(&mut desk.rt, 2);
    let method = "  /** @inheritDoc */\n  draw(): void {\n    |throw new Error('Method not implemented.');\n  }\n}\n";
    let expected = before.replace("|\n}\n", &format!("\n\n{method}"));
    assert_eq!(desk.marked(), expected);
}

const CHILD: &str = "import { Base } from './base';

class Child extends Base<number> {
  stop(): void {}
|
}
";

/// N20: the methods of the parents with a body that the class does not have, not the private and the static ones; the
/// chosen one calls the parent and has the word `override`, unless the settings say other.
#[test]
fn n20_override_methods_calls_the_parent() {
    let mut desk = Desk::new("", CHILD);
    desk.press("ctrl-o");
    assert_eq!(desk.title(), "Override Methods: Child");
    let expected = rows(&[
        (
            "area(scale = 1, ...rest: number[]): Promise<number>, Base",
            false,
        ),
        ("start(): string, Root", false),
    ]);
    assert_eq!(desk.rows(), expected);
    press(&mut desk.rt, Key::Enter);
    settle(&mut desk.rt, 2);
    let head = "area(scale = 1, ...rest: number[]): Promise<number> {";
    let method = format!(
        "\n  protected override {head}\n    |return super.area(scale, ...rest);\n  }}\n}}\n"
    );
    assert_eq!(desk.marked(), CHILD.replace("|\n}\n", &method));

    let plain = "generate-override-keyword = false\noverride-calls-parent = false\n";
    let mut desk = Desk::new(plain, CHILD);
    desk.press("ctrl-o");
    press(&mut desk.rt, Key::Enter);
    settle(&mut desk.rt, 2);
    let method = format!("\n  protected {head}\n  }}\n}}\n");
    let expected = CHILD.replace("|\n}\n", &method);
    assert_eq!(text(&desk.rt), expected);

    // What is abstract is implemented, not overridden; the other members of the class are there already.
    let mut desk = Desk::new("", CHILD);
    desk.press("ctrl-i");
    assert_eq!(desk.rows(), rows(&[("go(at: number): void, Base", true)]));
}

/// N20: the place of the declaration that the provider gives comes before the imports: the class may be of a package.
#[test]
fn n20_the_provider_says_where_the_parent_is() {
    let marked = CHILD.replace("'./base'", "'some-package'");
    let mut desk = Desk::new("", &marked);
    desk.press("ctrl-o");
    assert!(!desk.is_open());
    assert_eq!(
        desk.note(),
        Some("Override Methods: there is no method to override")
    );
    let name = BASE.find("Base").unwrap();
    let position = |at| crate::editor::text::position(BASE, at);
    let place = Location {
        path: "src/base.ts".into(),
        range: Range::new(position(name), position(name + 4)),
    };
    let places = vec![(Target::Declaration, vec![place])];
    desk.language.says(|answers| answers.places = places);
    desk.press("ctrl-o");
    assert_eq!(desk.rows().len(), 2);
}

/// N20: outside of a class the command says so; an answer about a text that is not there any more opens nothing.
#[test]
fn n20_without_a_class_nothing_opens() {
    let mut desk = Desk::new("", "let a;|\n\nclass A {}\n");
    for (keys, said) in [
        (
            "ctrl-i",
            "Implement Members: there is no class at the caret",
        ),
        ("ctrl-o", "Override Methods: there is no class at the caret"),
        ("cmd-n", "Generate: there is no class at the caret"),
    ] {
        desk.press(keys);
        assert_eq!(desk.note(), Some(said));
        assert!(!desk.is_open() && desk.listed().is_empty());
    }

    let mut desk = Desk::new("", CIRCLE);
    desk.language.hold();
    press_keys(&mut desk.rt, "ctrl-i");
    settle(&mut desk.rt, 2);
    typed(&mut desk.rt, "x");
    desk.language.release();
    answered(&mut desk.rt);
    settle(&mut desk.rt, 5);
    assert!(!desk.is_open());
}

const SHOP: &str = "class Shop {
  private readonly b: Bank;|
  open = false;
  name: string;

  go() {}
}
";

/// N51: the list has what can be written for the class; the constructor takes the fields without a value, in one step of
/// undo.
#[test]
fn n51_generate_writes_a_constructor() {
    let mut desk = Desk::new("", SHOP);
    let before = text(&desk.rt);
    desk.press("cmd-n");
    let of_fields = ["Constructor", "Getter", "Setter", "Getter and Setter"];
    assert_eq!(desk.listed(), of_fields);
    press(&mut desk.rt, Key::Enter);
    settle(&mut desk.rt, 2);
    assert_eq!(desk.title(), "Constructor: Shop");
    let expected = rows(&[("b: Bank", true), ("open", false), ("name: string", true)]);
    assert_eq!(desk.rows(), expected);
    assert!(!desk.is_on(AS_PARAMETERS));
    press(&mut desk.rt, Key::Enter);
    settle(&mut desk.rt, 2);
    let written = "  name: string;

  constructor(b: Bank, name: string) {
    this.b = b;
    this.name = name;
  |}
";
    let expected = before.replace("  name: string;\n", written);
    assert_eq!(desk.marked(), expected);
    press_keys(&mut desk.rt, "cmd-z");
    assert_eq!(text(&desk.rt), before, "one step");

    // A class with a constructor and with parents.
    let marked = CHILD.replace("  stop", "  constructor() { super(); }\n  stop");
    let mut desk = Desk::new("", &marked);
    desk.press("cmd-n");
    assert_eq!(desk.listed(), ["Implement Members…", "Override Methods…"]);
}

/// N51: in a class with a decorator the parameters of the constructor declare the fields, as the dependencies of Nest are
/// written; without fields the constructor is written at once.
#[test]
fn n51_the_parameters_declare_the_fields_of_a_decorated_class() {
    let decorated = format!("@Injectable()\n{SHOP}");
    let mut desk = Desk::new("", &decorated);
    desk.choose("Constructor");
    assert!(desk.is_on(AS_PARAMETERS));
    press(&mut desk.rt, Key::Down);
    press(&mut desk.rt, Key::Down);
    press(&mut desk.rt, Key::Text(" ".into()));
    press(&mut desk.rt, Key::Enter);
    settle(&mut desk.rt, 2);
    let expected = "@Injectable()
class Shop {
  open = false;
  name: string;

  constructor(private readonly b: Bank) {|}

  go() {}
}
";
    assert_eq!(desk.marked(), expected);

    let mut desk = Desk::new("", "class A {|}\n");
    desk.choose("Constructor");
    assert!(!desk.is_open());
    assert_eq!(desk.marked(), "class A {\n  constructor() {|}\n}\n");
}

/// N51: the accessors of a chosen field.
#[test]
fn n51_generate_writes_the_accessors() {
    let mut desk = Desk::new("", SHOP);
    let before = text(&desk.rt);
    desk.choose("Getter and Setter");
    assert_eq!(desk.title(), "Getter and Setter: Shop");
    let expected = rows(&[("open", false), ("name: string", false)]);
    assert_eq!(
        desk.rows(),
        expected,
        "a field that is only read has no setter"
    );
    click(&mut desk.rt, &row_key(1));
    click(&mut desk.rt, WRITE);
    wait_until(&mut desk.rt, "the accessors", |s| {
        s.editor.front().unwrap().edit.text.contains("set name")
    });
    let after = text(&desk.rt);
    assert!(after.contains("  private _name: string;\n"), "{after}");
    let accessors = "  get name(): string {
    return this._name;
  }

  set name(value: string) {
    this._name = value;
  }
";
    assert!(after.contains(accessors), "{after}");
    press_keys(&mut desk.rt, "cmd-z");
    assert_eq!(text(&desk.rt), before, "one step");
}
