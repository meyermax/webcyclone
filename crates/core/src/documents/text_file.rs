//! What a text file has besides its text, and how it is written back: the encoding, the byte order mark
//! and the line breaks (ED-5, UI-7).
//!
//! The text of a document has `\n` for every line break: the editor breaks lines there only, and Enter
//! types `\n`. The file keeps the one it had; in a file with several kinds of them the first one wins
//! (`docs/decisions/0024`).

/// How the characters of a file are bytes. Files in other encodings are not opened: changing them would
/// be the only way to show them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Encoding {
    Utf8,
    /// UTF-8 that starts with the byte order mark `EF BB BF`.
    Utf8WithBom,
    /// With the byte order mark: without it UTF-16 cannot be told from binary data.
    Utf16Le,
    Utf16Be,
}

impl Encoding {
    /// The name the status bar shows (UI-7). Names of standards, not words to translate.
    pub fn name(self) -> &'static str {
        match self {
            Self::Utf8 => "UTF-8",
            Self::Utf8WithBom => "UTF-8 with BOM",
            Self::Utf16Le => "UTF-16 LE",
            Self::Utf16Be => "UTF-16 BE",
        }
    }

    fn byte_order_mark(self) -> &'static [u8] {
        match self {
            Self::Utf8 => &[],
            Self::Utf8WithBom => &[0xEF, 0xBB, 0xBF],
            Self::Utf16Le => &[0xFF, 0xFE],
            Self::Utf16Be => &[0xFE, 0xFF],
        }
    }
}

/// How a line ends in a file.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LineBreak {
    Lf,
    CrLf,
    Cr,
}

impl LineBreak {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Lf => "\n",
            Self::CrLf => "\r\n",
            Self::Cr => "\r",
        }
    }

    /// The name the status bar shows (UI-7).
    pub fn name(self) -> &'static str {
        match self {
            Self::Lf => "LF",
            Self::CrLf => "CRLF",
            Self::Cr => "CR",
        }
    }
}

/// The content of a text file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextFile {
    /// Without the byte order mark, with `\n` for every line break.
    pub text: String,
    pub encoding: Encoding,
    /// The first line break of the file; absent when it has one line.
    pub line_break: Option<LineBreak>,
    /// Whether there are other line breaks too. Written back, they all become one.
    pub mixed_line_breaks: bool,
}

impl TextFile {
    /// The line break the file is written with: its own one; for a file without line breaks or with
    /// several kinds of them, the one `.editorconfig` asks for, otherwise its first one or `\n`.
    pub fn line_break_to_write(&self, wanted: Option<LineBreak>) -> LineBreak {
        match (self.line_break, self.mixed_line_breaks) {
            (Some(own), false) => own,
            (first, _) => wanted.or(first).unwrap_or(LineBreak::Lf),
        }
    }
}

/// Why a file is not opened as a text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotText {
    /// It has zero bytes: an image, an archive, a compiled program, or UTF-16 without a byte order mark.
    Binary,
    /// It is neither UTF-8 nor UTF-16 with a byte order mark.
    UnknownEncoding,
}

/// Reads the bytes of a file. Nothing is lost: [`encode`] makes the same bytes of the result, unless the
/// line breaks were mixed.
pub fn decode(bytes: &[u8]) -> Result<TextFile, NotText> {
    let (encoding, text) = if let Some(rest) = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        (Encoding::Utf8WithBom, utf8(rest)?)
    } else if let Some(rest) = bytes.strip_prefix(&[0xFF, 0xFE]) {
        (Encoding::Utf16Le, utf16(rest, u16::from_le_bytes)?)
    } else if let Some(rest) = bytes.strip_prefix(&[0xFE, 0xFF]) {
        (Encoding::Utf16Be, utf16(rest, u16::from_be_bytes)?)
    } else {
        (Encoding::Utf8, utf8(bytes)?)
    };
    // A text has no zero characters; UTF-32 read as UTF-16 has many.
    if text.contains('\0') {
        return Err(NotText::Binary);
    }
    let (text, line_break, mixed_line_breaks) = with_line_feeds(text);
    Ok(TextFile {
        text,
        encoding,
        line_break,
        mixed_line_breaks,
    })
}

