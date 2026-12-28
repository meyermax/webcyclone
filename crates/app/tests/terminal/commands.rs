//! The commands of the shell in the output of a terminal and the list at its cursor (U29, UI-150, UI-151,
//! docs/decisions/0190). The shells are played, and say what the scripts of the terminal make a shell say; the last two
//! tests run zsh and bash with the scripts in a home of their own.

use std::path::Path;

use webcyclone_builtin_terminal::{
    COMPLETE, COPY_COMMAND, COPY_OUTPUT, FOLD_OUTPUT, NEXT_COMMAND, PREVIOUS_COMMAND,
    SELECT_OUTPUT, integration,
    views::{COMPLETIONS, border_key, completion_key},
};

use webcyclone_view_api::MenuLine;

use super::*;

/// The key that asks the shell for the completions.
const ASK: &str = "\x1b[7747~";

/// The scripts in a folder of the test: the shells of the terminal start with them.
fn with_scripts() -> tempfile::TempDir {
    let folder = tempfile::tempdir().unwrap();
    for (name, script) in integration::FILES {
        let file = folder.path().join(name);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, script).unwrap();
    }
    let path = folder.path().to_owned();
    integration::keep_with(move || Some(path.clone()));
    folder
}

/// The project lives as long as its terminal: the settings are the default ones once its folder is gone.
fn with_settings(settings: &str) -> TestProject {
    project().settings(&format!(
        "[terminal]\nshell-path = \"/bin/zsh\"\n{settings}"
    ))
}

/// The token of the marks of the shell.
fn token() -> String {
    let (command, _) = played().running().pop().unwrap();
    let mut variables = command.environment.into_iter();
    let token = variables.find(|it| it.name == "WEBCYCLONE_SHELL");
    token.and_then(|it| it.value).expect("the token")
}

/// A prompt of the shell, which reads a line from now on.
fn prompt() -> String {
    let token = token();
    format!("\x1b]133;A\x07\x1b]133;P\x07$ \x1b]133;B\x07\x1b]7747;{token};B\x07")
}

fn runs(command: &str, output: &str) -> String {
    format!(
        "{command}\r\n\x1b]133;C;cmdline_url={command}\x07{output}{}",
        prompt()
    )
}

/// A terminal after two commands: the first screen has all of it.
fn opened(project: &TestProject) -> Runtime<Host> {
    let mut rt = open(project);
    played().say("\r");
    played().say(&prompt());
    played().say(&runs("seq 3", "1\r\n2\r\n3\r\n"));
    played().say(&runs("pwd", "/work\r\n"));
    wait_for_screen(&mut rt, "$ seq 3\n1\n2\n3\n$ pwd\n/work\n$");
    focus(&mut rt);
    rt
}

fn borders(rt: &Runtime<Host>) -> Vec<usize> {
    let rows = 0..30;
    rows.filter(|&row| rt.find(&border_key(row)).is_some())
        .collect()
}

/// Runs a command as Find Action does, and waits until the view did it.
fn run(rt: &mut Runtime<Host>, command: &str) {
    let before = rt.state.commands;
    rt.state.execute(command, Vec::new());
    wait(rt, command, |rt| rt.state.commands > before);
}

fn copied(rt: &mut Runtime<Host>, command: &str) -> String {
    rt.state.clipboard = None;
    run(rt, command);
    wait(rt, "the copy", |rt| rt.state.clipboard.is_some());
    rt.state.clipboard.clone().unwrap()
}

fn press_right(rt: &mut Runtime<Host>, line: usize) -> Vec<String> {
    let (x, y) = cell(rt, line, 1);
    rt.button_down(x, y, rune::PointerButton::Secondary);
    rt.button_up(x, y, rune::PointerButton::Secondary);
    rt.frame(1. / 60.);
    let lines = rt.state.menu().into_iter();
    let commands = lines.filter_map(|line| match line {
        MenuLine::Item { command, .. } => Some(command),
        _ => None,
    });
    commands.collect()
}

