//! A prompt for a line of text (`dialogs.wit`): its title, the field, and why the answer before was not taken.
//! See the module above.

use gpui_kit::{
    App, AppContext as _, Context, Entity, FocusHandle, Focusable, InteractiveElement as _,
    IntoElement, ParentElement as _, Render, SharedString, StatefulInteractiveElement as _,
    Styled as _, Subscription, Task, TestSupportExt as _, WeakEntity, Window,
    base::actions::Confirm,
    component::{
        ActiveTheme as _,
        input::{Input, InputEvent, InputState},
    },
    div, px,
};
use webcyclone_core::{
    Change, ExtensionPoint, PluginId,
    api::{commands::Argument, dialogs::TextPrompt, texts::Message},
};

use super::PickServices;
use crate::MainWindow;

/// Element id of a prompt.
pub const TEXT_PROMPT_ID: &str = "text-prompt";
/// Element id of its field.
pub const TEXT_PROMPT_INPUT_ID: &str = "text-prompt-input";
/// Element id of the text under the field: why the answer before was not taken.
pub const TEXT_PROMPT_ERROR_ID: &str = "text-prompt-error";

/// The fields of a new name of a file or a directory of the window Project (UI-23, docs/decisions/0147): Rename… and
/// Paste of a name that is taken. The core selects the name without its extension there; the contract says only that
/// the text is selected, so this is a rule of the core for its built-in plugin, not one for every field.
pub const NAME_PROMPTS: [&str; 2] = ["project-tree.rename-name", "project-tree.paste-name"];

/// Where the name of a file ends before its extension, if it has one: not at a dot at the start (`.env`).
fn stem_end(name: &str) -> Option<usize> {
    let dot = name.rfind('.')?;
    (dot > 0).then_some(dot)
}

/// How wide a prompt is.
pub(crate) const WIDTH: gpui_kit::Pixels = px(480.);

/// What the plugin asked.
pub(crate) struct Asked {
    pub(crate) plugin: PluginId,
    pub(crate) prompt: TextPrompt,
    pub(crate) initial: String,
    pub(crate) error: Option<Message>,
    pub(crate) arguments: Vec<Argument>,
}

pub struct TextPromptView {
    main_window: WeakEntity<MainWindow>,
    services: PickServices,
    plugin: PluginId,
    prompt: TextPrompt,
    title: SharedString,
    /// The name of a third-party plugin that asks.
    asked_by: Option<SharedString>,
    error: Option<SharedString>,
    arguments: Vec<Argument>,
    input: Entity<InputState>,
    is_open: bool,
    _subscription: Subscription,
    _follower: Task<()>,
}

impl TextPromptView {
    pub(crate) fn new(
        main_window: WeakEntity<MainWindow>,
        services: PickServices,
        asked: Asked,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let Asked {
            plugin,
            prompt,
            initial,
            error,
            arguments,
        } = asked;
        let locale = rust_i18n::locale();
        let registry = &services.registry;
        let text = |key: &str| registry.text(plugin.as_str(), key, &locale);
        let title = text(&prompt.title_key);
        let placeholder = prompt.placeholder_key.as_deref().map(text);
        let error = error.map(|error| registry.message(plugin.as_str(), &error, &locale));
        let input = cx.new(|cx| {
            let input = InputState::new(window, cx).default_value(initial);
            match placeholder {
                Some(placeholder) => input.placeholder(placeholder),
                None => input,
            }
        });
        let subscription = cx.subscribe_in(&input, window, |this, _, event, window, cx| {
            if let InputEvent::PressEnter { .. } = event {
                this.answer(window, cx);
            }
        });
        let follower = Self::follow_registry(&services, window, cx);
        let asked_by = super::confirm::asked_by(&services, &plugin);
        Self {
            main_window,
            services,
            plugin,
            prompt,
            title: title.into(),
            asked_by,
            error: error.map(Into::into),
            arguments,
            input,
            is_open: true,
            _subscription: subscription,
            _follower: follower,
        }
    }

    /// The text the plugin gave is selected: typing replaces it. In the fields of a new name of a file
    /// ([`NAME_PROMPTS`]) the name without its extension, as in the reference: `button` of `button.tsx`.
    pub(crate) fn select_all(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let is_name = NAME_PROMPTS.contains(&self.prompt.id.as_str());
        self.input.update(cx, |input, cx| {
            let text = input.value();
            match is_name.then(|| stem_end(&text)).flatten() {
                Some(end) => input.set_selected_range(0..end, cx),
                None => input.select_all(window, cx),
            }
        });
    }

