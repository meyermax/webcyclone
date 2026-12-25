//! The programs that run already and let a debugger in (R12, RN-61, RN-62, RN-64, docs/decisions/0203): `node --inspect`, what
//! `nest start --debug` starts, a container whose port is open on this computer. Only this computer is asked: whoever
//! reaches an inspector runs any code in its program, so a program elsewhere comes through `ssh -L`.

use std::{
    ffi::OsStr,
    io::{self, BufRead as _, BufReader, Read as _, Write as _},
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, TcpStream},
    ops::RangeInclusive,
    path::{Path, PathBuf},
    thread,
    time::Duration,
};

use serde_json::Value;

use super::{places::path_of, socket::Address, values::text_of};

/// The port of `node --inspect` without a number.
pub const PORT: u16 = 9229;
/// The ports that are looked at when nobody has said one: a second program is started with the next one.
pub const USUAL: RangeInclusive<u16> = PORT..=PORT + 20;

const PATIENCE: Duration = Duration::from_millis(500);
/// The list of the programs of an inspector is not longer.
const LONGEST: u64 = 256 * 1024;

/// A program that lets a debugger in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Listening {
    pub port: u16,
    /// `main.js`, as Node.js says it.
    pub title: String,
    /// The file that it runs, in the file system that it sees.
    pub program: Option<PathBuf>,
    pub address: Address,
}

/// The programs that the inspector at a port has. An error: nobody listens there, or it is no inspector. Waits: not for
/// the thread that draws.
pub fn ask(port: u16) -> io::Result<Vec<Listening>> {
    // `--inspect` listens at the first one, `--inspect=localhost:9229` at either.
    let hosts = [
        IpAddr::V4(Ipv4Addr::LOCALHOST),
        IpAddr::V6(Ipv6Addr::LOCALHOST),
    ];
    let mut last = io::Error::from(io::ErrorKind::ConnectionRefused);
    for host in hosts {
        match list(SocketAddr::new(host, port)) {
            Ok(list) => return Ok(read(&list, host, port)),
            Err(error) => last = error,
        }
    }
    Err(last)
}

/// The programs at all of the ports, by their ports.
pub fn listening(ports: impl IntoIterator<Item = u16>) -> Vec<Listening> {
    let there = ports.into_iter().filter_map(|port| ask(port).ok());
    there.flatten().collect()
}

/// The programs at the usual ports, looked for on another thread.
pub async fn found() -> Vec<Listening> {
    let (sender, found) = async_channel::bounded(1);
    let looks = thread::Builder::new().name("debugger looks".into());
    let looks = looks.spawn(move || {
        let _ = sender.try_send(listening(USUAL));
    });
    match looks {
        Ok(_) => found.recv().await.unwrap_or_default(),
        Err(_) => Vec::new(),
    }
}

/// `GET /json/list`. The inspector keeps the connection open, so the length of the answer counts.
fn list(place: SocketAddr) -> io::Result<Vec<u8>> {
    let mut stream = TcpStream::connect_timeout(&place, PATIENCE)?;
    stream.set_read_timeout(Some(PATIENCE))?;
    stream.set_write_timeout(Some(PATIENCE))?;
    let asked = format!("GET /json/list HTTP/1.1\r\nHost: {place}\r\nConnection: close\r\n\r\n");
    stream.write_all(asked.as_bytes())?;
    let mut answer = BufReader::new(stream).take(LONGEST);
    let refused = |why: &str| io::Error::new(io::ErrorKind::InvalidData, why.to_owned());
    let mut line = String::new();
    answer.read_line(&mut line)?;
    if line.split(' ').nth(1) != Some("200") {
        return Err(refused("no inspector"));
    }
    let mut length = None;
    loop {
        line.clear();
        if answer.read_line(&mut line)? == 0 {
            return Err(refused("the answer has no end"));
        }
        if line.trim().is_empty() {
            break;
        }
        if let Some((name, value)) = line.split_once(':')
            && name.eq_ignore_ascii_case("content-length")
        {
            length = value.trim().parse::<u64>().ok();
        }
    }
    let mut body = Vec::new();
    match length {
        Some(length) => answer.take(length).read_to_end(&mut body)?,
        None => answer.read_to_end(&mut body)?,
    };
    Ok(body)
}

