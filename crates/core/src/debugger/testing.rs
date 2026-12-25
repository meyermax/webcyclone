//! An inspector that a test plays, over a real connection of this computer: for the tests of the core and of the window.

use std::{
    fs,
    io::{Read as _, Write as _},
    net::{TcpListener, TcpStream},
    path::Path,
    sync::{Arc, Mutex},
    thread,
    time::{Duration, Instant},
};

use serde_json::{Value, json};

/// The other end of a connection.
pub struct Inspector {
    stream: TcpStream,
}

impl Inspector {
    /// Tells of a process in the folder of the session, as `connector.cjs` does, and takes the connection.
    pub fn announced(folder: &Path, pid: u32, program: &str) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let url = format!("ws://127.0.0.1:{port}/the-id");
        let told = json!({"url": url, "pid": pid, "parent": 1, "program": program});
        let part = folder.join(format!("{pid}.part"));
        fs::write(&part, told.to_string()).unwrap();
        fs::rename(&part, folder.join(format!("{pid}.json"))).unwrap();
        let (mut stream, _) = listener.accept().unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(20)))
            .unwrap();
        let mut hello = Vec::new();
        while !hello.ends_with(b"\r\n\r\n") {
            hello.push(byte(&mut stream).unwrap());
        }
        stream
            .write_all(b"HTTP/1.1 101 Switching Protocols\r\n\r\n")
            .unwrap();
        Self { stream }
    }

    /// The next message; `None`: the debugger has left.
    pub fn hear(&mut self) -> Option<Value> {
        let kind = byte(&mut self.stream)? & 0x0f;
        let length = match byte(&mut self.stream)? & 0x7f {
            126 => usize::from(byte(&mut self.stream)?) << 8 | usize::from(byte(&mut self.stream)?),
            127 => panic!("a long message"),
            short => short.into(),
        };
        let mut data = vec![0; 4 + length];
        self.stream.read_exact(&mut data).ok()?;
        let (mask, data) = data.split_at(4);
        let shown = data
            .iter()
            .zip(mask.iter().cycle())
            .map(|(byte, mask)| byte ^ mask);
        let shown: Vec<u8> = shown.collect();
        (kind == 1).then(|| serde_json::from_slice(&shown).unwrap())
    }

    /// Answers the messages up to one of the method with nothing, and gives that one.
    pub fn up_to(&mut self, method: &str) -> Value {
        loop {
            let message = self.hear().unwrap_or_else(|| panic!("no {method}"));
            let is_it = message["method"] == method;
            if !is_it {
                self.say(&json!({"id": message["id"], "result": {}}));
                continue;
            }
            return message;
        }
    }

    pub fn say(&mut self, message: &Value) {
        self.stream.write_all(&frame(message)).unwrap();
    }

    pub fn event(&mut self, method: &str, params: Value) {
        self.say(&json!({"method": method, "params": params}));
    }

    /// A message as JSON.
    pub fn say_text(&mut self, message: &str) {
        let message = serde_json::from_str(message);
        self.say(&message.expect("a message"));
    }

    /// An event with its parameters as JSON: for the tests of a crate that has no JSON.
    pub fn event_of(&mut self, method: &str, params: &str) {
        let params =
            serde_json::from_str(params).unwrap_or_else(|error| panic!("{error}: {params}"));
        self.event(method, params);
    }
}

/// An inspector that answers by itself, on a thread of its own: for a window that asks while it draws.
pub struct Served {
    stream: Arc<Mutex<TcpStream>>,
    asked: Arc<Mutex<Vec<(String, String)>>>,
}

impl Inspector {
    /// From now on every message is answered: with the JSON that `answer` gives for the method and the parameters, else
    /// with an empty result. A text that begins with `!` is an error.
    pub fn serve(
        mut self,
        answer: impl Fn(&str, &str) -> Option<String> + Send + 'static,
    ) -> Served {
        let writes = self.stream.try_clone().unwrap();
        let served = Served {
            stream: Arc::new(Mutex::new(writes)),
            asked: Arc::default(),
        };
        let (stream, asked) = (served.stream.clone(), served.asked.clone());
        // It waits for as long as the test runs.
        self.stream.set_read_timeout(None).unwrap();
        thread::spawn(move || {
            while let Some(message) = self.hear() {
                let method = message["method"].as_str().unwrap_or_default().to_owned();
                let params = message["params"].to_string();
                let given = answer(&method, &params).unwrap_or_else(|| "{}".to_owned());
                asked.lock().unwrap().push((method, params));
                let id = &message["id"];
                let reply = match given.strip_prefix('!') {
                    Some(error) => json!({"id": id, "error": {"message": error}}),
                    None => {
                        let given: Value = serde_json::from_str(&given).expect("an answer");
                        json!({"id": id, "result": given})
                    }
                };
                // The debugger may have left meanwhile.
                let _ = stream.lock().unwrap().write_all(&frame(&reply));
            }
        });
        served
    }
}

impl Served {
    pub fn event_of(&self, method: &str, params: &str) {
        let params: Value = serde_json::from_str(params).expect("the parameters");
        let event = json!({"method": method, "params": params});
        let mut stream = self.stream.lock().unwrap();
        stream.write_all(&frame(&event)).unwrap();
    }

    /// The parameters of every message of the method until now, as JSON.
    pub fn asked(&self, method: &str) -> Vec<String> {
        let asked = self.asked.lock().unwrap();
        let of_it = asked.iter().filter(|(asked, _)| asked == method);
        of_it.map(|(_, params)| params.clone()).collect()
    }
}

/// A message as a server sends it.
fn frame(message: &Value) -> Vec<u8> {
    let text = message.to_string();
    let mut frame = vec![0x81, 126];
    frame.extend((text.len() as u16).to_be_bytes());
    frame.extend(text.as_bytes());
    frame
}

fn byte(stream: &mut TcpStream) -> Option<u8> {
    let mut byte = [0];
    stream.read_exact(&mut byte).ok()?;
    Some(byte[0])
}

/// Waits until `found` has it, for as long as a busy machine needs.
pub fn wait_for<T>(what: &str, mut found: impl FnMut() -> Option<T>) -> T {
    let until = Instant::now() + Duration::from_secs(20);
    loop {
        if let Some(found) = found() {
            return found;
        }
        assert!(Instant::now() < until, "waited for {what}");
        thread::sleep(Duration::from_millis(5));
    }
}
