//! Where the methods run: the interface of a handler and how the handlers of the steps of stage 5 are connected.
//!
//! A handler takes the typed input of its method and answers its typed output or an [`ApiError`]; [`Handlers`]
//! keeps one per method, with the parameters read and the answer written by the table, so that a handler never sees
//! JSON. `Cx` is what the main thread owns: `gpui::App` in the application, anything in a test. The handlers of the
//! application are in `crates/app/src/control`, a file per group of methods; this crate knows no GPUI and no host of
//! plugins (AR-1).
//!
//! [`Call`] says who calls (the agent, one printable line), through which face, about which project, until when,
//! and whether the call is cancelled. The answer of a method on the main thread is boxed and written to JSON on the
//! thread of the server: the main thread does not serialize a large answer (AR-4).

use std::{
    any::Any,
    collections::BTreeMap,
    fmt,
    future::Future,
    path::{Path, PathBuf},
    pin::Pin,
    sync::Arc,
    task::{Context, Poll},
    time::{Duration, Instant},
};

use serde::Serialize;
use serde_json::Value;
use webcyclone_core::{ErrorCode, api::errors::ApiError, shown_text_problem};

use crate::table::{Method, Runs, Spec, parse};

/// The longest name of an agent, in characters.
pub const AGENT_NAME_LIMIT: usize = 64;

/// Who calls: the name a client gives itself. The person sees it in the notification of a change and in the history
/// of the configuration, so it is one line of printable characters (`core::shown`, docs/decisions/0087). It names;
/// it proves nothing: any program of the user reaches the socket (plan of stage 5, risk 3).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Agent(Arc<str>);

impl Agent {
    pub fn new(name: &str) -> Result<Self, ApiError> {
        let problem = if name.is_empty() {
            Some("it is empty".to_owned())
        } else if name.chars().count() > AGENT_NAME_LIMIT {
            Some(format!("it is longer than {AGENT_NAME_LIMIT} characters"))
        } else {
            shown_text_problem(name)
        };
        match problem {
            None => Ok(Self(name.into())),
            Some(problem) => Err(ErrorCode::ControlInvalidAgent.error(
                "the name of the agent",
                format!("the name cannot be shown: {problem}"),
                format!("one line of printable characters, at most {AGENT_NAME_LIMIT}"),
                "give the agent a short name such as `claude-code`",
            )),
        }
    }

