//! What an agent sees of a small window drawn for the test (RS-4, docs/decisions/0165). The window of the program is
//! read in `crates/app/tests/agents/window.rs`, its pixels in `crates/app/tests/control/window.rs`.

use std::{cell::RefCell, rc::Rc, sync::Arc};

use rune::{
    Cx, El, Env, Runtime, TextEdit, TextHighlight, TextStyle, Tx, col, row, text, text_input,
};
use webcyclone_view_api::Says as _;

use super::*;

/// What an agent sees of `view` in a window of 200 × 100 points.
fn seen(view: fn(&(), &mut Cx<()>) -> El) -> Seen {
    let mut rt = Runtime::new((), view, (200., 100.), Env::new(false, 2.));
    rt.frame(0.);
    Seen::of(&rt.elements(), true)
}

fn with_id<'a>(seen: &'a Seen, id: &str) -> &'a Element {
    let mut elements = seen.elements.iter();
    elements
        .find(|element| element.id.as_deref() == Some(id))
        .unwrap_or_else(|| panic!("no {id} in {:#?}", seen.elements))
}

/// Everything the elements say, in one text.
fn said(seen: &Seen) -> String {
    format!("{:?}", seen.elements)
}

/// RS-4, SEC-1: a view marked private is one element that says it is withheld: where it is, and nothing that is in it —
/// no name, no text, no element.
#[test]
fn rs4_sec1_a_private_view_says_only_where_it_is() {
    let seen = seen(|(), _| {
        col().child(text("above").key("above")).child(
            col()
                .key("terminal")
                .role("group")
                .label("typed into the shell")
                .test_id(PRIVATE)
                .w(80.)
                .h(40.)
                .child(text("the output of a program").key("output")),
        )
    });
    let terminal = with_id(&seen, "terminal");
    assert!(terminal.withheld);
    assert_eq!((&terminal.name, &terminal.text), (&None, &None));
    assert_eq!(terminal.rect[2..], [80., 40.]);
    assert_eq!(seen.withheld, [terminal.rect]);
    let said = said(&seen);
    assert!(said.contains("above"), "{said}");
    assert!(
        !said.contains("output") && !said.contains("shell"),
        "{said}"
    );
}

/// RS-4, SEC-1: what the person typed into a field is withheld, the field and its name are not; the text of an editor is
/// not a field of the person: a picture shows it, and the elements leave the text to `documents.text`.
#[test]
fn rs4_sec1_a_field_says_its_name_and_not_what_was_typed() {
    let seen = seen(|(), _| {
        col()
            .child(
                text_input(
                    &TextEdit::new("typed by the person"),
                    TextStyle::new(13., 400.),
                )
                .key("search")
                .label("Search")
                .w(100.),
            )
            .child(
                text_input(
                    &TextEdit::new("the text of a file"),
                    TextStyle::new(13., 400.),
                )
                .key("editor-text-7")
                .label("main.ts")
                .w(100.),
            )
    });
    let search = with_id(&seen, "search");
    assert_eq!(search.name.as_deref(), Some("Search"));
    assert!(search.withheld);
    let document = with_id(&seen, "editor-text-7");
    assert_eq!(document.name.as_deref(), Some("main.ts"));
    assert!(!document.withheld);
    assert_eq!(seen.withheld, [search.rect], "the field only");
    let said = said(&seen);
    assert!(!said.contains("typed by the person"), "{said}");
    assert!(!said.contains("the text of a file"), "{said}");
}

/// RS-4, SEC-1: a place of a field on a ground of its own is an element of Rune with the words that are there: they are the
/// ones of the field, whether it has the focus or not, and of the text of an editor the same.
#[test]
fn rs4_sec1_the_places_of_a_field_are_not_said() {
    let view = |(): &(), _: &mut Cx<()>| {
        let field = |key: &str, words: &str| {
            text_input(&TextEdit::new(words), TextStyle::new(13., 400.))
                .key(key.to_owned())
                .label(key.to_owned())
                .text_highlights([TextHighlight::new(0..5, Color::BLACK)])
                .w(100.)
        };
        col()
            .child(field("search", "typed by the person"))
            .child(field("editor-text-7", "the text of a file"))
    };
    let mut rt = Runtime::new((), view, (200., 100.), Env::new(false, 2.));
    rt.frame(0.);
    for focused in [None, Some("search"), Some("editor-text-7")] {
        if let Some(key) = focused {
            rt.click(key);
            rt.frame(0.1);
        }
        let elements = rt.elements();
        let places = elements.iter().filter(|element| element.role == "mark");
        assert_eq!(places.count(), 2, "for a reader of the screen");
        let seen = Seen::of(&elements, true);
        let ids: Vec<_> = seen
            .elements
            .iter()
            .map(|element| element.id.as_deref())
            .collect();
        assert_eq!(ids, [Some("search"), Some("editor-text-7")], "{focused:?}");
    }
}

