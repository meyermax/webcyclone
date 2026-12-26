//! A sign-in in the browser of the person (R28, RN-101): the grant "Authorization Code" of OAuth 2.0 as RFC 8252 wants it
//! of a program on a computer. The page of the server opens in the browser, never in this program, so the program does
//! not see the password. The browser comes back with a code to a port of this computer, which is open only while it is
//! waited for and only to this computer. What proves that the answer is ours — the `state`, and the secret of RFC 7636
//! that another program with the code does not have — is made anew for each sign-in.

use std::{
    io::{self, Read as _, Write as _},
    net::{Ipv4Addr, TcpListener, TcpStream},
    thread,
    time::{Duration, Instant},
};

use sha2::{Digest as _, Sha256};

use super::{Outgoing, send::form, sign_in::Client};
use crate::downloads::to_base64;

/// So often it is looked whether the browser came.
const LOOK: Duration = Duration::from_millis(50);
/// So long one connection may keep the others waiting.
const PATIENCE: Duration = Duration::from_secs(2);
/// More of what a browser sends is not read: the code is in the first line.
const LONGEST: usize = 16 * 1024;

/// A sign-in that needs the browser.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Page {
    /// The page of the server, `Auth URL`.
    pub(super) page: String,
    pub(super) scope: String,
    /// `Redirect URL`: what the server knows as the way back. Without it any port of this computer is.
    pub(super) back: Option<String>,
    pub(super) client: Client,
    /// Where the code becomes a token.
    pub(super) token: Outgoing,
    state: String,
    secret: String,
}

impl Page {
    pub(super) fn new(page: String, client: Client, token: Outgoing) -> io::Result<Self> {
        Ok(Self {
            page,
            scope: String::new(),
            back: None,
            client,
            token,
            state: unguessable()?,
            secret: unguessable()?,
        })
    }

    /// The address for the browser; `back` is the one of the [`Door`].
    pub fn address(&self, back: &str) -> String {
        let proof = for_an_address(&Sha256::digest(self.secret.as_bytes()));
        let mut pairs = vec![
            ("response_type", "code".to_owned()),
            ("client_id", self.client.id.clone()),
            ("redirect_uri", back.to_owned()),
            ("state", self.state.clone()),
            ("code_challenge", proof),
            ("code_challenge_method", "S256".to_owned()),
        ];
        if !self.scope.is_empty() {
            pairs.push(("scope", self.scope.clone()));
        }
        let joint = if self.page.contains('?') { '&' } else { '?' };
        format!("{}{joint}{}", self.page, form(&pairs))
    }

    /// The request that makes a token of the code.
    pub fn asks(&self, back: &str, code: &str) -> Outgoing {
        let pairs = vec![
            ("grant_type", "authorization_code".to_owned()),
            ("code", code.to_owned()),
            ("redirect_uri", back.to_owned()),
            ("code_verifier", self.secret.clone()),
        ];
        self.client.sign(self.token.clone(), pairs)
    }

    /// Opens the way back.
    pub fn door(&self) -> Result<Door, NoCode> {
        Door::open(self.back.as_deref())
    }
}

/// Why there is no code.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NoCode {
    Cancelled,
    TooLate,
    /// The `Redirect URL` is not an address `http://localhost:<port>/…`: the browser would not come back here.
    NotHere(String),
    /// The port is taken, or the system does not give it.
    NoPort(String),
    /// What the server says of it.
    Refused(String),
}

/// The port that the browser comes back to.
pub struct Door {
    listener: TcpListener,
    address: String,
    path: String,
}

impl Door {
    fn open(back: Option<&str>) -> Result<Self, NoCode> {
        let (port, path) = match back {
            Some(back) => port_and_path(back).ok_or_else(|| NoCode::NotHere(back.to_owned()))?,
            None => (0, "/".to_owned()),
        };
        let no_port = |error: io::Error| NoCode::NoPort(error.to_string());
        // Not `0.0.0.0`: nobody else in the network reaches it.
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, port)).map_err(no_port)?;
        listener.set_nonblocking(true).map_err(no_port)?;
        let address = match back {
            Some(back) => back.to_owned(),
            None => format!("http://{}/", listener.local_addr().map_err(no_port)?),
        };
        Ok(Self {
            listener,
            address,
            path,
        })
    }

    /// The way back as the server is told it.
    pub fn address(&self) -> &str {
        &self.address
    }

    /// Waits for the browser with the code of this sign-in. `words` are for the person, on the page that is left there.
    /// Whatever else comes to the port is turned away, and the waiting goes on.
    pub fn wait(
        self,
        page: &Page,
        words: &str,
        longest: Duration,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<String, NoCode> {
        let began = Instant::now();
        loop {
            match self.listener.accept() {
                Ok((stream, _)) => {
                    // A connection that breaks is one that said nothing.
                    let said = self.hear(stream, &page.state, words);
                    if let Ok(Some(said)) = said {
                        return said.map_err(NoCode::Refused);
                    }
                }
                Err(_) => thread::sleep(LOOK),
            }
            if cancelled() {
                return Err(NoCode::Cancelled);
            }
            if began.elapsed() > longest {
                return Err(NoCode::TooLate);
            }
        }
    }

    /// The code or the refusal that a connection brings; `None`: it is not about this sign-in.
    fn hear(
        &self,
        mut stream: TcpStream,
        state: &str,
        words: &str,
    ) -> io::Result<Option<Result<String, String>>> {
        stream.set_nonblocking(false)?;
        stream.set_read_timeout(Some(PATIENCE))?;
        stream.set_write_timeout(Some(PATIENCE))?;
        let mut head = Vec::new();
        let mut part = [0; 1024];
        while !head.contains(&b'\n') && head.len() < LONGEST {
            match stream.read(&mut part)? {
                0 => break,
                read => head.extend_from_slice(&part[..read]),
            }
        }
        let head = String::from_utf8_lossy(&head);
        let said = said_in(head.lines().next().unwrap_or_default(), &self.path, state);
        let (status, words) = match said {
            Some(_) => ("200 OK", words),
            None => ("404 Not Found", ""),
        };
        write!(
            stream,
            "HTTP/1.1 {status}\r\nContent-Type: text/plain; charset=utf-8\r\nCache-Control: no-store\r\n\
             Referrer-Policy: no-referrer\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{words}",
            words.len()
        )?;
        Ok(said)
    }
}

