//! The stderr of an instance and the place of a panic in it (docs/decisions/0126).
//!
//! An instance writes to its stderr what the plugin writes there, and a panic of Rust writes its line there before
//! the module traps: `thread '<unnamed>' panicked at src/lib.rs:31:41:` and the message on the next lines. The host
//! keeps only the end of the stderr, so whatever a plugin wrote before — `eprintln!` all its life — the line of the
//! panic is there and a write never fails; of a module in Rust it reads only that line, for the text of the trap and
//! the place in the source of the plugin.

use std::{
    collections::VecDeque,
    pin::Pin,
    sync::{Arc, Mutex},
    task::{Context, Poll},
};

use bytes::Bytes;
use wasmtime_wasi::{
    cli::{IsTerminal, StdoutStream},
    p2::{OutputStream, Pollable, StreamError},
};
use webcyclone_plugin_api as api;

/// What one write of the instance may give at once.
const PERMIT: usize = 64 << 10;

/// The most of a message of a panic in the text of a trap.
const MESSAGE: usize = 1000;

/// The last bytes an instance wrote to its stderr.
#[derive(Clone)]
pub(crate) struct Tail {
    keep: usize,
    bytes: Arc<Mutex<VecDeque<u8>>>,
}

impl Tail {
    /// Keeps the last `keep` bytes.
    pub(crate) fn new(keep: usize) -> Self {
        Self {
            keep,
            bytes: Arc::default(),
        }
    }

    pub(crate) fn contents(&self) -> Vec<u8> {
        crate::lock(&self.bytes).iter().copied().collect()
    }

    fn push(&self, bytes: &[u8]) {
        let mut kept = crate::lock(&self.bytes);
        let bytes = &bytes[bytes.len().saturating_sub(self.keep)..];
        kept.extend(bytes);
        let over = kept.len().saturating_sub(self.keep);
        kept.drain(..over);
    }
}

#[wasmtime_wasi::async_trait]
impl OutputStream for Tail {
    fn write(&mut self, bytes: Bytes) -> Result<(), StreamError> {
        self.push(&bytes);
        Ok(())
    }

    fn flush(&mut self) -> Result<(), StreamError> {
        Ok(())
    }

    fn check_write(&mut self) -> Result<usize, StreamError> {
        Ok(PERMIT)
    }
}

#[wasmtime_wasi::async_trait]
impl Pollable for Tail {
    async fn ready(&mut self) {}
}

impl tokio::io::AsyncWrite for Tail {
    fn poll_write(
        self: Pin<&mut Self>,
        _: &mut Context<'_>,
        bytes: &[u8],
    ) -> Poll<std::io::Result<usize>> {
        self.push(bytes);
        Poll::Ready(Ok(bytes.len()))
    }

    fn poll_flush(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Poll::Ready(Ok(()))
    }

    fn poll_shutdown(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Poll::Ready(Ok(()))
    }
}

impl IsTerminal for Tail {
    fn is_terminal(&self) -> bool {
        false
    }
}

impl StdoutStream for Tail {
    fn p2_stream(&self) -> Box<dyn OutputStream> {
        Box::new(self.clone())
    }

    fn async_stream(&self) -> Box<dyn tokio::io::AsyncWrite + Send + Sync> {
        Box::new(self.clone())
    }
}

/// A panic of Rust as its hook wrote it.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Panic {
    /// As the compiler named it: `src/lib.rs` for a file of the plugin, relative to its crate.
    file: String,
    /// From 1, as the hook writes them.
    line: u32,
    column: u32,
    message: String,
}

impl Panic {
    /// `panicked at src/lib.rs:31:41: the message`.
    pub(crate) fn line(&self) -> String {
        format!(
            "panicked at {}:{}:{}: {}",
            self.file, self.line, self.column, self.message
        )
    }

    /// Its place in the folder of the plugin when it is in the sources of the plugin, `rust/src/*.rs`; not when it is
    /// in the SDK or the standard library.
    pub(crate) fn source(&self) -> Option<api::errors::SourcePlace> {
        let in_plugin = self.file.starts_with("src/")
            && self.file.ends_with(".rs")
            && !self.file.split('/').any(|part| part == "..");
        in_plugin.then(|| api::errors::SourcePlace {
            path: format!("rust/{}", self.file),
            position: api::text::Position {
                line: self.line.saturating_sub(1),
                character: self.column.saturating_sub(1),
            },
        })
    }
}

