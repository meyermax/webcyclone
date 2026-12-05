//! Calls of the host and the JavaScript they run.
//!
//! Every export that runs JavaScript first asks the host which call it is (`engine-host.started`). The number
//! goes with the JavaScript that runs for the call: the interrupt handler of QuickJS asks the host whether
//! the time of exactly that call is over, and so does the engine before it runs JavaScript of the call
//! again after an `await`. Several calls may wait in one instance at the same time (component model async);
//! JavaScript runs for one of them at a time.
//!
//! A service that may take time gives the plugin a promise. Its import runs as a task of the call that
//! started it (`wit_bindgen::spawn_local`); when it ends, the promise is settled by whichever call runs
//! JavaScript next, and the jobs that follow run as part of the call that started the import. A call whose
//! time is over, or that the host dropped, gets nothing more: its promises are not settled.

use std::{
    cell::{Cell, RefCell},
    collections::BTreeMap,
    future::{Future, poll_fn},
    task::{Poll, Waker},
};

use rquickjs::{
    CatchResultExt, Ctx, Function, Object, Persistent, Promise, Value, function::This,
    function::Rest,
};

use crate::{
    bindings::webcyclone::{
        engine::engine_host::{self, Level},
        plugin::errors::ApiError,
    },
    convert::{Budget, Conv},
    errors, plugin,
};

/// What settles the promise of a service that ended: the value or the error, as values of JavaScript.
pub struct Settle(Box<dyn for<'js> FnOnce(&Ctx<'js>) -> rquickjs::Result<Result<Value<'js>, Value<'js>>>>);

impl Settle {
    pub fn new(
        settle: impl for<'js> FnOnce(&Ctx<'js>) -> rquickjs::Result<Result<Value<'js>, Value<'js>>> + 'static,
    ) -> Self {
        Settle(Box::new(settle))
    }
}

type Settlers = (Persistent<Function<'static>>, Persistent<Function<'static>>);

/// A promise that was rejected while nothing waited for it: the call it happened in, the promise, and what the
/// reason says.
struct Rejected {
    call: u64,
    promise: Persistent<Value<'static>>,
    message: String,
    stack: String,
}

#[derive(Default)]
struct Waiting {
    next: u64,
    /// The promises of services that run: the call that started each and what settles it.
    imports: BTreeMap<u64, (u64, Settlers)>,
    /// Where in the plugin each service that runs was called: `file:line:column`.
    called_at: BTreeMap<u64, String>,
    /// Promises rejected with no handler yet: reported when their call ends, unless a handler came meanwhile
    /// (review B, finding 13).
    rejected: Vec<Rejected>,
    /// Services that ended.
    done: Vec<(u64, Settle)>,
    /// One more each time a service ends.
    generation: u64,
    /// The calls that wait for a service to end.
    wakers: BTreeMap<u64, Waker>,
}

thread_local! {
    /// The call whose JavaScript runs; 0: none.
    static CURRENT: Cell<u64> = const { Cell::new(0) };
    static WAITING: RefCell<Waiting> = RefCell::new(Waiting::default());
}

/// The interrupt handler of QuickJS: whether the call whose JavaScript runs has to stop.
pub fn interrupted() -> bool {
    match CURRENT.get() {
        0 => false,
        call => engine_host::interrupted(call),
    }
}

/// Forgets everything of the plugin before another one is loaded: its values belong to its runtime.
pub fn clear() {
    WAITING.with_borrow_mut(|waiting| {
        waiting.imports.clear();
        waiting.called_at.clear();
        waiting.done.clear();
        waiting.rejected.clear();
    });
}

/// The promise rejection tracker of QuickJS: a promise rejected while nothing waits for it is kept with its call,
/// and forgotten when a handler is attached to it later (AG-6, review B, finding 13).
pub fn rejection<'js>(ctx: Ctx<'js>, promise: Value<'js>, reason: Value<'js>, is_handled: bool) {
    if is_handled {
        WAITING.with_borrow_mut(|waiting| {
            waiting.rejected.retain(|rejected| {
                let kept = rejected.promise.clone().restore(&ctx);
                !kept.is_ok_and(|kept| kept == promise)
            });
        });
        return;
    }
    let (message, stack) = match reason.as_object() {
        Some(object) if reason.as_exception().is_some() => {
            let name: String = object.get("name").unwrap_or_default();
            let message: String = object.get("message").unwrap_or_default();
            let stack: String = object.get("stack").unwrap_or_default();
            let message = if name.is_empty() { message } else { format!("{name}: {message}") };
            (message, stack)
        }
        _ => match errors::api_error_of(&reason) {
            Some(error) => (format!("{} ({})", error.message, error.code), String::new()),
            None => (errors::text_of(&ctx, reason), String::new()),
        },
    };
    let rejected = Rejected { call: CURRENT.get(), promise: Persistent::save(&ctx, promise), message, stack };
    WAITING.with_borrow_mut(|waiting| waiting.rejected.push(rejected));
}