    pub fn name(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for Agent {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Through what the agent calls. Every face is a client of the socket and passes the same checks (`policy`);
/// this only says so in the history and to the person.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Face {
    /// A request of JSON-RPC on the socket from a program of its own.
    Socket,
    /// `webcyclone ctl <method>`.
    Ctl,
    /// `webcyclone ctl mcp`, the bridge of MCP.
    Mcp,
}

/// One call of a method.
#[derive(Clone, Debug)]
pub struct Call {
    agent: Agent,
    face: Face,
    project: Option<PathBuf>,
    deadline: Instant,
    /// Closed when the call is cancelled.
    cancelled: async_channel::Receiver<()>,
}

/// What cancels a [`Call`]: the server keeps it while the call runs. Cancelling it, or dropping it, cancels the
/// call.
#[derive(Debug)]
pub struct Cancel(async_channel::Sender<()>);

impl Cancel {
    pub fn cancel(&self) {
        self.0.close();
    }
}

impl Call {
    /// A call that ends at `deadline`, about `project` for a method of a project.
    pub fn new(
        agent: Agent,
        face: Face,
        project: Option<PathBuf>,
        deadline: Instant,
    ) -> (Self, Cancel) {
        let (sender, receiver) = async_channel::bounded(1);
        let call = Self {
            agent,
            face,
            project,
            deadline,
            cancelled: receiver,
        };
        (call, Cancel(sender))
    }

    pub fn agent(&self) -> &Agent {
        &self.agent
    }

    pub fn face(&self) -> Face {
        self.face
    }

    /// The root of the open project of a method of a project; `None` for a method of the application.
    pub fn project(&self) -> Option<&Path> {
        self.project.as_deref()
    }

    /// When the caller gets `call.timeout`: work that has not started by then must not start.
    pub fn deadline(&self) -> Instant {
        self.deadline
    }

    pub fn remaining(&self) -> Duration {
        self.deadline.saturating_duration_since(Instant::now())
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancelled.is_closed()
    }

    /// Ends when the call is cancelled: a long method races its work against it.
    pub async fn cancelled(&self) {
        while self.cancelled.recv().await.is_ok() {}
    }

    /// Whether work for this call may still start: neither cancelled nor past its deadline ("timed out means not
    /// done", report of the probe of the channel).
    pub fn may_start(&self) -> bool {
        !self.is_cancelled() && Instant::now() < self.deadline
    }
}

/// How many bytes `value` takes as JSON, counted as it is written, without a copy: what a handler that cuts its answer
/// to its limit measures.
pub fn json_size<T: Serialize + ?Sized>(value: &T) -> usize {
    struct Count(usize);
    impl std::io::Write for Count {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0 += bytes.len();
            Ok(bytes.len())
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let mut count = Count(0);
    let _ = serde_json::to_writer(&mut count, value);
    count.0
}

/// What the main thread last told the thread of the server: what a method of [`Runs::Snapshot`] answers from.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Snapshot {
    /// The roots of the open projects.
    pub projects: Vec<PathBuf>,
    /// Of them, the ones a person trusts (SEC-2).
    pub trusted: Vec<PathBuf>,
    pub safe_mode: bool,
}

/// An answer that becomes JSON where it is sent, not where it is made.
pub trait IntoValue: Send {
    fn into_value(self: Box<Self>) -> Result<Value, ApiError>;
}

impl<T: Serialize + Send> IntoValue for T {
    fn into_value(self: Box<Self>) -> Result<Value, ApiError> {
        serde_json::to_value(*self).map_err(|error| {
            ErrorCode::ControlInternal.error(
                "the answer",
                format!("the answer does not serialize: {error}"),
                "an answer that serializes",
                "report it: this is a mistake of WebCyclone",
            )
        })
    }
}

pub type Answer = Box<dyn IntoValue>;

/// The answer of a long method, later. It does not hold a thread: the server awaits it with the deadline and the
/// cancellation of the call.
pub struct Pending<T>(Pin<Box<dyn Future<Output = Result<T, ApiError>> + Send>>);

impl<T: Send + 'static> Pending<T> {
    pub fn new(future: impl Future<Output = Result<T, ApiError>> + Send + 'static) -> Self {
        Self(Box::pin(future))
    }

    /// An answer known at once: a refusal before the work starts.
    pub fn ready(result: Result<T, ApiError>) -> Self {
        Self::new(std::future::ready(result))
    }

    /// An answer that a task sends: the task keeps the [`Reply`], the server awaits the `Pending`. A reply dropped
    /// without an answer is `control.internal`.
    pub fn reply() -> (Reply<T>, Self) {
        let (sender, receiver) = async_channel::bounded(1);
        let pending = Self::new(async move {
            match receiver.recv().await {
                Ok(result) => result,
                Err(_) => Err(ErrorCode::ControlInternal.error(
                    "the method",
                    "the method ended without an answer",
                    "an answer or an error",
                    "report it: this is a mistake of WebCyclone; call again",
                )),
            }
        });
        (Reply(sender), pending)
    }

    fn map<U: Send + 'static>(self, f: impl FnOnce(T) -> U + Send + 'static) -> Pending<U> {
        Pending::new(async move { self.await.map(f) })
    }
}

impl<T> Future for Pending<T> {
    type Output = Result<T, ApiError>;

    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        self.0.as_mut().poll(cx)
    }
}

/// Where a task sends the answer of a [`Pending`].
pub struct Reply<T>(async_channel::Sender<Result<T, ApiError>>);

impl<T> Reply<T> {
    /// Nobody listens any more when the call ended: the answer is dropped.
    pub fn send(self, result: Result<T, ApiError>) {
        let _ = self.0.try_send(result);
    }
}

/// The input of a method as the server read it, before the handler takes its type back.
pub struct Input(Box<dyn Any + Send>);

impl Input {
    /// The input as its type, for the checks of `policy` before the handler.
    pub(crate) fn downcast_ref<T: 'static>(&self) -> Option<&T> {
        self.0.downcast_ref()
    }
}

type MainFn<Cx> = dyn Fn(&mut Cx, &Call, Input) -> Result<Answer, ApiError> + Send + Sync;
type LongFn<Cx> = dyn Fn(&mut Cx, Call, Input) -> Pending<Answer> + Send + Sync;
type SnapshotFn = dyn Fn(&Snapshot, &Call, Input) -> Result<Answer, ApiError> + Send + Sync;
type ServerFn = dyn Fn(&Call, Input) -> Result<Answer, ApiError> + Send + Sync;

/// How a handler runs: see [`Runs`].
pub enum Run<Cx: 'static> {
    Main(Box<MainFn<Cx>>),
    Long(Box<LongFn<Cx>>),
    Snapshot(Box<SnapshotFn>),
    Server(Box<ServerFn>),
}

/// The handler of one method.
pub struct Handler<Cx: 'static> {
    pub method: &'static Method,
    /// Reads the parameters, without `project`, on the thread of the server.
    pub read: fn(Value) -> Result<Input, ApiError>,
    pub run: Run<Cx>,
}

fn read<M: Spec>(params: Value) -> Result<Input, ApiError> {
    let input: M::Input = parse(M::METHOD.name, params)?;
    Ok(Input(Box::new(input)))
}

