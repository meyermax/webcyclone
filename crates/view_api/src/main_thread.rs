//! A command that the main thread does, asked for from another thread (docs/decisions/0022).
//!
//! The commands of the core and of the native views are done in the main thread, with the window at hand.
//! A key, Find Action or a button runs them there already; a plugin that runs one (`commands.execute`)
//! calls the handler of its plugin on a background thread, and the handler asks the window this way.

use async_channel::{Receiver, Sender};
use webcyclone_plugin_api::{commands::Argument, errors::ApiError};

/// Asks the main thread to do a command: the handler of a plugin of the core, or of a plugin with native
/// views, gives it the commands that the window does. A clone asks the same window.
#[derive(Clone)]
pub struct MainThreadCommands(Sender<MainThreadRequest>);

/// One command that is asked for.
pub struct MainThreadRequest {
    command: String,
    args: Vec<Argument>,
    answer: Answer,
}

/// Where the result of a request goes. Nobody may be waiting for it.
pub struct Answer(Sender<Result<(), ApiError>>);

/// What [`MainThreadCommands`] asks for: the window of the project takes the requests and does them.
pub struct MainThreadRequests(Receiver<MainThreadRequest>);

/// For the handler of a plugin, and for the window that does its commands.
pub fn main_thread_commands() -> (MainThreadCommands, MainThreadRequests) {
    let (sender, requests) = async_channel::unbounded();
    (MainThreadCommands(sender), MainThreadRequests(requests))
}

impl MainThreadCommands {
    /// Ends when the command is done; with an error when there is no window to do it.
    pub async fn run(&self, command: String, args: Vec<Argument>) -> Result<(), ApiError> {
        let (answer, answers) = async_channel::bounded(1);
        let place = format!("command {command}");
        let request = MainThreadRequest {
            command,
            args,
            answer: Answer(answer),
        };
        // A request that cannot be sent is dropped together with the sender of the answer.
        let _ = self.0.try_send(request);
        answers.recv().await.unwrap_or_else(|_| {
            Err(ApiError {
                code: "ui.no-window".into(),
                place,
                message: "there is no window to run the command in".into(),
                expected: "an open window of the project".into(),
                fix: "open the project first".into(),
                source: None,
            })
        })
    }
}

impl MainThreadRequest {
    pub fn command(&self) -> &str {
        &self.command
    }

    /// The command, its arguments and where its result goes.
    pub fn into_parts(self) -> (String, Vec<Argument>, Answer) {
        (self.command, self.args, self.answer)
    }
}

impl Answer {
    pub fn send(self, result: Result<(), ApiError>) {
        // Nobody may be waiting.
        let _ = self.0.try_send(result);
    }
}

impl MainThreadRequests {
    /// The next request; `None` when nobody can ask any more.
    pub async fn next(&self) -> Option<MainThreadRequest> {
        self.0.recv().await.ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// REL-1: a plugin that asks a window that is gone is told so and does not wait for ever.
    #[test]
    fn rel1_a_command_without_a_window_says_so() {
        let (commands, requests) = main_thread_commands();
        drop(requests);
        let run = commands.run("sample.do".into(), Vec::new());
        let error = futures_executor(run).unwrap_err();
        assert_eq!(
            (error.code.as_str(), error.place.as_str()),
            ("ui.no-window", "command sample.do")
        );
    }

    /// A request is answered with what the window did.
    #[test]
    fn ag6_the_answer_of_the_window_comes_back() {
        let (commands, requests) = main_thread_commands();
        let window = std::thread::spawn(move || {
            let request = futures_executor(requests.next()).expect("a request");
            assert_eq!(request.command(), "sample.do");
            let (_, args, answer) = request.into_parts();
            assert_eq!(args.len(), 1);
            answer.send(Ok(()));
        });
        let args = vec![Argument::new("name", "value")];
        assert_eq!(
            futures_executor(commands.run("sample.do".into(), args)),
            Ok(())
        );
        window.join().unwrap();
    }

    /// A small executor for one future: the channels need no runtime.
    fn futures_executor<T>(future: impl std::future::Future<Output = T>) -> T {
        use std::{
            pin::pin,
            sync::Arc,
            task::{Context, Poll, Wake},
            thread::{self, Thread},
        };
        struct Unpark(Thread);
        impl Wake for Unpark {
            fn wake(self: Arc<Self>) {
                self.0.unpark();
            }
        }
        let waker = Arc::new(Unpark(thread::current())).into();
        let mut context = Context::from_waker(&waker);
        let mut future = pin!(future);
        loop {
            match future.as_mut().poll(&mut context) {
                Poll::Ready(value) => return value,
                Poll::Pending => thread::park(),
            }
        }
    }
}