/// The end of a call: what it left behind is told. A promise rejected that nothing waited for is a line of the
/// log with its stack and the error of the call; a service the call started and did not wait for gets no answer —
/// its task ends with the call — which is a line of the log with where it was called (AG-6, review B, finding 13).
fn ended(call: u64, place: &str) -> Result<(), ApiError> {
    let (rejected, forgotten) = WAITING.with_borrow_mut(|waiting| {
        let (ours, others): (Vec<Rejected>, Vec<Rejected>) =
            std::mem::take(&mut waiting.rejected).into_iter().partition(|rejected| rejected.call == call);
        waiting.rejected = others;
        let services: Vec<u64> =
            waiting.imports.iter().filter(|(_, (of, _))| *of == call).map(|(id, _)| *id).collect();
        let mut forgotten = Vec::new();
        for id in services {
            waiting.imports.remove(&id);
            forgotten.push(waiting.called_at.remove(&id).unwrap_or_default());
        }
        (ours, forgotten)
    });
    for at in forgotten {
        let at = if at.is_empty() { String::new() } else { format!(" at {at}") };
        engine_host::log(
            Level::Error,
            &format!(
                "{place}: the call ended before a service it called{at} answered, so its answer and its error are lost; \
                 `await` the promise of the service"
            ),
        );
    }
    let mut first = None;
    for rejected in rejected {
        let text = format!("Uncaught (in promise) {}", rejected.message);
        let shown = if rejected.stack.is_empty() { text.clone() } else { format!("{text}\n{}", rejected.stack) };
        engine_host::log(Level::Error, &format!("{place}: {shown}"));
        if first.is_none() {
            first = Some(errors::unhandled_rejection(place, &text, &rejected.stack));
        }
    }
    first.map_or(Ok(()), Err)
}

/// A service that may take time: starts it as a task of the current call and gives the plugin a promise.
pub fn import<'js>(ctx: &Ctx<'js>, future: impl Future<Output = Settle> + 'static) -> rquickjs::Result<Value<'js>> {
    let call = CURRENT.get();
    if call == 0 {
        return Err(rquickjs::Exception::throw_internal(ctx, "a service that waits is called outside of a call"));
    }
    let (promise, resolve, reject) = Promise::new(ctx)?;
    let settlers = (Persistent::save(ctx, resolve), Persistent::save(ctx, reject));
    // Where the plugin called the service: told if the call ends without waiting for it.
    let stack = rquickjs::Exception::from_message(ctx.clone(), "").ok().and_then(|error| error.stack());
    let called_at = stack.as_deref().and_then(errors::top_frame);
    let id = WAITING.with_borrow_mut(|waiting| {
        waiting.next += 1;
        waiting.imports.insert(waiting.next, (call, settlers));
        if let Some((file, line, column)) = called_at {
            waiting.called_at.insert(waiting.next, format!("{file}:{line}:{column}"));
        }
        waiting.next
    });
    // A task of the current call of the component model: dropped with the call.
    drop(wit_bindgen::spawn_local(async move {
        let settle = future.await;
        WAITING.with_borrow_mut(|waiting| {
            waiting.done.push((id, settle));
            waiting.generation += 1;
            for (_, waker) in std::mem::take(&mut waiting.wakers) {
                waker.wake();
            }
        });
    }));
    Ok(promise.into_value())
}

/// Runs `work` with JavaScript of the call, unless its time is over.
fn enter<R>(call: u64, place: &str, work: impl for<'js> FnOnce(&Ctx<'js>) -> Result<R, ApiError>) -> Result<R, ApiError> {
    if engine_host::interrupted(call) {
        return Err(errors::timeout(place));
    }
    let previous = CURRENT.replace(call);
    let result = plugin::with(place, work);
    CURRENT.set(previous);
    result
}

