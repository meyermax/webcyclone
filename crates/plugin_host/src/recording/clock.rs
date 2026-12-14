//! The time and the random bytes of an instance (AG-9, AG-11, question 7 of docs/decisions/0091).
//!
//! QuickJS in the engine reads `Date.now()` from `wasi:clocks/wall-clock`, `performance.now()` from the monotonic
//! clock, and seeds `Math.random()` from `wasi:random` once per context. Without a recording and without a
//! [`Clock`] an instance reads the clocks and the random bytes of the system, as before. While a plugin is recorded,
//! every reading is kept with the call that read it, and the bytes `wasi:random` gives are a stream made of the seed
//! of the recording ([`SeedStream`]: the seed, then bytes that do not repeat); a replay (step 8 of stage 5) gives an
//! instance a [`Clock`] that answers from the recording.

use std::{convert::Infallible, sync::Arc, time::Duration};

use sha2::{Digest as _, Sha256};
use wasmtime_wasi::{
    HostMonotonicClock, HostWallClock, WasiCtxBuilder,
    clocks::{MonotonicClock, WallClock},
};

use super::InstanceRecording;

/// Where an instance reads the time and its random bytes instead of the system: the readings of a recording.
pub trait Clock: Send + Sync + 'static {
    /// `wasi:clocks/wall-clock`: since 1970.
    fn wall(&self) -> Duration;
    /// `wasi:clocks/monotonic-clock`, in nanoseconds.
    fn monotonic(&self) -> u64;
    /// The seed of the bytes `wasi:random` gives the instance ([`SeedStream`]).
    fn seed(&self) -> Vec<u8>;
}

/// The clocks and the random bytes of an instance: of the recording, of `clock`, or of the system.
pub(crate) fn configure(
    wasi: &mut WasiCtxBuilder,
    recording: Option<&InstanceRecording>,
    clock: Option<&Arc<dyn Clock>>,
) {
    let seed = match (recording, clock) {
        (Some(recording), _) => {
            wasi.wall_clock(RecordedWall(recording.clone()));
            wasi.monotonic_clock(RecordedMonotonic {
                recording: recording.clone(),
                clock: MonotonicClock::new(),
            });
            recording.recorder().seed().to_vec()
        }
        (None, Some(clock)) => {
            wasi.wall_clock(GivenWall(clock.clone()));
            wasi.monotonic_clock(GivenMonotonic(clock.clone()));
            clock.seed()
        }
        (None, None) => return,
    };
    let mut low = [0u8; 16];
    for (index, byte) in seed.iter().take(16).enumerate() {
        low[index] = *byte;
    }
    wasi.secure_random(SeedStream::new(seed.clone()));
    wasi.insecure_random(SeedStream::new(seed));
    wasi.insecure_random_seed(u128::from_le_bytes(low));
}

/// The random bytes of an instance that is recorded or replayed: the seed itself first — what a recording made when
/// they were the seed repeated gave the code that took no more than the seed, QuickJS taking its seed once —, then
/// blocks of SHA-256 of the seed and a counter, which do not repeat. Two runs with one seed get the same bytes; the
/// code cannot tell them from the bytes of its work by a cycle (review A of stage 6, finding 1: a seed repeated told a
/// version in Rust that it was recorded or replayed).
pub(crate) struct SeedStream {
    seed: Vec<u8>,
    block: [u8; 32],
    /// How many bytes were given.
    given: u64,
}

impl SeedStream {
    pub(crate) fn new(seed: Vec<u8>) -> Self {
        Self {
            seed,
            block: [0; 32],
            given: 0,
        }
    }

    fn next_byte(&mut self) -> u8 {
        let at = self.given;
        self.given += 1;
        if let Some(byte) = usize::try_from(at).ok().and_then(|at| self.seed.get(at)) {
            return *byte;
        }
        let past = at - self.seed.len() as u64;
        if past.is_multiple_of(32) {
            self.block = Sha256::new()
                .chain_update(b"webcyclone random stream")
                .chain_update(&self.seed)
                .chain_update((past / 32).to_le_bytes())
                .finalize()
                .into();
        }
        self.block[(past % 32) as usize]
    }
}