/// The text of a file as it is, line breaks and all, without the byte order mark: for edits of a file that
/// is not open, which change nothing but what they say.
pub fn decode_as_is(bytes: &[u8]) -> Result<(String, Encoding), NotText> {
    let file = decode(bytes)?;
    let start = file.encoding.byte_order_mark().len();
    let text = match file.encoding {
        Encoding::Utf8 | Encoding::Utf8WithBom => utf8(&bytes[start..])?,
        Encoding::Utf16Le => utf16(&bytes[start..], u16::from_le_bytes)?,
        Encoding::Utf16Be => utf16(&bytes[start..], u16::from_be_bytes)?,
    };
    Ok((text, file.encoding))
}

/// The bytes of a text that has the line breaks it should have, with the byte order mark of the encoding.
pub fn encode_as_is(text: &str, encoding: Encoding) -> Vec<u8> {
    let mut bytes = encoding.byte_order_mark().to_vec();
    match encoding {
        Encoding::Utf8 | Encoding::Utf8WithBom => bytes.extend_from_slice(text.as_bytes()),
        Encoding::Utf16Le => bytes.extend(text.encode_utf16().flat_map(u16::to_le_bytes)),
        Encoding::Utf16Be => bytes.extend(text.encode_utf16().flat_map(u16::to_be_bytes)),
    }
    bytes
}

/// The bytes of a text: with this byte order mark and with this line break for every `\n`, `\r\n` and
/// `\r` of it.
pub fn encode(text: &str, encoding: Encoding, line_break: LineBreak) -> Vec<u8> {
    let text = with_line_break(text, line_break);
    let mut bytes = encoding.byte_order_mark().to_vec();
    match encoding {
        Encoding::Utf8 | Encoding::Utf8WithBom => bytes.extend_from_slice(text.as_bytes()),
        Encoding::Utf16Le => bytes.extend(text.encode_utf16().flat_map(u16::to_le_bytes)),
        Encoding::Utf16Be => bytes.extend(text.encode_utf16().flat_map(u16::to_be_bytes)),
    }
    bytes
}

fn utf8(bytes: &[u8]) -> Result<String, NotText> {
    if bytes.contains(&0) {
        return Err(NotText::Binary);
    }
    match std::str::from_utf8(bytes) {
        Ok(text) => Ok(text.to_owned()),
        Err(_) => Err(NotText::UnknownEncoding),
    }
}

fn utf16(bytes: &[u8], unit: fn([u8; 2]) -> u16) -> Result<String, NotText> {
    let (pairs, rest) = bytes.as_chunks::<2>();
    if !rest.is_empty() {
        return Err(NotText::UnknownEncoding);
    }
    let units = pairs.iter().map(|pair| unit(*pair));
    char::decode_utf16(units)
        .collect::<Result<String, _>>()
        .map_err(|_| NotText::UnknownEncoding)
}

/// The text with `\n` for every line break, its first line break and whether there are others.
fn with_line_feeds(text: String) -> (String, Option<LineBreak>, bool) {
    if !text.contains('\r') {
        let line_break = text.contains('\n').then_some(LineBreak::Lf);
        return (text, line_break, false);
    }
    let mut result = String::with_capacity(text.len());
    let mut first = None;
    let mut mixed = false;
    let mut seen = |line_break| match first {
        None => first = Some(line_break),
        Some(first) => mixed |= first != line_break,
    };
    let mut characters = text.chars().peekable();
    while let Some(character) = characters.next() {
        match character {
            '\r' if characters.peek() == Some(&'\n') => {
                characters.next();
                seen(LineBreak::CrLf);
                result.push('\n');
            }
            '\r' => {
                seen(LineBreak::Cr);
                result.push('\n');
            }
            '\n' => {
                seen(LineBreak::Lf);
                result.push('\n');
            }
            character => result.push(character),
        }
    }
    (result, first, mixed)
}

