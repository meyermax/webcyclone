//! What the output of a program may make a tab keep and draw (docs/decisions/0063, findings 2, 8, 10 and 12
//! of the second review of stage 3): one place for the numbers.
//!
//! `vte` keeps an OSC sequence (a title, a hyperlink, a clipboard text) in a vector without a limit until it
//! ends, and `alacritty_terminal` keeps the title and every combining mark of a cell as it came. A program
//! that never ends an OSC, writes a title of megabytes or a million marks on one letter took gigabytes and
//! half a second of every frame. [`OutputFilter`] cuts an OSC sequence before the parser sees it; the marks
//! are cut where the frame copies the screen (`session::snapshot`).

use std::borrow::Cow;

/// The longest OSC sequence the parser gets, in bytes: a hyperlink, a color or a notification is under a
/// kilobyte; a text that a program copies with OSC 52 (when the setting lets it) is base64, so a megabyte is
/// about 750 KB of text — a long log. The parser of a tab keeps at most this much.
pub const OSC_LIMIT: usize = 1024 * 1024;

/// The longest title (OSC 0, 1, 2), in bytes. A shell sets `user@host: ~/directory` or the command it runs —
/// tens of characters; the tab shows a few dozen. `alacritty_terminal` keeps up to 4096 titles on its stack
/// (CSI 22 t): with this limit, 4 MiB at most.
pub const TITLE_LIMIT: usize = 1024;

/// The combining marks of one cell that a frame copies and draws. The Stream-Safe Text Format of Unicode
/// (UAX #15) allows 30 non-starters in a row; no script needs more, and more only make a frame slow.
pub const MARKS_LIMIT: usize = 30;

/// The clusters the glyph cache of a window keeps in its newer generation before the older one goes (finding
/// 10): a screen of 200 × 50 has 10 000 cells but rarely more than a few hundred different clusters; a
/// thousand bytes or so each, a few megabytes at most for both generations.
pub const GLYPH_CACHE: usize = 4096;

/// The clusters a frame may shape that the cache does not have: each costs the text system of the platform
/// tens of microseconds and a new glyph in the atlas of GPUI. A screen of new clusters (a stream of
/// characters of many scripts) is drawn over a few frames instead of one frame of tens of milliseconds.
pub const NEW_CLUSTERS_PER_FRAME: usize = 64;

