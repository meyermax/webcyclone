//! `changes.*`: the repository of the configuration (stage 5, step 6, AG-4; docs/decisions/0094). Every method runs
//! in the queue of the repository of the process (`crate::agent_changes`), never on the main thread (AR-4): the
//! list reads the latest N commits, a rollback the commits from its target on. A commit and a rollback of an agent
//! are told to the person, and the plugins whose folders a rollback wrote follow it.

use crate::agent_changes::{
    agent_writes, close_settings, finish_with, no_settings, plugins_of, queue,
};
use webcyclone_config_repository::Actor;
use webcyclone_control_api::{
    Handlers, Pending,
    changes::{
        Change, ChangesCommit, ChangesCommitAnswer, ChangesList, ChangesListAnswer,
        ChangesRollback, ChangesRollbackAnswer,
    },
};
use webcyclone_ui::State;

pub(super) fn register(handlers: &mut Handlers<State>) {
    handlers.long::<ChangesList>(|cx, _call, input| {
        let Some(changes) = queue(cx) else {
            return Pending::ready(Err(no_settings()));
        };
        let listed = changes.list(input.count());
        Pending::new(async move {
            let changes = listed.await?;
            Ok(ChangesListAnswer {
                changes: changes.iter().map(Change::of).collect(),
            })
        })
    });
    handlers.long::<ChangesCommit>(|cx, call, input| {
        let (scope, message) = match input.read() {
            Ok(read) => read,
            Err(error) => return Pending::ready(Err(error)),
        };
        let Some(changes) = queue(cx) else {
            return Pending::ready(Err(no_settings()));
        };
        let agent = call.agent().name().to_owned();
        let writes = agent_writes(cx);
        close_settings(&changes, cx);
        let asked = changes.commit(Actor::Agent(agent.clone()), &message, "", scope);
        let done = finish_with(asked, Some(agent), writes, cx);
        Pending::new(async move {
            let applied = done.await?;
            Ok(ChangesCommitAnswer {
                change: applied.commit.unwrap_or_default(),
                paths: applied.paths,
                found: applied.saved_by_person,
            })
        })
    });
    handlers.long::<ChangesRollback>(|cx, call, input| {
        let target = match input.target() {
            Ok(target) => target,
            Err(error) => return Pending::ready(Err(error)),
        };
        let Some(changes) = queue(cx) else {
            return Pending::ready(Err(no_settings()));
        };
        let agent = call.agent().name().to_owned();
        let writes = agent_writes(cx);
        close_settings(&changes, cx);
        let asked = changes.rollback(Actor::Agent(agent.clone()), target);
        let done = finish_with(asked, Some(agent), writes, cx);
        Pending::new(async move {
            let applied = done.await?;
            let plugins = plugins_of(&applied);
            Ok(ChangesRollbackAnswer {
                change: applied.commit.unwrap_or_default(),
                rolled_back: applied.rolled_back,
                paths: applied.paths,
                plugins,
            })
        })
    });
}
