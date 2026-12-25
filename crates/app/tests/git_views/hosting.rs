//! A server of a hosting for the tests of the merge requests (G27…G30, G54): it lives on this machine, answers what the
//! test told it to, and remembers what it was asked. No test goes to a real server.

use std::{
    io::{BufRead, BufReader, Read, Write},
    net::{TcpListener, TcpStream},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread,
};

use serde_json::Value;

/// A request that came.
#[derive(Clone, Debug, PartialEq)]
pub struct Asked {
    /// `GET /api/v4/user`.
    pub what: String,
    /// The token, by the header of either hosting.
    pub token: String,
    pub body: Value,
}

/// What is answered to the requests that begin so: the status, the headers, the body. The one that was given last is the
/// first that is tried.
struct Answer {
    begins: String,
    status: u16,
    headers: String,
    body: String,
}

#[derive(Default)]
struct Told {
    answers: Vec<Answer>,
    asked: Vec<Asked>,
}

pub struct Server {
    port: u16,
    told: Arc<Mutex<Told>>,
    is_over: Arc<AtomicBool>,
}

impl Server {
    pub fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("a port");
        let port = listener.local_addr().expect("an address").port();
        let told = Arc::<Mutex<Told>>::default();
        let is_over = Arc::new(AtomicBool::new(false));
        thread::spawn({
            let (told, is_over) = (told.clone(), is_over.clone());
            move || {
                for stream in listener.incoming() {
                    if is_over.load(Ordering::SeqCst) {
                        return;
                    }
                    if let Ok(stream) = stream {
                        // One that breaks off is a request that the program gave up.
                        let _ = serve(stream, &told);
                    }
                }
            }
        });
        Self {
            port,
            told,
            is_over,
        }
    }

    /// `http://127.0.0.1:1234`.
    pub fn address(&self) -> String {
        format!("http://127.0.0.1:{}", self.port)
    }

    pub fn answer(&self, begins: &str, status: u16, body: &Value) {
        self.answer_with(begins, status, "", body);
    }

    /// `headers`: whole lines, `X-Next-Page: 2\r\n`.
    pub fn answer_with(&self, begins: &str, status: u16, headers: &str, body: &Value) {
        let answer = Answer {
            begins: begins.into(),
            status,
            headers: headers.into(),
            body: body.to_string(),
        };
        self.told.lock().unwrap().answers.insert(0, answer);
    }

    /// What came since the last call.
    pub fn asked(&self) -> Vec<Asked> {
        std::mem::take(&mut self.told.lock().unwrap().asked)
    }

    /// Whether a request with these words came since the last [`Self::asked`].
    pub fn was_asked(&self, words: &str) -> bool {
        let told = self.told.lock().unwrap();
        told.asked.iter().any(|asked| asked.what.contains(words))
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.is_over.store(true, Ordering::SeqCst);
        // The thread waits for a request.
        let _ = TcpStream::connect(("127.0.0.1", self.port));
    }
}

fn serve(stream: TcpStream, told: &Mutex<Told>) -> std::io::Result<()> {
    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    reader.read_line(&mut line)?;
    let what = line.rsplit_once(" HTTP/").map_or("", |(what, _)| what);
    let (what, mut token, mut length) = (what.to_owned(), String::new(), 0);
    loop {
        line.clear();
        if reader.read_line(&mut line)? == 0 || line.trim().is_empty() {
            break;
        }
        let (name, value) = line.split_once(':').unwrap_or_default();
        let value = value.trim();
        match name.to_ascii_lowercase().as_str() {
            "private-token" => token = value.to_owned(),
            "authorization" => token = value.trim_start_matches("Bearer ").to_owned(),
            "content-length" => length = value.parse().unwrap_or(0),
            _ => {}
        }
    }
    let mut body = vec![0; length];
    reader.read_exact(&mut body)?;
    let body = serde_json::from_slice(&body).unwrap_or(Value::Null);
    if what.is_empty() {
        return Ok(());
    }
    let mut told = told.lock().unwrap();
    let answer = told.answers.iter();
    let answer = answer.clone().find(|one| what.starts_with(&one.begins));
    let (status, headers, text) = match answer {
        Some(answer) => (answer.status, answer.headers.clone(), answer.body.clone()),
        None => (404, String::new(), r#"{"message":"404 Not found"}"#.into()),
    };
    told.asked.push(Asked { what, token, body });
    drop(told);
    let length = text.len();
    write!(
        reader.get_mut(),
        "HTTP/1.1 {status} Said\r\nContent-Type: application/json\r\nContent-Length: {length}\r\nConnection: close\r\n{headers}\r\n{text}"
    )
}
