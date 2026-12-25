//! The client side of a WebSocket (RFC 6455) as far as the inspector of Node.js needs it: text messages over a
//! connection to this computer, without extensions. Nothing else goes through it, so it is small and has no dependency
//! (R7, docs/decisions/0203).
//!
//! The reader and the writer are two halves for two threads: a read waits for as long as the program runs.

use std::{
    collections::hash_map::RandomState,
    hash::{BuildHasher as _, Hasher as _},
    io::{self, BufRead as _, BufReader, Read, Write},
    net::{IpAddr, Ipv4Addr, Ipv6Addr, Shutdown, SocketAddr, TcpStream},
    time::Duration,
};

/// How long the inspector may take to answer the connection.
const PATIENCE: Duration = Duration::from_secs(5);
/// The answer to the handshake is not longer.
const LONGEST_HEAD: u64 = 16 * 1024;
/// A message is not longer: the source of a big bundle fits.
const LONGEST_MESSAGE: u64 = 256 * 1024 * 1024;

const CONTINUED: u8 = 0;
const TEXT: u8 = 1;
const BINARY: u8 = 2;
const CLOSE: u8 = 8;
const PING: u8 = 9;
const PONG: u8 = 10;

/// Where an inspector listens: `ws://127.0.0.1:9229/0b1d…`. Only this computer: whoever reaches an inspector runs any
/// code in its program.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Address {
    host: IpAddr,
    port: u16,
    /// With the first `/`.
    path: String,
}

impl Address {
    /// `None`: not an address of a WebSocket, or one of another computer.
    pub fn parse(url: &str) -> Option<Self> {
        let rest = url.strip_prefix("ws://")?;
        let (place, path) = match rest.find('/') {
            Some(at) => rest.split_at(at),
            None => (rest, "/"),
        };
        let (host, port) = place.rsplit_once(':')?;
        let host = match host {
            "localhost" => IpAddr::V4(Ipv4Addr::LOCALHOST),
            "[::1]" => IpAddr::V6(Ipv6Addr::LOCALHOST),
            host => host.parse().ok()?,
        };
        // A line break in the path would add a header of its own.
        let is_plain = path.bytes().all(|byte| byte.is_ascii_graphic());
        (host.is_loopback() && is_plain).then_some(Self {
            host,
            port: port.parse().ok().filter(|port| *port != 0)?,
            path: path.to_owned(),
        })
    }

    pub fn port(&self) -> u16 {
        self.port
    }
}

/// What came.
#[derive(Debug, PartialEq, Eq)]
pub enum Message {
    Text(String),
    /// To answer with [`Writer::pong`].
    Ping(Vec<u8>),
}

pub struct Reader {
    stream: BufReader<TcpStream>,
    /// The frames of a message whose last one has not come: a ping may come between them.
    begun: Vec<u8>,
}

pub struct Writer {
    stream: TcpStream,
}

/// Connects to an inspector. Waits: not for the thread that draws.
pub fn connect(address: &Address) -> io::Result<(Reader, Writer)> {
    let place = SocketAddr::new(address.host, address.port);
    let mut stream = TcpStream::connect_timeout(&place, PATIENCE)?;
    stream.set_nodelay(true)?;
    stream.set_read_timeout(Some(PATIENCE))?;
    stream.set_write_timeout(Some(PATIENCE))?;
    let key = base64(&[random(), random()].concat());
    // The answer has a digest of the key, which says that the server is no cache in between. There is nothing in between
    // on one computer, so nobody checks it.
    let hello = format!(
        "GET {} HTTP/1.1\r\nHost: {place}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: {key}\r\n\
         Sec-WebSocket-Version: 13\r\n\r\n",
        address.path
    );
    stream.write_all(hello.as_bytes())?;
    let mut reader = BufReader::new(stream.try_clone()?);
    welcomed(&mut reader)?;
    reader.get_ref().set_read_timeout(None)?;
    let reader = Reader {
        stream: reader,
        begun: Vec::new(),
    };
    Ok((reader, Writer { stream }))
}