/// The rows of the list, `*` before the chosen one; `None`: there is no list.
fn list(rt: &Runtime<Host>) -> Option<Vec<String>> {
    rt.find(COMPLETIONS)?;
    let row = |at| {
        let row = element(rt, &completion_key(at))?;
        let name = row.get("name").and_then(Value::as_str)?.to_owned();
        let states = row.get("states").and_then(Value::as_array);
        let is_chosen =
            states.is_some_and(|states| states.iter().any(|it| it.as_str() == Some("selected")));
        Some(if is_chosen { format!("*{name}") } else { name })
    };
    Some((0..30).filter_map(row).collect())
}

fn answer(line: &str, word: &str, matches: &str) {
    played().say(&format!(
        "\x1b]7747;{};C;{line};{word};{matches}\x07",
        token()
    ));
}

fn wait_for_list(rt: &mut Runtime<Host>, expected: Option<&[&str]>) {
    let expected: Option<Vec<String>> =
        expected.map(|rows| rows.iter().map(|&row| row.to_owned()).collect());
    wait(rt, &format!("the list {expected:?}"), |rt| {
        list(rt) == expected
    });
}

/// The key of the list on this system.
fn ask(rt: &mut Runtime<Host>) {
    let before = rt.state.keys_to_the_window.len();
    press(
        rt,
        if MACOS {
            "ctrl-shift-space"
        } else {
            "ctrl-space"
        },
    );
    assert_eq!(
        rt.state.keys_to_the_window.len(),
        before + 1,
        "the keymap has it"
    );
    run(rt, COMPLETE);
}

/// U29, UI-151: a line is over every command but the first one of all; without the setting there is no line and no script.
#[test]
fn u29_ui151_a_line_between_the_commands() {
    let _scripts = with_scripts();
    let project = with_settings("");
    let mut rt = opened(&project);
    assert_eq!(borders(&rt), [4, 6]);
    let [x, y, width, height] = rect(&rt, &border_key(4));
    let [_, top, _, _] = rect(&rt, GRID);
    let [left, _, room, _] = rect(&rt, SCREEN);
    assert_eq!((x, height), (left, 1.));
    assert!((y - top - 4. * cell_size(&rt).1).abs() < 0.6, "{y}");
    assert!((width - room).abs() < 1., "{width} of {room}");
    // The lines go with the output.
    played().say(&runs("seq 40", &"x\r\n".repeat(40)));
    wait(&mut rt, "the last command", |rt| borders(rt).len() == 1);
}

/// U29: without the setting a shell has no script, and what it marks itself is not heard.
#[test]
fn u29_without_the_setting_nothing_is_marked() {
    let _scripts = with_scripts();
    let project = with_settings("shell-integration = false\n");
    let mut rt = open(&project);
    let (command, _) = played().running().pop().unwrap();
    assert!(command.environment.is_empty(), "{command:?}");
    played().say("\r\x1b]133;A\x07$ ls\r\n\x1b]133;C\x07file\r\n\x1b]133;A\x07$ pwd");
    wait_for_screen(&mut rt, "$ pwd");
    assert_eq!(borders(&rt), [0; 0]);
    assert!(!press_right(&mut rt, 1).contains(&COPY_OUTPUT.to_owned()));
}

/// U29, UI-151: the menu is about the command under the pointer; without a pointer the commands are about the last one.
#[test]
fn u29_ui151_the_output_is_copied_and_selected() {
    let _scripts = with_scripts();
    let project = with_settings("");
    let mut rt = opened(&project);
    let menu = press_right(&mut rt, 2);
    let of_the_command = [COPY_COMMAND, COPY_OUTPUT, SELECT_OUTPUT, FOLD_OUTPUT];
    // After the items of the screen, the last of which pause the output and scroll to its end (R6).
    assert_eq!(menu[6..10], of_the_command);
    assert_eq!(copied(&mut rt, COPY_OUTPUT), "1\n2\n3");
    // The next one is not of the menu any more.
    assert_eq!(copied(&mut rt, COPY_OUTPUT), "/work");
    press_right(&mut rt, 0);
    assert_eq!(copied(&mut rt, COPY_COMMAND), "seq 3");
    assert_eq!(copied(&mut rt, COPY_COMMAND), "pwd");
    press_right(&mut rt, 0);
    press(&mut rt, "x");
    assert_eq!(
        copied(&mut rt, COPY_COMMAND),
        "pwd",
        "a key ends what the menu was about"
    );

    press_right(&mut rt, 1);
    run(&mut rt, SELECT_OUTPUT);
    assert_eq!(copied(&mut rt, "terminal.copy"), "1\n2\n3\n");
    // What is selected says which command is meant.
    assert_eq!(copied(&mut rt, COPY_COMMAND), "seq 3");
}

