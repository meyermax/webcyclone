//! plugins.test (step 8 of stage 5, docs/decisions/0098): the recordings of a plugin replayed against its current
//! code — the tests of the plugin (AG-3, AG-11). The host of plugins replays them on a host and threads of its own
//! (`ProjectPlugins::test`); the plugin that runs is not touched and nothing is written. The method waits within its
//! limit and stops the replay when the agent goes away.

use std::time::{Duration, Instant};

use std::{future::Future as _, pin::pin, task::Poll};

use webcyclone_control_api::{
    Call, Handlers, Pending,
    methods::{
        plugins::{
            Difference, DifferenceKind, PluginsTest, PluginsTestAnswer, PluginsTestInput, Replayed,
            TestedCode,
        },
        recording::refusals,
    },
};
use webcyclone_plugin_host::{
    lifecycle::Tested,
    recording::replay::{self, Bounds},
};
use webcyclone_ui::State;

use crate::projects;

/// The differences of one recording an answer shows; the one that says where the replay stopped is always shown.
pub const SHOWN_A_RECORDING: usize = 20;

/// The bytes of the differences an answer shows, together: far under the limit of the answer of the method.
const SHOWN_BYTES: usize = 2 << 20;

/// A text of a value of a difference longer than this is cut.
const LONGEST_SHOWN_TEXT: usize = 4096;

/// The differences that fail after which a recording is replayed no further.
const MOST_DIFFERENCES: usize = 200;

/// How long before the limit of the method the replay stops, so that the answer still goes.
const MARGIN: Duration = Duration::from_secs(2);

pub(super) fn register(handlers: &mut Handlers<State>) {
    handlers.long::<PluginsTest>(test);
}

fn test(cx: &mut State, call: Call, input: PluginsTestInput) -> Pending<PluginsTestAnswer> {
    let PluginsTestInput { plugin, recordings } = input;
    let root = call
        .project()
        .map(std::path::Path::to_owned)
        .unwrap_or_default();
    let found = projects::projects_in_open_order(cx)
        .into_iter()
        .find(|app| {
            let given = app.paths.root();
            given == root || projects::real_path(given) == root
        });
    let Some(app) = found else {
        return Pending::ready(Err(refusals::project_closed(&root)));
    };
    let deadline = call
        .deadline()
        .checked_sub(MARGIN)
        .unwrap_or_else(Instant::now);
    let (stopping, stop) = async_channel::bounded(1);
    let bounds = Bounds {
        deadline,
        stop,
        differences: MOST_DIFFERENCES,
    };
    let tested = app.plugins.test(&plugin, recordings, bounds, 1);
    Pending::new(async move {
        // The agent went away: the replay stops between two calls into the plugin, and the one in flight is ended.
        let mut tested = pin!(tested);
        let mut cancelled = pin!(call.cancelled());
        let tested = std::future::poll_fn(|context| {
            if let Poll::Ready(tested) = tested.as_mut().poll(context) {
                return Poll::Ready(tested);
            }
            if cancelled.as_mut().poll(context).is_ready() {
                stopping.close();
            }
            Poll::Pending
        })
        .await?;
        Ok(answer(tested))
    })
}

/// The answer of the method: each recording with the differences that fit, and how many do not.
pub fn answer(tested: Tested) -> PluginsTestAnswer {
    let mut budget = SHOWN_BYTES;
    let recordings = tested
        .recordings
        .into_iter()
        .map(|replayed| {
            let passed = replayed.passed();
            let mut differences = Vec::new();
            let mut not_shown = 0u32;
            let count = replayed.differences.len();
            for (index, difference) in replayed.differences.into_iter().enumerate() {
                let difference = difference.with_texts_cut(LONGEST_SHOWN_TEXT);
                let size = difference.size();
                let difference = shown(difference);
                let last_stop = index + 1 == count && difference.kind == DifferenceKind::Stopped;
                let fits = differences.len() < SHOWN_A_RECORDING && size <= budget;
                if fits || last_stop {
                    budget = budget.saturating_sub(size);
                    differences.push(difference);
                } else {
                    not_shown += 1;
                }
            }
            Replayed {
                name: replayed.name,
                passed,
                calls: replayed.calls,
                replayed: replayed.replayed,
                differences,
                not_shown,
            }
        })
        .collect::<Vec<_>>();
    PluginsTestAnswer {
        plugin: tested.plugin,
        passed: recordings.iter().all(|replayed| replayed.passed),
        code: match tested.frozen {
            true => TestedCode::Frozen,
            false => TestedCode::Draft,
        },
        recordings,
    }
}

fn shown(difference: replay::Difference) -> Difference {
    let kind = match difference.kind {
        replay::DifferenceKind::OtherAnswer => DifferenceKind::OtherAnswer,
        replay::DifferenceKind::OtherArguments => DifferenceKind::OtherArguments,
        replay::DifferenceKind::ExtraCall => DifferenceKind::ExtraCall,
        replay::DifferenceKind::MissingCall => DifferenceKind::MissingCall,
        replay::DifferenceKind::OutOfOrder => DifferenceKind::OutOfOrder,
        replay::DifferenceKind::NotComparable => DifferenceKind::NotComparable,
        replay::DifferenceKind::Stopped => DifferenceKind::Stopped,
    };
    Difference {
        kind,
        place: difference.place,
        call: difference.call,
        host: difference.host,
        line: difference.line,
        expected: difference.expected,
        found: difference.found,
        message: difference.message,
        fix: difference.fix,
    }
}
