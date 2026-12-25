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

/// The longest mark of a command (OSC 133) and answer of the shell ([`OWN_MARK`]), in bytes: a command that a person
/// typed, or five hundred completions with what the shell says of each. A longer one says nothing.
pub const MARK_LIMIT: usize = 256 * 1024;

/// The OSC that the terminals and the shells mark the commands with, and the one of the script that the terminal gives
/// its own shell (U29, docs/decisions/0190).
const COMMAND_MARK: u32 = 133;
const OWN_MARK: u32 = 7747;

/// A mark of the shell in a part of the output.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RawMark {
    /// How many bytes of the part, as the parser gets it, come before what the mark is about.
    pub at: usize,
    /// It is of the script of the terminal and not one that every shell may write.
    pub is_own: bool,
    pub text: Vec<u8>,
}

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
    /// A mark of the shell: the filter keeps its text, and the parser gets the number alone.
    Mark {
        is_own: bool,
    },
    Other,
}

/// Cuts the OSC sequences of a stream at their limits, at the start of a character, and lets everything
/// else through as it is. The end of a cut sequence (BEL, ESC, CAN, SUB) still reaches the parser, so it
/// ends the sequence as the program meant. Where a sequence starts and ends is the automaton of `vte` 0.15:
/// in every state ESC leads to its state Escape, CAN and SUB to the ground, and only `]` in Escape starts an
/// OSC; in Escape the parser stays over the C0 controls, DEL and the bytes 0x80–0xFF (review C of stage 3,
/// finding 5: `ESC 0x80 ]` started an OSC that the filter did not see). The fuzz test of this module checks it
/// against the parser itself.
#[derive(Debug)]
pub struct OutputFilter {
    state: State,
    osc_limit: usize,
    title_limit: usize,
    /// The text of the mark that is being read, and whether it is over its limit.
    mark: Vec<u8>,
    is_too_long: bool,
    /// The mark that the last byte ended.
    ended: Option<bool>,
    marks: Vec<RawMark>,
}

impl Default for OutputFilter {
    fn default() -> Self {
        Self {
            state: State::default(),
            osc_limit: OSC_LIMIT,
            title_limit: TITLE_LIMIT,
            mark: Vec::new(),
            is_too_long: false,
            ended: None,
            marks: Vec::new(),
        }
    }
}