/// U29, UI-151: an output is one line until a click on it, the search or the command itself puts it back.
#[test]
fn u29_ui151_the_output_is_folded() {
    let _scripts = with_scripts();
    let project = with_settings("");
    let mut rt = opened(&project);
    let (whole, folded) = (screen(&rt), "$ seq 3\n⋯ 3 lines\n$ pwd\n/work\n$");
    let is = |rt: &mut Runtime<Host>, expected: &str| {
        wait(rt, expected, |rt| screen(rt) == expected);
    };
    for _ in 0..2 {
        press_right(&mut rt, 2);
        run(&mut rt, FOLD_OUTPUT);
        is(&mut rt, folded);
        assert_eq!(borders(&rt), [2, 4]);
        let (x, y) = cell(&rt, 1, 3);
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        is(&mut rt, &whole);
    }
    press_right(&mut rt, 2);
    run(&mut rt, FOLD_OUTPUT);
    is(&mut rt, folded);
    press_right(&mut rt, 1);
    assert_eq!(copied(&mut rt, COPY_OUTPUT), "1\n2\n3");
    run(&mut rt, webcyclone_builtin_terminal::FIND);
    is(&mut rt, &whole);
}

/// U29, UI-151: the keys that go from command to command.
#[test]
fn u29_ui151_from_command_to_command() {
    let _scripts = with_scripts();
    let project = with_settings("");
    let mut rt = opened(&project);
    played().say(&runs("seq 40", &"x\r\n".repeat(40)));
    wait(&mut rt, "the last command", |rt| borders(rt).len() == 1);
    for (command, first) in [
        (PREVIOUS_COMMAND, "$ seq 40"),
        (PREVIOUS_COMMAND, "$ pwd"),
        (PREVIOUS_COMMAND, "$ seq 3"),
        (NEXT_COMMAND, "$ pwd"),
        (NEXT_COMMAND, "$ seq 40"),
        (NEXT_COMMAND, "x"),
    ] {
        run(&mut rt, command);
        wait(&mut rt, first, |rt| {
            screen(rt).lines().next() == Some(first)
        });
    }
}

