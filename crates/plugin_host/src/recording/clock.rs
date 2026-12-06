//! The time and the random bytes of an instance (AG-9, AG-11, question 7 of docs/decisions/0091).
//!
//! QuickJS in the engine reads `Date.now()` from `wasi:clocks/wall-clock`, `performance.now()` from the monotonic
//! clock, and seeds `Math.random()` from `wasi:random` once per context. Without a recording and without a
//! [`Clock`] an instance reads the clocks and the random bytes of the system, as before. While a plugin is recorded,
//! every reading is kept with the call that read it, and the bytes `wasi:random` gives are the seed of the
//! recording, repeated; a replay (step 8 of stage 5) gives an instance a [`Clock`] that answers from the recording.

use std::{sync::Arc, time::Duration};

use wasmtime_wasi::{
    Deterministic, HostMonotonicClock, HostWallClock, WasiCtxBuilder,
    clocks::{MonotonicClock, WallClock},
};

use super::InstanceRecording;

/// Where an instance reads the time and its random bytes instead of the system: the readings of a recording.
pub trait Clock: Send + Sync + 'static {
    /// `wasi:clocks/wall-clock`: since 1970.
    fn wall(&self) -> Duration;
    /// `wasi:clocks/monotonic-clock`, in nanoseconds.
    fn monotonic(&self) -> u64;
    /// The bytes that `wasi:random` repeats to the instance.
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
    // An empty seed would be an endless loop of nothing in `Deterministic`.
    let seed = match seed.is_empty() {
        true => vec![0],
        false => seed,
    };
    let mut low = [0u8; 16];
    for (index, byte) in seed.iter().take(16).enumerate() {
        low[index] = *byte;
    }
    wasi.secure_random(Deterministic::new(seed.clone()));
    wasi.insecure_random(Deterministic::new(seed));
    wasi.insecure_random_seed(u128::from_le_bytes(low));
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
