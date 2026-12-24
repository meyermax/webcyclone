//! The tab of the preview (ED-07, UI-42, E23, docs/decisions/0176): a file that the person only looks at, as the one they
//! chose in the window Project, takes the place of the one before it, and the focus stays where it was. An edit, a double
//! click on the tab, Keep Tab Open, a drag, or opening the file in the usual way keep the tab.
//!
//! Which tab it is each bar knows ([`super::strip::Strip::preview`]).

use super::pins;
use crate::editor::{Editor, ask_to_close, requests::Where};

/// Shows a file in the tab of the preview: with the path, as `editor.open-file`. The one who asks looks at [`SETTING`].
pub const COMMAND: &str = "editor.preview-file";

/// Whether a file that is chosen in the window Project is shown at once.
pub const SETTING: &str = "editor.tabs-preview";

/// The tab in front is not a preview any more.
pub const KEEP: &str = "editor.keep-tab-open";

/// What waits between the two steps of opening a file.
#[derive(Default)]
pub struct Preview {
    /// The file that was asked for last. A slow disk may read the one before it later.
    wanted: Option<String>,
    /// The tab whose place another one took: it closes when that one is in front.
    pub(in crate::editor) replaced: Option<u64>,
}

/// A file was asked for.
pub(in crate::editor) fn asked(editor: &mut Editor, name: &str, to: Where) {
    let is_preview = to == Where::Preview;
    editor.parts.tabs.preview.wanted = is_preview.then(|| name.to_owned());
}

/// Whether a file that was read is still to be shown: the person may have chosen another one meanwhile.
pub(in crate::editor) fn is_wanted(editor: &Editor, name: &str, to: Where) -> bool {
    to != Where::Preview || editor.parts.tabs.preview.wanted.as_deref() == Some(name)
}

/// The tab came to the front as it was asked for.
pub(in crate::editor) fn came(editor: &mut Editor, id: u64, to: Where) {
    if to == Where::Preview {
        if let Some(tab) = editor.tab_mut(id) {
            tab.edit.focused = false;
        }
        if let Some(replaced) = editor.parts.tabs.preview.replaced.take() {
            ask_to_close(editor, replaced);
        }
    } else {
        editor.parts.splits.keep(id);
    }
    let bar = editor.parts.splits.layout().current().id;
    pins::keep_the_limit(editor, bar);
}

/// The start of a frame: a preview with an edit is a tab as any other. Whether there was one.
pub(in crate::editor) fn poll(editor: &mut Editor) -> bool {
    let groups = editor.parts.splits.layout().groups().into_iter();
    let previews = groups.filter_map(|group| group.strip().preview());
    let is_modified = |id: &u64| editor.tab(*id).is_some_and(|tab| tab.is_modified());
    let edited: Vec<u64> = previews.filter(is_modified).collect();
    for id in &edited {
        editor.parts.splits.keep(*id);
    }
    !edited.is_empty()
}