/// U29, UI-150: the list at the cursor: the shell is asked, the arrows choose, Enter and Tab type the rest of the word.
#[test]
fn u29_ui150_the_shell_completes() {
    let _scripts = with_scripts();
    let project = with_settings("");
    let mut rt = opened(&project);
    type_text(&mut rt, "co");
    wait_for_screen(&mut rt, "$ co");
    assert!(!played().typed().contains(ASK), "nobody asked yet");
    ask(&mut rt);
    wait_for_typed(&mut rt, &format!("co{ASK}"));
    assert_eq!(list(&rt), None, "no answer yet");
    answer("co", "co", "w,commit,record changes;c,cot,;h,co -f x,");
    let rows = [
        "*commit, record changes",
        "cot, command",
        "co -f x, history",
    ];
    wait_for_list(&mut rt, Some(&rows));
    // It stands under the word, and the screen has the keys.
    let (x, y) = cell(&rt, 6, 2);
    let [left, top, _, _] = rect(&rt, COMPLETIONS);
    assert!((left - (x - cell_size(&rt).0 / 2.)).abs() < 1., "{left}");
    assert!(top > y, "{top}");

    let chosen = |rt: &Runtime<Host>| {
        let rows = list(rt).unwrap_or_default();
        rows.iter().position(|row| row.starts_with('*'))
    };
    let mut seen = Vec::new();
    for key in ["down", "down", "down", "up", "up"] {
        press(&mut rt, key);
        seen.push(chosen(&rt).unwrap());
    }
    assert_eq!(seen, [1, 2, 0, 2, 1]);
    press(&mut rt, "enter");
    wait_for_typed(&mut rt, "t ");
    wait_for_list(&mut rt, None);
    assert_eq!(played().typed().matches(ASK).count(), 1);

    // Escape closes the list and is not the shell's; without a list it is.
    ask(&mut rt);
    answer("cot ", "", "f,a.rs,");
    wait_for_list(&mut rt, Some(&["*a.rs, file"]));
    press(&mut rt, "escape");
    wait_for_list(&mut rt, None);
    assert!(played().typed().ends_with(ASK));
    press(&mut rt, "escape");
    wait_for_typed(&mut rt, "\x1b");

    // What is in a directory follows it.
    ask(&mut rt);
    answer("cot s", "s", "d,src/,");
    wait_for_list(&mut rt, Some(&["*src/, directory"]));
    press(&mut rt, "tab");
    wait_for_typed(&mut rt, &format!("rc/{ASK}"));
    answer("cot src/", "src/", "f,src/a.rs,");
    wait_for_list(&mut rt, Some(&["*src/a.rs, file"]));
    click(&mut rt, &completion_key(0));
    wait_for_typed(&mut rt, "a.rs ");
    wait_for_list(&mut rt, None);

    // Nothing to choose.
    ask(&mut rt);
    answer("x", "x", "");
    wait(&mut rt, "it says so", |rt| rt.find(COMPLETIONS).is_some());
    assert_eq!(list(&rt), Some(Vec::new()));
    press(&mut rt, "escape");
    wait_for_list(&mut rt, None);
}

/// U29: the keys go on to the shell while the list is open, and the shell is asked again: what is typed for a match is
/// for the line of the last answer.
#[test]
fn u29_the_list_follows_what_is_typed() {
    let _scripts = with_scripts();
    let project = with_settings("");
    let mut rt = opened(&project);
    type_text(&mut rt, "c");
    ask(&mut rt);
    answer("c", "c", "w,cat,;w,cot,");
    wait_for_list(&mut rt, Some(&["*cat, argument", "cot, argument"]));
    press(&mut rt, "down");
    type_text(&mut rt, "o");
    wait_for_typed(&mut rt, &format!("o{ASK}"));
    // Enter waits for the answer: the shell has another word now.
    press(&mut rt, "enter");
    assert!(played().typed().ends_with(ASK));
    answer("co", "co", "w,cot,");
    wait_for_typed(&mut rt, "t ");
    wait_for_list(&mut rt, None);

    // The match is gone.
    ask(&mut rt);
    answer("c", "c", "w,cat,");
    wait_for_list(&mut rt, Some(&["*cat, argument"]));
    type_text(&mut rt, "o");
    press(&mut rt, "enter");
    wait_for_typed(&mut rt, &format!("o{ASK}"));
    answer("co", "co", "w,cot,");
    wait_for_list(&mut rt, None);
    assert!(played().typed().ends_with(ASK), "nothing was typed");

    // Two letters before the answer are one more question.
    ask(&mut rt);
    type_text(&mut rt, "ab");
    answer("co", "co", "w,cot,");
    wait_for_typed(&mut rt, &format!("{ASK}ab{ASK}"));
    answer("coab", "coab", "w,coabc,");
    wait_for_list(&mut rt, Some(&["*coabc, argument"]));
    type_text(&mut rt, "z");
    answer("coabz", "coabz", "");
    wait_for_list(&mut rt, None);
}