/// RS-4: what the person does not see is not given: outside of the window, or faded out.
#[test]
fn rs4_what_is_not_on_the_screen_is_not_given() {
    let seen = seen(|(), _| {
        col()
            .child(text("here").key("here"))
            .child(text("faded").key("faded").opacity(0.01))
            .child(text("far").key("far").absolute(0., 500.))
            .child(
                col()
                    .key("edge")
                    .role("button")
                    .label("Edge")
                    .w(50.)
                    .h(10.)
                    .absolute(180., 40.),
            )
    });
    let ids: Vec<_> = seen
        .elements
        .iter()
        .filter_map(|e| e.id.as_deref())
        .collect();
    assert_eq!(ids, ["here", "edge"]);
    assert_eq!(
        with_id(&seen, "edge").rect,
        [180., 40., 20., 10.],
        "the part in the window"
    );
}

/// RS-4: an element that only holds others is not given, and what is in it stands under the nearest one that is; `under`
/// gives an element with all that is in it and nothing after it.
#[test]
fn rs4_the_elements_are_a_tree_without_what_only_holds() {
    let seen = seen(|(), _| {
        col()
            .child(
                col().key("list").role("list").label("Files").child(
                    row().child(
                        row()
                            .key("row")
                            .role("listitem")
                            .label("a.ts")
                            .child(text("a.ts"))
                            .child(text("changed")),
                    ),
                ),
            )
            .child(text("after").key("after"))
    });
    let told = |elements: &[Element]| -> Vec<(u32, String)> {
        let words = |e: &Element| {
            e.name
                .clone()
                .or_else(|| e.text.clone())
                .unwrap_or_default()
        };
        elements.iter().map(|e| (e.depth, words(e))).collect()
    };
    let expected = [(0, "Files"), (1, "a.ts"), (2, "changed"), (0, "after")];
    let expected = expected.map(|(depth, words)| (depth, words.to_owned()));
    assert_eq!(
        told(&seen.elements),
        expected,
        "the text of the row is said once"
    );
    assert_eq!(told(seen.under("list").unwrap()), expected[..3]);
    assert_eq!(told(seen.under("row").unwrap()), expected[1..3]);
    assert_eq!(seen.under("missing"), None);
}

/// RS-4: what is selected and what is checked is said where the view says it (`webcyclone_view_api::Says`).
#[test]
fn rs4_an_element_says_that_it_is_selected_or_checked() {
    let seen = seen(|(), _| {
        let tab = |key: &str| {
            row()
                .key(key.to_owned())
                .role("tab")
                .label(key.to_owned())
                .w(40.)
                .h(10.)
        };
        let check = |key: &str| tab(key).role("checkbox");
        col()
            .child(tab("front").says_selected(true))
            .child(tab("behind").says_selected(false))
            .child(check("on").says_checked(true))
            .child(check("off").says_checked(false))
    });
    let states = ["front", "behind", "on", "off"].map(|id| {
        let element = with_id(&seen, id);
        (element.selected, element.checked)
    });
    assert_eq!(
        states,
        [
            (true, None),
            (false, None),
            (false, Some(true)),
            (false, Some(false))
        ]
    );
}

/// RS-4: a window the system does not draw has no picture, and says so at once.
#[test]
fn rs4_a_window_nobody_sees_has_no_picture() {
    let mut tx = Tx {
        window_hidden: true,
        ..Tx::default()
    };
    let answered = Rc::new(RefCell::new(None));
    let put = answered.clone();
    picture(None, &mut tx, move |picture| {
        *put.borrow_mut() = Some(picture.map(|_| ()));
    });
    assert_eq!(answered.take(), Some(Err(NoPicture::NotSeen)));
}

