//! Alt+Enter on a name that nothing declares, in the window (N15).

use std::sync::Arc;

use rune::{Key, Runtime};
use webcyclone_core::api::{
    languages::{CodeAction, CodeActionKind, HoverText, Location, Target},
    text::Range,
};

use super::{error, place, publish};
use crate::{
    editor::language::{
        sample::{Answers, SampleLanguage},
        tests::{answered, press, put_caret, text, typed, window_of},
    },
    testing::{TestProject, press_keys, settle, wait_until},
    window::State,
};

const BANK: &str = "export class Bank {
    name = '';

    open(): void {}
}
";

struct Desk {
    project: TestProject,
    rt: Runtime<State>,
    language: Arc<SampleLanguage>,
}

impl Desk {
    /// `src/a.ts` in front; the provider does not know the last `name` in it, by this message, and the caret is in it.
    fn new(source: &str, name: &str, code: &str) -> Self {
        let project = TestProject::new()
            .file("src/bank.ts", BANK)
            .settings("[editor]\nindent-size = 2\nimport-hints = false\n");
        let (project, mut rt, language) = window_of(project, source, Answers::default());
        let nth = source.matches(name).count() - 1;
        let unknown = place(&rt, name, nth);
        put_caret(&mut rt, source.rfind(name).unwrap() + 1);
        publish(&mut rt, vec![error(unknown, code)]);
        Self {
            project,
            rt,
            language,
        }
    }

    /// Without the comments that silence the message, which are behind everything else (N14).
    fn list(&mut self) -> Vec<String> {
        press_keys(&mut self.rt, "alt-enter");
        answered(&mut self.rt);
        settle(&mut self.rt, 1);
        let pick = self.rt.state.editor.language.tools.pick();
        let rows = pick.map(|pick| pick.rows.clone()).unwrap_or_default();
        let rows = rows.into_iter().map(|(row, _)| row);
        rows.filter(|row| !row.starts_with("Suppress ")).collect()
    }

    fn choose(&mut self, item: &str) {
        let list = self.list();
        let at = list.iter().position(|row| row == item).expect(item);
        for _ in 0..at {
            press(&mut self.rt, Key::Down);
        }
        press(&mut self.rt, Key::Enter);
        answered(&mut self.rt);
        settle(&mut self.rt, 2);
    }

    /// The text with the selection in `«»`.
    fn marked(&self) -> String {
        let edit = &self.rt.state.editor.front().unwrap().edit;
        let (start, end) = (edit.anchor.min(edit.focus), edit.anchor.max(edit.focus));
        let mut text = text(&self.rt);
        text.insert(end, '»');
        text.insert(start, '«');
        text
    }

    fn hovers(&self, words: &str) {
        let contents = format!("```typescript\n{words}\n```");
        let hover = HoverText {
            contents,
            range: None,
        };
        self.language.says(|answers| answers.hover = Some(hover));
    }

    /// The expression before the dot has the type `Bank`.
    fn has_a_bank(&self, target: Target) {
        let name = BANK.find("Bank").unwrap();
        let position = |at| crate::editor::text::position(BANK, at);
        let location = Location {
            path: "src/bank.ts".into(),
            range: Range::new(position(name), position(name + 4)),
        };
        let places = vec![(target, vec![location])];
        self.language.says(|answers| answers.places = places);
    }
}

/// N15: what can be made of the name is behind the fixes of the provider; a function has the types of its arguments, the
/// ones the text does not say from the provider; one step of undo.
#[test]
fn n15_a_function_is_made_of_its_call() {
    let source = "function go(user: User): boolean {\n  return check(user, 'a');\n}\n";
    let mut desk = Desk::new(source, "check", "2304");
    let fix = CodeAction {
        title: "Change spelling".into(),
        kind: CodeActionKind::QuickFix,
        preferred: false,
        data: "spelling".into(),
    };
    desk.language.says(|answers| answers.actions = vec![fix]);
    desk.hovers("(parameter) user: User");
    assert_eq!(desk.list(), ["Change spelling", "Create function 'check'"]);
    press(&mut desk.rt, Key::Escape);
    desk.choose("Create function 'check'");
    let function = "\nfunction check(user: User, value: string): boolean {
  «»throw new Error('Function not implemented.');
}
";
    assert_eq!(desk.marked(), format!("{source}{function}"));
    press_keys(&mut desk.rt, "cmd-z");
    assert_eq!(text(&desk.rt), source, "one step");
}

/// N15: a value: a variable before its statement, a parameter of the function, each with the word to type over selected.
#[test]
fn n15_a_variable_and_a_parameter_are_made_of_a_value() {
    let source = "function go() {\n  a(size);\n}\n";
    let mut desk = Desk::new(source, "size", "2304");
    let expected = [
        "Create variable 'size'",
        "Create function 'size'",
        "Create parameter 'size'",
    ];
    assert_eq!(desk.list(), expected);
    press(&mut desk.rt, Key::Enter);
    answered(&mut desk.rt);
    settle(&mut desk.rt, 2);
    let variable = "  const size = «undefined»;\n  a(size);";
    assert_eq!(desk.marked(), source.replace("  a(size);", variable));

    let mut desk = Desk::new(source, "size", "2304");
    desk.choose("Create parameter 'size'");
    let expected = source.replace("go()", "go(size: «unknown»)");
    assert_eq!(desk.marked(), expected);
    typed(&mut desk.rt, "Size");
    assert_eq!(text(&desk.rt), source.replace("go()", "go(size: Size)"));
}