    /// The prompt goes with its contribution, or with its plugin.
    fn follow_registry(
        services: &PickServices,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Task<()> {
        let mut changes = services.registry.subscribe();
        cx.spawn_in(window, async move |this, cx| {
            while let Some(change) = changes.next().await {
                let concerns = |change: &Change| match change {
                    Change::Removed { point, .. } => *point == ExtensionPoint::TextPrompts,
                    Change::PluginUnregistered(_) => true,
                    Change::Added { .. } | Change::PluginRegistered(_) => false,
                };
                let mut gone = concerns(&change);
                while let Some(change) = changes.try_next() {
                    gone |= concerns(&change);
                }
                let checked = this.update_in(cx, |this, window, cx| {
                    if gone {
                        this.check_contribution(window, cx);
                    }
                });
                if checked.is_err() {
                    return;
                }
            }
        })
    }

    fn check_contribution(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let entry = self.services.registry.find::<TextPrompt>(&self.prompt.id);
        if self.is_open && !entry.is_some_and(|entry| entry.plugin == self.plugin) {
            self.close(window, cx);
        }
    }

    /// Enter: the prompt closes, its command gets what was typed with the arguments of the question. A plugin
    /// that does not take the answer asks again.
    fn answer(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.is_open {
            return;
        }
        let text = self.input.read(cx).value().to_string();
        let mut arguments = self.arguments.clone();
        arguments.retain(|argument| argument.name != "text");
        arguments.push(Argument::new("text", text));
        self.close(window, cx);
        let _ = self
            .services
            .commands
            .execute_by_person(self.prompt.command.clone(), arguments);
    }

    fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.is_open = false;
        let main_window = self.main_window.clone();
        let this = cx.entity_id();
        window.defer(cx, move |window, cx| {
            if let Some(main_window) = main_window.upgrade() {
                main_window.update(cx, |main_window, cx| {
                    main_window.close_shown(this, window, cx);
                });
            }
        });
    }

    /// The id of the prompt.
    pub fn prompt(&self) -> &str {
        &self.prompt.id
    }

    /// The title, as the user sees it.
    pub fn title(&self) -> &str {
        &self.title
    }

    /// "Asked by the plugin …" when a third-party plugin asks.
    pub fn asked_by(&self) -> Option<&str> {
        self.asked_by.as_deref()
    }

    /// What the field has now.
    pub fn text(&self, cx: &App) -> String {
        self.input.read(cx).value().to_string()
    }

    /// Why the answer before was not taken, as the user sees it.
    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    /// Whether the prompt is still open where it was opened.
    pub fn is_open(&self) -> bool {
        self.is_open
    }

    /// The prompt was closed where it was open.
    pub(crate) fn closed(&mut self) {
        self.is_open = false;
    }

    /// The field: for the tests, which type into it.
    pub fn input(&self) -> &Entity<InputState> {
        &self.input
    }
}

impl Focusable for TextPromptView {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.input.focus_handle(cx)
    }
}

impl Render for TextPromptView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let error = self.error.clone().map(|error| {
            div()
                .id(TEXT_PROMPT_ERROR_ID)
                .test_support()
                .aria_label(error.clone())
                .text_size(crate::look::TEXT_SIZE)
                .text_color(theme.danger)
                .child(error)
        });
        div()
            .id(TEXT_PROMPT_ID)
            .test_support()
            .aria_label(self.title.clone())
            // Enter: the field says so and lets the key go on, and the dialog around it would close itself;
            // the prompt closes the way every palette does.
            .capture_action(cx.listener(|this, _: &Confirm, window, cx| {
                cx.stop_propagation();
                this.answer(window, cx);
            }))
            .flex()
            .flex_col()
            .gap_2()
            .p_3()
            .child(
                div()
                    .text_size(crate::look::TEXT_SIZE)
                    .child(self.title.clone()),
            )
            .children(self.asked_by.clone().map(|line| {
                div()
                    .id(super::ASKED_BY_ID)
                    .test_support()
                    .aria_label(line.clone())
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(line)
            }))
            .child(
                div()
                    .id(TEXT_PROMPT_INPUT_ID)
                    .test_support()
                    .child(Input::new(&self.input)),
            )
            .children(error)
    }
}

#[cfg(test)]
mod tests {
    use super::stem_end;

    #[test]
    fn ui23_the_name_of_a_file_ends_before_its_extension() {
        assert_eq!(stem_end("button.tsx"), Some(6));
        assert_eq!(stem_end("a.test.ts"), Some(6));
        assert_eq!(stem_end(".env"), None);
        assert_eq!(stem_end("src"), None);
    }
}