/// Where the output is between two parts: outside an OSC sequence (after an ESC or not) or inside one.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum State {
    #[default]
    Outside,
    /// An ESC came: `]` starts an OSC sequence. The parser stays here over C0 controls, as `vte` does.
    Escape,
    Osc {
        /// Bytes of the sequence given to the parser.
        kept: usize,
        /// The number before the first `;`, while it is read; then whether it is a title.
        number: Number,
        /// The limit was reached: the rest is dropped up to the end of the sequence.
        dropping: bool,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Number {
    Reading(u32),
    Title,
    Other,
}

/// Cuts the OSC sequences of a stream at their limits, at the start of a character, and lets everything
/// else through as it is. The end of a cut sequence (BEL, ESC, CAN, SUB) still reaches the parser, so it
/// ends the sequence as the program meant.
#[derive(Debug, Default)]
pub struct OutputFilter {
    state: State,
}

impl OutputFilter {
    /// The part as the parser gets it: borrowed when nothing was cut.
    pub fn filter<'a>(&mut self, bytes: &'a [u8]) -> Cow<'a, [u8]> {
        let mut cut: Option<Vec<u8>> = None;
        for (at, &byte) in bytes.iter().enumerate() {
            let keep = self.step(byte);
            match (&mut cut, keep) {
                (Some(cut), true) => cut.push(byte),
                (Some(_), false) => {}
                (None, true) => {}
                (None, false) => cut = Some(bytes[..at].to_vec()),
            }
        }
        match cut {
            Some(cut) => Cow::Owned(cut),
            None => Cow::Borrowed(bytes),
        }
    }

    /// One byte: whether the parser gets it.
    fn step(&mut self, byte: u8) -> bool {
        match self.state {
            State::Outside => {
                if byte == 0x1b {
                    self.state = State::Escape;
                }
                true
            }
            State::Escape => {
                self.state = match byte {
                    b']' => State::Osc {
                        kept: 0,
                        number: Number::Reading(0),
                        dropping: false,
                    },
                    // CAN and SUB end the escape; another ESC or a C0 control keeps it, as in `vte`.
                    0x18 | 0x1a => State::Outside,
                    0x00..=0x1f | 0x7f => State::Escape,
                    _ => State::Outside,
                };
                true
            }
            State::Osc {
                kept,
                number,
                dropping,
            } => {
                match byte {
                    0x07 | 0x18 | 0x1a => {
                        self.state = State::Outside;
                        return true;
                    }
                    0x1b => {
                        self.state = State::Escape;
                        return true;
                    }
                    _ => {}
                }
                if dropping {
                    return false;
                }
                let number = match number {
                    Number::Reading(value) => match byte {
                        b'0'..=b'9' => {
                            Number::Reading(value.saturating_mul(10) + u32::from(byte - b'0'))
                        }
                        b';' if value <= 2 => Number::Title,
                        _ => Number::Other,
                    },
                    known => known,
                };
                let limit = match number {
                    Number::Title => TITLE_LIMIT,
                    Number::Reading(_) | Number::Other => OSC_LIMIT,
                };
                // A character is not cut in two: the cut comes before the first byte of one that may not fit.
                let starts_a_character = !(0x80..0xc0).contains(&byte);
                if starts_a_character && kept + 4 > limit {
                    self.state = State::Osc {
                        kept,
                        number,
                        dropping: true,
                    };
                    return false;
                }
                self.state = State::Osc {
                    kept: kept + 1,
                    number,
                    dropping: false,
                };
                true
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn filtered(parts: &[&[u8]]) -> Vec<u8> {
        let mut filter = OutputFilter::default();
        parts
            .iter()
            .flat_map(|part| filter.filter(part).into_owned())
            .collect()
    }

    /// REL-1 (finding 8 of the review B): an OSC sequence is cut at its limit, whatever the parts, and its
    /// end still comes; what is around it is untouched and is not copied.
    #[test]
    fn rel1_an_osc_sequence_is_cut_at_its_limit_and_ends() {
        let mut long = b"\x1b]8;;http://x/".to_vec();
        long.extend(vec![b'a'; OSC_LIMIT * 3]);
        long.extend(b"\x07after");
        let parts: Vec<&[u8]> = long.chunks(64 * 1024).collect();
        let out = filtered(&parts);
        assert!(
            out.len() <= OSC_LIMIT + 2 + b"\x07after".len(),
            "the parser got {} bytes of an OSC of {}",
            out.len(),
            long.len()
        );
        assert!(out.ends_with(b"\x07after"), "the end of the sequence");
        let plain = b"\x1b[31mred\x1b[0m \x1b]0;title\x07 text".to_vec();
        let mut filter = OutputFilter::default();
        assert!(
            matches!(filter.filter(&plain), Cow::Borrowed(_)),
            "nothing cut, nothing copied"
        );
    }

    /// REL-1 (finding 12): a title has its own, smaller limit; it is cut before a character, not in it; ESC \
    /// ends it too, and the next sequence is whole.
    #[test]
    fn rel1_a_title_is_cut_before_a_character() {
        let mut title = b"\x1b]2;".to_vec();
        title.extend("я".repeat(TITLE_LIMIT).into_bytes());
        title.extend(b"\x1b\\\x1b]1337;whole\x07");
        let out = filtered(&[&title]);
        let end = out.windows(2).position(|pair| pair == b"\x1b\\").unwrap();
        let kept = &out[4..end];
        assert!(
            kept.len() <= TITLE_LIMIT,
            "{} bytes of the title",
            kept.len()
        );
        assert!(
            std::str::from_utf8(kept).is_ok(),
            "a whole number of characters"
        );
        assert!(out.ends_with(b"\x1b\\\x1b]1337;whole\x07"));
    }

    /// The parser's rule for the start: ESC ] after C0 controls between them starts a sequence too; ESC ( ]
    /// does not.
    #[test]
    fn rel1_the_start_of_an_osc_sequence_as_the_parser_sees_it() {
        let mut long = b"\x1b\n]0;".to_vec();
        long.extend(vec![b'a'; TITLE_LIMIT * 2]);
        assert!(filtered(&[&long]).len() < TITLE_LIMIT + 8);
        let mut not = b"\x1b(]0;".to_vec();
        not.extend(vec![b'a'; TITLE_LIMIT * 2]);
        assert_eq!(filtered(&[&not]).len(), not.len());
    }
}