impl OutputFilter {
    /// The same with other limits: for the tests, which cannot write megabytes per case.
    #[cfg(test)]
    fn with_limits(osc_limit: usize, title_limit: usize) -> Self {
        Self {
            osc_limit,
            title_limit,
            ..Self::default()
        }
    }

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
            if let Some(is_own) = self.ended.take() {
                self.marks.push(RawMark {
                    at: cut.as_ref().map_or(at + 1, Vec::len),
                    is_own,
                    text: std::mem::take(&mut self.mark),
                });
            }
        }
        match cut {
            Some(cut) => Cow::Owned(cut),
            None => Cow::Borrowed(bytes),
        }
    }

    /// The marks of the shell in the last part, in their order.
    pub fn take_marks(&mut self) -> Vec<RawMark> {
        std::mem::take(&mut self.marks)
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
                    // CAN and SUB end the escape; another ESC, a C0 control, DEL and a byte that is not
                    // ASCII keep it, as in `vte` (`advance_esc`: they do nothing there).
                    0x18 | 0x1a => State::Outside,
                    0x00..=0x1f | 0x7f..=0xff => State::Escape,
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
                    0x07 | 0x18 | 0x1a | 0x1b => {
                        self.state = match byte {
                            0x1b => State::Escape,
                            _ => State::Outside,
                        };
                        // CAN and SUB take back what they end.
                        if let Number::Mark { is_own } = number
                            && matches!(byte, 0x07 | 0x1b)
                            && !self.is_too_long
                        {
                            self.ended = Some(is_own);
                        }
                        return true;
                    }
                    _ => {}
                }
                if dropping {
                    return false;
                }
                if let Number::Mark { .. } = number {
                    // The parser passes over the controls in a sequence too.
                    if byte >= 0x20 {
                        self.is_too_long |= self.mark.len() == MARK_LIMIT;
                        if !self.is_too_long {
                            self.mark.push(byte);
                        }
                    }
                    return false;
                }
                let number = match number {
                    Number::Reading(value) => match byte {
                        b'0'..=b'9' => {
                            Number::Reading(value.saturating_mul(10) + u32::from(byte - b'0'))
                        }
                        b';' if value <= 2 => Number::Title,
                        b';' if value == COMMAND_MARK || value == OWN_MARK => {
                            self.mark.clear();
                            self.is_too_long = false;
                            Number::Mark {
                                is_own: value == OWN_MARK,
                            }
                        }
                        _ => Number::Other,
                    },
                    known => known,
                };
                let limit = match number {
                    Number::Title => self.title_limit,
                    Number::Reading(_) | Number::Mark { .. } | Number::Other => self.osc_limit,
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

    /// U29, UI-151: the marks of the shell come out with their places, whatever the parts; the parser gets the numbers alone,
    /// and what is not such a mark, was taken back or is too long is none.
    #[test]
    fn u29_the_marks_of_the_shell_come_out_with_their_places() {
        let stream =
            b"one\x1b]133;A\x07two\x1b]133;C;cmdline_url=ls %0A\n\x1b\\three\x1b]7747;t;B\x07\
            \x1b]133;D\x18\x1b]1337;A\x07\x1b]133\x07end";
        let mark = |at, is_own, text: &str| RawMark {
            at,
            is_own,
            text: text.into(),
        };
        let mut whole = OutputFilter::default();
        let out = whole.filter(stream).into_owned();
        let shown = b"one\x1b]133;\x07two\x1b]133;\x1b\\three\x1b]7747;\x07\x1b]133;\x18\x1b]1337;A\x07\x1b]133\x07end";
        assert_eq!(
            out.escape_ascii().to_string(),
            shown.escape_ascii().to_string()
        );
        assert_eq!(
            whole.take_marks(),
            [
                mark(10, false, "A"),
                mark(20, false, "C;cmdline_url=ls %0A"),
                mark(34, true, "t;B"),
            ]
        );
        assert_eq!(whole.take_marks(), []);

        // One that was taken back leaves nothing to the next one.
        let mut again = OutputFilter::default();
        again.filter(b"\x1b]133;C;cmdline_url=ls\x18\x1b]133;A\x07");
        let texts = again.take_marks().into_iter().map(|mark| mark.text);
        assert_eq!(texts.collect::<Vec<_>>(), [b"A".to_vec()]);

        // Byte by byte: a mark ends in the part of its last byte.
        let mut cut = OutputFilter::default();
        let mut found = Vec::new();
        for byte in stream.chunks(1) {
            cut.filter(byte);
            found.extend(cut.take_marks());
        }
        let texts = ["A", "C;cmdline_url=ls %0A", "t;B"];
        assert_eq!(found, texts.map(|text| mark(1, text == "t;B", text)));

        let of = |length: usize| {
            let mut filter = OutputFilter::default();
            let long = [b"\x1b]133;", &vec![b'a'; length][..], b"\x07"].concat();
            let out = filter.filter(&long).len();
            (out, filter.take_marks().len(), filter.mark.capacity())
        };
        assert_eq!(of(MARK_LIMIT).1, 1);
        let (out, marks, kept) = of(MARK_LIMIT * 4);
        assert_eq!((out, marks), (7, 0));
        assert!(
            kept <= MARK_LIMIT * 2,
            "{kept} bytes of a mark that says nothing"
        );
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

    /// What `vte` did with a stream: every event but the contents of the OSC sequences, and the lengths of the
    /// OSC sequences it ended (all of their parameters, and the first two of a title).
    #[derive(Default)]
    struct Events {
        other: Vec<String>,
        oscs: Vec<(usize, bool)>,
    }

    impl alacritty_terminal::vte::Perform for Events {
        fn print(&mut self, c: char) {
            self.other.push(format!("print {c:?}"));
        }

        fn execute(&mut self, byte: u8) {
            self.other.push(format!("execute {byte:#x}"));
        }

        fn hook(
            &mut self,
            params: &alacritty_terminal::vte::Params,
            intermediates: &[u8],
            ignore: bool,
            action: char,
        ) {
            self.other.push(format!(
                "hook {params:?} {intermediates:?} {ignore} {action:?}"
            ));
        }

        fn put(&mut self, byte: u8) {
            self.other.push(format!("put {byte:#x}"));
        }

        fn unhook(&mut self) {
            self.other.push("unhook".into());
        }

        fn osc_dispatch(&mut self, params: &[&[u8]], _bell_terminated: bool) {
            let length = params.iter().map(|param| param.len() + 1).sum::<usize>();
            let is_title = matches!(params.first(), Some(&(b"0" | b"1" | b"2")));
            self.oscs.push((length.saturating_sub(1), is_title));
            self.other.push("osc".into());
        }

        fn csi_dispatch(
            &mut self,
            params: &alacritty_terminal::vte::Params,
            intermediates: &[u8],
            ignore: bool,
            action: char,
        ) {
            self.other.push(format!(
                "csi {params:?} {intermediates:?} {ignore} {action:?}"
            ));
        }

        fn esc_dispatch(&mut self, intermediates: &[u8], ignore: bool, byte: u8) {
            self.other
                .push(format!("esc {intermediates:?} {ignore} {byte:#x}"));
        }
    }

    /// The events of `vte` for the stream in its parts, through the filter or not.
    fn parsed(parts: &[Vec<u8>], filter: Option<&mut OutputFilter>) -> Events {
        let mut parser = alacritty_terminal::vte::Parser::new();
        let mut events = Events::default();
        match filter {
            Some(filter) => {
                for part in parts {
                    parser.advance(&mut events, &filter.filter(part));
                }
            }
            None => {
                for part in parts {
                    parser.advance(&mut events, part);
                }
            }
        }
        events
    }

    /// A stream of the bytes that matter to the automaton — ESC, `]`, the ends, the starts of the other
    /// sequences, digits and `;`, bytes 0x80–0xFF and the ones of UTF-8 — and runs of text, in parts that
    /// cut it anywhere.
    fn stream(seed: &mut u64) -> Vec<Vec<u8>> {
        let mut next = || {
            *seed ^= *seed << 13;
            *seed ^= *seed >> 7;
            *seed ^= *seed << 17;
            *seed
        };
        const BYTES: &[u8] = &[
            0x1b, b']', b']', b'0', b'2', b'7', b'8', b';', b';', 0x07, 0x18, 0x1a, b'[', b'P',
            b'X', b'^', b'_', b'\\', b'(', b' ', 0x7f, 0x80, 0x9c, 0x9d, 0xc2, 0xd0, 0xb8, 0xe2,
            0xff, b'\n', b'a', b'm', b'H',
        ];
        let length = 1 + (next() % 160) as usize;
        let mut bytes = Vec::with_capacity(length);
        while bytes.len() < length {
            match next() % 6 {
                0 => bytes.extend(std::iter::repeat_n(b'x', (next() % 90) as usize)),
                1 => bytes.extend_from_slice("я".repeat((next() % 30) as usize).as_bytes()),
                _ => bytes.push(BYTES[(next() % BYTES.len() as u64) as usize]),
            }
        }
        let mut parts = Vec::new();
        let mut rest = bytes.as_slice();
        while !rest.is_empty() {
            let cut = 1 + (next() % rest.len() as u64) as usize;
            parts.push(rest[..cut].to_vec());
            rest = &rest[cut..];
        }
        parts
    }

    /// REL-1, AR-4 (review C of stage 3, finding 5): the filter agrees with `vte` itself on where an OSC sequence
    /// is. On random streams cut into random parts, with limits small enough to be reached: every OSC the parser
    /// ends after the filter is within its limit, and everything that is not the inside of an OSC — the text,
    /// the controls, the other sequences, the number of OSC sequences — is what the parser makes of the stream
    /// without the filter.
    #[test]
    fn rel1_the_filter_cuts_the_osc_sequences_that_vte_sees_and_nothing_else() {
        let (osc_limit, title_limit) = (48, 12);
        let mut seed = 0x9e37_79b9_7f4a_7c15_u64;
        for case in 0..40_000 {
            let parts = stream(&mut seed);
            let mut filter = OutputFilter::with_limits(osc_limit, title_limit);
            let filtered = parsed(&parts, Some(&mut filter));
            let plain = parsed(&parts, None);
            let bytes: Vec<u8> = parts.concat();
            for &(length, is_title) in &filtered.oscs {
                let limit = if is_title { title_limit } else { osc_limit };
                assert!(
                    length <= limit,
                    "case {case}: the parser ended an OSC of {length} bytes over the limit {limit} after the filter: {bytes:?}"
                );
            }
            assert_eq!(
                filtered.other, plain.other,
                "case {case}: the filter changed what is not inside an OSC: {bytes:?}"
            );
        }
    }

    /// The same with the bytes of the finding: ESC, a byte of 0x80 or more, `]`.
    #[test]
    fn rel1_an_osc_after_esc_and_a_byte_that_is_not_ascii_is_cut_too() {
        for start in [&b"\x1b\x80]0;"[..], b"\x1b\xff]2;", b"\x1b\x7f]8;;"] {
            let mut long = start.to_vec();
            long.extend(vec![b'a'; OSC_LIMIT * 2]);
            long.push(0x07);
            let out = filtered(&[&long]);
            assert!(
                out.len() <= OSC_LIMIT + start.len() + 1,
                "{start:?}: the parser got {} bytes of an OSC of {}",
                out.len(),
                long.len()
            );
        }
    }
}