fn input<M: Spec>(input: Input) -> Result<M::Input, ApiError> {
    input
        .0
        .downcast::<M::Input>()
        .map(|input| *input)
        .map_err(|_| {
            ErrorCode::ControlInternal.error(
                format!("method {}", M::METHOD.name),
                "the input is of another type",
                "the input the method reads",
                "report it: this is a mistake of WebCyclone",
            )
        })
}

fn answer<T: Serialize + Send + 'static>(output: T) -> Answer {
    Box::new(output)
}

/// The handlers of the methods, by name. Built once at the start; the server answers only the methods here, and
/// the reference, the tools of MCP and the help of `ctl` name only them.
pub struct Handlers<Cx: 'static> {
    handlers: BTreeMap<&'static str, Handler<Cx>>,
}

impl<Cx: 'static> Default for Handlers<Cx> {
    fn default() -> Self {
        Self::new()
    }
}

impl<Cx: 'static> Handlers<Cx> {
    pub fn new() -> Self {
        Self {
            handlers: BTreeMap::new(),
        }
    }

    /// The handler of a method of [`Runs::Main`]: on the main thread, answering in microseconds. The handler of any
    /// method — one that acts, and one that reads what the code of a plugin answers, such as the content of its tool
    /// window — runs as a part of what an agent does (`core::for_agent`, docs/decisions/0102, 0107).
    pub fn main<M: Spec>(
        &mut self,
        handler: impl Fn(&mut Cx, &Call, M::Input) -> Result<M::Output, ApiError>
        + Send
        + Sync
        + 'static,
    ) -> &mut Self {
        let run = Run::Main(Box::new(move |cx: &mut Cx, call: &Call, given: Input| {
            let given = input::<M>(given)?;
            webcyclone_core::for_agent(|| handler(cx, call, given)).map(answer)
        }));
        self.add::<M>(Runs::Main, run)
    }

    /// The handler of a method of [`Runs::Long`]: starts on the main thread and returns at once. The handler of any
    /// method, and every step of its answer, runs as a part of what an agent does: every call of a plugin it causes
    /// there is the agent's — a command it runs, a page of a table it asks for (`core::for_agent`, AG-5,
    /// docs/decisions/0102, 0107). Whether a method reads or acts does not decide it: a read that runs code of a
    /// plugin runs it as the agent's too. What it leaves to other threads carries that itself.
    pub fn long<M: Spec>(
        &mut self,
        handler: impl Fn(&mut Cx, Call, M::Input) -> Pending<M::Output> + Send + Sync + 'static,
    ) -> &mut Self {
        let run = Run::Long(Box::new(
            move |cx: &mut Cx, call: Call, given: Input| match input::<M>(given) {
                Ok(given) => {
                    let pending = webcyclone_core::for_agent(|| handler(cx, call, given));
                    Pending::new(webcyclone_core::ForAgent::new(pending)).map(answer)
                }
                Err(error) => Pending::ready(Err(error)),
            },
        ));
        self.add::<M>(Runs::Long, run)
    }

    /// The handler of a method of [`Runs::Snapshot`].
    pub fn snapshot<M: Spec>(
        &mut self,
        handler: impl Fn(&Snapshot, &Call, M::Input) -> Result<M::Output, ApiError>
        + Send
        + Sync
        + 'static,
    ) -> &mut Self {
        let run = Run::Snapshot(Box::new(
            move |snapshot: &Snapshot, call: &Call, given: Input| {
                handler(snapshot, call, input::<M>(given)?).map(answer)
            },
        ));
        self.add::<M>(Runs::Snapshot, run)
    }

    /// The handler of a method of [`Runs::Server`].
    pub fn server<M: Spec>(
        &mut self,
        handler: impl Fn(&Call, M::Input) -> Result<M::Output, ApiError> + Send + Sync + 'static,
    ) -> &mut Self {
        let run = Run::Server(Box::new(move |call: &Call, given: Input| {
            handler(call, input::<M>(given)?).map(answer)
        }));
        self.add::<M>(Runs::Server, run)
    }

    /// A handler must run where its row says and come once: the application does not start otherwise, and its
    /// test of the handlers says which.
    fn add<M: Spec>(&mut self, runs: Runs, run: Run<Cx>) -> &mut Self {
        let method = &M::METHOD;
        let name = method.name;
        assert!(
            method.runs == runs,
            "the handler of {name} runs as {runs:?}, the table says {:?}",
            method.runs
        );
        let found = crate::table::find(name)
            .or_else(|| crate::person::find(name))
            .expect("a method of the table, or one of the person");
        let handler = Handler {
            method: found,
            read: read::<M>,
            run,
        };
        assert!(
            self.handlers.insert(name, handler).is_none(),
            "{name} has two handlers"
        );
        self
    }

    pub fn get(&self, name: &str) -> Option<&Handler<Cx>> {
        self.handlers.get(name)
    }

    /// The methods that answer, in the order of the table.
    pub fn methods(&self) -> impl Iterator<Item = &'static Method> + '_ {
        crate::table::all().filter(|method| self.handlers.contains_key(method.name))
    }
}
