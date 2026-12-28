//! The replay of a recording against the current code of a plugin: the tests of a plugin (AG-11, AG-3,
//! docs/decisions/0098).
//!
//! A new instance of the plugin, on a host of its own — never the one of the live plugins, whose instance does not
//! see it —, gets the recorded calls one after another: `activate` loads its module, `reload` makes a new instance,
//! a handler is called with the recorded arguments. Its bridge answers every call of a service from the recording
//! before the check of the call and its service, so no real service runs: no file, no process, no window, no
//! notification, no store, no secret, no clipboard (`State::record` in `instance.rs`). The permissions are the
//! recorded ones: a refusal in the recording is a refusal again. The clocks and the random bytes of the instance are
//! the recorded ones ([`Player`] is its [`Clock`](super::Clock)).
//!
//! Each difference ([`Difference`]) has its place in the file; one does not hide the next: the replay goes on while
//! the recording still applies, and says where it stopped and why — a call that ran into its limit or broke the
//! instance where the recording has no such end (each next call would wait for the limit again, and the memory of the
//! plugin is gone), a plugin that does not load, the time of the replay, too many differences, a cancellation.

use std::{
    collections::BTreeSet,
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant},
};

use futures_util::{StreamExt as _, stream::FuturesUnordered};
use serde_json::Value as Json;
use webcyclone_core::{
    ErrorCode, NotConnected,
    api::{
        self as api, BoxFuture,
        commands::{Argument, Commands},
        errors::ApiError,
        project::{DirectoryEntry, EntryTime, Project},
        settings::Settings,
        tool_windows::ToolWindows,
        values::Value,
    },
};

mod lines;
mod player;
mod read;

pub use player::{Difference, DifferenceKind};
pub(crate) use player::{Given, Player};
pub use read::{LONGEST_FILE, Recorded, read};

use super::{ToJson as _, generated};
use crate::{Code, PluginHost, instance::Extras, permissions::Caller, recording::places::Places};
use read::{Answer, Called};

/// The calls into a plugin that end its instance or the call by a limit: past one that the recording does not have,
/// the replay stops.
const BREAKING: [&str; 4] = [
    "call.timeout",
    "plugin.trap",
    "plugin.out-of-memory",
    "plugin.stack-overflow",
];

/// Where the replays of a plugin run and what they are made with.
pub struct Replays {
    /// A host of its own, with the limits of the live one (`PluginHost::sibling`).
    pub host: PluginHost,
    pub plugin: String,
    /// The code of the plugin now: of its sources, or of its snapshot when it is frozen.
    pub code: Code,
    /// The places of this machine that the names of a recording stand for: `$PROJECT`, `$PLUGIN`, `$DATA`, `~`.
    pub project: PathBuf,
    pub plugin_folder: PathBuf,
    pub data: Option<PathBuf>,
    pub home: Option<PathBuf>,
    /// The key of the fingerprints of marked values of this installation (AG-10).
    pub key: [u8; 32],
}

/// When a replay stops.
#[derive(Clone)]
pub struct Bounds {
    /// No call into the plugin starts after it, and one that runs is ended.
    pub deadline: Instant,
    /// Closed: the one who asked does not wait any more.
    pub stop: async_channel::Receiver<()>,
    /// The differences that fail the test after which a recording is replayed no further.
    pub differences: usize,
}

/// What the replay of one recording found.
#[derive(Clone, Debug)]
pub struct Replayed {
    pub name: String,
    /// The calls into the plugin of the recording.
    pub calls: u32,
    /// The ones replayed: all of them, unless the replay stopped.
    pub replayed: u32,
    /// In the order they were found; the one that says where the replay stopped is the last.
    pub differences: Vec<Difference>,
    pub took: Duration,
}

impl Replayed {
    /// No difference that fails: what is not comparable does not.
    pub fn passed(&self) -> bool {
        !self
            .differences
            .iter()
            .any(|difference| difference.kind.fails())
    }
}