/// The port and the path of a way back to this computer: `http://localhost:8080/back`.
fn port_and_path(back: &str) -> Option<(u16, String)> {
    let rest = back.strip_prefix("http://")?;
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let (host, port) = match rest[..end].split_once(':') {
        Some((host, port)) => (host, port.parse().ok()?),
        None => (&rest[..end], 80),
    };
    let path = rest[end..].split(['?', '#']).next().unwrap_or_default();
    let path = if path.is_empty() { "/" } else { path };
    matches!(host, "localhost" | "127.0.0.1").then(|| (port, path.to_owned()))
}

/// What the first line of a request says: `GET /back?code=…&state=… HTTP/1.1`. Only what has the `state` of this sign-in
/// counts: another page may send the browser here with a code of its own.
fn said_in(line: &str, path: &str, state: &str) -> Option<Result<String, String>> {
    let target = line.strip_prefix("GET ")?.split(' ').next()?;
    let (own, query) = target.split_once('?')?;
    if own != path {
        return None;
    }
    let value = |name: &str| {
        let mut pairs = query.split('&').filter_map(|pair| pair.split_once('='));
        let found = pairs.find(|(known, _)| *known == name);
        found.map(|(_, value)| decoded(value))
    };
    if value("state")? != state {
        return None;
    }
    match value("code") {
        Some(code) => Some(Ok(code)),
        None => Some(Err(value("error_description").or(value("error"))?)),
    }
}

