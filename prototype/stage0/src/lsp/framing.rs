//! `Content-Length` framing of the LSP base protocol.
//!
//! Pure byte handling with no I/O, so it is tested without a server: the
//! reader task feeds whatever chunks the pipe delivers into [`FrameDecoder`].

use std::fmt;

/// Headers longer than this mean the stream is not LSP at all.
const MAX_HEADER_BYTES: usize = 8 * 1024;

/// Upper bound for one message body. A corrupted length must not make the
/// client allocate without limit.
pub const MAX_BODY_BYTES: usize = 256 * 1024 * 1024;

const HEADER_END: &[u8] = b"\r\n\r\n";

/// Wraps a JSON body into one frame.
pub fn encode_frame(body: &[u8]) -> Vec<u8> {
    let mut frame = format!("Content-Length: {}\r\n\r\n", body.len()).into_bytes();
    frame.extend_from_slice(body);
    frame
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FrameError {
    /// No end of headers within [`MAX_HEADER_BYTES`].
    HeaderTooLong,
    /// A header line is not `Name: value` or is not ASCII.
    MalformedHeader(String),
    /// The headers ended without `Content-Length`.
    MissingContentLength,
    /// `Content-Length` is not a non-negative integer.
    InvalidContentLength(String),
    /// `Content-Length` is above [`MAX_BODY_BYTES`].
    BodyTooLarge(usize),
}

impl fmt::Display for FrameError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::HeaderTooLong => {
                write!(f, "no end of headers within {MAX_HEADER_BYTES} bytes")
            }
            Self::MalformedHeader(line) => write!(f, "malformed header line {line:?}"),
            Self::MissingContentLength => write!(f, "headers without Content-Length"),
            Self::InvalidContentLength(value) => write!(f, "invalid Content-Length {value:?}"),
            Self::BodyTooLarge(length) => {
                write!(
                    f,
                    "Content-Length {length} is above the {MAX_BODY_BYTES} byte limit"
                )
            }
        }
    }
}

impl std::error::Error for FrameError {}

/// Incremental decoder: push bytes in any split, take whole bodies out.
///
/// After an error the stream position is lost, so the decoder must be dropped
/// together with the connection.
#[derive(Default)]
pub struct FrameDecoder {
    buffer: Vec<u8>,
    /// Header length and body length of the frame being received.
    current: Option<(usize, usize)>,
}

impl FrameDecoder {
    pub fn push(&mut self, bytes: &[u8]) {
        self.buffer.extend_from_slice(bytes);
    }

    /// Returns the next complete body, or `None` when more bytes are needed.
    pub fn next_frame(&mut self) -> Result<Option<Vec<u8>>, FrameError> {
        let (header_len, body_len) = match self.current {
            Some(current) => current,
            None => {
                let Some(header_len) = find_header_end(&self.buffer) else {
                    if self.buffer.len() > MAX_HEADER_BYTES {
                        return Err(FrameError::HeaderTooLong);
                    }
                    return Ok(None);
                };
                let body_len = parse_content_length(&self.buffer[..header_len])?;
                self.current = Some((header_len, body_len));
                (header_len, body_len)
            }
        };

        let frame_len = header_len + body_len;
        if self.buffer.len() < frame_len {
            return Ok(None);
        }
        let body = self.buffer[header_len..frame_len].to_vec();
        self.buffer.drain(..frame_len);
        self.current = None;
        Ok(Some(body))
    }
}

/// Length of the header block including the blank line, if it is complete.
fn find_header_end(buffer: &[u8]) -> Option<usize> {
    let window = &buffer[..buffer.len().min(MAX_HEADER_BYTES + HEADER_END.len())];
    window
        .windows(HEADER_END.len())
        .position(|bytes| bytes == HEADER_END)
        .map(|start| start + HEADER_END.len())
}