/// U29: the list is of the line that a person writes: another tab in front takes it away, and so does the focus that goes to
/// the field of the search.
#[test]
fn u29_the_list_goes_with_its_line() {
    let _scripts = with_scripts();
    let project = with_settings("");
    let mut rt = opened(&project);
    let opens = |rt: &mut Runtime<Host>| {
        ask(rt);
        answer("c", "c", "w,cat,;w,cot,");
        wait_for_list(rt, Some(&["*cat, argument", "cot, argument"]));
    };
    type_text(&mut rt, "c");
    opens(&mut rt);
    run(&mut rt, webcyclone_builtin_terminal::FIND);
    wait_for_list(&mut rt, None);
    press(&mut rt, "escape");
    focus(&mut rt);

    opens(&mut rt);
    rt.state.execute(NEW_TAB, Vec::new());
    wait(&mut rt, "two tabs", |rt| {
        tabs(rt) == ["Local", "Local (2)*"]
    });
    wait_for_list(&mut rt, None);
    rt.state.execute(PREVIOUS_TAB, Vec::new());
    wait(&mut rt, "the first tab", |rt| tabs(rt)[0] == "Local*");
    assert_eq!(list(&rt), None, "it does not come back");

    // Also when both shells read a line.
    rt.state.execute(NEXT_TAB, Vec::new());
    wait(&mut rt, "the second tab", |rt| tabs(rt)[1] == "Local (2)*");
    // A shell begins with a prompt of its own, without the marks.
    played().say(&runs("pwd", "/work\r\n"));
    wait_for_screen(&mut rt, "/work\n$");
    type_text(&mut rt, "c");
    opens(&mut rt);
    rt.state.execute(PREVIOUS_TAB, Vec::new());
    wait(&mut rt, "the first tab", |rt| tabs(rt)[0] == "Local*");
    rt.state.execute(NEXT_TAB, Vec::new());
    wait(&mut rt, "the second tab", |rt| tabs(rt)[1] == "Local (2)*");
    assert_eq!(list(&rt), None, "it does not come back");
}

/// U29, UI-151: what is cleared has no commands any more; the next ones have their lines.
#[test]
fn u29_ui151_what_is_cleared_has_no_commands() {
    let _scripts = with_scripts();
    let project = with_settings("");
    let mut rt = opened(&project);
    assert_eq!(borders(&rt).len(), 2);
    run(&mut rt, CLEAR);
    wait(&mut rt, "no line", |rt| borders(rt).is_empty());
    played().say(&runs("seq 3", "1\r\n2\r\n3\r\n"));
    wait_for_screen(&mut rt, "1\n2\n3");
    let lines = borders(&rt).len();
    assert!(lines > 0, "the next commands are marked");
}

/// U29, UI-151: without the setting an open tab has no commands either: the folded output is whole again, and what the shell
/// marks from then on is not heard.
#[test]
fn u29_ui151_the_setting_takes_the_commands_away() {
    let _scripts = with_scripts();
    let project = with_settings("");
    let mut rt = opened(&project);
    let whole = screen(&rt);
    press_right(&mut rt, 2);
    run(&mut rt, FOLD_OUTPUT);
    wait(&mut rt, "it is folded", |rt| {
        screen(rt).contains("⋯ 3 lines")
    });
    let without = "[terminal]\nshell-path = \"/bin/zsh\"\nshell-integration = false\n";
    std::fs::write(project.paths().settings(), without).unwrap();
    wait(&mut rt, "it is whole", |rt| screen(rt) == whole);
    wait(&mut rt, "no line", |rt| borders(rt).is_empty());
    played().say("ls\r\n\x1b]133;C\x07file\r\n\x1b]133;A\x07$ later");
    wait_for_screen(&mut rt, "$ later");
    assert!(borders(&rt).is_empty());
}

/// U29, UI-151: the menu of a tab is not about the command that was under the pointer before.
#[test]
fn u29_ui151_the_menu_of_a_tab_is_of_no_command() {
    let _scripts = with_scripts();
    let project = with_settings("");
    let mut rt = opened(&project);
    let menu = press_right(&mut rt, 2);
    assert!(menu.contains(&COPY_OUTPUT.to_owned()));
    let [x, y, ..] = rect(&rt, &tab_key(0));
    rt.button_down(x + 12., y + 8., rune::PointerButton::Secondary);
    rt.button_up(x + 12., y + 8., rune::PointerButton::Secondary);
    rt.frame(1. / 60.);
    assert_eq!(copied(&mut rt, COPY_OUTPUT), "/work", "of the last command");
}