impl rand_core::TryRng for SeedStream {
    type Error = Infallible;

    fn try_next_u32(&mut self) -> Result<u32, Infallible> {
        let mut bytes = [0; 4];
        self.try_fill_bytes(&mut bytes)?;
        Ok(u32::from_be_bytes(bytes))
    }

    fn try_next_u64(&mut self) -> Result<u64, Infallible> {
        let mut bytes = [0; 8];
        self.try_fill_bytes(&mut bytes)?;
        Ok(u64::from_be_bytes(bytes))
    }

    fn try_fill_bytes(&mut self, bytes: &mut [u8]) -> Result<(), Infallible> {
        for byte in bytes {
            *byte = self.next_byte();
        }
        Ok(())
    }
}

/// The wall clock of the system, each reading recorded to the microsecond: the plugin gets what is recorded.
struct RecordedWall(InstanceRecording);

impl HostWallClock for RecordedWall {
    fn resolution(&self) -> Duration {
        Duration::from_micros(1)
    }

    fn now(&self) -> Duration {
        let now = WallClock::new().now();
        let micros = u64::try_from(now.as_micros()).unwrap_or(u64::MAX);
        self.0.reading("wall", micros);
        Duration::from_micros(micros)
    }
}

/// The monotonic clock of the instance, each reading recorded.
struct RecordedMonotonic {
    recording: InstanceRecording,
    clock: MonotonicClock,
}

impl HostMonotonicClock for RecordedMonotonic {
    fn resolution(&self) -> u64 {
        self.clock.resolution()
    }

    fn now(&self) -> u64 {
        let now = self.clock.now();
        self.recording.reading("monotonic", now);
        now
    }
}

struct GivenWall(Arc<dyn Clock>);

impl HostWallClock for GivenWall {
    fn resolution(&self) -> Duration {
        Duration::from_micros(1)
    }

    fn now(&self) -> Duration {
        self.0.wall()
    }
}

struct GivenMonotonic(Arc<dyn Clock>);

impl HostMonotonicClock for GivenMonotonic {
    fn resolution(&self) -> u64 {
        1000
    }

    fn now(&self) -> u64 {
        self.0.monotonic()
    }
}

#[cfg(test)]
mod tests {
    use wasmtime_wasi::Rng as _;

    use super::*;

    /// AG-14, AG-11 (review A of stage 6, finding 1): the random bytes of a recorded or replayed instance begin with the
    /// seed, as the seed repeated gave them before — a recording made then replays as it was, also when the code drew
    /// numbers of the seed, not bytes — and then go on without repeating it: no cycle of 32 bytes tells the code that it
    /// is recorded or replayed. The same seed gives the same bytes.
    #[test]
    fn ag14_ag11_the_random_bytes_of_a_replay_begin_with_the_seed_and_do_not_repeat() {
        let seed: Vec<u8> = (1..=32).collect();
        let mut stream = SeedStream::new(seed.clone());
        let mut before = wasmtime_wasi::Deterministic::new(seed.clone());
        assert_eq!(stream.next_u32(), before.next_u32());
        assert_eq!(stream.next_u64(), before.next_u64());
        let mut rest = [0u8; 20];
        let mut rest_before = [0u8; 20];
        stream.fill_bytes(&mut rest);
        before.fill_bytes(&mut rest_before);
        assert_eq!(rest, rest_before, "the seed first, as before");

        let mut bytes = vec![0u8; 4096];
        SeedStream::new(seed.clone()).fill_bytes(&mut bytes);
        assert_eq!(bytes[..32], seed[..]);
        for period in [16, 32, 64] {
            assert_ne!(
                bytes[32..32 + period],
                bytes[32 + period..32 + 2 * period],
                "a cycle of {period} bytes"
            );
        }
        let blocks: std::collections::BTreeSet<&[u8]> = bytes.chunks(32).collect();
        assert_eq!(blocks.len(), bytes.len() / 32, "no block of 32 bytes twice");
        let mut again = vec![0u8; 4096];
        SeedStream::new(seed).fill_bytes(&mut again);
        assert_eq!(bytes, again, "one seed, one stream");
    }
}
