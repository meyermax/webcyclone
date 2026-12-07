//! The tests of the repository (report of the probe of the repository, section 8): here and not in `tests/`,
//! because the seams that show a protection is needed — `Git::skipping`, `Git::inheriting_the_environment`,
//! `Repository::before_writing` — exist only in the build of the tests of this crate.

mod attribution;
mod broken;
mod directory;
mod find;
mod history;
mod isolation;
mod person;
mod queue;
mod review_a;
mod rollback;
mod saves;
mod search;
mod settings;
mod support;

/// The codes the tests expect, by the names of the probe.
pub(crate) mod codes {
    pub const NO_GIT: &str = "changes.no-git";
    pub const GIT_TIMEOUT: &str = "changes.git-timeout";
    pub const BUSY: &str = "changes.busy";
    pub const INDEX_LOCKED: &str = "changes.index-locked";
    pub const IN_THE_MIDDLE: &str = "changes.in-the-middle";
    pub const BROKEN: &str = "changes.broken-repository";
    pub const FOREIGN: &str = "changes.foreign-repository";
    pub const NESTED: &str = "changes.nested-repository";
    pub const OUTSIDE: &str = "changes.outside";
    pub const NOT_CONFIGURATION: &str = "changes.not-configuration";
    pub const TOO_BIG: &str = "changes.too-big";
    pub const NOTHING: &str = "changes.nothing";
    pub const UNKNOWN_CHANGE: &str = "changes.unknown-change";
    pub const NOT_ROLLABLE: &str = "changes.not-rollable";
    pub const ALREADY_ROLLED_BACK: &str = "changes.already-rolled-back";
    pub const NOTHING_TO_ROLL_BACK: &str = "changes.nothing-to-roll-back";
    pub const CONFLICT: &str = "changes.rollback-conflict";
    pub const CHANGED_MEANWHILE: &str = "changes.changed-meanwhile";

    /// AG-6: the names of the tests are the codes of the one list of the core.
    #[test]
    fn ag6_the_codes_of_the_tests_are_the_ones_of_the_core() {
        use webcyclone_core::ErrorCode as E;
        let pairs = [
            (NO_GIT, E::ChangesNoGit),
            (GIT_TIMEOUT, E::ChangesGitTimeout),
            (BUSY, E::ChangesBusy),
            (INDEX_LOCKED, E::ChangesIndexLocked),
            (IN_THE_MIDDLE, E::ChangesInTheMiddle),
            (BROKEN, E::ChangesBrokenRepository),
            (FOREIGN, E::ChangesForeignRepository),
            (NESTED, E::ChangesNestedRepository),
            (OUTSIDE, E::ChangesOutside),
            (NOT_CONFIGURATION, E::ChangesNotConfiguration),
            (TOO_BIG, E::ChangesTooBig),
            (NOTHING, E::ChangesNothing),
            (UNKNOWN_CHANGE, E::ChangesUnknownChange),
            (NOT_ROLLABLE, E::ChangesNotRollable),
            (ALREADY_ROLLED_BACK, E::ChangesAlreadyRolledBack),
            (NOTHING_TO_ROLL_BACK, E::ChangesNothingToRollBack),
            (CONFLICT, E::ChangesRollbackConflict),
            (CHANGED_MEANWHILE, E::ChangesChangedMeanwhile),
        ];
        for (name, code) in pairs {
            assert_eq!(name, code.as_str());
        }
    }
}