/// Runs the jobs of QuickJS. A job that throws is told to the log, unless the engine stopped it; the others run.
fn drain(ctx: &Ctx<'_>) {
    while let Err(error) = ctx.drain_jobs() {
        let text = match error.into_value(ctx) {
            Ok(value) => errors::text_of(ctx, value),
            Err(error) => error.to_string(),
        };
        if text != "InternalError: interrupted" {
            engine_host::log(Level::Error, &format!("Uncaught in a job: {text}"));
        }
    }
}

/// Settles the promises of the services that ended, each as a part of the call that started it.
fn deliver(ctx: &Ctx<'_>) {
    let done = WAITING.with_borrow_mut(|waiting| std::mem::take(&mut waiting.done));
    for (id, settle) in done {
        let Some((call, (resolve, reject))) = WAITING.with_borrow_mut(|waiting| {
            waiting.called_at.remove(&id);
            waiting.imports.remove(&id)
        }) else {
            continue;
        };
        // Nobody waits for a call that is over.
        if engine_host::interrupted(call) {
            continue;
        }
        let previous = CURRENT.replace(call);
        let settled = (settle.0)(ctx).catch(ctx);
        let outcome = match settled {
            Ok(Ok(value)) => resolve.restore(ctx).and_then(|resolve| resolve.call::<_, ()>((value,))),
            Ok(Err(error)) => reject.restore(ctx).and_then(|reject| reject.call::<_, ()>((error,))),
            Err(caught) => {
                let error = rquickjs::Exception::from_message(ctx.clone(), &caught.to_string());
                reject.restore(ctx).and_then(|reject| reject.call::<_, ()>((error?,)))
            }
        };
        if let Err(error) = outcome {
            engine_host::log(Level::Error, &format!("a promise of a service was not settled: {error}"));
        }
        drain(ctx);
        CURRENT.set(previous);
    }
}

/// Removes the waker of a call when its future ends or is dropped.
struct Task(u64);

impl Drop for Task {
    fn drop(&mut self) {
        WAITING.with_borrow_mut(|waiting| waiting.wakers.remove(&self.0));
    }
}

/// Waits until a service ends, whichever call started it.
async fn next_service(call: u64, seen: u64) {
    poll_fn(|context| {
        WAITING.with_borrow_mut(|waiting| {
            if waiting.generation != seen {
                return Poll::Ready(());
            }
            waiting.wakers.insert(call, context.waker().clone());
            Poll::Pending
        })
    })
    .await
}

/// Waits until `value`, a promise or not, is settled: runs the jobs of QuickJS and settles the promises of
/// services as they end.
pub async fn settle(call: u64, place: &str, value: Persistent<Value<'static>>) -> Result<Persistent<Value<'static>>, ApiError> {
    let _task = Task(call);
    loop {
        let seen = WAITING.with_borrow(|waiting| waiting.generation);
        let settled = enter(call, place, |ctx| {
            deliver(ctx);
            drain(ctx);
            let value = value.clone().restore(ctx).map_err(|error| errors::engine(place, error.to_string()))?;
            let Some(promise) = value.as_promise() else {
                return Ok(Some(Persistent::save(ctx, value)));
            };
            match promise.result::<Value>() {
                None => Ok(None),
                Some(Ok(value)) => Ok(Some(Persistent::save(ctx, value))),
                Some(Err(error)) => {
                    let caught = rquickjs::CaughtError::from_error(ctx, error);
                    Err(errors::caught(ctx, call, place, caught))
                }
            }
        })?;
        if let Some(value) = settled {
            return Ok(value);
        }
        next_service(call, seen).await;
    }
}

/// A handler: calls the method of the object that the entry module exported by default, waits for what it
/// returns and converts it.
pub async fn handle<T>(
    handler: &'static str,
    method: &'static str,
    args: impl for<'js> FnOnce(&Ctx<'js>) -> rquickjs::Result<Vec<Value<'js>>>,
    result: impl for<'js> FnOnce(&Ctx<'js>, Value<'js>) -> Conv<T>,
) -> Result<T, ApiError> {
    let call = engine_host::started();
    run(call, handler, method, args, result).await?.ok_or_else(|| no_handler(&format!("{handler}.{method}")))
}