/// Reads the answer to the handshake up to its empty line.
fn welcomed(reader: &mut BufReader<TcpStream>) -> io::Result<()> {
    let mut head = reader.take(LONGEST_HEAD);
    let mut line = String::new();
    head.read_line(&mut line)?;
    let status = line.split(' ').nth(1).unwrap_or_default().to_owned();
    if status != "101" {
        let said = line.trim();
        return Err(refused(format!("the inspector answered `{said}`")));
    }
    loop {
        line.clear();
        if head.read_line(&mut line)? == 0 {
            return Err(refused("the answer of the inspector has no end".into()));
        }
        if line.trim().is_empty() {
            return Ok(());
        }
    }
}

fn refused(why: String) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, why)
}

impl Reader {
    /// The next message; `None`: the other side has closed the connection.
    pub fn read(&mut self) -> io::Result<Option<Message>> {
        loop {
            let mut head = [0; 2];
            match self.stream.read_exact(&mut head) {
                Ok(()) => {}
                Err(error) if error.kind() == io::ErrorKind::UnexpectedEof => return Ok(None),
                Err(error) if error.kind() == io::ErrorKind::ConnectionReset => return Ok(None),
                Err(error) => return Err(error),
            }
            let (is_last, kind) = (head[0] & 0x80 != 0, head[0] & 0x0f);
            // A server never hides what it sends.
            if head[1] & 0x80 != 0 {
                return Err(refused("the inspector sent a masked frame".into()));
            }
            let length = match head[1] {
                126 => u64::from(u16::from_be_bytes(self.array()?)),
                127 => u64::from_be_bytes(self.array()?),
                short => u64::from(short),
            };
            if length.saturating_add(self.begun.len() as u64) > LONGEST_MESSAGE {
                return Err(refused(format!(
                    "the inspector sent a message of {length} bytes"
                )));
            }
            // What is promised is not taken for granted: the room grows with what comes.
            let mut data = Vec::new();
            (&mut self.stream).take(length).read_to_end(&mut data)?;
            if data.len() as u64 != length {
                return Ok(None);
            }
            match kind {
                CLOSE => return Ok(None),
                PING => return Ok(Some(Message::Ping(data))),
                PONG => {}
                TEXT | CONTINUED | BINARY => {
                    self.begun.append(&mut data);
                    if is_last {
                        let text = String::from_utf8(std::mem::take(&mut self.begun));
                        let text = text.map_err(|_| refused("a message is not UTF-8".into()))?;
                        return Ok(Some(Message::Text(text)));
                    }
                }
                other => return Err(refused(format!("a frame of the unknown kind {other}"))),
            }
        }
    }

    fn array<const N: usize>(&mut self) -> io::Result<[u8; N]> {
        let mut bytes = [0; N];
        self.stream.read_exact(&mut bytes)?;
        Ok(bytes)
    }
}

impl Writer {
    pub fn text(&mut self, text: &str) -> io::Result<()> {
        self.stream.write_all(&frame(TEXT, text.as_bytes(), mask()))
    }

    pub fn pong(&mut self, data: &[u8]) -> io::Result<()> {
        self.stream.write_all(&frame(PONG, data, mask()))
    }

    /// Says that it is the end, and ends the read of the other half too.
    pub fn close(&mut self) {
        let _ = self.stream.write_all(&frame(CLOSE, &[], mask()));
        let _ = self.stream.shutdown(Shutdown::Both);
    }
}

/// One whole frame of a client, which has to hide its data with a mask.
fn frame(kind: u8, data: &[u8], mask: [u8; 4]) -> Vec<u8> {
    let mut frame = Vec::with_capacity(data.len() + 14);
    frame.push(0x80 | kind);
    match data.len() {
        short @ 0..=125 => frame.push(0x80 | short as u8),
        middle @ 126..=0xffff => {
            frame.push(0x80 | 126);
            frame.extend((middle as u16).to_be_bytes());
        }
        long => {
            frame.push(0x80 | 127);
            frame.extend((long as u64).to_be_bytes());
        }
    }
    frame.extend(mask);
    let hidden = data.iter().zip(mask.iter().cycle());
    frame.extend(hidden.map(|(byte, mask)| byte ^ mask));
    frame
}