/// The last panic in what an instance wrote: `panicked at <file>:<line>:<column>:` and its message up to the note of
/// the hook or the end.
pub(crate) fn panic_of(stderr: &str) -> Option<Panic> {
    const AT: &str = " panicked at ";
    let start = stderr.rfind(AT)? + AT.len();
    let rest = &stderr[start..];
    let (head, message) = rest.split_once('\n').unwrap_or((rest, ""));
    let head = head.trim_end().strip_suffix(':').unwrap_or(head.trim_end());
    let mut parts = head.rsplitn(3, ':');
    let column = parts.next()?.parse().ok()?;
    let line = parts.next()?.parse().ok()?;
    let file = parts.next()?.to_owned();
    let message = message
        .split("\nnote: ")
        .next()
        .unwrap_or_default()
        .trim()
        .replace('\n', " ");
    let message = match message.chars().count() > MESSAGE {
        true => format!("{}…", message.chars().take(MESSAGE).collect::<String>()),
        false => message,
    };
    Some(Panic {
        file,
        line,
        column,
        message,
    })
}

/// The line the standard library of Rust writes before it aborts when an allocation fails — the memory of the instance
/// is at its limit: `memory allocation of 1048576 bytes failed`.
pub(crate) fn out_of_memory(stderr: &str) -> Option<String> {
    const LINE: &str = "memory allocation of ";
    let start = stderr.rfind(LINE)?;
    let line = stderr[start..].lines().next()?;
    line.ends_with(" bytes failed").then(|| line.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// AG-6, AG-16 (docs/decisions/0126): the place of a panic of a module in Rust is read from the line its hook
    /// writes, in the folder of the plugin when it is in its sources.
    #[test]
    fn ag6_the_place_of_a_panic_is_read_from_its_line() {
        let wrote = "eeee\nthread '<unnamed>' panicked at src/marks.rs:31:41:\nno mark at 7\nnote: run with \
                     `RUST_BACKTRACE=1` environment variable to display a backtrace\n";
        let panic = panic_of(wrote).expect("a panic");
        assert_eq!(panic.line(), "panicked at src/marks.rs:31:41: no mark at 7");
        let source = panic.source().expect("in the sources of the plugin");
        assert_eq!(source.path, "rust/src/marks.rs");
        assert_eq!((source.position.line, source.position.character), (30, 40));

        let in_sdk =
            panic_of("thread 'main' panicked at set/sdk/src/lib.rs:2:3:\nboom").expect("a panic");
        assert_eq!(in_sdk.source(), None, "not a file of the plugin");
        assert_eq!(panic_of("eeee only"), None);
        // The last one is the one that ended the instance.
        let two =
            "x panicked at src/a.rs:1:1:\nfirst\nnote: …\ny panicked at src/b.rs:2:2:\nsecond";
        assert_eq!(panic_of(two).expect("a panic").file, "src/b.rs");
    }

    /// PL-18: a module whose allocation failed at the limit of its memory said so.
    #[test]
    fn pl18_an_allocation_that_failed_is_read_from_its_line() {
        assert_eq!(
            out_of_memory("x\nmemory allocation of 1048576 bytes failed\n").as_deref(),
            Some("memory allocation of 1048576 bytes failed")
        );
        assert_eq!(out_of_memory("memory allocation of a lot"), None);
    }

    /// AG-6: whatever a plugin wrote before, the end of its stderr is kept and every write is taken.
    #[test]
    fn ag6_the_stderr_keeps_its_end() {
        let mut tail = Tail::new(8);
        for _ in 0..100 {
            assert!(OutputStream::write(&mut tail, Bytes::from_static(b"eeeeeeeeee")).is_ok());
        }
        OutputStream::write(&mut tail, Bytes::from_static(b"panic")).expect("taken");
        assert_eq!(tail.contents(), b"eeepanic");
        assert_eq!(OutputStream::check_write(&mut tail).ok(), Some(PERMIT));
    }
}
