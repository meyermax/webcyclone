//! From the layers to the bindings in force.

use std::collections::{BTreeMap, HashMap};

use super::{
    Binding, Clash, Conflict, Keymap, Reason, Source,
    file::{self, KeymapFile},
    keys::Keys,
    reserved::reserved,
    scheme::takes,
};
use crate::{
    api::{
        commands::Command,
        errors::ApiError,
        keymap::{KeyBinding, Platform},
    },
    commands::is_action,
    condition::{Condition, can_hold},
    error::ErrorCode,
    registry::{Entry, Registry},
};

/// The default keymap of a platform. The errors are defects of the application, a test looks for
/// them.
pub(super) fn default_keymap(platform: Platform) -> file::ParsedFile {
    let (text, name) = match platform {
        Platform::Macos => (
            include_str!("../../keymaps/default-macos.toml"),
            "default-macos.toml",
        ),
        Platform::Windows | Platform::Linux => (
            include_str!("../../keymaps/default-windows-linux.toml"),
            "default-windows-linux.toml",
        ),
    };
    file::parse(text, name)
}

/// What a keymap is made of besides the registry.
pub(super) struct Layers<'a> {
    pub(super) platform: Platform,
    pub(super) default: &'a KeymapFile,
    /// The ready keymap that the person chose.
    pub(super) scheme: &'a KeymapFile,
    pub(super) user: &'a KeymapFile,
    /// What the errors call the file of the user.
    pub(super) user_file: &'a str,
}

/// A binding of the default keymap or of a plugin, in force or not.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Below {
    pub(super) command: String,
    pub(super) keys: Keys,
    pub(super) context: Option<Condition>,
}

pub(super) fn resolve(layers: &Layers<'_>, registry: &Registry) -> Keymap {
    let mut problems = Vec::new();
    let is_here =
        |platforms: &[Platform]| platforms.is_empty() || platforms.contains(&layers.platform);

    let mut lower = file_bindings(layers.default, |_| Source::Default, is_here);
    for entry in registry.all::<KeyBinding>() {
        if is_here(&entry.value.platforms) {
            match contributed(&entry) {
                Ok(binding) => lower.push(binding),
                Err(error) => problems.push(error),
            }
        }
    }
    let commands: HashMap<_, _> = registry
        .all::<Command>()
        .into_iter()
        .map(|entry| (entry.value.id.clone(), entry))
        .collect();
    let scheme = file_bindings(layers.scheme, |_| Source::Default, is_here);
    // Keys of the lower layers, also the ones the file of the user takes away: a person presses them for what these layers
    // bind, and may get it back (AG-5, review A of stage 5).
    let below = lower.iter().chain(&scheme).map(|binding| Below {
        command: binding.command.clone(),
        keys: binding.keys.clone(),
        context: binding.context.clone(),
    });
    let below = below.collect();
    lower.retain(|below| !scheme.iter().any(|over| takes(over, below, &commands)));
    lower.extend(scheme);
    lower.retain(|binding| {
        !layers.user.unbind.iter().any(|unbind| {
            unbind.command == binding.command
                && unbind.keys == binding.keys
                && is_here(&unbind.platforms)
        })
    });
    let mut user = file_bindings(layers.user, |line| Source::User { line }, is_here);
    // A command only a person runs does not take keys that a lower layer binds in force: a plugin or a new default
    // keymap that binds them later keeps them, so that the person never runs it meaning another command — whoever
    // wrote the binding (AG-5, review A of stage 5). The person unbinds the lower binding first to have it there.
    user.retain(|binding| {
        let person_only = crate::permissions::is_for_a_person(&binding.command);
        let below = lower.iter().find(|lower| {
            lower.keys.starts_with(&binding.keys) || binding.keys.starts_with(&lower.keys)
        });
        match (person_only, below) {
            (true, Some(below)) => {
                problems.push(yields(binding, below, layers.user_file));
                false
            }
            _ => true,
        }
    });

    let mut bindings = Vec::new();
    for mut binding in lower.into_iter().chain(user) {
        // The plugin that has the command may be absent.
        let Some(command) = commands.get(&binding.command) else {
            continue;
        };
        if !is_action(&command.value) {
            problems.push(not_an_action(&binding, layers.user_file));
            continue;
        }
        let condition = command.value.condition.as_deref().map(Condition::parse);
        // The command is never available; `CommandCatalog::problems` says why.
        let Ok(condition) = condition.transpose() else {
            continue;
        };
        binding.when = Condition::all([binding.context.clone(), condition]);
        bindings.push(binding);
    }

    Keymap {
        below,
        conflicts: conflicts(&bindings),
        clashes: clashes(&bindings, layers.platform),
        shortcuts: shortcuts(&bindings),
        bindings,
        problems,
    }
}

/// The bindings that run their command somewhere and whose keys something else takes too.
fn clashes(bindings: &[Binding], platform: Platform) -> Vec<Clash> {
    let mut clashes = Vec::new();
    for (index, binding) in bindings.iter().enumerate() {
        if !wins(bindings, index, None) {
            continue;
        }
        let reserved = reserved(binding, platform).into_iter();
        clashes.extend(reserved.map(|reserved| Clash {
            binding: binding.clone(),
            reserved,
        }));
    }
    clashes
}

