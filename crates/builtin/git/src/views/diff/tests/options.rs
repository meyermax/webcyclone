//! What a person chooses for the differences (G19, G48, docs/decisions/0198): what is ignored, how it is painted, the
//! lists of the bar.

use webcyclone_plugin_api::values::Value;
use webcyclone_view_api::MenuLine;

use super::*;
use crate::diff::{
    Highlighting, Ignore, Options,
    commands::{IGNORE_DIFFERENCES, SHOW_OPTIONS},
};

/// The person chose something: the settings of the plugin changed.
fn choose(
    source: &Arc<Fake>,
    rt: &mut Runtime<Stage>,
    view: &Rc<DiffView>,
    change: impl FnOnce(&mut Options),
) {
    change(&mut source.options.lock().unwrap());
    let readings = view.readings();
    source.changes.everything();
    read(rt, view, readings + 1);
}

/// GT-137: what is ignored is no difference: the bar counts the others, the lines are drawn as unchanged ones, the tab
/// says it when nothing is left. The next choice brings them back.
#[test]
fn g19_gt137_what_is_ignored_is_drawn_as_unchanged() {
    let source = Fake::new("if (a) {\nb();\n}\nc();\n", "if (a) {\n  b();\n\n}\nd();\n");
    let (mut rt, view, _) = open(&source, &DiffKey::working(PATH));
    assert_eq!(groups(&view), 2);
    choose(&source, &mut rt, &view, |options| {
        options.ignore = Ignore::BlankLines;
    });
    assert_eq!(groups(&view), 1);
    assert_eq!(
        label(&rt, "diff-differences").as_deref(),
        Some("1 difference")
    );
    let (old, new) = (code(&rt, "code-old"), code(&rt, "code-new"));
    assert_eq!(words(&old), ["if (a) {", "b();", "}", "c();"]);
    assert_eq!(words(&new), ["if (a) {", "  b();", "", "}", "d();"]);
    assert_eq!(
        old[1].0, new[1].0,
        "a line with other spaces is beside its pair"
    );
    assert_eq!(old[2].0, new[3].0, "after the blank line");
    assert!(found(&rt, &sign_key(1, false)).is_none(), "no sign");
    assert!(found(&rt, &sign_key(4, false)).is_some());
    source.set(Ok(sides("a( 1 )\n", "a(1)\n")));
    read(&mut rt, &view, 3);
    assert_eq!(
        label(&rt, "diff-message").as_deref(),
        Some("The only differences are the ones that are ignored now.")
    );
    choose(&source, &mut rt, &view, |options| {
        options.ignore = Ignore::Nothing;
    });
    assert!(found(&rt, "diff-message").is_none());
    assert_eq!(groups(&view), 1);
}

/// GT-137, GIT-2: the parts of one change of git go into the commit together: a flag is about all of them.
#[test]
fn g19_gt137_the_parts_of_a_change_have_one_flag() {
    let (source, commit) = a_tab_of_a_commit();
    source.set(Ok(sides("a\nb\nc\n", "A\n b\nC\n")));
    let (mut rt, view, _) = open(&source, &DiffKey::for_commit(PATH));
    assert_eq!(view.core.chosen_groups(), Some(vec![true]));
    choose(&source, &mut rt, &view, |options| {
        options.ignore = Ignore::Trim;
    });
    assert_eq!(view.core.chosen_groups(), Some(vec![true, true]));
    let keys = view.core.inner.borrow().keys.clone();
    assert_eq!(keys.len(), 1);
    click(&mut rt, &choose_key(1));
    assert_eq!(commit.group(PATH, keys[0]), Some(Resolved::Out));
    assert_eq!(view.core.chosen_groups(), Some(vec![false, false]));
    assert!(
        view.summary().ends_with("2/2 chosen 0"),
        "{}",
        view.summary()
    );
}