/// U29: the key is the program's while the shell reads no line, and a mark without the token of the tab says nothing.
#[test]
fn u29_the_key_of_the_list_is_the_program_s_too() {
    let _scripts = with_scripts();
    let project = with_settings("");
    let mut rt = open(&project);
    focus(&mut rt);
    let keys = if MACOS {
        "ctrl-shift-space"
    } else {
        "ctrl-space"
    };
    played().say("\x1b]7747;guess;B\x07\x1b]7747;guess;C;c;c;w,curl,\x07\r\n\x1b]133;A\x07here ");
    wait_for_screen(&mut rt, "here");
    press(&mut rt, keys);
    wait_for_typed(&mut rt, "\0");
    assert!(rt.state.keys_to_the_window.is_empty());
    run(&mut rt, COMPLETE);
    assert!(!played().typed().contains(ASK));

    played().say(&prompt());
    // The played shell has shown a `$` since its start.
    wait_for_screen(&mut rt, "here $");
    ask(&mut rt);
    wait_for_typed(&mut rt, ASK);
    answer("", "", "w,x,");
    wait_for_list(&mut rt, Some(&["*x, argument"]));
    // A program runs: the list goes, and the key is the program's again.
    played().say("vim\r\n\x1b]133;C\x07~");
    wait_for_screen(&mut rt, "~");
    wait_for_list(&mut rt, None);
    press(&mut rt, keys);
    wait_for_typed(&mut rt, "\0");

    // After Enter nobody knows who reads until the next prompt.
    played().say(&format!("\r\n{}", prompt()));
    wait_for_screen(&mut rt, "~\n$");
    ask(&mut rt);
    press(&mut rt, "escape");
    press(&mut rt, "enter");
    press(&mut rt, keys);
    wait_for_typed(&mut rt, "\r\0");
}

/// U29, UI-150: the list opens by itself while a person types, as the setting says, and Enter still runs the command.
#[test]
fn u29_ui150_the_list_opens_by_itself() {
    let _scripts = with_scripts();
    let project = with_settings("completion = \"parameters\"\n");
    let mut rt = opened(&project);
    type_text(&mut rt, "g");
    wait_for_typed(&mut rt, &format!("g{ASK}"));
    // Before the answer: whoever answers between two letters is asked after the first of them.
    type_text(&mut rt, "it ");
    wait_for_typed(&mut rt, "it ");
    answer("g", "g", "c,git,");
    wait_for_typed(&mut rt, &format!("it {ASK}"));
    answer("git ", "", "w,push,;w,pull,;h,git push,");
    wait_for_list(&mut rt, Some(&["pull, argument", "push, argument"]));
    press(&mut rt, "enter");
    wait_for_typed(&mut rt, "\r");
    wait_for_list(&mut rt, None);

    played().say(&prompt());
    drop(rt);
    let project = with_settings("completion = \"always\"\n");
    let mut rt = opened(&project);
    type_text(&mut rt, "g");
    wait_for_typed(&mut rt, &format!("g{ASK}"));
    answer("g", "g", "c,git,;h,git push,");
    wait_for_list(&mut rt, Some(&["git, command", "git push, history"]));
    press(&mut rt, "down");
    press(&mut rt, "down");
    press(&mut rt, "enter");
    wait_for_typed(&mut rt, "it push");
    wait_for_list(&mut rt, None);
}

/// A shell of the system that reads only the files of the test.
fn real(shell: &str, files: &[(&str, &str)]) -> Option<(TestProject, tempfile::TempDir)> {
    if !Path::new(shell).exists() {
        return None;
    }
    // As in `run1_rel1_ru7_the_real_shell_of_the_user`.
    assert!(!rune::text::installed_families().is_empty());
    let home = tempfile::tempdir().unwrap();
    for (name, text) in files {
        std::fs::write(home.path().join(name), text).unwrap();
    }
    let settings = format!(
        "[terminal]\nshell-path = \"{shell}\"\nenvironment = [\"HOME={}\", \"ZDOTDIR\"]\n",
        home.path().display()
    );
    let project = TestProject::new()
        .with_plugins(with_runner, terminal_with_real_shells)
        .settings(&settings)
        .file("notes/first.txt", "")
        .file("two words.txt", "");
    Some((project, home))
}