fn file_bindings(
    file: &KeymapFile,
    source: impl Fn(usize) -> Source,
    is_here: impl Fn(&[Platform]) -> bool,
) -> Vec<Binding> {
    let bindings = file.bindings.iter();
    let bindings = bindings.filter(|binding| is_here(&binding.platforms));
    bindings
        .map(|binding| Binding {
            command: binding.command.clone(),
            keys: binding.keys.clone(),
            context: binding.context.clone(),
            when: None,
            source: source(binding.line),
        })
        .collect()
}

fn contributed(entry: &Entry<KeyBinding>) -> Result<Binding, ApiError> {
    let KeyBinding {
        command,
        keys,
        platforms: _,
        context,
    } = &entry.value;
    let place = |part: &str| {
        format!(
            "plugin {}, key binding {keys} of {command}, {part}",
            entry.plugin
        )
    };
    let parsed = Keys::parse(keys).map_err(|error| error.at(&place("keys")))?;
    let context = context.as_deref().map(Condition::parse).transpose();
    Ok(Binding {
        command: command.clone(),
        keys: parsed,
        context: context.map_err(|error| error.at(&place("context")))?,
        when: None,
        source: Source::Plugin(entry.plugin.clone()),
    })
}

/// A binding of the user to a command only a person runs whose keys a lower layer binds in force.
fn yields(binding: &Binding, below: &Binding, user_file: &str) -> ApiError {
    let Binding { command, keys, .. } = binding;
    let place = match &binding.source {
        Source::User { line } => format!("file {user_file}, line {line}"),
        source => format!("{source}, key binding {keys} of {command}"),
    };
    ErrorCode::KeymapInvalidKeys.error(
        place,
        format!(
            "{keys} of {command}, which only a person runs, are bound to {} by the {}: the person would run \
             {command} meaning that",
            below.command, below.source
        ),
        "keys that no binding of the default keymap or of a plugin uses",
        format!("unbind {} from {} first with [[unbind]], or bind other keys", below.keys, below.command),
    )
}

fn not_an_action(binding: &Binding, user_file: &str) -> ApiError {
    let Binding { command, keys, .. } = binding;
    let place = match &binding.source {
        Source::User { line } => format!("file {user_file}, line {line}"),
        source => format!("{source}, key binding {keys} of {command}"),
    };
    ErrorCode::KeymapNotAnAction.error(
        place,
        format!("the command {command} has required parameters, keys have nothing to pass"),
        "a command without required parameters",
        "bind another command",
    )
}

/// `bindings` have the highest priority last.
fn conflicts(bindings: &[Binding]) -> Vec<Conflict> {
    let mut same_keys: BTreeMap<&Keys, Vec<usize>> = BTreeMap::new();
    for (index, binding) in bindings.iter().enumerate() {
        same_keys.entry(&binding.keys).or_default().push(index);
    }
    let mut conflicts = Vec::new();
    for indexes in same_keys.values() {
        for (position, &loser) in indexes.iter().enumerate() {
            for &winner in &indexes[position + 1..] {
                let (loser, winning) = (&bindings[loser], &bindings[winner]);
                if loser.command == winning.command || !wins(bindings, winner, loser.when.as_ref())
                {
                    continue;
                }
                let reason = if winning.source.layer() > loser.source.layer() {
                    Reason::HigherLayer
                } else {
                    Reason::LaterInLayer
                };
                conflicts.push(Conflict {
                    winner: winning.clone(),
                    loser: loser.clone(),
                    reason,
                });
            }
        }
    }
    conflicts
}

/// The keys of each command, the highest priority first; what the mouse does comes after what the keyboard does, which a
/// menu can show.
fn shortcuts(bindings: &[Binding]) -> BTreeMap<String, Vec<Keys>> {
    let mut shortcuts: BTreeMap<String, Vec<Keys>> = BTreeMap::new();
    for (index, binding) in bindings.iter().enumerate().rev() {
        if !wins(bindings, index, None) {
            continue;
        }
        let keys = shortcuts.entry(binding.command.clone()).or_default();
        if !keys.contains(&binding.keys) {
            keys.push(binding.keys.clone());
        }
    }
    for keys in shortcuts.values_mut() {
        keys.sort_by_key(Keys::is_of_the_mouse);
    }
    shortcuts
}

/// Whether there is a context, one where `also` holds, in which a binding works and no binding of
/// higher priority takes its keys. The start of a chord is taken too: GPUI runs a binding of higher
/// priority at once and does not wait for the rest of the chord.
pub(super) fn wins(bindings: &[Binding], index: usize, also: Option<&Condition>) -> bool {
    let binding = &bindings[index];
    let mut conditions = vec![binding.when.clone(), also.cloned()];
    for higher in &bindings[index + 1..] {
        if !binding.keys.starts_with(&higher.keys) {
            continue;
        }
        match &higher.when {
            None => return false,
            Some(when) => conditions.push(Some(Condition::Not(Box::new(when.clone())))),
        }
    }
    let condition = Condition::all(conditions);
    condition.is_none_or(|condition| can_hold(&condition))
}
