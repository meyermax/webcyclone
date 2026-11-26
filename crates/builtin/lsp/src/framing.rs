//! `Content-Length` framing of the base protocol, from the client of stage 0 (`prototype/stage0`).
//!
//! Pure bytes: the parts of the output of the server come in any split, also inside a character.

use std::fmt;

/// Headers longer than this mean that the stream is not the protocol at all.
const MAX_HEADER: usize = 8 * 1024;

/// A corrupted length must not make the client take memory without limit.
const MAX_BODY: usize = 256 * 1024 * 1024;

const HEADER_END: &[u8] = b"\r\n\r\n";

/// A body in its frame.
pub(crate) fn frame(body: &[u8]) -> Vec<u8> {
    let mut frame = format!("Content-Length: {}\r\n\r\n", body.len()).into_bytes();
    frame.extend_from_slice(body);
    frame
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum FrameError {
    HeaderTooLong,
    MalformedHeader(String),
    MissingLength,
    InvalidLength(String),
    BodyTooLarge(usize),
}

impl fmt::Display for FrameError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::HeaderTooLong => write!(f, "no end of the headers within {MAX_HEADER} bytes"),
            Self::MalformedHeader(line) => write!(f, "the header {line:?} is not `Name: value`"),
            Self::MissingLength => write!(f, "the headers have no Content-Length"),
            Self::InvalidLength(value) => write!(f, "the Content-Length {value:?} is not a number"),
            Self::BodyTooLarge(length) => {
                write!(f, "the Content-Length {length} is over {MAX_BODY} bytes")
            }
        }
    }
}

/// Takes bytes in any split and gives whole bodies. After an error the place in the stream is lost: the
/// connection ends.
#[derive(Default)]
pub(crate) struct Decoder {
    buffer: Vec<u8>,
    /// The length of the headers and of the body of the frame that is coming.
    current: Option<(usize, usize)>,
}

impl Decoder {
    pub(crate) fn push(&mut self, bytes: &[u8]) {
        self.buffer.extend_from_slice(bytes);
    }

    /// The next whole body; `None` until there are enough bytes.
    pub(crate) fn next(&mut self) -> Result<Option<Vec<u8>>, FrameError> {
        let (header, body) = match self.current {
            Some(current) => current,
            None => {
                let Some(header) = header_end(&self.buffer) else {
                    if self.buffer.len() > MAX_HEADER {
                        return Err(FrameError::HeaderTooLong);
                    }
                    return Ok(None);
                };
                let body = content_length(&self.buffer[..header])?;
                self.current = Some((header, body));
                (header, body)
            }
        };
        if self.buffer.len() < header + body {
            return Ok(None);
        }
        let taken = self.buffer[header..header + body].to_vec();
        self.buffer.drain(..header + body);
        self.current = None;
        Ok(Some(taken))
    }
}

fn header_end(buffer: &[u8]) -> Option<usize> {
    let window = &buffer[..buffer.len().min(MAX_HEADER + HEADER_END.len())];
    let start = window
        .windows(HEADER_END.len())
        .position(|bytes| bytes == HEADER_END);
    start.map(|start| start + HEADER_END.len())
}

fn content_length(headers: &[u8]) -> Result<usize, FrameError> {
    let text = String::from_utf8_lossy(headers);
    let headers = std::str::from_utf8(headers)
        .map_err(|_| FrameError::MalformedHeader(text.clone().into_owned()))?;
    let mut length = None;
    for line in headers.split("\r\n").filter(|line| !line.is_empty()) {
        let Some((name, value)) = line.split_once(':') else {
            return Err(FrameError::MalformedHeader(line.to_owned()));
        };
        // Other headers, such as Content-Type, are allowed.
        if name.trim().eq_ignore_ascii_case("content-length") {
            let value = value.trim();
            let parsed: usize = value
                .parse()
                .map_err(|_| FrameError::InvalidLength(value.to_owned()))?;
            if parsed > MAX_BODY {
                return Err(FrameError::BodyTooLarge(parsed));
            }
            length = Some(parsed);
        }
    }
    length.ok_or(FrameError::MissingLength)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bodies(decoder: &mut Decoder) -> Vec<String> {
        let mut bodies = Vec::new();
        while let Some(body) = decoder.next().unwrap() {
            bodies.push(String::from_utf8(body).unwrap());
        }
        bodies
    }

    #[test]
    fn nav2_the_length_counts_bytes() {
        let body = r#"{"text":"привет 👋"}"#;
        let frame = frame(body.as_bytes());
        assert_eq!(
            frame,
            format!("Content-Length: 28\r\n\r\n{body}").as_bytes()
        );
        let mut decoder = Decoder::default();
        decoder.push(&frame);
        assert_eq!(bodies(&mut decoder), [body]);
    }

    #[test]
    fn nav2_a_frame_split_anywhere_is_put_together() {
        let sent = [
            r#"{"id":1,"result":null}"#,
            r#"{"method":"кириллица 🎉"}"#,
            "{}",
        ];
        let stream: Vec<u8> = sent
            .iter()
            .flat_map(|body| frame(body.as_bytes()))
            .collect();
        let mut decoder = Decoder::default();
        let mut got = Vec::new();
        for byte in &stream {
            decoder.push(std::slice::from_ref(byte));
            got.extend(bodies(&mut decoder));
        }
        assert_eq!(got, sent);
        for split in 0..=stream.len() {
            let mut decoder = Decoder::default();
            decoder.push(&stream[..split]);
            let mut got = bodies(&mut decoder);
            decoder.push(&stream[split..]);
            got.extend(bodies(&mut decoder));
            assert_eq!(got, sent, "split at {split}");
        }
    }

    #[test]
    fn nav2_other_headers_and_any_case_are_taken() {
        let mut decoder = Decoder::default();
        decoder.push(b"content-type: application/vscode-jsonrpc; charset=utf-8\r\nCONTENT-LENGTH:  2 \r\n\r\n{}");
        assert_eq!(bodies(&mut decoder), ["{}"]);
    }

    #[test]
    fn rel1_garbage_is_an_error_not_a_panic() {
        for (input, expected) in [
            (&b"Content-Type: x\r\n\r\n{}"[..], FrameError::MissingLength),
            (
                b"Content-Length: twelve\r\n\r\n",
                FrameError::InvalidLength("twelve".into()),
            ),
            (
                b"Content-Length: -1\r\n\r\n",
                FrameError::InvalidLength("-1".into()),
            ),
            (
                b"not a header\r\n\r\n",
                FrameError::MalformedHeader("not a header".into()),
            ),
            (
                b"Content-Length: 999999999999\r\n\r\n",
                FrameError::BodyTooLarge(999_999_999_999),
            ),
        ] {
            let mut decoder = Decoder::default();
            decoder.push(input);
            assert_eq!(decoder.next(), Err(expected));
        }
        let mut decoder = Decoder::default();
        decoder.push(&vec![b'x'; MAX_HEADER]);
        assert_eq!(decoder.next(), Ok(None));
        decoder.push(b"more");
        assert_eq!(decoder.next(), Err(FrameError::HeaderTooLong));
    }
}