/// How a call into the plugin ended at the replay.
enum Ended {
    Answered(Json),
    /// It waited for a service the recording has as cancelled: it ends there, as it did.
    Cut,
}

/// What the replay waits for besides the calls in flight.
enum Event {
    Ended(usize, Ended),
    /// The plugin reached an answer that is held.
    Reached,
    Late,
    Cancelled,
}

/// Why the replay stops.
enum Stop {
    At(usize, String, String),
}

impl Replays {
    /// Replays `recorded` once in a new instance of the plugin. The calls into it begin in the recorded order; one that
    /// began while others were in flight begins where they waited (`during`), so the calls run at once as they ran.
    pub async fn replay(&self, recorded: Arc<Recorded>, bounds: &Bounds) -> Replayed {
        let started = Instant::now();
        let places = Places::new(
            &self.project,
            &self.plugin_folder,
            self.data.as_deref(),
            self.home.as_deref(),
        );
        let player = Player::new(recorded.clone(), places, self.key);
        let extras = Extras {
            recording: None,
            clock: Some(player.clone()),
            replay: Some(player.clone()),
            // A replay is not the work of the plugin: its time is in no account (AG-17).
            code_time: None,
        };
        let running = self.host.plugin_with(
            &self.plugin,
            self.code.clone(),
            nothing(),
            Caller::nobody(&self.plugin),
            extras,
        );
        let handlers = running.unchecked_handlers();
        let deadline = self.host.alarm(bounds.deadline).await;
        let reaching = player.reaching();
        let mut flying: FuturesUnordered<BoxFuture<'static, (usize, Ended)>> =
            FuturesUnordered::new();
        let mut in_flight: BTreeSet<usize> = BTreeSet::new();
        let mut replayed = 0u32;
        let mut stop: Option<Stop> = None;
        'calls: for (index, entry) in recorded.entries.iter().enumerate() {
            player.release_for(index, &entry.during, &in_flight);
            // Before it began, the calls not in flight then had ended, and the ones in flight waited where it says.
            loop {
                let ready = in_flight.iter().all(|call| {
                    entry
                        .during
                        .iter()
                        .any(|(during, host)| during == call && player.waits_at(*during, *host))
                });
                if ready {
                    break;
                }
                match next(&mut flying, &reaching, deadline.as_ref(), &bounds.stop).await {
                    Event::Ended(call, ended) => {
                        in_flight.remove(&call);
                        replayed += 1;
                        if let Some(stopped) = self.ended(&player, &recorded, call, ended) {
                            stop = Some(stopped);
                            break 'calls;
                        }
                    }
                    Event::Reached => {}
                    Event::Late => {
                        stop = Some(Stop::At(index, late(&recorded, index), late_fix()));
                        break 'calls;
                    }
                    Event::Cancelled => {
                        stop = Some(cancelled(index));
                        break 'calls;
                    }
                }
            }
            if bounds.stop.is_closed() {
                stop = Some(cancelled(index));
                break;
            }
            if Instant::now() >= bounds.deadline {
                stop = Some(Stop::At(index, late(&recorded, index), late_fix()));
                break;
            }
            if player.failing() >= bounds.differences {
                let message = format!(
                    "the replay stops after {} differences: {} calls of the recording are not replayed",
                    bounds.differences,
                    recorded.entries.len() - index
                );
                stop = Some(Stop::At(
                    index,
                    message,
                    "fix the first differences, then replay again".to_owned(),
                ));
                break;
            }
            let cut = player.dispatching(index);
            let call: BoxFuture<'static, Json> = match &entry.called {
                Called::Reload => {
                    // The memory of the plugin is gone here: a new instance answers the next call.
                    running.renew();
                    replayed += 1;
                    continue;
                }
                Called::Activate => {
                    let running = running.clone();
                    Box::pin(async move { running.activate().await.to_json() })
                }
                Called::Handler(function) => {
                    let mut args = entry.args.clone();
                    player.places().show_all(&mut args);
                    match generated::dispatch(&handlers, function.name, &args) {
                        Ok(call) => call,
                        // The arguments were read with the types of the handler before anything ran.
                        Err(problem) => {
                            let fix = "correct the call in the recording: its handler and arguments are in \
                                       webcyclone.d.ts";
                            stop = Some(Stop::At(
                                index,
                                format!("the call cannot be made: {problem}"),
                                fix.to_owned(),
                            ));
                            break;
                        }
                    }
                }
            };
            in_flight.insert(index);
            let starting = player.clone();
            flying.push(Box::pin(async move {
                // The handler is called when its future is first polled: the bridge takes the call being started.
                starting.starts(index);
                let answered = async { Ended::Answered(call.await) };
                let cut = async {
                    let _ = cut.recv().await;
                    Ended::Cut
                };
                (index, futures_lite::future::or(answered, cut).await)
            }));
        }
        // The rest of the calls in flight end: each held answer goes when the calls that began during it yield — every
        // one of them has begun, and a held answer is only ever waited for by a later call, so none waits in a circle.
        // A replay that stops lets them go at once.
        if stop.is_some() {
            player.release_all();
        }
        if stop.is_none() {
            while !in_flight.is_empty() {
                match next(&mut flying, &reaching, deadline.as_ref(), &bounds.stop).await {
                    Event::Ended(call, ended) => {
                        in_flight.remove(&call);
                        replayed += 1;
                        if let Some(stopped) = self.ended(&player, &recorded, call, ended) {
                            stop = Some(stopped);
                            break;
                        }
                    }
                    Event::Reached => {}
                    Event::Late => {
                        let first = in_flight.first().copied().unwrap_or_default();
                        stop = Some(Stop::At(first, late(&recorded, first), late_fix()));
                        break;
                    }
                    Event::Cancelled => {
                        stop = Some(cancelled(in_flight.first().copied().unwrap_or_default()));
                        break;
                    }
                }
            }
        }
        player.release_all();
        drop(flying);
        if let Some(Stop::At(index, message, fix)) = stop {
            player.stop(index, message, fix);
        }
        player.finish();
        Replayed {
            name: recorded.name.clone(),
            calls: u32::try_from(recorded.entries.len()).unwrap_or(u32::MAX),
            replayed,
            differences: player.differences(),
            took: started.elapsed(),
        }
    }

    /// A call into the plugin ended: its answer is compared. One that ran into its limit or broke the instance, or a
    /// plugin that did not load, where the recording has no such end, stops the replay: each call after it would
    /// wait for the limit again, and the memory of the plugin is gone.
    fn ended(
        &self,
        player: &Player,
        recorded: &Recorded,
        index: usize,
        ended: Ended,
    ) -> Option<Stop> {
        let entry = &recorded.entries[index];
        let Ended::Answered(answer) = ended else {
            player.answered(index, None);
            return None;
        };
        let code = error_code(&answer);
        let recorded_code = match &entry.answer {
            Answer::Given(answer) => error_code(answer),
            _ => None,
        };
        player.answered(index, Some(answer));
        let rest = recorded.entries.len() - index - 1;
        let loading = matches!(entry.called, Called::Activate);
        let code = code?;
        if code == recorded_code.unwrap_or_default()
            || !(loading || BREAKING.contains(&code.as_str()))
            || rest == 0
        {
            return None;
        }
        let why = match loading {
            true => "the plugin did not load".to_owned(),
            false => format!("the call ended with {code}"),
        };
        Some(Stop::At(
            index,
            format!(
                "the replay stops here: {why}, which the recording does not have, so the {rest} calls after it \
                 cannot be replayed"
            ),
            format!("make calls[{index}] end as it did, then replay again"),
        ))
    }
}

