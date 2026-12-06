//! Probe of stage 5, step 1: the directory of the settings as a git repository of the system `git` (AG-4).
//! Throwaway reference code; the report is `docs/plans/stage-5/report-step-1-repository.md`.

pub mod git;
pub mod message;
pub mod refusal;
pub mod repository;
pub mod rules;

pub use git::{Git, Layout};
pub use message::{Actor, Kind, Marks};
pub use refusal::{Refusal, codes};
pub use repository::{Applied, Change, Limits, Repository, Scope, State, Target, Written};
