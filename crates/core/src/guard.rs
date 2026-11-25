//! Code of a plugin must not unwind into the core (REL-1).
//!
//! What cannot be caught is a panic while another one unwinds, for example in the `drop` of a local
//! variable of a handler that panicked: Rust ends the process (docs/decisions/0015).

use std::{
    any::Any,
    panic::{AssertUnwindSafe, catch_unwind},
    pin::Pin,
    task::{Context, Poll},
};

use crate::api::BoxFuture;

/// A future of a plugin: a panic while it runs or while it is dropped does not reach the core.
pub(crate) struct Guarded<T>(Option<BoxFuture<'static, T>>);

impl<T> Guarded<T> {
    pub(crate) fn new(future: BoxFuture<'static, T>) -> Self {
        Self(Some(future))
    }
}

impl<T> Future for Guarded<T> {
    /// The result, or what the panic said.
    type Output = Result<T, String>;

    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        let Some(future) = &mut self.0 else {
            return Poll::Pending; // ended already
        };
        let output = match guarded(|| future.as_mut().poll(cx)) {
            Ok(Poll::Pending) => return Poll::Pending,
            Ok(Poll::Ready(output)) => Ok(output),
            Err(panic) => Err(panic),
        };
        if let Some(future) = self.0.take() {
            drop_quietly(future);
        }
        Poll::Ready(output)
    }
}

impl<T> Drop for Guarded<T> {
    fn drop(&mut self) {
        if let Some(future) = self.0.take() {
            drop_quietly(future);
        }
    }
}

/// Runs code of a plugin. The error is what the panic said.
pub(crate) fn guarded<T>(code: impl FnOnce() -> T) -> Result<T, String> {
    catch_unwind(AssertUnwindSafe(code)).map_err(panic_message)
}

/// Drops a value that belongs to a plugin.
pub(crate) fn drop_quietly<T>(value: T) {
    let _ = guarded(|| drop(value));
}

fn panic_message(payload: Box<dyn Any + Send>) -> String {
    let payload = match payload.downcast::<&'static str>() {
        Ok(message) => return (*message).to_owned(),
        Err(payload) => payload,
    };
    match payload.downcast::<String>() {
        Ok(message) => *message,
        Err(payload) => {
            // A value of the plugin whose `drop` could panic again.
            std::mem::forget(payload);
            "a panic without a message".to_owned()
        }
    }
}

#[cfg(test)]
mod tests {
    use futures_lite::future::block_on;

    use super::*;

    struct PanicsOnDrop;

    impl Drop for PanicsOnDrop {
        fn drop(&mut self) {
            panic!("dropped");
        }
    }

    #[test]
    fn rel1_a_panic_becomes_its_message() {
        let literal = Guarded::<()>::new(Box::pin(async { panic!("plain") }));
        assert_eq!(block_on(literal), Err("plain".to_owned()));
        let formatted = Guarded::<()>::new(Box::pin(async { panic!("number {}", 1) }));
        assert_eq!(block_on(formatted), Err("number 1".to_owned()));
        let value = Guarded::<()>::new(Box::pin(async { std::panic::panic_any(PanicsOnDrop) }));
        assert_eq!(block_on(value), Err("a panic without a message".to_owned()));
    }

    #[test]
    fn rel1_a_panic_while_a_future_is_dropped_does_not_unwind() {
        struct Finishes {
            _alive: PanicsOnDrop,
        }
        impl Future for Finishes {
            type Output = u8;
            fn poll(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<u8> {
                Poll::Ready(1)
            }
        }
        let finished = Guarded::new(Box::pin(Finishes {
            _alive: PanicsOnDrop,
        }));
        assert_eq!(block_on(finished), Ok(1));

        let mut abandoned = Guarded::<()>::new(Box::pin(async {
            let _alive = PanicsOnDrop;
            std::future::pending::<()>().await;
        }));
        let polled = block_on(futures_lite::future::poll_once(&mut abandoned));
        assert!(polled.is_none());
        drop(abandoned);
    }
}