/// Every line break of the text, whatever it is, replaced with this one. The text of the editor may have
/// a `\r` that came with a pasted text.
fn with_line_break(text: &str, line_break: LineBreak) -> std::borrow::Cow<'_, str> {
    if line_break == LineBreak::Lf && !text.contains('\r') {
        return text.into();
    }
    let mut result = String::with_capacity(text.len() + text.len() / 32);
    let mut characters = text.chars().peekable();
    while let Some(character) = characters.next() {
        match character {
            '\r' => {
                if characters.peek() == Some(&'\n') {
                    characters.next();
                }
                result.push_str(line_break.as_str());
            }
            '\n' => result.push_str(line_break.as_str()),
            character => result.push(character),
        }
    }
    result.into()
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEXT: &str = "// 🎉 праздник\nlet 👩‍👩‍👧 = 1;\n";

    fn round_trip(bytes: &[u8]) -> TextFile {
        let file = decode(bytes).unwrap();
        let line_break = file.line_break_to_write(None);
        assert_eq!(
            encode(&file.text, file.encoding, line_break),
            bytes,
            "{file:?}"
        );
        file
    }

    #[test]
    fn ed5_crlf_and_the_byte_order_mark_are_written_back_as_they_were() {
        let crlf = TEXT.replace('\n', "\r\n");
        let file = round_trip(crlf.as_bytes());
        assert_eq!(file.text, TEXT);
        assert_eq!(file.line_break, Some(LineBreak::CrLf));
        assert_eq!(file.encoding, Encoding::Utf8);

        let with_bom = [&[0xEF, 0xBB, 0xBF], crlf.as_bytes()].concat();
        let file = round_trip(&with_bom);
        assert_eq!(file.text, TEXT, "the mark is not a part of the text");
        assert_eq!(file.encoding, Encoding::Utf8WithBom);

        let lf = round_trip(TEXT.as_bytes());
        assert_eq!(
            (lf.line_break, lf.mixed_line_breaks),
            (Some(LineBreak::Lf), false)
        );
        let cr = round_trip(TEXT.replace('\n', "\r").as_bytes());
        assert_eq!(
            (cr.text.as_str(), cr.line_break),
            (TEXT, Some(LineBreak::Cr))
        );
        let one_line = round_trip("без перевода строки".as_bytes());
        assert_eq!(one_line.line_break, None);
        round_trip(b"");
    }

    #[test]
    fn ed5_utf16_with_the_byte_order_mark_is_read_and_written_back() {
        let crlf = TEXT.replace('\n', "\r\n");
        let little: Vec<u8> = [0xFF, 0xFE]
            .into_iter()
            .chain(crlf.encode_utf16().flat_map(u16::to_le_bytes))
            .collect();
        let file = round_trip(&little);
        assert_eq!(
            (file.text.as_str(), file.encoding, file.line_break),
            (TEXT, Encoding::Utf16Le, Some(LineBreak::CrLf))
        );
        let big: Vec<u8> = [0xFE, 0xFF]
            .into_iter()
            .chain(TEXT.encode_utf16().flat_map(u16::to_be_bytes))
            .collect();
        assert_eq!(round_trip(&big).encoding, Encoding::Utf16Be);
    }

    #[test]
    fn ed5_what_is_not_a_text_is_refused_and_not_changed() {
        assert_eq!(
            decode(b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR"),
            Err(NotText::Binary)
        );
        let without_mark: Vec<u8> = TEXT.encode_utf16().flat_map(u16::to_le_bytes).collect();
        assert_eq!(decode(&without_mark), Err(NotText::Binary));
        // Latin-1, Windows-1251.
        assert_eq!(decode(b"Gr\xfc\xdfe"), Err(NotText::UnknownEncoding));
        assert_eq!(
            decode(b"\xcf\xf0\xe8\xe2\xe5\xf2"),
            Err(NotText::UnknownEncoding)
        );
        assert_eq!(decode(&[0xFF, 0xFE, 0x41]), Err(NotText::UnknownEncoding));
        // An unpaired surrogate.
        assert_eq!(
            decode(&[0xFF, 0xFE, 0x00, 0xD8]),
            Err(NotText::UnknownEncoding)
        );
        // UTF-32 with its mark looks like UTF-16 with zero characters.
        let utf32 = [0xFF, 0xFE, 0, 0, b'a', 0, 0, 0];
        assert_eq!(decode(&utf32), Err(NotText::Binary));
    }

    #[test]
    fn ed5_mixed_line_breaks_become_the_first_one() {
        let file = decode(b"one\r\ntwo\nthree\rfour").unwrap();
        assert_eq!(file.text, "one\ntwo\nthree\nfour");
        assert_eq!(
            (file.line_break, file.mixed_line_breaks),
            (Some(LineBreak::CrLf), true)
        );
        let written = encode(&file.text, file.encoding, file.line_break_to_write(None));
        assert_eq!(written, b"one\r\ntwo\r\nthree\r\nfour");
        // `.editorconfig` decides for a mixed file and for one without line breaks.
        let wanted = Some(LineBreak::Lf);
        assert_eq!(file.line_break_to_write(wanted), LineBreak::Lf);
        let one_line = decode(b"one").unwrap();
        assert_eq!(one_line.line_break_to_write(wanted), LineBreak::Lf);
        assert_eq!(
            one_line.line_break_to_write(Some(LineBreak::CrLf)),
            LineBreak::CrLf
        );
        // A file with one kind keeps it.
        let crlf = decode(b"one\r\ntwo").unwrap();
        assert_eq!(crlf.line_break_to_write(wanted), LineBreak::CrLf);
    }

    #[test]
    fn pl7_a_file_that_is_not_open_is_changed_as_it_is() {
        let bytes = [b"\xef\xbb\xbf".as_slice(), b"one\r\ntwo\rthree\n"].concat();
        let (text, encoding) = decode_as_is(&bytes).unwrap();
        assert_eq!(text, "one\r\ntwo\rthree\n", "the line breaks stay");
        assert_eq!(encoding, Encoding::Utf8WithBom);
        assert_eq!(encode_as_is(&text, encoding), bytes);
        let utf16: Vec<u8> = [0xFE, 0xFF]
            .into_iter()
            .chain("a\r\nб".encode_utf16().flat_map(u16::to_be_bytes))
            .collect();
        let (text, encoding) = decode_as_is(&utf16).unwrap();
        assert_eq!((text.as_str(), encoding), ("a\r\nб", Encoding::Utf16Be));
        assert_eq!(encode_as_is(&text, encoding), utf16);
        assert_eq!(decode_as_is(b"\0"), Err(NotText::Binary));
    }

    #[test]
    fn ed5_a_pasted_carriage_return_is_written_as_the_line_break_of_the_file() {
        let written = encode("a\r\nb\rc\nd", Encoding::Utf8, LineBreak::CrLf);
        assert_eq!(written, b"a\r\nb\r\nc\r\nd");
        let written = encode("a\r\nb\rc\nd", Encoding::Utf8, LineBreak::Lf);
        assert_eq!(written, b"a\nb\nc\nd");
        assert_eq!(encode("a\nb", Encoding::Utf8, LineBreak::Cr), b"a\rb");
    }

    #[test]
    fn ui7_the_encoding_and_the_line_break_have_names() {
        let names = [
            Encoding::Utf8,
            Encoding::Utf8WithBom,
            Encoding::Utf16Le,
            Encoding::Utf16Be,
        ]
        .map(Encoding::name);
        assert_eq!(names, ["UTF-8", "UTF-8 with BOM", "UTF-16 LE", "UTF-16 BE"]);
        let names = [LineBreak::Lf, LineBreak::CrLf, LineBreak::Cr].map(LineBreak::name);
        assert_eq!(names, ["LF", "CRLF", "CR"]);
    }
}