/// The next thing that happens: a call in flight ends, the plugin reaches a held answer, the time runs out, the one
/// who asked goes.
async fn next(
    flying: &mut FuturesUnordered<BoxFuture<'static, (usize, Ended)>>,
    reaching: &async_channel::Receiver<()>,
    deadline: Option<&async_channel::Receiver<()>>,
    stop: &async_channel::Receiver<()>,
) -> Event {
    let ended = async {
        match flying.next().await {
            Some((call, ended)) => Event::Ended(call, ended),
            None => std::future::pending().await,
        }
    };
    let reached = async {
        let _ = reaching.recv().await;
        Event::Reached
    };
    let late = async {
        match deadline {
            Some(deadline) => {
                let _ = deadline.recv().await;
                Event::Late
            }
            None => std::future::pending().await,
        }
    };
    let stopped = async {
        let _ = stop.recv().await;
        Event::Cancelled
    };
    futures_lite::future::or(
        ended,
        futures_lite::future::or(reached, futures_lite::future::or(late, stopped)),
    )
    .await
}

fn cancelled(index: usize) -> Stop {
    Stop::At(
        index,
        "the replay was cancelled".to_owned(),
        "replay again".to_owned(),
    )
}

fn error_code(answer: &Json) -> Option<String> {
    let error = answer.as_object()?.get("error")?;
    Some(error.get("code")?.as_str()?.to_owned())
}