fn mask() -> [u8; 4] {
    let [a, b, c, d, ..] = random();
    [a, b, c, d]
}

/// Bytes that nobody guesses: the seed of the maps of `std` is random for each of them.
fn random() -> [u8; 8] {
    RandomState::new().build_hasher().finish().to_ne_bytes()
}

fn base64(bytes: &[u8]) -> String {
    const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut text = String::new();
    for three in bytes.chunks(3) {
        let at = |place: usize| u32::from(three.get(place).copied().unwrap_or_default());
        let bits = at(0) << 16 | at(1) << 8 | at(2);
        for letter in 0..4 {
            text.push(match letter <= three.len() {
                true => LETTERS[(bits >> (18 - 6 * letter) & 63) as usize].into(),
                false => '=',
            });
        }
    }
    text
}

#[cfg(test)]
mod tests {
    use std::{net::TcpListener, thread};

    use super::*;

    /// R7: only an inspector of this computer has an address.
    #[test]
    fn r7_the_address_is_of_this_computer() {
        let parsed = Address::parse("ws://127.0.0.1:9229/0b1d-2").unwrap();
        assert_eq!((parsed.port(), parsed.path.as_str()), (9229, "/0b1d-2"));
        assert!(Address::parse("ws://localhost:1/a").is_some());
        assert!(Address::parse("ws://[::1]:1/a").is_some());
        assert_eq!(Address::parse("ws://127.0.0.1:80").unwrap().path, "/");
        for other in [
            "ws://10.0.0.1:9229/a",
            "ws://example.com:9229/a",
            "ws://0.0.0.0:9229/a",
            "http://127.0.0.1:9229/a",
            "ws://127.0.0.1/a",
            "ws://127.0.0.1:0/a",
            "ws://127.0.0.1:99999/a",
            "ws://127.0.0.1:9229/a\r\nHost: b",
            "",
        ] {
            assert_eq!(Address::parse(other), None, "{other}");
        }
    }

    /// R7: the frame of a client by the example of RFC 6455, 5.7, and the three ways to write a length.
    #[test]
    fn r7_a_frame_hides_its_data() {
        let hello = frame(TEXT, b"Hello", [0x37, 0xfa, 0x21, 0x3d]);
        let expected = [
            0x81, 0x85, 0x37, 0xfa, 0x21, 0x3d, 0x7f, 0x9f, 0x4d, 0x51, 0x58,
        ];
        assert_eq!(hello, expected);
        let head = |length: usize| frame(TEXT, &vec![0; length], [0; 4])[1..10].to_vec();
        assert_eq!(head(125)[0], 0x80 | 125);
        assert_eq!(head(126)[..3], [0x80 | 126, 0, 126]);
        assert_eq!(head(0xffff)[..3], [0x80 | 126, 0xff, 0xff]);
        assert_eq!(head(0x1_0000), [0x80 | 127, 0, 0, 0, 0, 0, 1, 0, 0]);
    }

    #[test]
    fn r7_base64_of_the_key() {
        let texts = ["", "f", "fo", "foo", "foob", "fooba", "foobar"];
        let written = texts.map(|text| base64(text.as_bytes()));
        let expected = [
            "", "Zg==", "Zm8=", "Zm9v", "Zm9vYg==", "Zm9vYmE=", "Zm9vYmFy",
        ];
        assert_eq!(written, expected);
        assert_ne!(random(), random());
    }