/// A frame of `width` × `height` pixels, two a point; the red of a pixel is its column, the green its row.
fn frame(width: u32, height: u32) -> FramePixels {
    let pixels = (0..height).flat_map(|y| (0..width).map(move |x| [x as u8, y as u8, 0, 255]));
    FramePixels {
        width,
        height,
        scale: 2.,
        rgba: Arc::from(pixels.flatten().collect::<Vec<u8>>()),
    }
}

/// The pixels of a picture that were painted over, by column and row, and the first pixel.
fn painted(cut: &Cut) -> (Vec<(usize, usize)>, [u8; 4]) {
    let width = cut.frame.width as usize;
    let pixels = cut.frame.rgba.as_chunks::<4>().0;
    let gray = pixels
        .iter()
        .enumerate()
        .filter(|(_, pixel)| **pixel == [128, 128, 128, 255]);
    let places = gray.map(|(at, _)| (at % width, at / width)).collect();
    (places, pixels[0])
}

/// RS-4, SEC-1: what an agent does not read is painted over, to whole pixels outwards, and nothing else is.
#[test]
fn rs4_sec1_a_picture_is_painted_over_where_it_is_withheld() {
    let cut = Picture {
        frame: frame(8, 6),
        part: None,
        // From the pixel 2.5 to the pixel 4.5 across, from 1 to 2 down.
        withheld: vec![[1.25, 0.5, 1., 0.5]],
        underlay: [0; 3],
    }
    .cut()
    .unwrap();
    assert_eq!(
        painted(&cut),
        (vec![(2, 1), (3, 1), (4, 1)], [0, 0, 0, 255])
    );
    assert_eq!((cut.frame.width, cut.frame.height), (8, 6));
    assert_eq!(cut.origin, [0., 0.]);
    assert_eq!(cut.withheld.len(), 1);
}

/// RS-4: a picture of an element is its part of the window; what is withheld elsewhere is not said of it, and what
/// reaches into it from outside is painted over in it.
#[test]
fn rs4_sec1_a_part_of_a_picture_has_its_place_and_its_own_withheld() {
    let cut = Picture {
        frame: frame(8, 6),
        part: Some([1., 1., 2., 1.]),
        withheld: vec![[0., 0., 1.5, 1.5], [3.5, 0., 0.5, 3.]],
        underlay: [0; 3],
    }
    .cut()
    .unwrap();
    assert_eq!((cut.frame.width, cut.frame.height), (4, 2));
    assert_eq!(cut.origin, [1., 1.]);
    let (places, _) = painted(&cut);
    assert_eq!(places, [(0, 0)], "the corner that reaches into it");
    assert_eq!(cut.withheld, [[0., 0., 1.5, 1.5]]);
    // The first pixel that is not painted is the one of the window there.
    assert_eq!(cut.frame.rgba[4..8], [3, 2, 0, 255]);
}

/// RS-4: a part without pixels is no picture, not a panic.
#[test]
fn rs4_a_part_without_pixels_is_no_picture() {
    let of = |part| Picture {
        frame: frame(8, 6),
        part: Some(part),
        withheld: Vec::new(),
        underlay: [0; 3],
    };
    assert!(of([1., 1., 0., 0.]).cut().is_none());
    assert!(
        of([90., 1., 5., 5.]).cut().is_none(),
        "outside of the frame"
    );
    assert!(of([0., 0., 4., 3.]).cut().is_some());
}

/// RS-4: where the frame is transparent the picture has the color of the theme: it is opaque, and its texts are readable
/// on whatever it is shown on.
#[test]
fn rs4_a_picture_is_opaque_on_the_color_of_the_theme() {
    let cut = Picture {
        frame: FramePixels {
            width: 3,
            height: 1,
            scale: 1.,
            rgba: Arc::from([200, 100, 0, 255, 200, 100, 0, 0, 200, 100, 0, 102]),
        },
        part: None,
        withheld: Vec::new(),
        underlay: [50, 60, 70],
    }
    .cut()
    .unwrap();
    let pixels = cut.frame.rgba.as_chunks::<4>().0;
    assert_eq!(
        pixels,
        [[200, 100, 0, 255], [50, 60, 70, 255], [110, 76, 42, 255]]
    );
    assert_eq!(bytes(Color::srgb(0x33_66_99)), [0x33, 0x66, 0x99]);
}
