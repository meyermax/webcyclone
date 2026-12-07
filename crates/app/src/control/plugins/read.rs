//! `plugins.list`, `plugins.log` (step 4 of stage 5, AG-2; docs/decisions/0096): the plugins of a project and the
//! console of one, from the service `plugins` of the project — what its window Plugins shows (docs/decisions/0081),
//! nothing more. Both run on the main thread: the statuses of a few dozen plugins and at most 1000 lines with 1 MiB
//! of text of one instance are in memory (AR-4). Nothing here changes a plugin.

use gpui_kit::App;
use webcyclone_control_api::{
    Call, Handlers,
    plugins::{
        Account, Level, LogLine, Origin, Permission, Plugin, PluginsList, PluginsListAnswer,
        PluginsLog, PluginsLogAnswer, PluginsLogInput, State, log_refusals,
    },
    table::Spec,
    types::{Error, Nothing},
};
use webcyclone_core::api::{
    errors::ApiError,
    plugins::{ConsoleLevel, PluginOrigin, PluginState, PluginSummary, Plugins as _},
};

use crate::control::{inside, project};

pub(super) fn register(handlers: &mut Handlers<App>) {
    handlers.main::<PluginsList>(list);
    handlers.main::<PluginsLog>(log);
}

fn list(cx: &mut App, call: &Call, _: Nothing) -> Result<PluginsListAnswer, ApiError> {
    let app = project::of_call(cx, call)?;
    let plugins = app.plugins_service.all()?;
    Ok(PluginsListAnswer {
        plugins: plugins.into_iter().map(plugin).collect(),
    })
}

fn log(cx: &mut App, call: &Call, input: PluginsLogInput) -> Result<PluginsLogAnswer, ApiError> {
    let count = input.count()?;
    let app = project::of_call(cx, call)?;
    let entries = app
        .plugins_service
        .console(input.plugin.clone(), count)
        .map_err(|error| match error.code == "plugin.not-found" {
            // The words for an agent, with the nearest ids (review B of stage 5); the person's are in the window.
            true => {
                let plugins = app.plugins_service.all().unwrap_or_default();
                let ids = plugins.iter().map(|plugin| plugin.id.as_str());
                webcyclone_control_api::plugins::acting::not_found(&input.plugin, ids)
            }
            false => error,
        })?;
    let lines: Vec<LogLine> = entries
        .into_iter()
        .map(|entry| LogLine {
            level: match entry.level {
                ConsoleLevel::Debug => Level::Debug,
                ConsoleLevel::Info => Level::Info,
                ConsoleLevel::Warn => Level::Warn,
                ConsoleLevel::Error => Level::Error,
            },
            text: entry.text,
        })
        .collect();
    within_the_answer(
        &input.plugin,
        count,
        &lines,
        PluginsLog::METHOD.limits.output,
    )?;
    Ok(PluginsLogAnswer {
        plugin: input.plugin,
        lines,
    })
}

/// Whether the lines make an answer of at most `most` bytes; if not, the refusal says how many of the newest would
/// (AG-6). Counted from the newest line back, a little more than JSON takes.
fn within_the_answer(
    plugin: &str,
    count: u32,
    lines: &[LogLine],
    most: usize,
) -> Result<(), ApiError> {
    let mut bytes = 64 + inside::json_length(plugin);
    let mut fits = 0;
    for line in lines.iter().rev() {
        bytes += 32 + inside::json_length(&line.text);
        if bytes <= most {
            fits += 1;
        }
    }
    match bytes > most {
        true => Err(log_refusals::too_large(plugin, count, bytes, most, fits)),
        false => Ok(()),
    }
}

/// A plugin as the service gives it, as the control API says it.
fn plugin(summary: PluginSummary) -> Plugin {
    let (state, error) = match summary.state {
        PluginState::Found => (State::Found, None),
        PluginState::Sleeping => (State::Sleeping, None),
        PluginState::WaitsForWindow => (State::WaitsForWindow, None),
        PluginState::Running => (State::Running, None),
        PluginState::WaitsForPermissions => (State::WaitsForPermissions, None),
        PluginState::Failed(error) => (State::Failed, Some(Error::from(error))),
        PluginState::Disabled => (State::Disabled, None),
        PluginState::SafeMode => (State::SafeMode, None),
        PluginState::UntrustedProject => (State::UntrustedProject, None),
    };
    let account = summary.account;
    Plugin {
        id: summary.id,
        name: summary.name,
        version: summary.version,
        origin: match summary.origin {
            PluginOrigin::BuiltIn => Origin::BuiltIn,
            PluginOrigin::Global => Origin::Global,
            PluginOrigin::Project => Origin::Project,
        },
        state,
        error,
        frozen: summary.frozen,
        draft_differs: summary.draft_differs,
        folder: summary.folder,
        owner: summary.owner,
        problems: summary.problems.into_iter().map(Error::from).collect(),
        permissions: summary
            .permissions
            .into_iter()
            .map(|line| Permission {
                text: line.text,
                granted: line.granted,
                new: line.new,
                dangerous: line.dangerous,
            })
            .collect(),
        asking: summary.asking,
        account: Account {
            calls: account.calls,
            errors: account.errors,
            total_microseconds: account.total_microseconds,
            worst_microseconds: account.worst_microseconds,
            memory_bytes: account.memory_bytes,
            reloads: account.reloads,
            last_error: account.last_error.map(Error::from),
        },
    }
}

#[cfg(test)]
mod tests {
    use webcyclone_control_api::plugins::{Level, LogLine, PluginsLogAnswer};

    /// AG-6, AR-4: a console whose last lines make an answer over the limit of `plugins.log` — a full one of control
    /// characters, six bytes each in JSON — is refused with the number of the newest lines that fit, and they do.
    #[test]
    fn ag6_a_console_over_the_limit_of_the_answer_says_how_many_lines_fit() {
        let most = 4 * 1024 * 1024;
        let line = |text: String| LogLine {
            level: Level::Info,
            text,
        };
        let plain: Vec<LogLine> = (0..1000).map(|_| line("x".repeat(1024))).collect();
        assert!(super::within_the_answer("acme.chatty", 1000, &plain, most).is_ok());
        let control: Vec<LogLine> = (0..1000).map(|_| line("\u{1}".repeat(1024))).collect();
        let refused = super::within_the_answer("acme.chatty", 1000, &control, most).expect_err(
            "1000 lines of 1 KiB of control characters make an answer of 6 MiB, over 4 MiB",
        );
        assert_eq!(refused.code, "control.answer-too-large", "{refused:?}");
        let fits: usize = refused
            .fix
            .split_whitespace()
            .find_map(|word| word.parse().ok())
            .unwrap_or_else(|| panic!("a number in {:?}", refused.fix));
        assert!(fits > 100 && fits < 1000, "{refused:?}");
        let answer = PluginsLogAnswer {
            plugin: "acme.chatty".into(),
            lines: control[control.len() - fits..].to_vec(),
        };
        assert!(serde_json::to_string(&answer).unwrap().len() <= most);
    }
}
