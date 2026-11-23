//! Turns server answers into what the editor's LSP hooks expect.
//!
//! Pure functions, run off the main thread by the providers. They exist
//! because the editor of gpui-component 0.11.0 takes the answers quite
//! literally:
//!
//! - the completion menu neither filters nor sorts: it shows the list as is;
//! - an item with `insertText` and no `textEdit` is inserted at the caret
//!   without replacing the typed prefix (`insert_completion` in
//!   `gpui-base/src/input/editor/lsp/overlay.rs`), so `gre` + `greet` would
//!   give `gregreet`;
//! - every range is read as "column in characters", while servers answer in
//!   UTF-16 code units.

use std::ops::Range;

use gpui_kit::component::input::Rope;
use lsp_types::{
    CompletionContext, CompletionItem, CompletionResponse, CompletionTextEdit,
    CompletionTriggerKind, GotoDefinitionResponse, InsertReplaceEdit, LocationLink, TextEdit,
};

use super::position::{lsp_range_to_editor, offsets_to_editor_range};

/// The menu is a short list under the caret; a server may return thousands of globals.
pub const MAX_COMPLETION_ITEMS: usize = 200;

/// Characters of a JavaScript identifier, close enough for a word prefix.
pub fn is_identifier_char(character: char) -> bool {
    character.is_alphanumeric() || character == '_' || character == '$'
}

/// Start of the identifier that ends at `offset`.
pub fn word_start(text: &Rope, offset: usize) -> usize {
    let offset = offset.min(text.len());
    let word_len: usize = text
        .chars_at(offset)
        .reversed()
        .take_while(|character| is_identifier_char(*character))
        .map(char::len_utf8)
        .sum();
    offset - word_len
}

/// Whether typing `new_text` should ask for completions: one identifier
/// character (refine the list while typing a name) or a member access dot.
/// Called by the editor on the main thread for every keystroke.
pub fn is_completion_trigger(new_text: &str) -> bool {
    let mut characters = new_text.chars();
    match (characters.next(), characters.next()) {
        (Some(character), None) => is_identifier_char(character) || character == '.',
        _ => false,
    }
}

/// The context to send to the server.
///
/// The editor puts the whole word typed so far into `trigger_character`. The
/// protocol allows a trigger character only if it is one of those the server
/// registered; anything else is a plain invocation.
pub fn request_context(
    from_editor: CompletionContext,
    server_triggers: &[String],
) -> CompletionContext {
    let trigger = from_editor
        .trigger_character
        .filter(|_| from_editor.trigger_kind == CompletionTriggerKind::TRIGGER_CHARACTER)
        .and_then(|typed| typed.chars().last())
        .map(|character| character.to_string())
        .filter(|character| server_triggers.contains(character));
    match trigger {
        Some(character) => CompletionContext {
            trigger_kind: CompletionTriggerKind::TRIGGER_CHARACTER,
            trigger_character: Some(character),
        },
        None => CompletionContext {
            trigger_kind: CompletionTriggerKind::INVOKED,
            trigger_character: None,
        },
    }
}

/// Prepares a completion answer for the editor's menu.
///
/// `text` is the document the request was made for and `offset` the caret in
/// it. The result is filtered by the word before the caret, ordered by the
/// server's `sortText`, cut to [`MAX_COMPLETION_ITEMS`], and every item
/// carries a `textEdit` in the editor's own position unit that replaces that
/// word.
pub fn completion_items(
    response: Option<CompletionResponse>,
    text: &Rope,
    offset: usize,
) -> Vec<CompletionItem> {
    let items = match response {
        Some(CompletionResponse::Array(items)) => items,
        Some(CompletionResponse::List(list)) => list.items,
        None => Vec::new(),
    };

    let word = word_start(text, offset)..offset.min(text.len());
    let prefix = text.slice(word.clone()).to_string().to_lowercase();
    let word_range = offsets_to_editor_range(text, word);

    let mut items: Vec<CompletionItem> = items
        .into_iter()
        .filter(|item| {
            let key = item.filter_text.as_deref().unwrap_or(&item.label);
            key.to_lowercase().starts_with(&prefix)
        })
        .map(|mut item| {
            item.text_edit = Some(match item.text_edit.take() {
                Some(CompletionTextEdit::Edit(edit)) => CompletionTextEdit::Edit(TextEdit {
                    range: lsp_range_to_editor(text, edit.range),
                    new_text: edit.new_text,
                }),
                Some(CompletionTextEdit::InsertAndReplace(edit)) => {
                    CompletionTextEdit::InsertAndReplace(InsertReplaceEdit {
                        new_text: edit.new_text,
                        insert: lsp_range_to_editor(text, edit.insert),
                        replace: lsp_range_to_editor(text, edit.replace),
                    })
                }
                None => CompletionTextEdit::Edit(TextEdit {
                    range: word_range,
                    new_text: item
                        .insert_text
                        .clone()
                        .unwrap_or_else(|| item.label.clone()),
                }),
            });
            item
        })
        .collect();

    // Stable: items with equal keys keep the server's order.
    items.sort_by(|left, right| sort_key(left).cmp(sort_key(right)));
    items.truncate(MAX_COMPLETION_ITEMS);
    items
}

