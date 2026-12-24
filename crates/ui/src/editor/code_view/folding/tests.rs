//! The folding of a tab with the field of Rune: what it shows, where the carets go, what an edit does.

use super::{regions::regions, *};

/// The source of the tests of `main` (`crates/editor/tests/editing/folding.rs` there).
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

/// A tab without its window.
struct Folded {
    folding: Folding,
    field: TextEdit,
    text: String,
    version: u32,
}

impl Folded {
    fn new(text: &str, at_first: AtFirst) -> Self {
        let mut tab = Self {
            folding: Folding::default(),
            field: TextEdit::new(text),
            text: text.to_owned(),
            version: 1,
        };
        let now = document(&tab.text, tab.version);
        tab.folding.read(now, at_first, &mut tab.field);
        tab
    }

    fn at(mut self, place: &str) -> Self {
        self.field.set_caret(self.text.find(place).unwrap());
        self
    }

    /// Does a command where the caret is; the first lines of what is folded then, seen or not.
    fn run(&mut self, command: Command) -> Vec<usize> {
        let line = text::count_line_feeds(&self.text.as_bytes()[..self.field.focus]);
        let now = document(&self.text, self.version);
        self.folding.run(command, line, now, &mut self.field);
        self.folded()
    }

    fn folded(&self) -> Vec<usize> {
        assert_eq!(self.folding.folds.placeholders(), self.field.replacements());
        let all = self.folding.folds.all().into_iter();
        all.map(|region| region.first).collect()
    }

    /// What the field was told to do is a version of the text.
    fn follow(&mut self) {
        let Some(change) = text::change(&self.text, &self.field.text, (0, 0)) else {
            return;
        };
        self.text = self.field.text.clone();
        self.version += 1;
        self.folding.edited(&change, &self.text, &self.field);
    }

    /// The text as the person sees it.
    fn seen(&self) -> String {
        let mut seen = String::new();
        let mut at = 0;
        for (hidden, placeholder) in self.field.replacements() {
            seen += &self.field.text[at..hidden.start];
            seen += placeholder;
            at = hidden.end;
        }
        seen + &self.field.text[at..]
    }
}

fn document(text: &str, version: u32) -> Document<'_> {
    Document {
        language: "typescript",
        text,
        version,
        lines: text::count_line_feeds(text.as_bytes()) + 1,
    }
}

/// ED-4, E35: the commands do what they did in `main`: from the inside out, all, with what is inside.
#[test]
fn e35_ed4_the_commands_fold_as_in_main() {
    let mut tab = Folded::new(SOURCE, AtFirst::default()).at("y();");
    assert_eq!(tab.run(Command::Fold), [3]);
    assert_eq!(tab.run(Command::Fold), [2, 3]);
    assert_eq!(tab.run(Command::Unfold), [3], "the inner one stays folded");
    assert_eq!(tab.run(Command::FoldAll), [0, 2, 3, 7, 11, 12]);
    assert_eq!(tab.seen(), "function a() {...}\nclass C {...}\n");
    assert_eq!(tab.run(Command::UnfoldAll), [0; 0]);
    assert_eq!(tab.seen(), SOURCE);
    let mut tab = Folded::new(SOURCE, AtFirst::default()).at("function b");
    assert_eq!(tab.run(Command::FoldRecursively), [2, 3]);
    assert_eq!(tab.run(Command::UnfoldRecursively), [0; 0]);
}

/// E35: Toggle Folding folds the region that begins on the line of the caret and unfolds it, or else the one around it.
#[test]
fn e35_toggle_folding_goes_both_ways() {
    let mut tab = Folded::new(SOURCE, AtFirst::default()).at("function b");
    assert_eq!(tab.run(Command::Toggle), [2]);
    assert_eq!(tab.run(Command::Toggle), [0; 0]);
    let mut tab = Folded::new(SOURCE, AtFirst::default()).at("y();");
    assert_eq!(tab.run(Command::Toggle), [3]);
    assert_eq!(
        tab.run(Command::Toggle),
        [0; 0],
        "the caret is at its start"
    );
}

/// E35: the caret that a placeholder hides goes to its start, the other carets stay.
#[test]
fn e35_a_caret_does_not_stay_behind_a_placeholder() {
    let mut tab = Folded::new(SOURCE, AtFirst::default()).at("y();");
    tab.run(Command::Fold);
    let start = SOURCE.find("if (x) {").unwrap() + "if (x) ".len();
    assert_eq!((tab.field.anchor, tab.field.focus), (start, start));
    let mut tab = Folded::new(SOURCE, AtFirst::default());
    let (y, z) = (SOURCE.find("y()").unwrap(), SOURCE.find("z").unwrap());
    tab.field.set_carets(Caret::caret(z), [Caret::caret(y)]);
    let line_of_y = 4;
    let now = document(SOURCE, 1);
    assert!(
        tab.folding
            .run(Command::Fold, line_of_y, now, &mut tab.field)
    );
    assert_eq!(tab.field.carets(), [Caret::caret(z), Caret::caret(start)]);
}

