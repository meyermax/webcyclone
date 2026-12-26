//! The tabs come back with the project, and a tab has the name a person gives it (U27, UI-145, UI-147,
//! docs/decisions/0190).

use webcyclone_builtin_terminal::{RENAME_TAB, SPLIT_DOWN, UNSPLIT, views::in_slot};
use webcyclone_core::SettingsLayer;

use super::*;

/// The project closes with its window; whoever opens it again finds what was kept.
pub fn close(rt: Runtime<Host>) {
    rt.state.close();
    drop(rt);
    let deadline = Instant::now() + Duration::from_secs(20);
    while !played().running().is_empty() {
        assert!(Instant::now() < deadline, "a shell goes on");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// What the store of the plugin has on the disk.
fn on_the_disk(project: &TestProject) -> String {
    let stores = project.paths().plugin_data().join("terminal/projects");
    let files = std::fs::read_dir(stores).into_iter().flatten().flatten();
    let texts = files.filter_map(|file| std::fs::read_to_string(file.path()).ok());
    texts.collect()
}

fn say(rt: &mut Runtime<Host>, text: &str) {
    played().say(&format!("{text}\r\n"));
    wait_for_screen(rt, text);
}

/// Asks for the name of the tab in front.
pub fn ask(rt: &mut Runtime<Host>) {
    rt.state.execute(RENAME_TAB, Vec::new());
    wait(rt, "the question", |rt| rt.state.asked().is_some());
}

/// Answers the question for a name as a person does.
pub fn answer(rt: &mut Runtime<Host>, name: &str) -> String {
    let (command, initial, mut arguments) = rt.state.asked().take().expect("the question");
    arguments.push(Argument::new("text", name));
    rt.state.execute(&command, arguments);
    initial
}

/// UI-145: the name a person gives stays whatever the program calls itself; an empty one gives the title of the program
/// back.
#[test]
fn u27_ui145_a_tab_gets_a_name() {
    let project = project();
    let mut rt = open(&project);
    rt.state.execute(NEW_TAB, Vec::new());
    wait(&mut rt, "two tabs", |rt| {
        tabs(rt) == ["Local", "Local (2)*"]
    });
    ask(&mut rt);
    // It is about the tab it was asked for, not about the one in front by then.
    rt.state.execute(PREVIOUS_TAB, Vec::new());
    wait(&mut rt, "the first tab", |rt| tabs(rt)[0] == "Local*");
    assert_eq!(answer(&mut rt, " the\tserver "), "Local (2)");
    wait(&mut rt, "the name", |rt| {
        tabs(rt) == ["Local*", "theserver"]
    });
    rt.state.execute(NEXT_TAB, Vec::new());
    played().say("\x1b]0;vim\x07");
    say(&mut rt, "ready");
    assert_eq!(tabs(&rt), ["Local", "theserver*"]);

    // A name that nobody can read to its end is cut.
    ask(&mut rt);
    answer(&mut rt, &"x".repeat(1_000));
    let long = format!("{}*", "x".repeat(200));
    wait(&mut rt, "the long name", |rt| tabs(rt)[1] == long);

    ask(&mut rt);
    assert_eq!(answer(&mut rt, "  "), "x".repeat(200));
    wait(&mut rt, "the title of the program", |rt| {
        tabs(rt) == ["Local", "vim*"]
    });
}

/// UI-147: the tabs come back in their places with their names, their directories and their output; the shell of a tab
/// starts when a person comes to it.
#[test]
fn u27_ui147_the_tabs_come_back() {
    let project = project();
    let mut rt = open(&project);
    focus(&mut rt);
    played().set_directory(Some("/work/app"));
    type_text(&mut rt, "one");
    played().say("\x1b[31mred\x1b[0m ");
    say(&mut rt, "of the first");
    rt.state.execute(SPLIT_DOWN, Vec::new());
    wait(&mut rt, "two shells", |rt| {
        played().running().len() == 2 && tabs(rt) == ["Local (2)*"]
    });
    ask(&mut rt);
    answer(&mut rt, "work");
    wait(&mut rt, "the name", |rt| tabs(rt) == ["work*"]);
    rt.state.execute(NEW_TAB, Vec::new());
    wait(&mut rt, "three shells", |rt| {
        played().running().len() == 3 && tabs(rt) == ["work", "Local (3)*"]
    });
    // A program with the second screen: the output is behind it.
    say(&mut rt, "of the third");
    type_text(&mut rt, "x");
    played().say("\x1b[?1049h");
    say(&mut rt, "the editor");
    close(rt);

    played().set_directory(None);
    let mut rt = open(&project);
    assert_eq!(tabs(&rt), ["work", "Local (3)*"]);
    let directories = || -> Vec<Option<String>> {
        let shells = played().running().into_iter();
        shells.map(|(command, _)| command.directory).collect()
    };
    let app = || Some("/work/app".to_owned());
    wait(&mut rt, "a shell", |_| !played().running().is_empty());
    assert_eq!(directories(), [app()], "only what is in front");
    assert!(screen(&rt).contains("of the third"), "{}", screen(&rt));
    assert!(!screen(&rt).contains("the editor"));
    focus(&mut rt);
    type_text(&mut rt, "typed");
    wait_for_typed(&mut rt, "typed");

    rt.state.execute(PREVIOUS_TAB, Vec::new());
    wait(&mut rt, "the parts of the first tab", |rt| {
        played().running().len() == 3 && rt.find(&in_slot(SCREEN, 1)).is_some()
    });
    assert_eq!(directories(), [app(), app(), app()]);
    wait_for_screen(&mut rt, "red of the first");
    assert_eq!(tabs(&rt), ["work*", "Local (3)"]);
    // The next shell has the next number.
    rt.state.execute(NEW_TAB, Vec::new());
    wait(&mut rt, "a new tab", |rt| {
        tabs(rt) == ["work", "Local (3)", "Local (4)*"]
    });

    // A tab where nobody typed has the same output the next time: one more prompt is no output.
    rt.state.execute(PREVIOUS_TAB, Vec::new());
    rt.state.execute(PREVIOUS_TAB, Vec::new());
    wait(&mut rt, "the first tab", |rt| tabs(rt)[0] == "work*");
    let before = screen(&rt);
    close(rt);
    let mut rt = open(&project);
    wait(&mut rt, "what was there", |rt| screen(rt) == before);
    // The name stays with the part that has the keys.
    rt.state.execute(UNSPLIT, Vec::new());
    wait(&mut rt, "four tabs", |rt| tabs(rt).len() == 4);
    let names = tabs(&rt);
    assert!(names.contains(&"work*".to_owned()), "{names:?}");
    assert!(names.contains(&"Local".to_owned()), "{names:?}");
}

/// UI-147, SEC-2: in a project that is not trusted what was there is shown, and no shell starts before a person acts.
#[test]
fn u27_sec2_an_untrusted_project_starts_nothing() {
    let project = project();
    let mut rt = open(&project);
    focus(&mut rt);
    type_text(&mut rt, "x");
    say(&mut rt, "seen before");
    close(rt);
    let mut rt = open_with(&project, false, false);
    wait_for_screen(&mut rt, "seen before");
    for _ in 0..20 {
        rt.frame(1. / 60.);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(played().running().is_empty());
    click(&mut rt, SCREEN);
    type_text(&mut rt, "y");
    wait(&mut rt, "the shell", |_| played().running().len() == 1);
    wait(&mut rt, "its prompt after what was there", |rt| {
        let screen = screen(rt);
        screen.find("seen before") < screen.rfind(PROMPT.trim())
    });
}

/// UI-147: a tab whose directory is gone comes back in the one of a new tab, with its output.
#[test]
fn u27_ui147_a_directory_that_is_gone() {
    let project = project();
    let mut rt = open(&project);
    focus(&mut rt);
    played().set_directory(Some("/work/gone"));
    type_text(&mut rt, "x");
    say(&mut rt, "made there");
    close(rt);
    played().set_directory(None);
    played().set_missing("/work/gone");
    let mut rt = open(&project);
    wait(&mut rt, "a shell", |_| played().running().len() == 1);
    assert_eq!(played().running()[0].0.directory, None);
    assert!(screen(&rt).contains("made there"), "{}", screen(&rt));
    assert_eq!(tabs(&rt), ["Local*"]);
}

/// U27: the setting says what is on the disk, and what a person clears or closes is not there any more.
#[test]
fn u27_what_is_not_to_be_kept_is_not_on_the_disk() {
    let secret = "a-secret-of-mine";
    let left = |setting: &str| {
        let project = project().settings(&format!("[terminal]\n{setting}\n"));
        let mut rt = open(&project);
        focus(&mut rt);
        type_text(&mut rt, "x");
        say(&mut rt, secret);
        close(rt);
        on_the_disk(&project)
    };
    let all = left("");
    assert!(all.contains(secret) && all.contains("Local"), "{all}");
    let tabs_only = left("restore = \"tabs\"");
    assert!(!tabs_only.contains(secret), "{tabs_only}");
    assert!(tabs_only.contains("Local"), "{tabs_only}");
    let nothing = left("restore = \"nothing\"");
    assert!(
        !nothing.contains(secret) && !nothing.contains("Local"),
        "{nothing}"
    );

    let project = project();
    let mut rt = open(&project);
    focus(&mut rt);
    type_text(&mut rt, "x");
    say(&mut rt, secret);
    close(rt);
    assert!(on_the_disk(&project).contains(secret));
    // It comes back and is cleared, without a key for its shell.
    let mut rt = open(&project);
    wait_for_screen(&mut rt, secret);
    rt.state.execute(CLEAR, Vec::new());
    wait(&mut rt, "the empty screen", |rt| {
        !screen(rt).contains(secret)
    });
    close(rt);
    let kept = on_the_disk(&project);
    assert!(!kept.contains(secret) && kept.contains("Local"), "{kept}");

    // A new setting takes away what is there, also when nobody opens the terminal.
    let mut rt = open(&project);
    focus(&mut rt);
    type_text(&mut rt, "x");
    say(&mut rt, secret);
    close(rt);
    assert!(on_the_disk(&project).contains(secret));
    let mut rt = open(&project);
    let settings = &rt.state.project.settings;
    drop(
        settings
            .set(SettingsLayer::User, "terminal.restore", "nothing")
            .unwrap(),
    );
    wait(&mut rt, "it is gone", |_| {
        let kept = on_the_disk(&project);
        !kept.contains(secret) && !kept.contains("Local")
    });
}

/// UI-147: a tab that a person closed does not come back, and neither does the program of another plugin.
#[test]
fn u27_ui147_a_closed_tab_does_not_come_back() {
    let project = project();
    let mut rt = open(&project);
    focus(&mut rt);
    rt.state.execute(NEW_TAB, Vec::new());
    wait(&mut rt, "two tabs", |rt| {
        tabs(rt) == ["Local", "Local (2)*"] && played().running().len() == 2
    });
    type_text(&mut rt, "x");
    say(&mut rt, "of the second");
    rt.state.execute(CLOSE_TAB, Vec::new());
    wait(&mut rt, "one tab", |rt| tabs(rt) == ["Local*"]);
    rt.state.execute("runner.build", Vec::new());
    wait(&mut rt, "the run", |rt| tabs(rt).len() == 2);
    close(rt);
    let kept = on_the_disk(&project);
    assert!(!kept.contains("of the second"), "{kept}");
    let rt = open(&project);
    assert_eq!(tabs(&rt), ["Local*"]);
}

/// UI-147, REL-3: a store that says of one terminal that it is in two places gives no tab with it, and the window has a shell.
#[test]
fn u27_rel3_a_terminal_is_in_one_place() {
    let project = project();
    let mut rt = open(&project);
    focus(&mut rt);
    rt.state.execute(SPLIT_DOWN, Vec::new());
    wait(&mut rt, "two shells", |_| played().running().len() == 2);
    close(rt);
    let stores = project.paths().plugin_data().join("terminal/projects");
    let files = std::fs::read_dir(stores).unwrap().flatten();
    let mut files = files.map(|file| file.path());
    let is_a_store = |file: &std::path::PathBuf| file.extension().is_some_and(|it| it == "toml");
    let file = files.find(is_a_store).expect("the store of the project");
    let kept = std::fs::read_to_string(&file).unwrap();
    // `column 0.5 0 1`: the parts after the share are the terminals.
    let place = &kept[kept
        .find("column ")
        .unwrap_or_else(|| panic!("a split: {kept}"))..];
    let end = place.find(['"', '\\', '\n']).unwrap_or(place.len());
    let place = &place[..end];
    let words: Vec<&str> = place.split(' ').collect();
    let [column, share, first, second] = words[..] else {
        panic!("{place}");
    };
    assert_ne!(first, second);
    let twice = format!("{column} {share} {first} {first}");
    std::fs::write(&file, kept.replace(place, &twice)).unwrap();
    let mut rt = open(&project);
    wait(&mut rt, "a shell of its own", |rt| {
        played().running().len() == 1 && tabs(rt).len() == 1
    });
    assert!(rt.find(&in_slot(SCREEN, 1)).is_none(), "no split");
}

/// UI-147: a tab that nobody came to in one run is in its directory in the next one too, and a program that runs in a shell
/// does not say where the shell is.
#[test]
fn u27_ui147_the_directory_stays() {
    let project = project();
    played().set_directory(Some("/work/shell"));
    let mut rt = open(&project);
    focus(&mut rt);
    played().set_foreground(Some("vim"));
    played().set_directory(Some("/work/vim"));
    rt.state.execute(NEW_TAB, Vec::new());
    wait(&mut rt, "two tabs", |rt| {
        tabs(rt) == ["Local", "Local (2)*"] && played().running().len() == 2
    });
    close(rt);
    played().set_foreground(None);
    played().set_directory(None);

    // Only the tab in front starts its shell.
    let rt = open(&project);
    assert_eq!(played().running().len(), 1);
    close(rt);
    let mut rt = open(&project);
    rt.state.execute(PREVIOUS_TAB, Vec::new());
    wait(&mut rt, "the shell of the first tab", |rt| {
        tabs(rt) == ["Local*", "Local (2)"] && played().running().len() == 2
    });
    let shells = played().running();
    let directory = shells[1].0.directory.as_deref();
    assert_eq!(directory, Some("/work/shell"));
}

/// U27: what the setting does not let come back is not shown, also when it was kept before the setting changed.
#[test]
fn u27_another_setting_before_the_next_start() {
    let after = |setting: &str| {
        let project = project();
        let mut rt = open(&project);
        focus(&mut rt);
        type_text(&mut rt, "x");
        say(&mut rt, "of the last run");
        ask(&mut rt);
        answer(&mut rt, "mine");
        wait(&mut rt, "the name", |rt| tabs(rt) == ["mine*"]);
        close(rt);
        assert!(on_the_disk(&project).contains("of the last run"));
        let settings = format!("[terminal]\nrestore = \"{setting}\"\n");
        std::fs::write(project.paths().settings(), settings).unwrap();
        let rt = open(&project);
        let has_output = screen(&rt).contains("of the last run");
        (tabs(&rt), has_output)
    };
    assert_eq!(after("tabs"), (vec!["mine*".to_owned()], false));
    assert_eq!(after("nothing"), (vec!["Local*".to_owned()], false));
}
