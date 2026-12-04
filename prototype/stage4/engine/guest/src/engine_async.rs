//! The world `engine-async` (question 5 b): the handlers are `async func` of the component model, and the
//! slow service is an `async func` import. To the plugin `slowRead` gives a promise; the import runs as a
//! subtask of the call, and the handler returns to the host while it waits, so the host may call the
//! instance again meanwhile.

use std::{
    cell::RefCell,
    collections::BTreeMap,
    future::poll_fn,
    task::{Poll, Waker},
};

use rquickjs::{CatchResultExt, Ctx, Error, Function, IntoJs, Persistent, Promise, Value};

use crate::{
    bindings::exports::webcyclone::probe::engine::CallError,
    engine::{self, caught, response},
    wit::{commands::Argument, documents::DocumentEvent, errors::ApiError},
};

type Settle = (Persistent<Function<'static>>, Persistent<Function<'static>>);

#[derive(Default)]
struct Waiting {
    next: u64,
    /// The functions that settle the promises of imports that run.
    promises: BTreeMap<u64, Settle>,
    /// Imports that ended: what to settle their promises with.
    done: Vec<(u64, Result<String, ApiError>)>,
    wakers: Vec<Waker>,
}

thread_local! {
    static WAITING: RefCell<Waiting> = RefCell::new(Waiting::default());
}

pub mod services {
    use rquickjs::{Ctx, Function, Object, Persistent, Promise};

    use super::WAITING;
    use crate::wit::services_async;

    pub fn install<'js>(ctx: &Ctx<'js>, host: &Object<'js>) -> rquickjs::Result<()> {
        host.set(
            "answer",
            Function::new(ctx.clone(), |question: String| services_async::answer(&question))?,
        )?;
        host.set(
            "slowRead",
            Function::new(ctx.clone(), |ctx: Ctx<'js>, path: String| -> rquickjs::Result<Promise<'js>> {
                let (promise, resolve, reject) = Promise::new(&ctx)?;
                let settle = (Persistent::save(&ctx, resolve), Persistent::save(&ctx, reject));
                let id = WAITING.with_borrow_mut(|waiting| {
                    waiting.next += 1;
                    waiting.promises.insert(waiting.next, settle);
                    waiting.next
                });
                // A subtask of the current call of the component model.
                wit_bindgen::spawn_local(async move {
                    let result = services_async::slow_read(path).await;
                    WAITING.with_borrow_mut(|waiting| {
                        waiting.done.push((id, result));
                        for waker in waiting.wakers.drain(..) {
                            waker.wake();
                        }
                    });
                });
                Ok(promise)
            })?,
        )?;
        Ok(())
    }
}

/// Settles the promises of the imports that ended. Inside `with_plugin`.
fn deliver(ctx: &Ctx<'_>) -> Result<(), CallError> {
    let done = WAITING.with_borrow_mut(|waiting| std::mem::take(&mut waiting.done));
    for (id, result) in done {
        let Some((resolve, reject)) = WAITING.with_borrow_mut(|waiting| waiting.promises.remove(&id)) else {
            continue;
        };
        let call = match result {
            Ok(text) => resolve
                .restore(ctx)
                .and_then(|resolve| resolve.call::<_, ()>((text,))),
            Err(error) => reject.restore(ctx).and_then(|reject| {
                let message = format!("{}: {}", error.code, error.message);
                reject.call::<_, ()>((rquickjs::Exception::from_message(ctx.clone(), &message)?,))
            }),
        };
        call.map_err(|error| CallError::Engine(error.to_string()))?;
    }
    Ok(())
}

/// Waits until an import ends.
async fn next_import() {
    let mut first = true;
    poll_fn(|context| {
        WAITING.with_borrow_mut(|waiting| {
            if !first && !waiting.done.is_empty() {
                return Poll::Ready(());
            }
            first = false;
            if !waiting.done.is_empty() {
                return Poll::Ready(());
            }
            waiting.wakers.push(context.waker().clone());
            Poll::Pending
        })
    })
    .await
}

enum Step {
    Done(Persistent<Value<'static>>),
    Wait,
}

/// Runs the jobs of QuickJS until the value of the handler is settled, waiting for imports between.
async fn settle(value: Persistent<Value<'static>>) -> Result<Persistent<Value<'static>>, CallError> {
    loop {
        let step = engine::with_plugin(|ctx, _| {
            deliver(ctx)?;
            let value = value.clone().restore(ctx).map_err(|error| CallError::Engine(error.to_string()))?;
            let Ok(promise) = Promise::from_value(value.clone()) else {
                return Ok(Step::Done(Persistent::save(ctx, value)));
            };
            match promise.finish::<Value>() {
                Ok(result) => Ok(Step::Done(Persistent::save(ctx, result))),
                Err(Error::WouldBlock) => Ok(Step::Wait),
                Err(error) => match Err::<(), Error>(error).catch(ctx) {
                    Err(error) => Err(caught(ctx, error)),
                    Ok(()) => Err(CallError::Engine("an error without an error".into())),
                },
            }
        })?;
        match step {
            Step::Done(value) => return Ok(value),
            Step::Wait => {
                if WAITING.with_borrow(|waiting| waiting.promises.is_empty()) {
                    return Err(CallError::Engine("the handler waits for something that never comes".into()));
                }
                next_import().await;
            }
        }
    }
}

pub async fn call_run(command: String, args: Vec<Argument>) -> Result<String, CallError> {
    let value = engine::with_plugin(|ctx, exports| {
        let run = engine::exported(&exports, "run")?;
        let args = args.into_js(ctx).map_err(|error| CallError::Engine(error.to_string()))?;
        let value: Value = run.call((command, args)).catch(ctx).map_err(|error| caught(ctx, error))?;
        Ok(Persistent::save(ctx, value))
    })?;
    let value = settle(value).await?;
    engine::with_plugin(|ctx, _| {
        let value = value.restore(ctx).map_err(|error| CallError::Engine(error.to_string()))?;
        response(ctx, value)
    })
}

pub async fn call_event(event: DocumentEvent) -> Result<(), CallError> {
    let value = engine::with_plugin(|ctx, exports| {
        let handler = engine::exported(&exports, "event")?;
        let event = event.into_js(ctx).map_err(|error| CallError::Engine(error.to_string()))?;
        let value: Value = handler.call((event,)).catch(ctx).map_err(|error| caught(ctx, error))?;
        Ok(Persistent::save(ctx, value))
    })?;
    settle(value).await.map(|_| ())
}