/// The text of a value of an address.
fn decoded(value: &str) -> String {
    let mut bytes = Vec::with_capacity(value.len());
    let mut rest = value.as_bytes();
    while let Some((first, after)) = rest.split_first() {
        let pair = after
            .get(..2)
            .and_then(|pair| std::str::from_utf8(pair).ok());
        let byte = pair.and_then(|pair| u8::from_str_radix(pair, 16).ok());
        let (byte, left) = match (*first, byte) {
            (b'%', Some(byte)) => (byte, &after[2..]),
            (b'+', _) => (b' ', after),
            (other, _) => (other, after),
        };
        bytes.push(byte);
        rest = left;
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

/// Base64 with the letters that an address may have.
fn for_an_address(bytes: &[u8]) -> String {
    let text = to_base64(bytes).replace('+', "-").replace('/', "_");
    text.trim_end_matches('=').to_owned()
}

/// 32 bytes that nobody guesses, from the system.
#[cfg(unix)]
fn unguessable() -> io::Result<String> {
    let mut bytes = [0; 32];
    std::fs::File::open("/dev/urandom")?.read_exact(&mut bytes)?;
    Ok(for_an_address(&bytes))
}

/// The keys of `RandomState` are from the system, 128 bits of them for each thread; what comes out does not give them away.
#[cfg(not(unix))]
fn unguessable() -> io::Result<String> {
    use std::hash::{BuildHasher as _, Hasher as _, RandomState};

    let mut hash = Sha256::new();
    for _ in 0..4 {
        let made = thread::spawn(|| RandomState::new().build_hasher().finish());
        let made = made
            .join()
            .map_err(|_| io::Error::other("a thread ended"))?;
        hash.update(made.to_ne_bytes());
    }
    Ok(for_an_address(&hash.finalize()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page() -> Page {
        let client = Client {
            id: "web app".into(),
            ..Client::default()
        };
        let token = Outgoing {
            method: "POST".into(),
            address: "http://a/token".into(),
            ..Outgoing::default()
        };
        Page::new("http://a/sign?tenant=1".into(), client, token).unwrap()
    }

    /// R28, RN-101: the address for the browser has the proof of the secret and not the secret, which goes with the code; no
    /// two sign-ins have the same.
    #[test]
    fn r28_rn101_the_address_of_the_page_and_the_code() {
        let mut page = page();
        page.secret = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk".into();
        page.state = "s".into();
        page.scope = "a b".into();
        // The example of RFC 7636, appendix B.
        let expected = "http://a/sign?tenant=1&response_type=code&client_id=web%20app&\
                        redirect_uri=http%3A%2F%2F127.0.0.1%3A5%2F&state=s&\
                        code_challenge=E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM&\
                        code_challenge_method=S256&scope=a%20b";
        assert_eq!(page.address("http://127.0.0.1:5/"), expected);
        let asks = page.asks("http://127.0.0.1:5/", "c/1");
        let body = String::from_utf8(asks.body).unwrap();
        let expected = "grant_type=authorization_code&code=c%2F1&redirect_uri=http%3A%2F%2F127.0.0.1%3A5%2F&\
                        code_verifier=dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk&client_id=web%20app";
        assert_eq!(body, expected);
        let (one, other) = (super::tests::page(), super::tests::page());
        assert!(one.state != other.state && one.secret != other.secret && one.state != one.secret);
        assert_eq!(one.secret.len(), 43);
    }

    /// R28, RN-101: the way back is a port of this computer; of what comes there only the answer to this sign-in counts.
    #[test]
    fn r28_rn101_what_the_browser_brings() {
        let of = |back: &str| port_and_path(back);
        assert_eq!(
            of("http://localhost:8080/back?x=1"),
            Some((8080, "/back".into()))
        );
        assert_eq!(of("http://127.0.0.1"), Some((80, "/".into())));
        for other in [
            "https://localhost:8080/",
            "http://example.com:8080/",
            "http://localhost.example.com:8080/",
            "http://localhost:80800/",
            "app://back",
        ] {
            assert_eq!(of(other), None, "{other}");
        }
        let said = |line: &str| said_in(line, "/back", "s 1");
        let code = said("GET /back?code=a%2Fb%20c+d&state=s%201 HTTP/1.1");
        assert_eq!(code, Some(Ok("a/b c d".into())));
        let refused = said("GET /back?error=access_denied&error_description=No&state=s+1 HTTP/1.1");
        assert_eq!(refused, Some(Err("No".into())));
        for other in [
            "GET /back?code=x HTTP/1.1",
            "GET /back?code=x&state=other HTTP/1.1",
            "GET /favicon.ico?code=x&state=s%201 HTTP/1.1",
            "GET /back HTTP/1.1",
            "POST /back?code=x&state=s%201 HTTP/1.1",
            "GET /back?state=s%201 HTTP/1.1",
            "",
        ] {
            assert_eq!(said(other), None, "{other}");
        }
    }

    /// R28, RN-101: the port turns away what is not about the sign-in and goes on waiting; it closes with the answer, with
    /// the time and with Cancel.
    #[test]
    fn r28_rn101_the_port_is_open_while_it_is_waited_for() {
        let page = page();
        let door = page.door().unwrap();
        let address = door.address().to_owned();
        let host = address
            .strip_prefix("http://")
            .and_then(|it| it.strip_suffix('/'))
            .unwrap()
            .to_owned();
        assert!(host.starts_with("127.0.0.1:"), "{host}");
        let state = page.state.clone();
        let there = host.clone();
        let browser = thread::spawn(move || {
            let ask = |target: &str| {
                let mut stream = TcpStream::connect(&there).unwrap();
                write!(stream, "GET {target} HTTP/1.1\r\nHost: {there}\r\n\r\n").unwrap();
                let mut answer = String::new();
                stream.read_to_string(&mut answer).unwrap();
                answer
            };
            let other = ask("/?code=x&state=y");
            (other, ask(&format!("/?code=c&state={state}")))
        });
        let code = door.wait(&page, "Готово", Duration::from_secs(20), &|| false);
        assert_eq!(code, Ok("c".into()));
        let (other, own) = browser.join().unwrap();
        assert!(other.starts_with("HTTP/1.1 404 "), "{other}");
        assert!(
            own.starts_with("HTTP/1.1 200 ") && own.ends_with("\r\n\r\nГотово"),
            "{own}"
        );
        assert!(TcpStream::connect(&host).is_err(), "it is closed");

        let wait = |longest: u64, is_cancelled: bool| {
            let door = page.door().unwrap();
            door.wait(&page, "", Duration::from_millis(longest), &|| is_cancelled)
        };
        assert_eq!(wait(10, false), Err(NoCode::TooLate));
        assert_eq!(wait(20_000, true), Err(NoCode::Cancelled));
        let taken = page.door().unwrap();
        let mut other = page.clone();
        other.back = Some(taken.address().to_owned());
        assert!(matches!(other.door(), Err(NoCode::NoPort(_))));
        other.back = Some("https://example.com/".into());
        assert_eq!(
            other.door().err(),
            Some(NoCode::NotHere("https://example.com/".into()))
        );
    }
}
