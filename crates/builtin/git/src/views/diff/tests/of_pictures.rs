//! A difference of two pictures (G48, GT-148).

use super::*;

/// Of 4×2 and of 8×2 pixels.
const RED: [u8; 73] = [
    137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 4, 0, 0, 0, 2, 8, 2, 0,
    0, 0, 240, 202, 234, 52, 0, 0, 0, 16, 73, 68, 65, 84, 120, 218, 99, 248, 207, 192, 0, 71, 12,
    200, 28, 0, 111, 170, 7, 249, 104, 221, 175, 167, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96, 130,
];
const BLUE: [u8; 73] = [
    137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 8, 0, 0, 0, 2, 8, 2, 0,
    0, 0, 234, 246, 10, 186, 0, 0, 0, 16, 73, 68, 65, 84, 120, 218, 99, 96, 96, 248, 143, 3, 225,
    144, 0, 0, 126, 193, 15, 241, 60, 214, 61, 49, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96, 130,
];
const LOGO: &str = "logo.png";

fn picture(content: Content) -> Side {
    Side::new(LOGO, Message::new("diff.side.index"), content)
}

/// GT-148: the pictures are beside each other with their sizes; the one of the disk is read by the window, again when the
/// file changes; a side without the file says so, and a file that cannot be read says why.
#[test]
fn g48_gt148_two_pictures_are_beside_each_other() {
    let sides = |old: Content, new: Content| Sides {
        old: picture(old),
        new: picture(new),
        ..sides("", "")
    };
    let source = Fake::new("", "");
    source.set(Ok(sides(Content::Bytes(RED[..].into()), Content::Binary)));
    source.close();
    let (mut rt, _, host) = open(&source, &DiffKey::working(LOGO));
    host.files.borrow_mut().insert(LOGO.into(), BLUE.into());
    source.open();
    let said = |rt: &Runtime<Stage>, old: bool| label(rt, pictures::words_key(old));
    wait_until(&mut rt, "both pictures", |rt| {
        [true, false].map(|old| found(rt, pictures::picture_key(old)).is_some()) == [true, true]
    });
    assert_eq!(said(&rt, true).as_deref(), Some("4×2, 0.1 kB"));
    assert_eq!(said(&rt, false).as_deref(), Some("8×2, 0.1 kB"));
    let place = |rt: &Runtime<Stage>, old: bool| element(rt, pictures::picture_key(old)).rect;
    let (old, new) = (place(&rt, true), place(&rt, false));
    assert_eq!(([old[2], old[3]], [new[2], new[3]]), ([4., 2.], [8., 2.]));
    assert!(old[0] + old[2] < SIZE.0 / 2. && new[0] > SIZE.0 / 2.);
    assert!(found(&rt, "diff-message").is_none());

    host.files.borrow_mut().insert(LOGO.into(), RED.into());
    source.changes.file(LOGO);
    wait_until(&mut rt, "the picture of now", |rt| {
        said(rt, false).as_deref() == Some("4×2, 0.1 kB")
    });

    host.files.borrow_mut().clear();
    source.set(Ok(sides(Content::Absent, Content::Binary)));
    source.changes.everything();
    wait_until(&mut rt, "no old picture", |rt| {
        said(rt, true).as_deref() == Some("No picture")
    });
    assert!(found(&rt, pictures::picture_key(true)).is_none());
    wait_until(&mut rt, "why there is no new one", |rt| {
        said(rt, false).as_deref() == Some("The picture cannot be shown: gone")
    });
}

/// GT-148: what is no picture says that it is binary, as before.
#[test]
fn g48_gt148_another_binary_file_is_said_to_be_one() {
    let source = Fake::new("", "");
    source.set(Ok(Sides {
        old: Side::bytes("a.bin", Message::new("diff.side.index"), b"a\0"),
        new: Side::new("a.bin", Message::new("diff.side.working"), Content::Binary),
        ..sides("", "")
    }));
    let (rt, _, _) = open(&source, &DiffKey::working(PATH));
    let said = label(&rt, "diff-message").unwrap();
    assert!(said.contains("binary"), "{said}");
}