fn late(recorded: &Recorded, index: usize) -> String {
    format!(
        "the time of the replay ran out: {} calls of the recording are not replayed",
        recorded.entries.len() - index
    )
}

fn late_fix() -> String {
    "replay fewer recordings at a time, or record shorter scenarios".to_owned()
}

/// The services of a plugin at a replay: none. Its bridge answers from the recording before it would reach them; a
/// call that came here anyway is refused.
pub(crate) fn nothing() -> api::Host {
    NotConnected::host(
        Arc::new(Nothing),
        Arc::new(Nothing),
        Arc::new(Nothing),
        Arc::new(Nothing),
    )
}

struct Nothing;

impl Nothing {
    fn refused(service: &str) -> ApiError {
        ErrorCode::ReplayNotRecorded.error(
            format!("replay, {service}"),
            "a replay calls no service: the recording answers",
            "a call of a service the recording has",
            "record the scenario again",
        )
    }
}

impl Commands for Nothing {
    fn execute(&self, _command: String, _args: Vec<Argument>) -> Result<(), ApiError> {
        Err(Self::refused("commands"))
    }
}

impl Settings for Nothing {
    fn get(&self, _key: String) -> Result<Value, ApiError> {
        Err(Self::refused("settings"))
    }
}

impl ToolWindows for Nothing {
    fn refresh(&self, _window: String, _parent: Option<String>) -> Result<(), ApiError> {
        Err(Self::refused("tool-windows"))
    }

    fn show(&self, _window: String, _focus: bool) -> Result<(), ApiError> {
        Err(Self::refused("tool-windows"))
    }

    fn toggle(&self, _window: String) -> Result<(), ApiError> {
        Err(Self::refused("tool-windows"))
    }

    fn select(&self, _window: String, _node: String) -> Result<(), ApiError> {
        Err(Self::refused("tool-windows"))
    }
}

impl Project for Nothing {
    fn root(&self) -> BoxFuture<'_, String> {
        Box::pin(async { String::new() })
    }

    fn read_directory(
        &self,
        _path: String,
    ) -> BoxFuture<'_, Result<Vec<DirectoryEntry>, ApiError>> {
        Box::pin(async { Err(Self::refused("project")) })
    }

    fn read_times(&self, _path: String) -> BoxFuture<'_, Result<Vec<EntryTime>, ApiError>> {
        Box::pin(async { Err(Self::refused("project")) })
    }

    fn absolute_path(&self, _path: String) -> Result<String, ApiError> {
        Err(Self::refused("project"))
    }

    fn is_trusted(&self) -> bool {
        false
    }
}