/// E35: a caret and a selection of a program unfold what hides them, the regions around too, and nothing else.
#[test]
fn e35_a_jump_unfolds_its_place() {
    let folded = || {
        let mut tab = Folded::new(SOURCE, AtFirst::default());
        tab.run(Command::FoldAll);
        tab
    };
    let mut tab = folded();
    let at = SOURCE.find("y()").unwrap();
    tab.folding.reveal(at, at, &mut tab.field);
    tab.field.set_caret(at);
    assert_eq!(tab.field.focus, at);
    assert_eq!(tab.folded(), [7, 11, 12]);
    // The whole of a region, as a search or Extend Selection selects it.
    let mut tab = folded();
    let of_c = tab.folding.regions()[4].hidden.clone();
    tab.folding.reveal(of_c.end, of_c.start, &mut tab.field);
    assert_eq!(tab.folded(), [0, 2, 3, 7, 12]);
    // At an edge a caret is seen.
    let mut tab = folded();
    tab.folding.reveal(of_c.start, of_c.start, &mut tab.field);
    assert_eq!(tab.folded().len(), 6);
}

/// E35, ED-5: an edit of a program behind a placeholder changes its own range: without the unfolding the field would
/// replace the whole hidden text by it.
#[test]
fn e35_ed5_an_edit_behind_a_placeholder_keeps_the_hidden_text() {
    let mut tab = Folded::new(SOURCE, AtFirst::default());
    tab.run(Command::FoldAll);
    let name = SOURCE.find("y()").unwrap();
    let edits = [(name..name + 1, "renamed".to_owned())];
    reveal_edits(&mut tab.field, &edits);
    tab.field.set_selection(name, name + 1);
    tab.field.insert("renamed");
    assert_eq!(tab.field.text, SOURCE.replace("y()", "renamed()"));
    tab.follow();
    assert_eq!(tab.folded(), [11, 12], "the other class is folded still");
    // One beside a placeholder leaves it.
    let mut tab = Folded::new(SOURCE, AtFirst::default());
    tab.run(Command::FoldAll);
    reveal_edits(&mut tab.field, &[(0..8, "f".to_owned())]);
    assert_eq!(tab.folded().len(), 6);
}

/// E35: Backspace behind a placeholder and Delete before it take a character, not the hidden text.
#[test]
fn e35_backspace_beside_a_placeholder_unfolds_it() {
    let mut tab = Folded::new("a {\n  b();\n}\n", AtFirst::default());
    tab.run(Command::FoldAll);
    let end = tab.text.rfind('}').unwrap() + 1;
    tab.field.set_caret(end);
    assert!(
        !tab.folding.unfold_beside(&mut tab.field, true),
        "nothing after"
    );
    assert!(tab.folding.unfold_beside(&mut tab.field, false));
    assert_eq!(tab.folded(), [0; 0]);
    tab.run(Command::FoldAll);
    tab.field.set_caret(2);
    assert!(!tab.folding.unfold_beside(&mut tab.field, false));
    // A selection is what the person means to delete.
    tab.field.set_selection(2, end);
    assert!(!tab.folding.unfold_beside(&mut tab.field, false));
    tab.field.set_caret(2);
    assert!(tab.folding.unfold_beside(&mut tab.field, true));
}

