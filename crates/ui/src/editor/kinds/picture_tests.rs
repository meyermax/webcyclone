//! The tests of the viewer of pictures in the window (E49, docs/decisions/0177): on `rune::Runtime` without a screen.

use std::{
    fs,
    path::PathBuf,
    sync::{Arc, Mutex},
};

use rune::{MagnifyEvent, Runtime};
use webcyclone_core::api::{commands::Argument, values::Value};

use super::{
    commands::{OPEN_IN_EXTERNAL_EDITOR, SHOW_PICTURE},
    picture::MARGIN,
    viewer::{
        ACTUAL_SIZE, CHESSBOARD, CHESSBOARD_ID, FAILED_ID, FIT, GRID, GRID_ID, IMAGE_ID, SAID_ID,
        VIEW, ZOOM_IN, ZOOM_OUT,
    },
};
use crate::{
    editor::{
        menu, plugin,
        tests::{done, front_text, open, run, window},
        view, views,
    },
    testing::{TestProject, click, element_text, press_keys, rect, settle, wait_until},
    window::State,
};

const LOGO: &str = "img/logo.bmp";
const SVG: &str = "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"16\" height=\"8\"><rect width=\"16\" height=\"8\"/></svg>\n";

/// A picture of one color without compression.
fn bmp(width: u32, height: u32) -> Vec<u8> {
    let row = (width * 3).next_multiple_of(4);
    let size = row * height;
    let mut bytes = b"BM".to_vec();
    for number in [54 + size, 0, 54, 40, width, height] {
        bytes.extend(number.to_le_bytes());
    }
    // One plane, 24 bits for a pixel.
    bytes.extend([1, 0, 24, 0]);
    for number in [0, size, 2835, 2835, 0, 0] {
        bytes.extend(u32::to_le_bytes(number));
    }
    bytes.resize(bytes.len() + size as usize, 0x40);
    bytes
}

fn write(project: &TestProject, name: &str, bytes: &[u8]) {
    let file = project.root().join(name);
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(file, bytes).unwrap();
}

fn project(width: u32, height: u32) -> TestProject {
    let project = TestProject::new()
        .file("a.txt", "a\n")
        .file("img/mark.svg", SVG);
    write(&project, LOGO, &bmp(width, height));
    project
}

fn run_with_path(rt: &mut Runtime<State>, command: &str, path: &str) {
    let path = Argument {
        name: plugin::PATH.into(),
        value: Value::Text(path.into()),
    };
    run(rt, command, vec![path]);
}

fn is_in_front(s: &State, name: &str) -> bool {
    let front = s.editor.front_view();
    front.is_some_and(|tab| tab.view == VIEW && tab.key == name)
}

