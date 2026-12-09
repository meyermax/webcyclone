//! AG-11: the replay of recordings against the current code of a plugin — the tests of a plugin
//! (docs/decisions/0098). The recordings are made by the host as the application makes them (`World`), or written
//! by hand where a test needs a recording the host would not write.

use std::time::{Duration, Instant};

use webcyclone_core::{api::errors::ApiError, testing::wait};
use webcyclone_plugin_host::{
    lifecycle::Tested,
    recording::replay::{Bounds, Difference, DifferenceKind},
};

use crate::World;

mod answers;
mod busy;
mod differences;
mod examples;
mod nothing;
mod review_a;
mod untrusted;

impl World {
    /// Replays the recordings of the plugin, every one or the ones named, `repeat` times each.
    pub(crate) fn test(
        &self,
        id: &str,
        names: Option<&[&str]>,
        repeat: u32,
    ) -> Result<Tested, ApiError> {
        let (_waiting, stop) = async_channel::bounded::<()>(1);
        let bounds = Bounds {
            deadline: Instant::now() + Duration::from_secs(600),
            stop,
            differences: 1000,
        };
        let names = names.map(|names| names.iter().map(|name| (*name).to_owned()).collect());
        wait(self.plugins.test(id, names, bounds, repeat))
    }
}

/// The differences of every replay, as an agent reads them.
pub(crate) fn shown(tested: &Tested) -> String {
    let mut text = String::new();
    for replayed in &tested.recordings {
        for difference in &replayed.differences {
            text.push_str(&format!("{}\n", line(difference)));
        }
    }
    text
}

fn line(difference: &Difference) -> String {
    let value = |value: &Option<serde_json::Value>| {
        value.as_ref().map_or(String::new(), |value| {
            let text = value.to_string();
            text.chars().take(300).collect()
        })
    };
    format!(
        "{} at {}: {}\n  expected: {}\n  found:    {}\n  fix: {}",
        difference.kind.as_str(),
        difference.place,
        difference.message,
        value(&difference.expected),
        value(&difference.found),
        difference.fix
    )
}

/// The kinds of the differences of all replays, in order.
fn kinds(tested: &Tested) -> Vec<DifferenceKind> {
    let all = tested
        .recordings
        .iter()
        .flat_map(|replayed| replayed.differences.iter());
    all.map(|difference| difference.kind).collect()
}