fn parse_content_length(headers: &[u8]) -> Result<usize, FrameError> {
    let headers = std::str::from_utf8(headers)
        .map_err(|_| FrameError::MalformedHeader(String::from_utf8_lossy(headers).into_owned()))?;

    let mut content_length = None;
    for line in headers.split("\r\n").filter(|line| !line.is_empty()) {
        let Some((name, value)) = line.split_once(':') else {
            return Err(FrameError::MalformedHeader(line.to_string()));
        };
        // Other headers (Content-Type) are allowed and ignored.
        if name.trim().eq_ignore_ascii_case("content-length") {
            let value = value.trim();
            let length: usize = value
                .parse()
                .map_err(|_| FrameError::InvalidContentLength(value.to_string()))?;
            if length > MAX_BODY_BYTES {
                return Err(FrameError::BodyTooLarge(length));
            }
            content_length = Some(length);
        }
    }
    content_length.ok_or(FrameError::MissingContentLength)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn decode_all(decoder: &mut FrameDecoder) -> Vec<String> {
        let mut bodies = Vec::new();
        while let Some(body) = decoder.next_frame().expect("valid frames") {
            bodies.push(String::from_utf8(body).unwrap());
        }
        bodies
    }

    #[test]
    fn nav_2_frame_length_counts_bytes_not_characters() {
        // "привет 👋" is 8 characters but 17 bytes in UTF-8.
        let body = r#"{"text":"привет 👋"}"#;
        let frame = encode_frame(body.as_bytes());
        let expected = format!("Content-Length: {}\r\n\r\n{body}", body.len());
        assert_eq!(frame, expected.as_bytes());
        assert_eq!(body.len(), 28);

        let mut decoder = FrameDecoder::default();
        decoder.push(&frame);
        assert_eq!(decode_all(&mut decoder), [body]);
    }

    #[test]
    fn nav_2_frames_split_at_every_byte_are_reassembled() {
        let bodies = [
            r#"{"jsonrpc":"2.0","id":1,"result":null}"#,
            r#"{"jsonrpc":"2.0","method":"кириллица 🎉"}"#,
            "{}",
        ];
        let stream: Vec<u8> = bodies
            .iter()
            .flat_map(|body| encode_frame(body.as_bytes()))
            .collect();

        // One byte at a time: every header and every multi-byte character is split.
        let mut decoder = FrameDecoder::default();
        let mut decoded = Vec::new();
        for byte in &stream {
            decoder.push(std::slice::from_ref(byte));
            decoded.extend(decode_all(&mut decoder));
        }
        assert_eq!(decoded, bodies);

        // Every possible two-part split of the same stream.
        for split in 0..=stream.len() {
            let mut decoder = FrameDecoder::default();
            decoder.push(&stream[..split]);
            let mut decoded = decode_all(&mut decoder);
            decoder.push(&stream[split..]);
            decoded.extend(decode_all(&mut decoder));
            assert_eq!(decoded, bodies, "split at {split}");
        }
    }

    #[test]
    fn nav_2_several_frames_in_one_chunk_come_out_in_order() {
        let mut decoder = FrameDecoder::default();
        let mut chunk = encode_frame(b"first");
        chunk.extend(encode_frame(b""));
        chunk.extend(encode_frame(b"third"));
        decoder.push(&chunk);
        assert_eq!(decode_all(&mut decoder), ["first", "", "third"]);
        assert_eq!(decoder.next_frame(), Ok(None));
    }

    #[test]
    fn nav_2_extra_headers_and_header_case_are_accepted() {
        let mut decoder = FrameDecoder::default();
        decoder.push(
            b"content-type: application/vscode-jsonrpc; charset=utf-8\r\nCONTENT-LENGTH:  2 \r\n\r\n{}",
        );
        assert_eq!(decode_all(&mut decoder), ["{}"]);
    }

    #[test]
    fn rel_1_broken_frames_are_errors_not_panics() {
        let cases: [(&[u8], FrameError); 5] = [
            (
                b"Content-Type: x\r\n\r\n{}",
                FrameError::MissingContentLength,
            ),
            (
                b"Content-Length: twelve\r\n\r\n{}",
                FrameError::InvalidContentLength("twelve".into()),
            ),
            (
                b"Content-Length: -1\r\n\r\n{}",
                FrameError::InvalidContentLength("-1".into()),
            ),
            (
                b"this is not a header\r\n\r\n{}",
                FrameError::MalformedHeader("this is not a header".into()),
            ),
            (
                b"Content-Length: 999999999999\r\n\r\n",
                FrameError::BodyTooLarge(999_999_999_999),
            ),
        ];
        for (input, expected) in cases {
            let mut decoder = FrameDecoder::default();
            decoder.push(input);
            assert_eq!(decoder.next_frame(), Err(expected));
        }
    }

    #[test]
    fn rel_1_a_stream_without_headers_is_rejected_once_it_is_too_long() {
        let mut decoder = FrameDecoder::default();
        decoder.push(&vec![b'x'; MAX_HEADER_BYTES]);
        assert_eq!(decoder.next_frame(), Ok(None));
        decoder.push(b"more garbage");
        assert_eq!(decoder.next_frame(), Err(FrameError::HeaderTooLong));
    }

    #[test]
    fn rel_1_non_utf8_headers_are_rejected() {
        let mut decoder = FrameDecoder::default();
        decoder.push(b"Content-Length: 2\r\n\xff\xfe: 1\r\n\r\n{}");
        assert!(matches!(
            decoder.next_frame(),
            Err(FrameError::MalformedHeader(_))
        ));
    }
}