/// Frames until the viewer says something that starts so.
fn said(rt: &mut Runtime<State>, start: &str) -> String {
    let deadline = std::time::Instant::now() + crate::testing::WAIT;
    loop {
        settle(rt, 1);
        let said = element_text(rt, SAID_ID).unwrap_or_default();
        if said.contains(start) {
            return said;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "{said:?} is not {start:?}"
        );
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
}

fn opened(project: &TestProject) -> Runtime<State> {
    let mut rt = window(project);
    run_with_path(&mut rt, plugin::OPEN_FILE, LOGO);
    wait_until(&mut rt, "the picture is in front", |s| is_in_front(s, LOGO));
    rt
}

/// The command as the person runs it in the tab in front.
fn told(rt: &mut Runtime<State>, command: &str) {
    done(rt, command);
    settle(rt, 1);
}

/// Where the tab in front is.
fn place(rt: &Runtime<State>) -> [f32; 4] {
    let front = rt.state.editor.front.expect("a tab");
    rect(rt, &views::content_key(front))
}

fn width(rt: &Runtime<State>) -> f32 {
    rect(rt, IMAGE_ID)[2]
}

#[test]
fn e49_a_picture_opens_in_a_tab_that_says_its_size() {
    let project = project(40, 20);
    let mut rt = opened(&project);
    let said = said(&mut rt, "40×20 BMP 100%");
    assert!(said.contains("2.5 kB"), "{said}");
    assert_eq!(rect(&rt, IMAGE_ID)[2..], [40., 20.]);
    assert_eq!(rt.state.editor.front_view().unwrap().title(), "logo.bmp");
    // Once more: the same tab.
    run_with_path(&mut rt, plugin::OPEN_FILE, "a.txt");
    wait_until(&mut rt, "the text is in front", |s| {
        s.editor.front().is_some()
    });
    run_with_path(&mut rt, plugin::OPEN_FILE, LOGO);
    wait_until(&mut rt, "the picture is in front", |s| is_in_front(s, LOGO));
    assert_eq!(rt.state.editor.views.len(), 1);
}

#[test]
fn e49_the_scale_goes_by_the_commands_the_keys_and_the_buttons() {
    let project = project(40, 20);
    let mut rt = opened(&project);
    said(&mut rt, "100%");
    told(&mut rt, ZOOM_IN);
    said(&mut rt, "200%");
    assert_eq!(width(&rt), 80.);
    press_keys(&mut rt, "cmd-=");
    said(&mut rt, "400%");
    press_keys(&mut rt, "cmd--");
    said(&mut rt, "200%");
    told(&mut rt, ZOOM_OUT);
    told(&mut rt, ZOOM_OUT);
    said(&mut rt, "50%");
    click(&mut rt, ACTUAL_SIZE);
    said(&mut rt, "100%");
    assert_eq!(width(&rt), 40.);
}

/// A picture bigger than the tab is seen whole, and Fit brings that back.
#[test]
fn e49_a_big_picture_is_fitted() {
    let project = project(3000, 30);
    let mut rt = opened(&project);
    said(&mut rt, "3000×30");
    let [left, _, fitted, _] = rect(&rt, IMAGE_ID);
    let [x, _, room, _] = place(&rt);
    assert_eq!(fitted, room - 2. * MARGIN);
    assert_eq!(left, x + MARGIN);
    told(&mut rt, ACTUAL_SIZE);
    assert_eq!(width(&rt), 3000.);
    told(&mut rt, FIT);
    assert_eq!(width(&rt), fitted);
}

#[test]
fn e49_what_is_under_a_pinch_stays_there() {
    let project = project(3000, 2000);
    let mut rt = opened(&project);
    said(&mut rt, "3000×2000");
    told(&mut rt, ACTUAL_SIZE);
    let [left, top, ..] = rect(&rt, IMAGE_ID);
    let [x, y, w, h] = place(&rt);
    let at = [x + w * 0.4, y + h * 0.6];
    rt.magnify_event(MagnifyEvent::new(0.5).at(at[0], at[1]));
    settle(&mut rt, 3);
    said(&mut rt, "150%");
    let [new_left, new_top, new_width, _] = rect(&rt, IMAGE_ID);
    assert_eq!(new_width, 4500.);
    for (before, after, at) in [(left, new_left, at[0]), (top, new_top, at[1])] {
        let (before, after) = (at - before, (at - after) / 1.5);
        assert!((before - after).abs() < 1.5, "{before} {after}");
    }
}

#[test]
fn e49_the_grid_is_between_big_pixels_and_the_chessboard_under_the_picture() {
    let project = project(40, 20);
    let mut rt = opened(&project);
    said(&mut rt, "100%");
    assert!(rt.find(CHESSBOARD_ID).is_some());
    told(&mut rt, CHESSBOARD);
    assert!(rt.find(CHESSBOARD_ID).is_none());
    told(&mut rt, GRID);
    assert!(rt.find(GRID_ID).is_none(), "the pixels are too small");
    told(&mut rt, ZOOM_IN);
    told(&mut rt, ZOOM_IN);
    said(&mut rt, "400%");
    assert!(rt.find(GRID_ID).is_some());
    told(&mut rt, GRID);
    assert!(rt.find(GRID_ID).is_none());
}

#[test]
fn e49_a_picture_that_changed_on_the_disk_is_shown_anew() {
    let project = project(40, 20);
    let mut rt = opened(&project);
    said(&mut rt, "40×20");
    write(&project, LOGO, &bmp(50, 20));
    said(&mut rt, "50×20");
}

#[test]
fn e49_what_is_not_a_picture_says_why() {
    let project = project(40, 20);
    write(&project, "img/broken.png", b"not a picture");
    let mut rt = window(&project);
    run_with_path(&mut rt, plugin::OPEN_FILE, "img/broken.png");
    wait_until(&mut rt, "the tab is in front", |s| {
        is_in_front(s, "img/broken.png")
    });
    let deadline = std::time::Instant::now() + crate::testing::WAIT;
    while element_text(&rt, FAILED_ID).is_none() {
        assert!(std::time::Instant::now() < deadline, "nothing is said");
        settle(&mut rt, 1);
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    let failed = element_text(&rt, FAILED_ID).unwrap();
    assert!(failed.contains("The picture cannot be shown"), "{failed}");
}

/// An SVG opens as the text it is; its picture comes in the split at the right, by an item of the menu too, which a text
/// without a picture does not have.
#[test]
fn e49_an_svg_is_a_text_and_a_picture_beside_it() {
    let project = project(40, 20);
    let mut rt = window(&project);
    open(&mut rt, "a.txt");
    let has_the_item = |rt: &mut Runtime<State>| {
        rt.update(|s, _| {
            let id = s.editor.front.unwrap();
            menu::view::open(s, id, (200., 200.));
        });
        settle(rt, 2);
        let key = format!("editor-menu-item-{SHOW_PICTURE}");
        let has = rt.find(&key).is_some();
        rt.update(|s, _| s.editor.parts.menu.open = None);
        has
    };
    assert!(!has_the_item(&mut rt));
    open(&mut rt, "img/mark.svg");
    assert_eq!(front_text(&rt), SVG);
    assert!(has_the_item(&mut rt));
    told(&mut rt, SHOW_PICTURE);
    wait_until(&mut rt, "the picture is in front", |s| {
        is_in_front(s, "img/mark.svg")
    });
    said(&mut rt, "16×8 SVG 100%");
    assert_eq!(rt.state.editor.groups_shown().matches('[').count(), 2);
    // Drawn again for a big scale, and as big as it has to be.
    for _ in 0..4 {
        told(&mut rt, ZOOM_IN);
    }
    said(&mut rt, "1600%");
    assert_eq!(width(&rt), 256.);
}

#[test]
fn e49_the_file_opens_in_the_application_of_the_system() {
    let project = project(40, 20);
    let mut rt = opened(&project);
    let asked: Arc<Mutex<Vec<PathBuf>>> = Arc::default();
    let files = asked.clone();
    rt.update(|s, _| {
        s.editor.parts.kinds.open_outside = Arc::new(move |file, _| {
            files.lock().unwrap().push(file.to_owned());
        });
    });
    told(&mut rt, OPEN_IN_EXTERNAL_EDITOR);
    open(&mut rt, "a.txt");
    told(&mut rt, OPEN_IN_EXTERNAL_EDITOR);
    let files = asked.clone();
    wait_until(&mut rt, "both files are open", move |_| {
        files.lock().unwrap().len() == 2
    });
    let asked = asked.lock().unwrap();
    let names = asked.iter().map(|file| file.file_name().unwrap());
    assert_eq!(names.collect::<Vec<_>>(), ["logo.bmp", "a.txt"]);
}

/// Open in Right Split takes a picture too.
#[test]
fn e49_a_picture_opens_in_the_split_at_the_right() {
    let project = project(40, 20);
    let mut rt = window(&project);
    open(&mut rt, "a.txt");
    run_with_path(&mut rt, plugin::OPEN_IN_RIGHT_SPLIT, LOGO);
    wait_until(&mut rt, "the picture is in front", |s| is_in_front(s, LOGO));
    settle(&mut rt, 2);
    let text = rect(
        &rt,
        &view::text_key(rt.state.editor.named("a.txt").unwrap().id),
    );
    assert!(rect(&rt, IMAGE_ID)[0] >= text[0] + text[2]);
    assert_eq!(rt.state.editor.groups_shown().matches('[').count(), 2);
}