/// E35, ED-81: what a person wants folded folds the first time a text is read, and only then.
#[test]
fn e35_ed81_what_is_folded_when_a_file_opens() {
    let text = "\
#!/usr/bin/env node
/*
 * License
 */
import a from 'a';
import b from 'b';
/**
 * Docs.
 */
function c() {
  if (d) {
  }
}
//#region Name
e();
//#endregion
";
    let none = AtFirst::default();
    let folded = |at_first| Folded::new(text, at_first).folded();
    assert_eq!(folded(none), [0; 0]);
    let imports = AtFirst {
        imports: true,
        ..none
    };
    let header = AtFirst {
        header: true,
        ..none
    };
    assert_eq!(folded(imports), [4]);
    assert_eq!(folded(header), [1]);
    assert_eq!(
        folded(AtFirst {
            documentation: true,
            ..none
        }),
        [6]
    );
    assert_eq!(
        folded(AtFirst {
            functions: true,
            ..none
        }),
        [9]
    );
    assert_eq!(
        folded(AtFirst {
            customs: true,
            ..none
        }),
        [13]
    );
    // A header may be a documentation; what stands right before a declaration is about it, and a comment alone in its
    // file is all there is to read.
    let comment = "/** One.\n * two\n */\n";
    for (after, expected) in [
        ("\na();\n", &[0][..]),
        ("import a from 'a';\n", &[0]),
        ("a();\n", &[]),
        ("", &[]),
        ("\n", &[]),
    ] {
        let first = Folded::new(&format!("{comment}{after}"), header);
        assert_eq!(first.folded(), expected, "{after:?}");
    }
    // Nobody has ended the comment yet.
    let open = Folded::new("/** One.\n\na();\n", header);
    assert!(open.folding.regions().is_empty());
    // The person unfolded them: another reading does not fold them again.
    let mut tab = Folded::new(text, imports);
    tab.run(Command::UnfoldAll);
    let now = document(&tab.text, tab.version);
    tab.folding.read(now, imports, &mut tab.field);
    assert_eq!(tab.folded(), [0; 0]);
}

/// E35: after an edit the text is read again: a fold whose region grew goes on over the whole of it, one whose region is
/// gone unfolds, what was read of an older version is of no use.
#[test]
fn e35_the_folds_go_on_with_the_text_that_is_read_again() {
    let text = "import a from 'a';\nimport b from 'b';\n\nc(() => {\n  d();\n});\n";
    let imports = AtFirst {
        imports: true,
        ..AtFirst::default()
    };
    let mut tab = Folded::new(text, imports);
    // An import is added right after the last one, as the completion does it.
    let after = tab.text.find("\n\n").unwrap();
    tab.field.set_caret(after);
    tab.field.insert("\nimport e from 'e';");
    let old = regions("typescript", &tab.text);
    tab.follow();
    let now = document(&tab.text, tab.version);
    assert!(tab.folding.is_behind(tab.version));
    let heard = tab.folding.heard(1, old, now, imports, &mut tab.field);
    assert!(!heard, "of the version before");
    tab.folding.read(now, imports, &mut tab.field);
    assert!(!tab.folding.is_behind(tab.version));
    assert_eq!(tab.seen(), "import ...\n\nc(() => {\n  d();\n});\n");
    // The bracket behind the placeholder goes, and the region with it.
    tab.run(Command::FoldAll);
    let arrow = tab.text.find("=>").unwrap();
    tab.field.set_selection(arrow, arrow + 2);
    tab.field.insert("/*");
    tab.follow();
    let now = document(&tab.text, tab.version);
    tab.folding.read(now, imports, &mut tab.field);
    assert_eq!(tab.folded(), [0]);
}

/// E35: the arrow of a line says whether its region is folded.
#[test]
fn e35_an_arrow_knows_its_region() {
    let mut tab = Folded::new(SOURCE, AtFirst::default()).at("function b");
    tab.run(Command::Toggle);
    let arrow = |line| {
        let arrow = tab.folding.arrow_of(line);
        arrow.map(|(region, folded)| (region.last, folded))
    };
    assert_eq!(arrow(0), Some((10, false)));
    assert_eq!(arrow(2), Some((6, true)));
    assert_eq!(arrow(1), None);
}

/// E35: a file opened at a place that would be folded shows it.
#[test]
fn e35_the_place_a_file_opens_at_is_seen() {
    let text = "import a from 'a';\nimport b from 'b';\n\nc();\n";
    let imports = AtFirst {
        imports: true,
        ..AtFirst::default()
    };
    let mut tab = Folded::new(text, AtFirst::default());
    tab.folding = Folding::default();
    tab.field.set_caret(text.find("b from").unwrap());
    tab.folding.read(document(text, 1), imports, &mut tab.field);
    assert_eq!(tab.folded(), [0; 0]);
    assert_eq!(tab.field.focus, text.find("b from").unwrap());
}

/// E35: Backspace unfolds beside each of several carets.
#[test]
fn e35_backspace_unfolds_beside_every_caret() {
    let mut tab = Folded::new("a {\n  b();\n}\nc {\n  d();\n}\n", AtFirst::default());
    tab.run(Command::FoldAll);
    let ends: Vec<_> = tab.text.match_indices('}').map(|(at, _)| at + 1).collect();
    let caret = |at: usize| Caret::caret(at);
    tab.field.set_carets(caret(ends[0]), [caret(ends[1])]);
    assert!(tab.folding.unfold_beside(&mut tab.field, false));
    assert_eq!(tab.folded(), [0; 0]);
}
