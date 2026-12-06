//! The time and the random bytes of an instance (AG-11), with `patched/host.diff`: a recording keeps every reading
//! of the clocks of WASI with the call that made it and the bytes `wasi:random` repeats; a replay gives them back.

use std::{
    sync::Arc,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use sha2::{Digest, Sha256};
use webcyclone_plugin_host::Clock;

use crate::{player::Player, recorder::Recorder};

/// 32 bytes that differ from one recording to the next.
pub fn new_seed() -> Vec<u8> {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
    let digest = Sha256::new()
        .chain_update(now.as_nanos().to_le_bytes())
        .chain_update(std::process::id().to_le_bytes())
        .chain_update(format!("{:?}", std::thread::current().id()).as_bytes())
        .finalize();
    digest.to_vec()
}

pub struct RecordingClock {
    pub recorder: Arc<Recorder>,
    pub seed: Vec<u8>,
    pub origin: Instant,
}

impl Clock for RecordingClock {
    fn wall(&self) -> Duration {
        let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
        let micros = u64::try_from(now.as_micros()).unwrap_or(u64::MAX);
        self.recorder.reading("wall", micros);
        Duration::from_micros(micros)
    }

    fn monotonic(&self) -> u64 {
        let nanos = u64::try_from(self.origin.elapsed().as_nanos()).unwrap_or(u64::MAX);
        self.recorder.reading("monotonic", nanos);
        nanos
    }

    fn seed(&self) -> Vec<u8> {
        self.seed.clone()
    }
}

pub struct ReplayingClock {
    pub player: Arc<Player>,
    pub seed: Vec<u8>,
}

impl Clock for ReplayingClock {
    fn wall(&self) -> Duration {
        Duration::from_micros(self.player.reading("wall"))
    }

    fn monotonic(&self) -> u64 {
        self.player.reading("monotonic")
    }

    fn seed(&self) -> Vec<u8> {
        self.seed.clone()
    }
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

pub fn unhex(text: &str) -> Vec<u8> {
    (0..text.len() / 2).filter_map(|at| u8::from_str_radix(text.get(at * 2..at * 2 + 2)?, 16).ok()).collect()
}