/// GT-138: the words, the letters or the lines only; without a highlighting a changed line has its sign and no ground.
#[test]
fn g48_gt138_how_a_changed_line_is_painted() {
    let source = Fake::new("total(1)\nx\n", "totals(1)\ny\n");
    let (mut rt, view, _) = open(&source, &DiffKey::working(PATH));
    let marks = |view: &DiffView| {
        let dress = view.core.inner.borrow().dress.clone();
        let words = dress.words(false, 0, 0).iter();
        words.map(|word| (word.start, word.end)).collect::<Vec<_>>()
    };
    let until_marked = |rt: &mut Runtime<Stage>, view: &Rc<DiffView>, wanted: &[(usize, usize)]| {
        let shown = view.clone();
        wait_until(rt, &format!("the marks {wanted:?}"), move |_| {
            marks(&shown) == wanted
        });
    };
    until_marked(&mut rt, &view, &[(0, 6)]);
    let has_ground = |rt: &Runtime<Stage>| element(rt, "line-0").fill != rune::Color::TRANSPARENT;
    assert!(has_ground(&rt));
    let paint = |rt: &mut Runtime<Stage>, how: Highlighting| {
        choose(&source, rt, &view, |options| options.highlighting = how);
    };
    paint(&mut rt, Highlighting::Characters);
    until_marked(&mut rt, &view, &[(5, 6)]);
    paint(&mut rt, Highlighting::Lines);
    until_marked(&mut rt, &view, &[]);
    assert_eq!(groups(&view), 1);
    assert!(has_ground(&rt));
    paint(&mut rt, Highlighting::Nothing);
    assert!(!has_ground(&rt));
    assert!(found(&rt, &sign_key(0, false)).is_some());
}

/// GT-138, Split Changes: a changed line beside a line that came are two differences, each with its arrow.
#[test]
fn g48_gt138_a_change_is_cut_into_its_lines() {
    let source = Fake::new("f(1)\ng(1)\n", "f(2)\ng(2)\n");
    source.options.lock().unwrap().highlighting = Highlighting::Split;
    let (mut rt, view, host) = open(&source, &DiffKey::working(PATH));
    assert_eq!(groups(&view), 2);
    click(&mut rt, &group_key(1));
    assert_eq!(host.take_ran(), [REVERT_DIFFERENCE]);
    run(&mut rt, REVERT_DIFFERENCE);
    wait_until(&mut rt, "the revert", |_| {
        !source.reverts.lock().unwrap().is_empty()
    });
    let reverts = source.reverts.lock().unwrap();
    assert_eq!(
        (reverts[0].2.lines.clone(), reverts[0].2.text.as_str()),
        (1..2, "g(1)\n")
    );
}

/// GT-139: how many lines stay around a change; the numbers of the lines are not there when nobody wants them; Next
/// Difference goes round in its file when the next file is not wanted.
#[test]
fn g48_gt139_the_lines_around_the_numbers_and_the_next_file() {
    let old = numbered(30);
    let new = old.replace("const line15 = 15;", "const line15 = 0;");
    let source = Fake::new(&old, &new);
    let key = DiffKey::working(PATH);
    let other = DiffKey::working("src/b.ts");
    source.with_files(&[(&key, old.as_str(), new.as_str()), (&other, "a\n", "b\n")]);
    let (mut rt, view, _) = open(&source, &key);
    assert_eq!(code(&rt, "code-new").len(), 7);
    let numbers = element(&rt, "diff-numbers").rect[2];
    choose(&source, &mut rt, &view, |options| {
        (options.context, options.numbers, options.next_file) = (1, false, false);
    });
    assert_eq!(code(&rt, "code-new").len(), 3);
    assert!(element(&rt, "diff-numbers").rect[2] < numbers);
    let shown = code(&rt, "numbers");
    assert!(!words(&shown).contains(&"15"), "{shown:?}");
    for _ in 0..3 {
        run(&mut rt, NEXT_DIFFERENCE);
    }
    assert!(found(&rt, "diff-hint").is_none());
    assert_eq!(key_of(&view), key);
}

