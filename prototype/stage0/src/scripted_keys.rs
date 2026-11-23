//! Scripted key presses for checks in the real window.
//!
//! Stage 0 has to show features working in a live window (screenshots in
//! `docs/plans/stage-0/evidence`), and synthetic input through the OS needs
//! the Accessibility permission. So the prototype can replay a short script
//! itself, through `Window::dispatch_keystroke`: the keys take the same path
//! as real ones from the key binding lookup on.
//!
//! `WEBCYCLONE_STAGE0_KEYS` holds steps separated by `;`:
//!
//! | Step | Meaning |
//! | --- | --- |
//! | `wait:500` | pause, in milliseconds |
//! | `text:admin.` | type the characters one by one |
//! | `cmd-b`, `ctrl-space`, `down` | one key press in GPUI's keystroke syntax |
//!
//! Example: `wait:3000;cmd-down;text:admin.;wait:2000`.

use std::time::Duration;

use gpui_kit::{AnyWindowHandle, App, Keystroke};

pub const ENV: &str = "WEBCYCLONE_STAGE0_KEYS";

/// Pause between two key presses, so each one gets its frame.
const KEY_INTERVAL: Duration = Duration::from_millis(40);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    Wait(Duration),
    Text(String),
    Key(String),
}

pub fn parse(script: &str) -> Result<Vec<Step>, String> {
    script
        .split(';')
        .map(str::trim)
        .filter(|step| !step.is_empty())
        .map(|step| {
            if let Some(milliseconds) = step.strip_prefix("wait:") {
                milliseconds
                    .parse()
                    .map(|milliseconds| Step::Wait(Duration::from_millis(milliseconds)))
                    .map_err(|_| format!("`{step}`: the pause is not a number of milliseconds"))
            } else if let Some(text) = step.strip_prefix("text:") {
                Ok(Step::Text(text.to_string()))
            } else {
                Ok(Step::Key(step.to_string()))
            }
        })
        .collect()
}

/// Replays the script from the environment in `window`, if there is one.
pub fn run_from_env(window: AnyWindowHandle, cx: &mut App) {
    let Ok(script) = std::env::var(ENV) else {
        return;
    };
    let steps = match parse(&script) {
        Ok(steps) => steps,
        Err(error) => {
            eprintln!("{ENV}: {error}");
            return;
        }
    };

    cx.spawn(async move |cx| {
        let timer = cx.background_executor().clone();
        for step in steps {
            let keys = match step {
                Step::Wait(pause) => {
                    timer.timer(pause).await;
                    continue;
                }
                Step::Text(text) => text.chars().map(|c| (c.to_string(), true)).collect(),
                Step::Key(key) => vec![(key, false)],
            };
            for (key, is_text) in keys {
                let pressed = window.update(cx, |_, window, cx| {
                    match Keystroke::parse_with_os(&key, cx.platform_info().os) {
                        Ok(mut keystroke) => {
                            if is_text {
                                keystroke.key_char = Some(key.clone());
                            }
                            window.dispatch_keystroke(keystroke, cx);
                        }
                        Err(error) => eprintln!("{ENV}: `{key}`: {error}"),
                    }
                });
                if pressed.is_err() {
                    // The window is gone.
                    return;
                }
                timer.timer(KEY_INTERVAL).await;
            }
        }
    })
    .detach();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stage0_key_script_is_parsed_into_steps() {
        assert_eq!(
            parse("wait:3000; cmd-down;text:admin.;;ctrl-space ;text:привет 👋"),
            Ok(vec![
                Step::Wait(Duration::from_millis(3000)),
                Step::Key("cmd-down".into()),
                Step::Text("admin.".into()),
                Step::Key("ctrl-space".into()),
                Step::Text("привет 👋".into()),
            ])
        );
        assert_eq!(parse(""), Ok(Vec::new()));
        assert!(parse("wait:soon").is_err());
    }
}
