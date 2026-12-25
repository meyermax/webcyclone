//! The numbers of the viewer of pictures (E49, ED-141, docs/decisions/0177): which files are pictures, how big one is
//! shown, and what is said of it. A scale of 1 shows a pixel of the picture as a point of the window.

use std::path::Path;

/// The scales that Zoom In and Zoom Out go by, as in the reference: twice as big, twice as small.
const STEP: f32 = 2.;
pub const LEAST: f32 = 1. / 64.;
pub const MOST: f32 = 64.;

/// The room left around a picture that is fitted into the tab.
pub const MARGIN: f32 = 16.;

/// From this scale on the pixels are far enough apart for a grid between them.
pub const GRID_FROM: f32 = 4.;

/// The extensions of the pictures the viewer shows.
pub const EXTENSIONS: [&str; 8] = ["png", "jpg", "jpeg", "gif", "webp", "svg", "bmp", "ico"];

/// Whether the file is a picture the viewer shows, by its name.
pub fn is_picture(name: &str) -> bool {
    let extension = Path::new(name).extension();
    let extension = extension.and_then(std::ffi::OsStr::to_str);
    extension.is_some_and(|extension| {
        let mut known = EXTENSIONS.iter();
        known.any(|known| extension.eq_ignore_ascii_case(known))
    })
}

/// An SVG is a text too: its file opens as one, and as a picture by a command.
pub fn is_svg(name: &str) -> bool {
    let extension = Path::new(name).extension();
    extension.is_some_and(|extension| extension.eq_ignore_ascii_case("svg"))
}

/// Whether the file opens in the viewer and not as a text.
pub fn opens_as_one(name: &str) -> bool {
    is_picture(name) && !is_svg(name)
}

/// The scale at which the whole picture is seen in a room: a small one is not made bigger.
pub fn fitted(size: [f32; 2], room: [f32; 2]) -> f32 {
    let along = |at: usize| {
        let room = (room[at] - 2. * MARGIN).max(1.);
        room / size[at].max(1.)
    };
    along(0).min(along(1)).clamp(LEAST, 1.)
}

/// The next scale up or down: the powers of two, whatever the scale is now.
pub fn stepped(scale: f32, is_in: bool) -> f32 {
    // Next to a power of two the scale is that power: a fitted picture has a scale of many digits.
    let power = scale.log2();
    let near = power.round();
    let power = match ((power - near).abs() < 0.01, is_in) {
        (true, true) => near + 1.,
        (true, false) => near - 1.,
        (false, true) => power.ceil(),
        (false, false) => power.floor(),
    };
    STEP.powf(power).clamp(LEAST, MOST)
}

/// The scale after a pinch or a turn of the wheel by `factor`.
pub fn scaled(scale: f32, factor: f32) -> f32 {
    (scale * factor).clamp(LEAST, MOST)
}

/// A picture whose scale changes `from` one `to` another in a room.
#[derive(Clone, Copy, Debug)]
pub struct Zoomed {
    pub size: [f32; 2],
    pub room: [f32; 2],
    pub from: f32,
    pub to: f32,
}

/// Where the viewer is scrolled to after the scale changed, so that what is under the pointer stays there. `scroll`: how
/// far it was scrolled; `at`: the pointer from the corner of the viewport.
pub fn scroll_after(zoomed: Zoomed, scroll: [f32; 2], at: [f32; 2]) -> [f32; 2] {
    let Zoomed {
        size,
        room,
        from,
        to,
    } = zoomed;
    let along = |axis: usize| {
        // A picture that is smaller than the room is in the middle of it.
        let start = |scale: f32| ((room[axis] - size[axis] * scale) / 2.).max(MARGIN);
        let place = (scroll[axis] + at[axis] - start(from)) / from;
        let most = (size[axis] * to + 2. * MARGIN - room[axis]).max(0.);
        (place * to + start(to) - at[axis]).clamp(0., most)
    };
    [along(0), along(1)]
}

/// "1024×768 PNG 100% 12.5 kB", as the reference has it: the size in pixels, the kind of the file, the scale, the size on
/// the disk.
pub fn said(name: &str, size: [f32; 2], bytes: u64, scale: f32) -> String {
    let kind = Path::new(name).extension().unwrap_or_default();
    let kind = kind.to_string_lossy().to_uppercase();
    let [width, height] = size.map(f32::round);
    let percent = scale * 100.;
    let percent = match percent < 10. {
        true => format!("{percent:.1}"),
        false => format!("{percent:.0}"),
    };
    format!("{width}×{height} {kind} {percent}% {}", weight(bytes))
}