/// GT-139, Soft Wraps: a line longer than its side goes on below itself, both sides stay beside each other, the numbers and
/// the signs are at its first row, and what is copied is the line.
#[test]
fn g48_gt139_a_long_line_is_seen_whole() {
    let long = format!("call({});", "argument, ".repeat(20));
    let source = Fake::new(&format!("{long}\nend\n"), "short\nend\n");
    source.options.lock().unwrap().wraps = true;
    let (mut rt, view, _) = open(&source, &DiffKey::working(PATH));
    settle(&mut rt, 3);
    let (old, new) = (code(&rt, "code-old"), code(&rt, "code-new"));
    assert!(old.len() > 3, "{old:?}");
    let parts: String = words(&old[..old.len() - 1]).concat();
    assert_eq!(parts, long);
    let end = |lines: &[(f32, String)]| lines.last().unwrap().clone();
    assert_eq!(
        end(&old),
        end(&new),
        "the lines after it are beside each other"
    );
    let numbers = code(&rt, "numbers");
    let of = |number: &str| numbers.iter().filter(|(_, text)| text == number).count();
    assert_eq!((of("1"), of("2")), (2, 2));
    assert_eq!(view.core.across_most.get(), 0., "nothing is to the right");
    let x = element(&rt, "diff-code-old").rect[0] + 1.;
    let end = old[old.len() - 1].0;
    rt.pointer_down(x, old[0].0 + 4.);
    settle(&mut rt, 1);
    rt.pointer_move(x, end + 4.);
    settle(&mut rt, 2);
    rt.pointer_up(x, end + 4.);
    settle(&mut rt, 2);
    let copied = copied(&mut rt);
    assert_eq!(copied.trim_end(), long);
}

/// GT-139: the spaces and the tabs have signs, over the code: the code is copied as it is.
#[test]
fn g48_gt139_the_whitespaces_are_seen() {
    let source = Fake::new("a b\n", "\tb c\n");
    let (mut rt, view, _) = open(&source, &DiffKey::working(PATH));
    assert!(found(&rt, &draw::blanks_key(0, false)).is_none());
    choose(&source, &mut rt, &view, |options| options.whitespace = true);
    let signs = element(&rt, &draw::blanks_key(0, false));
    assert_eq!(signs.text.as_deref(), Some("→    ·"));
    assert_eq!(
        element(&rt, &draw::blanks_key(0, true)).text.as_deref(),
        Some(" ·")
    );
    assert!(words(&code(&rt, "code-new")).contains(&"\tb c"));
}

/// GT-137, GT-139, UI-4: the buttons run the commands, and those open the lists under them: values of the settings of the
/// plugin, which the window marks and writes. The button says what is ignored now.
#[test]
fn g19_g48_the_lists_are_the_settings_of_the_plugin() {
    let source = Fake::new("a\n", "b\n");
    let (mut rt, view, host) = open(&source, &DiffKey::working(PATH));
    click(&mut rt, IGNORE_DIFFERENCES);
    click(&mut rt, SHOW_OPTIONS);
    assert_eq!(host.take_ran(), [IGNORE_DIFFERENCES, SHOW_OPTIONS]);
    run(&mut rt, IGNORE_DIFFERENCES);
    let choices = host.take_menu_lines();
    let values = choices.iter().map(|line| match line {
        MenuLine::Choice {
            setting,
            value: Value::Text(value),
            ..
        } if setting == "git.diff-ignore" => value.as_str(),
        line => panic!("{line:?}"),
    });
    assert_eq!(
        values.collect::<Vec<_>>(),
        [
            "nothing",
            "trim",
            "whitespace",
            "blank-lines",
            "formatting",
            "imports"
        ]
    );
    run(&mut rt, SHOW_OPTIONS);
    let lines = host.take_menu_lines();
    let names = lines.iter().map(|line| match line {
        MenuLine::Separator => "-".to_owned(),
        MenuLine::Submenu { name, lines, .. } => format!("{name} {}", lines.len()),
        MenuLine::Switch { setting, .. } => setting.clone(),
        MenuLine::Item { command, .. } => command.clone(),
        line => panic!("{line:?}"),
    });
    assert_eq!(
        names.collect::<Vec<_>>(),
        [
            "highlighting 5",
            "context 5",
            COLLAPSE_UNCHANGED,
            "-",
            "git.diff-soft-wraps",
            "git.diff-whitespace",
            "git.diff-line-numbers",
            "-",
            "git.diff-next-file-after-last"
        ]
    );
    let says = |rt: &Runtime<Stage>| label(rt, IGNORE_DIFFERENCES).unwrap_or_default();
    assert_eq!(says(&rt), "Ignore Differences…: Do Not Ignore");
    choose(&source, &mut rt, &view, |options| {
        options.ignore = Ignore::Formatting;
    });
    assert_eq!(says(&rt), "Ignore Differences…: Ignore Formatting");
}

