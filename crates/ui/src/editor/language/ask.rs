//! The questions of the editors to the providers of languages (docs/decisions/0025, 0162): each runs on a thread of the
//! core, its answer waits in an inbox that `poll` of the window drains (`crate::bell`), and no key waits for it (AR-4).
//! A question lives as long as its [`Question`] is kept: dropped, it cancels the call of the plugin.

use std::sync::Arc;

use async_channel::{Receiver, Sender};
use webcyclone_core::Runtime;

use crate::bell::{Bell, Inbox, forward};

/// A question on its way. Dropping it cancels it: its answer never comes.
#[derive(Debug)]
pub struct Question {
    id: u64,
    /// Closed when the question is dropped: the task that waits for the answer ends.
    _kept: Sender<()>,
}

impl Question {
    pub fn is(&self, id: u64) -> bool {
        self.id == id
    }
}

/// Asks, and keeps the answers of type `T` until the window takes them.
pub struct Questions<T> {
    runtime: Arc<dyn Runtime>,
    send: Sender<(u64, T)>,
    answers: Inbox<(u64, T)>,
    last: u64,
}

impl<T: Send + 'static> Questions<T> {
    pub fn new(runtime: Arc<dyn Runtime>, bell: &Bell) -> Self {
        let (send, receive) = async_channel::unbounded();
        let answers = forward(
            &*runtime,
            bell,
            receive,
            |answers: &mut Receiver<(u64, T)>| Box::pin(async move { answers.recv().await.ok() }),
        );
        Self {
            runtime,
            send,
            answers,
            last: 0,
        }
    }

    /// What came since the window looked last, with the id of the question of each.
    pub fn drain(&self) -> Vec<(u64, T)> {
        self.answers.drain()
    }

    /// Asks: `asking` gets the end of the channel, for a question that says something before its answer.
    pub fn ask<F>(&mut self, asking: impl FnOnce(Say<T>) -> F) -> Question
    where
        F: Future<Output = T> + Send + 'static,
    {
        self.last += 1;
        let id = self.last;
        let (kept, dropped) = async_channel::bounded::<()>(1);
        let say = Say {
            id,
            send: self.send.clone(),
        };
        let answer = asking(say);
        let send = self.send.clone();
        self.runtime.spawn(Box::pin(async move {
            let answered = async { Some(answer.await) };
            let gone = async {
                let _ = dropped.recv().await;
                None
            };
            if let Some(answer) = futures_lite::future::or(answered, gone).await {
                let _ = send.send((id, answer)).await;
            }
        }));
        Question { id, _kept: kept }
    }
}

/// What a question says before its answer, such as that it still waits for the server.
pub struct Say<T> {
    id: u64,
    send: Sender<(u64, T)>,
}

impl<T> Say<T> {
    pub fn say(&self, said: T) {
        let _ = self.send.try_send((self.id, said));
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use webcyclone_core::testing::{ThreadRuntime, eventually};

    use super::*;

    /// AR-4, NAV-2: the answer of a question that is kept comes with its id; one that was dropped is cancelled, its
    /// call is dropped with it and says nothing.
    #[test]
    fn rs1_ar4_a_dropped_question_is_cancelled() {
        let mut questions = Questions::<&str>::new(Arc::new(ThreadRuntime), &Bell::default());
        let (first, first_answer) = async_channel::bounded::<&str>(1);
        let (second, second_answer) = async_channel::bounded::<&str>(1);
        let dropped = questions.ask(|_| async move { first_answer.recv().await.unwrap_or("none") });
        let kept = questions.ask(|say| async move {
            say.say("waiting");
            second_answer.recv().await.unwrap_or("none")
        });
        drop(dropped);
        // The call of the dropped question goes: its channel has no receiver any more.
        eventually(|| first.is_closed());
        second.try_send("answer").unwrap();
        let heard = std::cell::RefCell::new(Vec::new());
        eventually(|| {
            heard.borrow_mut().extend(questions.drain());
            heard.borrow().len() == 2
        });
        let heard = heard.into_inner();
        assert!(heard.iter().all(|(id, _)| kept.is(*id)));
        let said: Vec<_> = heard.iter().map(|(_, said)| *said).collect();
        assert_eq!(said, ["waiting", "answer"]);
        std::thread::sleep(Duration::from_millis(20));
        assert!(questions.drain().is_empty(), "the dropped one says nothing");
    }
}