/// A size on the disk in the units of the system: a kilobyte is a thousand bytes.
fn weight(bytes: u64) -> String {
    const UNITS: [&str; 3] = ["kB", "MB", "GB"];
    if bytes < 1000 {
        return format!("{bytes} B");
    }
    let mut size = bytes as f64 / 1000.;
    let mut unit = 0;
    while size >= 999.95 && unit + 1 < UNITS.len() {
        size /= 1000.;
        unit += 1;
    }
    format!("{size:.1} {}", UNITS[unit])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn e49_a_picture_is_known_by_its_name() {
        for name in ["a.png", "b/C.JPG", "d.jpeg", "e.gif", "f.webp", "g.svg"] {
            assert!(is_picture(name), "{name}");
        }
        assert!(opens_as_one("a.png") && !opens_as_one("a.svg") && !opens_as_one("a.ts"));
        assert!(is_svg("a/b.SVG") && !is_svg("svg") && !is_svg("a.png"));
        for name in ["png", "a.ts", "a.png.ts", ".gitignore", ""] {
            assert!(!is_picture(name), "{name}");
        }
    }

    #[test]
    fn e49_a_picture_is_fitted_and_never_made_bigger() {
        let room = [432., 232.];
        assert_eq!(fitted([100., 50.], room), 1.);
        // The room without its margins is 400 by 200.
        assert_eq!(fitted([800., 100.], room), 0.5);
        assert_eq!(fitted([800., 800.], room), 0.25);
        assert_eq!(fitted([1e9, 1.], room), LEAST);
        // Before the first layout, and a picture without a size.
        assert!(fitted([10., 10.], [0., 0.]) > 0.);
        assert_eq!(fitted([0., 0.], room), 1.);
    }

    #[test]
    fn e49_the_steps_of_the_scale_are_powers_of_two() {
        assert_eq!(stepped(1., true), 2.);
        assert_eq!(stepped(1., false), 0.5);
        assert_eq!(stepped(0.37, true), 0.5);
        assert_eq!(stepped(0.37, false), 0.25);
        assert_eq!(stepped(0.999, true), 2.);
        assert_eq!(stepped(MOST, true), MOST);
        assert_eq!(stepped(LEAST, false), LEAST);
        assert_eq!(scaled(1., 1.5), 1.5);
        assert_eq!(scaled(MOST, 1.5), MOST);
    }

    #[test]
    fn e49_what_is_under_the_pointer_stays_there() {
        let at = [116., 56.];
        let zoomed = |from, to| Zoomed {
            size: [1000., 1000.],
            room: [400., 400.],
            from,
            to,
        };
        let scroll = scroll_after(zoomed(1., 2.), [20., 0.], at);
        assert_eq!(scroll, [140., 40.]);
        // The same place of the picture is under the pointer.
        let place = |scroll: f32, scale: f32| (scroll + at[0] - MARGIN) / scale;
        assert_eq!(place(20., 1.), place(scroll[0], 2.));
        assert_eq!(scroll_after(zoomed(2., 1.), scroll, at), [20., 0.]);
        // The whole picture is in the room: there is nothing to scroll.
        assert_eq!(scroll_after(zoomed(1., 0.25), [20., 0.], at), [0., 0.]);
        // It was in the middle, and grows from under the pointer.
        let from_the_middle = scroll_after(zoomed(0.25, 2.), [0., 0.], [200., 200.]);
        assert_eq!(from_the_middle, [816., 816.]);
    }

    #[test]
    fn e49_what_is_said_of_a_picture() {
        assert_eq!(
            said("a/b.png", [1024., 768.], 12_480, 1.),
            "1024×768 PNG 100% 12.5 kB"
        );
        assert_eq!(
            said("b.svg", [16., 16.], 999, 0.0625),
            "16×16 SVG 6.2% 999 B"
        );
        assert_eq!(weight(1000), "1.0 kB");
        assert_eq!(weight(999_960), "1.0 MB");
        assert_eq!(weight(3_400_000_000_000), "3400.0 GB");
    }
}