fn enter(rt: &mut Runtime<Host>, command: &str, result: &str) {
    type_text(rt, command);
    press(rt, "enter");
    wait(rt, result, |rt| screen(rt).ends_with(result));
}

/// U29, UI-150, UI-151: zsh with the script marks its commands, completes with the rules of zsh, and reads the files of
/// the person as it would without it.
#[test]
fn u29_ui150_ui151_the_script_of_zsh() {
    let _scripts = with_scripts();
    let files = [
        (".zshenv", "export FROM_ENV=1\n"),
        // The prompt is made anew before each command by a hook of the person.
        (
            ".zshrc",
            "function own() { PS1=\"$?> \" }\nprecmd_functions+=(own)\nHISTFILE=~/.history\n",
        ),
    ];
    let Some((project, _home)) = real("/bin/zsh", &files) else {
        return;
    };
    let mut rt = open(&project);
    wait_for_screen(&mut rt, "0>");
    focus(&mut rt);
    enter(
        &mut rt,
        "echo \"$FROM_ENV <$ZDOTDIR> <$WEBCYCLONE_SHELL>\"",
        "\n1 <> <>\n0>",
    );
    enter(&mut rt, "false", "\n1>");
    assert_eq!(copied(&mut rt, COPY_OUTPUT), "1 <> <>");
    assert_eq!(copied(&mut rt, COPY_COMMAND), "false");
    assert_eq!(borders(&rt).len(), 2);

    // The prompt is there before the shell reads a line: only then the key is a question to it.
    type_text(&mut rt, "cat no");
    wait_for_screen(&mut rt, "\n1> cat no");
    ask(&mut rt);
    wait_for_list(&mut rt, Some(&["*notes/, directory"]));
    press(&mut rt, "tab");
    wait_for_list(&mut rt, Some(&["*notes/first.txt, file"]));
    press(&mut rt, "enter");
    wait_for_screen(&mut rt, "cat notes/first.txt");
    type_text(&mut rt, "tw");
    ask(&mut rt);
    wait_for_list(&mut rt, Some(&["*two\\ words.txt, file"]));
    press(&mut rt, "enter");
    enter(&mut rt, "&& echo done", "\ndone\n0>");
    // The history of the shell.
    type_text(&mut rt, "ec");
    wait_for_screen(&mut rt, "\n0> ec");
    ask(&mut rt);
    let of_the_history = "echo \"$FROM_ENV <$ZDOTDIR> <$WEBCYCLONE_SHELL>\", history";
    wait(&mut rt, "the command before", |rt| {
        let rows = list(rt).unwrap_or_default();
        rows.iter().any(|row| row.ends_with(of_the_history)) && rows[0].starts_with("*echo, ")
    });
    drop(rt.state.project.close());
}

/// U29, UI-151: bash with the script marks its commands, and its key of the list is the program's.
#[test]
fn u29_ui151_the_script_of_bash() {
    let _scripts = with_scripts();
    let files = [(
        ".bash_profile",
        "FROM_PROFILE=1\nPROMPT_COMMAND='LAST=$?'\nPS1='$LAST> '\n",
    )];
    let Some((project, _home)) = real("/bin/bash", &files) else {
        return;
    };
    let mut rt = open(&project);
    wait_for_screen(&mut rt, "0>");
    focus(&mut rt);
    enter(&mut rt, "echo $FROM_PROFILE; echo two", "\n1\ntwo\n0>");
    enter(&mut rt, "(exit 3)", "\n3>");
    enter(&mut rt, "echo [$WEBCYCLONE_SHELL]", "\n[]\n0>");
    assert_eq!(copied(&mut rt, COPY_OUTPUT), "[]");
    assert_eq!(copied(&mut rt, COPY_COMMAND), "echo [$WEBCYCLONE_SHELL]");
    let line = screen(&rt).lines().position(|line| line == "two").unwrap();
    press_right(&mut rt, line);
    assert_eq!(
        copied(&mut rt, COPY_COMMAND),
        "echo $FROM_PROFILE; echo two"
    );
    press_right(&mut rt, line);
    assert_eq!(copied(&mut rt, COPY_OUTPUT), "1\ntwo");
    drop(rt.state.project.close());
}