fn sort_key(item: &CompletionItem) -> &str {
    item.sort_text.as_deref().unwrap_or(&item.label)
}

/// Which bytes of a label the menu paints as matched.
///
/// The stock highlighter paints `query.len()` bytes, where the query is what
/// the editor latched when the menu opened: after `admin.` that is the dot,
/// and the first letter of every member would be painted. This one paints
/// the identifier part of the query when the label starts with it.
pub fn completion_highlight(query: &str, item: &CompletionItem) -> Vec<Range<usize>> {
    let typed: String = query
        .chars()
        .rev()
        .take_while(|character| is_identifier_char(*character))
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    if typed.is_empty() {
        return Vec::new();
    }

    let mut end = 0;
    let mut label = item.label.chars();
    for typed_char in typed.chars() {
        match label.next() {
            Some(label_char) if label_char.to_lowercase().eq(typed_char.to_lowercase()) => {
                end += label_char.len_utf8();
            }
            _ => return Vec::new(),
        }
    }
    // One range, not "every number in it": the lint guards against the other reading.
    #[allow(clippy::single_range_in_vec_init)]
    let ranges = vec![0..end];
    ranges
}

/// Brings the three shapes of a definition answer to the one the editor takes.
///
/// `originSelectionRange` is converted to the editor's position unit against
/// `text`, the document the request was made in: the editor underlines it.
/// The target ranges stay as the server sent them, in UTF-16: they belong to
/// another document, whose text is not known here. Only our `show_document`
/// hook reads them, after it has opened that document.
pub fn definition_links(
    response: Option<GotoDefinitionResponse>,
    text: &Rope,
) -> Vec<LocationLink> {
    let from_location = |location: lsp_types::Location| LocationLink {
        origin_selection_range: None,
        target_uri: location.uri,
        target_range: location.range,
        target_selection_range: location.range,
    };
    match response {
        None => Vec::new(),
        Some(GotoDefinitionResponse::Scalar(location)) => vec![from_location(location)],
        Some(GotoDefinitionResponse::Array(locations)) => {
            locations.into_iter().map(from_location).collect()
        }
        Some(GotoDefinitionResponse::Link(links)) => links
            .into_iter()
            .map(|mut link| {
                link.origin_selection_range = link
                    .origin_selection_range
                    .map(|range| lsp_range_to_editor(text, range));
                link
            })
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    use std::str::FromStr as _;

    use gpui_kit::component::input::RopeExt as _;
    use lsp_types::{CompletionList, Location, Position, Uri};

    use super::*;

    fn item(label: &str, sort_text: &str) -> CompletionItem {
        CompletionItem {
            label: label.into(),
            sort_text: Some(sort_text.into()),
            ..Default::default()
        }
    }

    fn range(line: u32, start: u32, end: u32) -> lsp_types::Range {
        lsp_types::Range::new(Position::new(line, start), Position::new(line, end))
    }

    fn edit_of(item: &CompletionItem) -> &TextEdit {
        match item.text_edit.as_ref() {
            Some(CompletionTextEdit::Edit(edit)) => edit,
            other => panic!("expected a plain edit, got {other:?}"),
        }
    }

    /// Applies the item the way the editor's `insert_completion` does: the
    /// range goes through `RopeExt::position_to_offset`, columns in characters.
    fn insert(text: &str, item: &CompletionItem) -> String {
        let rope = Rope::from(text);
        let edit = edit_of(item);
        let start = rope.position_to_offset(&edit.range.start);
        let end = rope.position_to_offset(&edit.range.end);
        let mut result = text.to_string();
        result.replace_range(start..end, &edit.new_text);
        result
    }

    #[test]
    fn nav_2_completion_items_are_filtered_by_the_typed_prefix_and_sorted() {
        let text = "const x = admin.gr";
        let response = CompletionResponse::List(CompletionList {
            is_incomplete: false,
            items: vec![
                item("id", "11"),
                item("greeting", "11"),
                item("displayName", "11"),
                item("Group", "12"),
                item("greet", "10"),
            ],
        });
        let items = completion_items(Some(response), &Rope::from(text), text.len());
        let labels: Vec<&str> = items.iter().map(|item| item.label.as_str()).collect();
        // Prefix `gr`, case-insensitive; `sortText` first, server order within it.
        assert_eq!(labels, ["greet", "greeting", "Group"]);
    }

    #[test]
    fn nav_2_an_empty_prefix_keeps_everything_and_null_is_an_empty_list() {
        let text = "admin.";
        let response = CompletionResponse::Array(vec![item("b", "2"), item("a", "1")]);
        let items = completion_items(Some(response), &Rope::from(text), text.len());
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].label, "a");
        assert!(completion_items(None, &Rope::from(text), text.len()).is_empty());
    }

    #[test]
    fn nav_2_filter_text_wins_over_the_label_when_filtering() {
        let text = "x.for";
        let mut alias = item("∀ loop", "1");
        alias.filter_text = Some("forall".into());
        let response =
            CompletionResponse::Array(vec![alias, item("format", "2"), item("map", "3")]);
        let items = completion_items(Some(response), &Rope::from(text), text.len());
        let labels: Vec<&str> = items.iter().map(|item| item.label.as_str()).collect();
        assert_eq!(labels, ["∀ loop", "format"]);
    }

    #[test]
    fn nav_2_the_list_is_cut_to_the_menu_limit() {
        let many: Vec<CompletionItem> = (0..5000)
            .map(|index| item(&format!("global{index:04}"), "15"))
            .collect();
        let items = completion_items(Some(CompletionResponse::Array(many)), &Rope::from(""), 0);
        assert_eq!(items.len(), MAX_COMPLETION_ITEMS);
        assert_eq!(items[0].label, "global0000");
    }

    #[test]
    fn nav_2_an_item_without_text_edit_replaces_the_typed_word_on_non_ascii_lines() {
        // The word stands after an emoji and Cyrillic text: byte, character and
        // UTF-16 columns all differ here.
        let text = "const a = '😀 привет'; adm";
        let rope = Rope::from(text);

        // `tsc --lsp` sends neither `textEdit` nor `insertText` for plain names.
        let items = completion_items(
            Some(CompletionResponse::Array(vec![item("admin", "11")])),
            &rope,
            text.len(),
        );
        // Character columns: 22 characters before `adm`.
        assert_eq!(edit_of(&items[0]).range, range(0, 22, 25));
        assert_eq!(insert(text, &items[0]), "const a = '😀 привет'; admin");

        // `insertText` without `textEdit` must replace the prefix too.
        let mut with_insert_text = item("administrator", "11");
        with_insert_text.insert_text = Some("administrator()".into());
        let items = completion_items(
            Some(CompletionResponse::Array(vec![with_insert_text])),
            &rope,
            text.len(),
        );
        assert_eq!(
            insert(text, &items[0]),
            "const a = '😀 привет'; administrator()"
        );
    }

    #[test]
    fn nav_2_a_cyrillic_prefix_is_matched_and_replaced() {
        let text = "/* 👩‍💻 */ привет";
        let rope = Rope::from(text);
        let response = CompletionResponse::Array(vec![
            item("приветствовать", "11"),
            item("Приветствие", "11"),
            item("greet", "11"),
        ]);
        let items = completion_items(Some(response), &rope, text.len());
        let labels: Vec<&str> = items.iter().map(|item| item.label.as_str()).collect();
        assert_eq!(labels, ["приветствовать", "Приветствие"]);
        assert_eq!(insert(text, &items[0]), "/* 👩‍💻 */ приветствовать");
    }

    #[test]
    fn nav_2_server_text_edits_are_converted_from_utf16_to_editor_columns() {
        let text = "const a = '😀 привет'; adm";
        let rope = Rope::from(text);
        // The server's range for `adm`: UTF-16 columns 23..26 (the emoji is 2 units).
        let mut plain = item("admin", "1");
        plain.text_edit = Some(CompletionTextEdit::Edit(TextEdit {
            range: range(0, 23, 26),
            new_text: "admin".into(),
        }));
        let mut insert_replace = item("admins", "2");
        insert_replace.text_edit = Some(CompletionTextEdit::InsertAndReplace(InsertReplaceEdit {
            new_text: "admins".into(),
            insert: range(0, 23, 26),
            replace: range(0, 23, 26),
        }));

        let items = completion_items(
            Some(CompletionResponse::Array(vec![plain, insert_replace])),
            &rope,
            text.len(),
        );
        assert_eq!(edit_of(&items[0]).range, range(0, 22, 25));
        assert_eq!(insert(text, &items[0]), "const a = '😀 привет'; admin");
        assert_eq!(
            items[1].text_edit,
            Some(CompletionTextEdit::InsertAndReplace(InsertReplaceEdit {
                new_text: "admins".into(),
                insert: range(0, 22, 25),
                replace: range(0, 22, 25),
            }))
        );
    }

    #[test]
    fn nav_2_completion_triggers_on_identifier_characters_and_the_dot() {
        for typed in ["a", "Z", "_", "$", "7", "п", "."] {
            assert!(is_completion_trigger(typed), "{typed:?}");
        }
        // Whitespace, punctuation, pasted text and emoji do not open the menu.
        for typed in ["", " ", "\n", ";", "(", "ab", "x.", "👋"] {
            assert!(!is_completion_trigger(typed), "{typed:?}");
        }
    }

    #[test]
    fn nav_2_the_request_context_only_names_registered_trigger_characters() {
        let triggers = vec![".".to_string(), "\"".to_string()];
        let typed = |text: &str| CompletionContext {
            trigger_kind: CompletionTriggerKind::TRIGGER_CHARACTER,
            trigger_character: Some(text.into()),
        };
        let invoked = CompletionContext {
            trigger_kind: CompletionTriggerKind::INVOKED,
            trigger_character: None,
        };

        assert_eq!(request_context(typed("."), &triggers), typed("."));
        // The editor passes the whole typed word; its last character decides.
        assert_eq!(request_context(typed("admin."), &triggers), typed("."));
        assert_eq!(request_context(typed("adm"), &triggers), invoked);
        assert_eq!(request_context(typed("."), &[]), invoked);
        assert_eq!(request_context(invoked.clone(), &triggers), invoked);
    }

    #[test]
    fn nav_2_the_highlight_marks_the_typed_identifier_not_the_trigger_dot() {
        let greeting = item("greeting", "1");
        assert_eq!(completion_highlight("gr", &greeting), vec![0..2]);
        assert_eq!(completion_highlight("GR", &greeting), vec![0..2]);
        assert_eq!(completion_highlight(".gr", &greeting), vec![0..2]);
        // Right after the dot nothing is typed yet.
        assert!(completion_highlight(".", &greeting).is_empty());
        assert!(completion_highlight("", &greeting).is_empty());
        assert!(completion_highlight("xy", &greeting).is_empty());
        // Byte ranges never split a character.
        assert_eq!(
            completion_highlight("при", &item("приветствие", "1")),
            vec![0..6]
        );
    }

    #[test]
    fn nav_3_every_definition_answer_shape_becomes_location_links() {
        let text = Rope::from("const a = '😀'; greet(a);");
        let target_uri = Uri::from_str("file:///project/src/greeter.ts").unwrap();
        let target = range(4, 16, 21);
        let location = Location {
            uri: target_uri.clone(),
            range: target,
        };

        assert!(definition_links(None, &text).is_empty());

        let scalar = definition_links(
            Some(GotoDefinitionResponse::Scalar(location.clone())),
            &text,
        );
        assert_eq!(scalar.len(), 1);
        assert_eq!(scalar[0].target_uri, target_uri);
        assert_eq!(scalar[0].target_selection_range, target);
        assert_eq!(scalar[0].origin_selection_range, None);

        let array = definition_links(
            Some(GotoDefinitionResponse::Array(vec![
                location.clone(),
                location,
            ])),
            &text,
        );
        assert_eq!(array.len(), 2);

        // `greet` is at UTF-16 columns 16..21 and character columns 15..20.
        let link = LocationLink {
            origin_selection_range: Some(range(0, 16, 21)),
            target_uri: target_uri.clone(),
            target_range: range(4, 0, 6),
            target_selection_range: target,
        };
        let links = definition_links(Some(GotoDefinitionResponse::Link(vec![link])), &text);
        assert_eq!(links[0].origin_selection_range, Some(range(0, 15, 20)));
        // Targets are untouched: they are positions in another document.
        assert_eq!(links[0].target_selection_range, target);
        assert_eq!(links[0].target_range, range(4, 0, 6));
    }
}