fn read(list: &[u8], host: IpAddr, port: u16) -> Vec<Listening> {
    let Ok(Value::Array(all)) = serde_json::from_slice(list) else {
        return Vec::new();
    };
    let programs = all.iter().filter(|it| text_of(it, "type") == Some("node"));
    let programs = programs.filter_map(|it| {
        let url = text_of(it, "webSocketDebuggerUrl")?;
        // A container says the address that it has inside: only the path of it counts here.
        let (_, path) = url.strip_prefix("ws://")?.split_once('/')?;
        let place = SocketAddr::new(host, port);
        Some(Listening {
            port,
            title: text_of(it, "title").unwrap_or("node").to_owned(),
            program: text_of(it, "url").and_then(program),
            address: Address::parse(&format!("ws://{place}/{path}"))?,
        })
    });
    programs.collect()
}

/// The file of a program: its URL is written there without `%20`, so a sign that is none of an encoded one is itself.
fn program(url: &str) -> Option<PathBuf> {
    path_of(url).or_else(|| Some(url.strip_prefix("file://")?.into()))
}

/// Where the root of the project is for a program that sees other files, as one in a container: `/app` for
/// `/app/dist/main.js`, when the project has `dist/main.js`. `None`: the program is of the project itself, or of none.
pub fn root_there(
    program: &Path,
    root: &Path,
    is_there: impl Fn(&Path) -> bool,
) -> Option<PathBuf> {
    if program.starts_with(root) {
        return None;
    }
    let parts: Vec<&OsStr> = program.iter().collect();
    // The longest end of the path that is in the project; the root of the disk is no part of it.
    (1..parts.len()).find_map(|at| {
        let end: PathBuf = parts[at..].iter().collect();
        is_there(&root.join(end)).then(|| parts[..at].iter().collect())
    })
}

#[cfg(test)]
mod tests {
    use std::net::TcpListener;

    use super::*;

    const LIST: &str = r#"[
        {"title": "main.js", "type": "node", "url": "file:///app/my dist/main.js",
         "webSocketDebuggerUrl": "ws://0.0.0.0:9229/04e8-6a"},
        {"title": "a page", "type": "page", "webSocketDebuggerUrl": "ws://127.0.0.1:9229/1"},
        {"title": "no address", "type": "node"}
    ]"#;

    /// R12, RN-62: the programs of an inspector, whose connection stays open after the answer; the address is the one that
    /// was asked, whatever the program believes to listen at.
    #[test]
    fn r12_rn62_the_programs_of_a_port() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut asked = String::new();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            while !asked.ends_with("\r\n\r\n") {
                reader.read_line(&mut asked).unwrap();
            }
            let head = format!("HTTP/1.0 200 OK\r\nContent-Length: {}\r\n\r\n", LIST.len());
            stream.write_all(head.as_bytes()).unwrap();
            stream.write_all(LIST.as_bytes()).unwrap();
            (asked, stream)
        });
        let found = ask(port).unwrap();
        let (asked, _stream) = server.join().unwrap();
        assert!(asked.starts_with("GET /json/list HTTP/1.1\r\n"), "{asked}");
        assert_eq!(found.len(), 1);
        assert_eq!((found[0].port, found[0].title.as_str()), (port, "main.js"));
        let program = found[0].program.as_deref();
        assert_eq!(program, Some(Path::new("/app/my dist/main.js")));
        let address = Address::parse(&format!("ws://127.0.0.1:{port}/04e8-6a"));
        assert_eq!(Some(&found[0].address), address.as_ref());
    }

    #[test]
    fn r12_nobody_listens() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        drop(listener);
        assert!(ask(port).is_err());
        assert_eq!(listening([port]), []);
        assert_eq!(read(b"no JSON", IpAddr::V4(Ipv4Addr::LOCALHOST), 1), []);
    }

    /// RN-64: the folder of the project in a container is found by the file that the program runs.
    #[test]
    fn r12_rn64_the_root_in_a_container() {
        let root = Path::new("/home/me/shop");
        let files = ["/home/me/shop/dist/main.js", "/home/me/shop/main.js"];
        let of = |program: &str| {
            let is_there = |path: &Path| files.iter().any(|file| Path::new(file) == path);
            let found = root_there(Path::new(program), root, is_there)?;
            Some(found.to_string_lossy().into_owned())
        };
        assert_eq!(of("/app/dist/main.js").as_deref(), Some("/app"));
        assert_eq!(of("/dist/main.js").as_deref(), Some("/"));
        assert_eq!(of("/srv/api/main.js").as_deref(), Some("/srv/api"));
        assert_eq!(of("/home/me/shop/dist/main.js"), None, "it is here");
        assert_eq!(of("/app/other.js"), None);
    }
}