/// GT-136: Edit opens the working file at the line of the current difference; a side that is a revision has nothing to
/// edit.
#[test]
fn g18_gt136_edit_is_of_the_working_file() {
    let source = Fake::new("a\nb\nc\nd\n", "a\nB\nc\nD\n");
    let key = DiffKey::working(PATH);
    let (mut rt, _, host) = open(&source, &key);
    click(&mut rt, EDIT);
    assert_eq!(host.take_ran(), [EDIT]);
    for command in [NEXT_DIFFERENCE, NEXT_DIFFERENCE, EDIT] {
        run(&mut rt, command);
    }
    wait_until(&mut rt, "the file", |_| {
        !source.edits.lock().unwrap().is_empty()
    });
    assert_eq!(*source.edits.lock().unwrap(), [(key, 3)]);

    let (mut rt, _, _) = open(&source, &DiffKey::in_commit("1234567", PATH, None));
    assert!(is_off(&rt, EDIT));
    run(&mut rt, EDIT);
    a_while(&mut rt);
    assert_eq!(source.edits.lock().unwrap().len(), 1);
}

/// GT-133, GT-131: Annotate puts a column beside each side; a press on a line shows its commit, its menu goes to the
/// difference that the commit made. The tabs that open next have the columns too.
#[test]
fn g47_gt133_both_sides_are_annotated() {
    use webcyclone_plugin_api::{
        text::{Position, Range},
        vcs::Annotation,
    };
    let one = |first: u32, end: u32, author: &str| Annotation {
        lines: Range::new(Position::new(first, 0), Position::new(end, 0)),
        revision: format!("of-{author}"),
        author: author.into(),
        time: 1_798_113_600,
        summary: "Why".into(),
    };
    let source = Fake::new("a\nb\nc\n", "a\nB\nc\n");
    *source.authors.lock().unwrap() = [vec![one(0, 2, "Anna"), one(2, 3, "Boris")], Vec::new()];
    let (mut rt, _, host) = open(&source, &DiffKey::working(PATH));
    let author = |rt: &Runtime<Stage>, row: usize, old: bool| {
        let shown = label(rt, &authors::author_key(row, old))?;
        Some(shown.split(' ').next_back()?.to_owned())
    };
    assert_eq!(author(&rt, 0, true), None);
    click(&mut rt, ANNOTATE);
    assert_eq!(host.take_ran(), [ANNOTATE]);
    run(&mut rt, ANNOTATE);
    wait_until(&mut rt, "the authors", |rt| author(rt, 0, true).is_some());
    let old = [0, 1, 2].map(|row| author(&rt, row, true));
    assert_eq!(
        old,
        ["Anna", "Anna", "Boris"].map(|name| Some(name.to_owned()))
    );
    let new = [0, 1, 2].map(|row| author(&rt, row, false));
    assert_eq!(new[1], None, "the line is not committed");
    assert_eq!(
        (new[0].as_deref(), new[2].as_deref()),
        (Some("Anna"), Some("Boris"))
    );
    click(&mut rt, &authors::author_key(2, true));
    crate::views::testing::right_click(&mut rt, &authors::author_key(0, false));
    let menu: Vec<String> = host
        .take_menu()
        .into_iter()
        .map(|(command, _)| command)
        .collect();
    assert_eq!(menu, [SHOW_ANNOTATED, ANNOTATE_PREVIOUS, ANNOTATE]);
    run(&mut rt, ANNOTATE_PREVIOUS);
    wait_until(&mut rt, "both", |_| source.asked.lock().unwrap().len() == 2);
    let mut asked = source.asked.lock().unwrap().clone();
    asked.sort();
    assert_eq!(asked, ["before of-Anna", "show of-Boris"]);

    let (mut rt, _, _) = open(&source, &DiffKey::working(PATH));
    wait_until(&mut rt, "the authors of the next tab", |rt| {
        author(rt, 0, true).is_some()
    });
    run(&mut rt, ANNOTATE);
    assert_eq!(author(&rt, 0, true), None);
}