/// An event: a plugin without the handler object does not listen to it, which is not an error.
pub async fn event(
    handler: &'static str,
    method: &'static str,
    args: impl for<'js> FnOnce(&Ctx<'js>) -> rquickjs::Result<Vec<Value<'js>>>,
    result: impl for<'js> FnOnce(&Ctx<'js>, Value<'js>) -> Conv<()>,
) -> Result<(), ApiError> {
    let call = engine_host::started();
    let listens = enter(call, handler, |ctx| Ok(plugin::has_handler(ctx, handler)))?;
    if !listens {
        return Ok(());
    }
    run(call, handler, method, args, result).await?.ok_or_else(|| no_handler(&format!("{handler}.{method}")))
}

/// Calls the method; `None` when the plugin does not have it.
async fn run<T>(
    call: u64,
    handler: &'static str,
    method: &'static str,
    args: impl for<'js> FnOnce(&Ctx<'js>) -> rquickjs::Result<Vec<Value<'js>>>,
    result: impl for<'js> FnOnce(&Ctx<'js>, Value<'js>) -> Conv<T>,
) -> Result<Option<T>, ApiError> {
    let place = format!("{handler}.{method}");
    let value = enter(call, &place, |ctx| {
        let (object, function) = match plugin::handler(ctx, handler, method) {
            Ok(found) => found,
            Err(Some(error)) => return Err(error),
            Err(None) => return Ok(None),
        };
        let args = args(ctx).catch(ctx).map_err(|caught| errors::caught(ctx, call, &place, caught))?;
        let value: Value = function
            .call((This(object), Rest(args)))
            .catch(ctx)
            .map_err(|caught| errors::caught(ctx, call, &place, caught))?;
        Ok(Some(Persistent::save(ctx, value)))
    })?;
    let Some(value) = value else {
        return Ok(None);
    };
    let value = settle(call, &place, value).await;
    let left = ended(call, &place);
    let value = value?;
    let converted = enter(call, &place, |ctx| {
        let value = value.restore(ctx).map_err(|error| errors::engine(&place, error.to_string()))?;
        let budget = Budget::start();
        let converted = result(ctx, value).map_err(|wrong| errors::wrong(&place, wrong, call, ctx));
        drop(budget);
        converted.map(Some)
    })?;
    left.map(|()| converted)
}

/// The methods of the handlers of the loaded plugin, as a call with its limit: reading them may run its code.
pub async fn methods() -> Result<Vec<String>, ApiError> {
    let call = engine_host::started();
    let place = "engine.handlers";
    enter(call, place, |ctx| {
        plugin::methods(ctx).catch(ctx).map_err(|caught| errors::caught(ctx, call, place, caught))
    })
}

fn no_handler(place: &str) -> ApiError {
    errors::error(
        "plugin.missing-handler",
        place,
        "the plugin has no such handler",
        "the handler in what the entry module exports by default",
        "export it: `export default { commandHandler: { run(command, args) { … } } }`",
    )
}

/// Loads the plugin from what `make` gives, as the call `call`.
pub async fn load(
    call: u64,
    place: &str,
    main: &str,
    make: impl FnOnce() -> Result<(), ApiError>,
) -> Result<(), ApiError> {
    clear();
    make()?;
    let promise = enter(call, place, |ctx| {
        let promise = rquickjs::Module::import(ctx, main)
            .catch(ctx)
            .map_err(|caught| errors::caught(ctx, call, place, caught))?;
        Ok(Persistent::save(ctx, promise.into_value()))
    });
    let namespace = match promise {
        Ok(promise) => settle(call, place, promise).await,
        Err(error) => Err(error),
    };
    let left = ended(call, place);
    // An `import` that is refused is the error, with its place, whatever QuickJS made of it.
    let namespace = namespace.map_err(|error| match plugin::take_refused() {
        Some(refused) => errors::refused_import(place, refused),
        None => error,
    })?;
    let handlers = enter(call, place, |ctx| {
        let namespace = namespace.restore(ctx).map_err(|error| errors::engine(place, error.to_string()))?;
        let handlers = namespace
            .as_object()
            .and_then(|namespace| namespace.get::<_, Option<Object>>("default").ok().flatten());
        let Some(handlers) = handlers else {
            return Err(errors::error(
                "plugin.no-default-export",
                &format!("{place}, {main}"),
                "the entry module exports no object by default",
                "the handlers of the plugin as the default export",
                "end the entry module with `export default { … } satisfies Plugin`",
            ));
        };
        Ok(Persistent::save(ctx, handlers))
    })?;
    plugin::keep_handlers(handlers);
    left
}