/// N15: a class of `new`, an interface of a type.
#[test]
fn n15_a_class_and_an_interface_are_made() {
    let mut desk = Desk::new("const a = new Shop(1);\n", "Shop", "2304");
    assert_eq!(desk.list(), ["Create class 'Shop'"]);
    press(&mut desk.rt, Key::Enter);
    answered(&mut desk.rt);
    settle(&mut desk.rt, 2);
    let class = "class Shop {«»\n  constructor(value: number) {}\n}\n\nconst a = new Shop(1);\n";
    assert_eq!(desk.marked(), class);

    let mut desk = Desk::new("let a: Shop;\n", "Shop", "2304");
    let expected = ["Create interface 'Shop'", "Create class 'Shop'"];
    assert_eq!(desk.list(), expected);
}

/// N15: a method and a field of the class itself, private.
#[test]
fn n15_the_members_of_the_class_are_made() {
    let source = "class Shop {\n  a = 1;\n\n  async go() {\n    await this.load(1);\n  }\n}\n";
    let mut desk = Desk::new(source, "load", "2339");
    desk.choose("Create method 'load' in 'Shop'");
    let method = "  }

  private async load(value: number): Promise<void> {
    «»throw new Error('Method not implemented.');
  }
}
";
    assert_eq!(desk.marked(), source.replace("  }\n}\n", method));

    let source = "class Shop {\n  a = 1;\n\n  go() {\n    this.name = 'a';\n  }\n}\n";
    let mut desk = Desk::new(source, "name", "2339");
    desk.choose("Create field 'name' in 'Shop'");
    let expected = source.replace("a = 1;", "a = 1;\n  private name: «string»;");
    assert_eq!(desk.marked(), expected);
}

/// N15: a member of another class goes into its file with its import, in the way that file is written, and the file is
/// shown; a class that is named itself gets a static one.
#[test]
fn n15_a_member_goes_into_the_file_of_its_class() {
    let source = "import { User } from './user';\n\nfunction go(bank: Bank, user: User) {\n  bank.pay(user);\n}\n";
    let mut desk = Desk::new(source, "pay", "2339");
    let expected: [&str; 0] = [];
    assert_eq!(desk.list(), expected, "nobody knows the class");
    desk.has_a_bank(Target::TypeDefinition);
    desk.hovers("(parameter) user: User");
    desk.choose("Create method 'pay' in 'Bank'");
    wait_until(&mut desk.rt, "the file of the class", |s| {
        s.editor
            .front()
            .is_some_and(|tab| tab.name == "src/bank.ts")
    });
    settle(&mut desk.rt, 2);
    let method = "    open(): void {}

    pay(user: User): void {
        «»throw new Error('Method not implemented.');
    }
";
    let expected = BANK.replace("    open(): void {}\n", method);
    let expected = format!("import {{ User }} from './user';\n\n{expected}");
    assert_eq!(desk.marked(), expected);
    let on_disk = desk.project.root().join("src/bank.ts");
    let on_disk = std::fs::read_to_string(on_disk).unwrap();
    assert_eq!(on_disk, expected.replace(['«', '»'], ""));

    let mut desk = Desk::new("Bank.pay();\n", "pay", "2339");
    desk.has_a_bank(Target::Declaration);
    desk.choose("Create method 'pay' in 'Bank'");
    wait_until(&mut desk.rt, "the file of the class", |s| {
        s.editor
            .front()
            .is_some_and(|tab| tab.name == "src/bank.ts")
    });
    assert!(text(&desk.rt).contains("    static pay(): void {"));
}

/// N15: a known name, a message about something else and a decorator offer nothing; what is made of a text that is another
/// one by now is not written.
#[test]
fn n15_nothing_is_offered_where_nothing_can_be_made() {
    for (source, code) in [("a(size);\n", "2345"), ("@size() class A {}\n", "2304")] {
        let mut desk = Desk::new(source, "size", code);
        let expected: [&str; 0] = [];
        assert_eq!(desk.list(), expected, "{source}");
    }

    let mut desk = Desk::new("go(size);\n", "go", "2304");
    assert_eq!(desk.list(), ["Create function 'go'"]);
    desk.language.hold();
    press(&mut desk.rt, Key::Enter);
    settle(&mut desk.rt, 2);
    typed(&mut desk.rt, "x");
    desk.language.release();
    answered(&mut desk.rt);
    settle(&mut desk.rt, 5);
    assert_eq!(text(&desk.rt), "gxo(size);\n");
}