    /// A server that takes one connection, reads its handshake and does `then` with it.
    fn server(
        answer: &'static str,
        then: impl FnOnce(TcpStream) + Send + 'static,
    ) -> (Address, thread::JoinHandle<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let served = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut hello = Vec::new();
            while !hello.ends_with(b"\r\n\r\n") {
                let mut byte = [0];
                stream.read_exact(&mut byte).unwrap();
                hello.push(byte[0]);
            }
            stream.write_all(answer.as_bytes()).unwrap();
            then(stream);
            String::from_utf8(hello).unwrap()
        });
        let address = Address::parse(&format!("ws://127.0.0.1:{port}/the-id")).unwrap();
        (address, served)
    }

    const WELCOME: &str = "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\n\r\n";

    /// R7: a message in one frame, in several with a ping between them, a long one; then the end.
    #[test]
    fn r7_the_messages_of_a_server() {
        let long = "x".repeat(70_000);
        let sent = long.clone();
        let (address, served) = server(WELCOME, move |mut stream| {
            stream.write_all(&[0x81, 2, b'{', b'}']).unwrap();
            stream.write_all(&[0x01, 1, b'a', 0x8a, 0]).unwrap();
            stream.write_all(&[0x00, 1, b'b', 0x89, 1, b'p']).unwrap();
            stream.write_all(&[0x80, 1, b'c']).unwrap();
            stream.write_all(&[0x81, 127]).unwrap();
            let length = (sent.len() as u64).to_be_bytes();
            stream.write_all(&length).unwrap();
            stream.write_all(sent.as_bytes()).unwrap();
            stream.write_all(&[0x88, 0]).unwrap();
        });
        let (mut reader, _writer) = connect(&address).unwrap();
        let mut next = || reader.read().unwrap();
        assert_eq!(next(), Some(Message::Text("{}".into())));
        assert_eq!(next(), Some(Message::Ping(b"p".to_vec())));
        assert_eq!(next(), Some(Message::Text("abc".into())));
        assert_eq!(next(), Some(Message::Text(long)));
        assert_eq!(next(), None);
        let hello = served.join().unwrap();
        assert!(hello.starts_with("GET /the-id HTTP/1.1\r\n"), "{hello}");
        assert!(hello.contains("Sec-WebSocket-Version: 13\r\n"), "{hello}");
    }

    /// R7: what the client writes comes as it was, and a connection that broke off is an end, not an error.
    #[test]
    fn r7_the_messages_of_the_client() {
        let (address, served) = server(WELCOME, |mut stream| {
            let mut frame = [0; 11];
            stream.read_exact(&mut frame).unwrap();
            let shown: Vec<u8> = (0..5).map(|at| frame[6 + at] ^ frame[2 + at % 4]).collect();
            assert_eq!(
                (&frame[..2], &shown[..]),
                (&[0x81, 0x85][..], &b"Hello"[..])
            );
            // Half of a frame.
            stream.write_all(&[0x81, 5, b'a']).unwrap();
        });
        let (mut reader, mut writer) = connect(&address).unwrap();
        writer.text("Hello").unwrap();
        assert_eq!(reader.read().unwrap(), None);
        served.join().unwrap();
    }

    /// R7: a server that is no inspector, and one that sends what a server does not.
    #[test]
    fn r7_another_server_is_refused() {
        let (address, served) = server("HTTP/1.1 400 Bad Request\r\n\r\n", |_| {});
        let error = connect(&address).err().unwrap().to_string();
        assert!(error.contains("400 Bad Request"), "{error}");
        served.join().unwrap();
        for (bytes, why) in [
            (&[0x81, 0x81, 0, 0, 0, 0, b'a'][..], "masked"),
            (&[0x83, 0][..], "unknown kind"),
            (&[0x81, 127, 0x10, 0, 0, 0, 0, 0, 0, 0][..], "bytes"),
            (&[0x81, 1, 0xff][..], "UTF-8"),
        ] {
            let (address, served) = server(WELCOME, move |mut stream| {
                stream.write_all(bytes).unwrap();
            });
            let (mut reader, _writer) = connect(&address).unwrap();
            let error = reader.read().unwrap_err().to_string();
            assert!(error.contains(why), "{error}");
            served.join().unwrap();
        }
    }
}
