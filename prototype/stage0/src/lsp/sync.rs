//! Keeps the server's copy of a document equal to the editor's (`didOpen`,
//! incremental `didChange`).
//!
//! The editor reports every change as `InputEditsEvent`: a list of
//! `(InputEdit, Rope)` with byte offsets and the text right after each edit.
//! The server wants ranges in the text *before* each edit, in UTF-16. So
//! [`DocumentSync`] keeps the last text the server was told about (a rope
//! clone is cheap) and converts against it.

use gpui_kit::component::input::{InputEdit, Rope};
use lsp_types::{
    DidChangeTextDocumentParams, DidOpenTextDocumentParams, TextDocumentContentChangeEvent,
    TextDocumentItem, Uri, VersionedTextDocumentIdentifier,
};

use super::position::range_to_lsp;

pub struct DocumentSync {
    uri: Uri,
    language_id: &'static str,
    version: i32,
    /// The document as the server knows it.
    server_text: Rope,
}

impl DocumentSync {
    pub fn new(uri: Uri, language_id: &'static str, text: Rope) -> Self {
        Self {
            uri,
            language_id,
            version: 1,
            server_text: text,
        }
    }

    pub fn uri(&self) -> &Uri {
        &self.uri
    }

    pub fn language_id(&self) -> &'static str {
        self.language_id
    }

    #[cfg(test)]
    pub fn version(&self) -> i32 {
        self.version
    }

    /// Length of the server's copy, for a cheap "are we in sync" check.
    pub fn server_len(&self) -> usize {
        self.server_text.len()
    }

    /// Builds `didOpen` lazily: the returned closure copies the whole text, so
    /// it is meant to run off the main thread (megabytes for a large file).
    pub fn did_open(&self) -> impl FnOnce() -> DidOpenTextDocumentParams + Send + 'static {
        let uri = self.uri.clone();
        let language_id = self.language_id;
        let version = self.version;
        let text = self.server_text.clone();
        move || DidOpenTextDocumentParams {
            text_document: TextDocumentItem {
                uri,
                language_id: language_id.to_string(),
                version,
                text: text.to_string(),
            },
        }
    }

    /// Converts one editor change into `didChange`.
    ///
    /// Returns `None` when there is nothing to send. Edits that do not fit the
    /// text we track are not trusted: the whole document is sent instead.
    pub fn did_change(
        &mut self,
        edits: &[(InputEdit, Rope)],
    ) -> Option<DidChangeTextDocumentParams> {
        let (_, final_text) = edits.last()?;
        let final_text = final_text.clone();

        let mut text = self.server_text.clone();
        let mut changes = Vec::with_capacity(edits.len());
        for (edit, after) in edits {
            match incremental_change(&text, edit, after) {
                Some(change) => changes.push(change),
                None => return Some(self.resync(&final_text)),
            }
            text = after.clone();
        }

        self.server_text = final_text;
        self.version += 1;
        Some(self.params(changes))
    }

    /// Full-text `didChange`: replaces whatever the server has.
    pub fn resync(&mut self, text: &Rope) -> DidChangeTextDocumentParams {
        self.server_text = text.clone();
        self.version += 1;
        self.params(vec![TextDocumentContentChangeEvent {
            range: None,
            range_length: None,
            text: text.to_string(),
        }])
    }

    fn params(
        &self,
        content_changes: Vec<TextDocumentContentChangeEvent>,
    ) -> DidChangeTextDocumentParams {
        DidChangeTextDocumentParams {
            text_document: VersionedTextDocumentIdentifier {
                uri: self.uri.clone(),
                version: self.version,
            },
            content_changes,
        }
    }
}

/// One edit as an incremental change, or `None` if its offsets do not
/// describe a replacement of `before` that results in `after`.
fn incremental_change(
    before: &Rope,
    edit: &InputEdit,
    after: &Rope,
) -> Option<TextDocumentContentChangeEvent> {
    let InputEdit {
        start_byte,
        old_end_byte,
        new_end_byte,
        ..
    } = *edit;

    let consistent = start_byte <= old_end_byte
        && start_byte <= new_end_byte
        && old_end_byte <= before.len()
        && new_end_byte <= after.len()
        // Same number of bytes after the replaced range on both sides.
        && before.len() - old_end_byte == after.len() - new_end_byte
        && before.is_char_boundary(start_byte)
        && before.is_char_boundary(old_end_byte)
        && after.is_char_boundary(start_byte)
        && after.is_char_boundary(new_end_byte);
    if !consistent {
        return None;
    }

    Some(TextDocumentContentChangeEvent {
        // The range is in the text before the edit, in UTF-16 units.
        range: Some(range_to_lsp(before, start_byte..old_end_byte)),
        range_length: None,
        text: after.slice(start_byte..new_end_byte).to_string(),
    })
}

/// Test helpers shared with the client tests: a document model that applies
/// `didChange` the way a server does, with no rope and no shared code.
#[cfg(test)]
pub mod model {
    use lsp_types::{Position, TextDocumentContentChangeEvent};

    /// Byte offset of a UTF-16 position, by walking the string. Lines end at
    /// `\n`, `\r\n` or a lone `\r`, as the protocol defines them.
    pub fn utf16_position_to_offset(text: &str, position: Position) -> usize {
        let bytes = text.as_bytes();
        let mut line_start = 0;
        for _ in 0..position.line {
            let Some(found) = bytes[line_start..]
                .iter()
                .position(|byte| matches!(byte, b'\n' | b'\r'))
            else {
                return text.len();
            };
            line_start += found + 1;
            if bytes[line_start - 1] == b'\r' && bytes.get(line_start) == Some(&b'\n') {
                line_start += 1;
            }
        }

        let mut units = 0;
        for (index, character) in text[line_start..].char_indices() {
            if matches!(character, '\n' | '\r') || units >= position.character as usize {
                return line_start + index;
            }
            units += character.len_utf16();
        }
        text.len()
    }

    pub fn apply_changes(text: &mut String, changes: &[TextDocumentContentChangeEvent]) {
        for change in changes {
            match change.range {
                None => *text = change.text.clone(),
                Some(range) => {
                    let start = utf16_position_to_offset(text, range.start);
                    let end = utf16_position_to_offset(text, range.end);
                    text.replace_range(start..end, &change.text);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::str::FromStr as _;

    use gpui_kit::component::input::{Point, RopeExt as _};
    use lsp_types::Position;

    use super::{model::apply_changes, *};

    fn uri() -> Uri {
        Uri::from_str("file:///project/src/main.ts").unwrap()
    }

    /// The edit the editor reports for replacing `range` of `before` with
    /// `new_text`: same fields as gpui-base's `replacement_input_edit`.
    fn replace(before: &str, range: std::ops::Range<usize>, new_text: &str) -> (InputEdit, Rope) {
        let old = Rope::from(before);
        let mut after = before.to_string();
        after.replace_range(range.clone(), new_text);
        let new = Rope::from(after.as_str());
        let new_end = range.start + new_text.len();
        let edit = InputEdit {
            start_byte: range.start,
            old_end_byte: range.end,
            new_end_byte: new_end,
            start_position: old.offset_to_point(range.start),
            old_end_position: old.offset_to_point(range.end),
            new_end_position: new.offset_to_point(new_end),
        };
        (edit, new)
    }

    #[test]
    fn nav_2_did_open_carries_the_full_text_at_version_1() {
        let text = "const привет = '👋';\n";
        let sync = DocumentSync::new(uri(), "typescript", Rope::from(text));
        let params = (sync.did_open())();
        assert_eq!(params.text_document.uri, uri());
        assert_eq!(params.text_document.language_id, "typescript");
        assert_eq!(params.text_document.version, 1);
        assert_eq!(params.text_document.text, text);
    }

    #[test]
    fn nav_2_did_change_ranges_are_utf16_positions_in_the_old_text() {
        // Insert after an emoji and Cyrillic text on the second line.
        let before = "let a;\nlet привет = '👋';\n";
        let insert_at = before.rfind(';').unwrap();

        let mut sync = DocumentSync::new(uri(), "typescript", Rope::from(before));
        let params = sync
            .did_change(&[replace(before, insert_at..insert_at, ".length")])
            .unwrap();

        assert_eq!(params.text_document.version, 2);
        assert_eq!(params.content_changes.len(), 1);
        let change = &params.content_changes[0];
        // `let привет = '` is 14 units, 👋 is 2, the quote is 1: column 17.
        // In bytes the column is 25, in characters 16.
        let expected = Position::new(1, 17);
        assert_eq!(
            change.range,
            Some(lsp_types::Range::new(expected, expected))
        );
        assert_eq!(change.text, ".length");
        assert_eq!(change.range_length, None);
        assert_eq!(
            Rope::from(before).offset_to_point(insert_at),
            Point::new(1, 25)
        );
    }

    #[test]
    fn nav_2_did_change_replaying_on_a_utf16_model_gives_the_editor_text() {
        let mut editor = String::from("const a = 1;\nconst б = 'я';\n// 👩‍💻\n");
        let mut server = editor.clone();
        let mut sync = DocumentSync::new(uri(), "typescript", Rope::from(editor.as_str()));

        // Each step looks at the current text and returns (range to replace, replacement).
        type Step = fn(&str) -> (std::ops::Range<usize>, &'static str);
        let steps: [Step; 5] = [
            // Type Cyrillic at the end of line 1.
            |text| {
                let at = text.find(";\n// ").unwrap();
                (at..at, " + 'ю'")
            },
            // Insert an emoji at the very start: every later column on row 0 shifts by 2 units.
            |_| (0..0, "🎉"),
            // Replace the ZWJ emoji (5 units, 11 bytes) with text.
            |text| {
                let start = text.find("👩‍💻").unwrap();
                (start..start + "👩‍💻".len(), "кодер 🧑")
            },
            // Delete across a line break.
            |text| {
                let start = text.find(";\nconst б").unwrap();
                (start..start + ";\nconst ".len(), ", ")
            },
            // Append a line with mixed text at the end.
            |text| (text.len()..text.len(), "export const итог = 'готово ✅';\n"),
        ];
        for (index, step) in steps.into_iter().enumerate() {
            let (range, new_text) = step(&editor);
            let (edit, after) = replace(&editor, range.clone(), new_text);
            let params = sync.did_change(&[(edit, after)]).unwrap();
            assert_eq!(params.text_document.version, index as i32 + 2);
            assert!(
                params
                    .content_changes
                    .iter()
                    .all(|change| change.range.is_some())
            );

            editor.replace_range(range, new_text);
            apply_changes(&mut server, &params.content_changes);
            assert_eq!(server, editor, "after step {index}");
        }
        assert_eq!(sync.server_len(), editor.len());
    }

    /// The server counts a lone `\r` as a line break and the editor does
    /// not: ranges must use the server's line numbers.
    #[test]
    fn nav_2_did_change_after_a_lone_carriage_return_uses_the_servers_lines() {
        let mut editor = String::from("let a = 'привет 👋';\rlet b = a;\r\nlet c = b;\n");
        let mut server = editor.clone();
        let mut sync = DocumentSync::new(uri(), "typescript", Rope::from(editor.as_str()));

        // Insert after `b` on the server's line 1, which is the editor's row 0.
        let at = editor.find(" = a;").unwrap();
        let (edit, after) = replace(&editor, at..at, "eta");
        assert_eq!(edit.start_position.row, 0, "the editor's row");
        let params = sync.did_change(&[(edit, after)]).unwrap();
        let expected = Position::new(1, 5);
        assert_eq!(
            params.content_changes[0].range,
            Some(lsp_types::Range::new(expected, expected))
        );
        editor.replace_range(at..at, "eta");
        apply_changes(&mut server, &params.content_changes);
        assert_eq!(server, editor);

        // Replace across the lone `\r`, then edit after the `\r\n`.
        let start = editor.find(";\rlet beta").unwrap();
        let range = start..start + ";\r".len();
        let (edit, after) = replace(&editor, range.clone(), "; ");
        let params = sync.did_change(&[(edit, after)]).unwrap();
        editor.replace_range(range, "; ");
        apply_changes(&mut server, &params.content_changes);
        assert_eq!(server, editor);

        let at = editor.find("c = b").unwrap();
        let (edit, after) = replace(&editor, at..at + 1, "гамма");
        let params = sync.did_change(&[(edit, after)]).unwrap();
        assert_eq!(
            params.content_changes[0].range.unwrap().start,
            Position::new(1, 4)
        );
        editor.replace_range(at..at + 1, "гамма");
        apply_changes(&mut server, &params.content_changes);
        assert_eq!(server, editor);
    }

    #[test]
    fn nav_2_several_edits_of_one_change_apply_in_order() {
        // A multi-cursor edit: the editor reports each replacement with the
        // text after it, and later offsets already include earlier edits.
        let start = "а = 1;\nб = 2;\n";
        let (first, after_first) = replace(start, 0..0, "let ");
        let middle = after_first.to_string();
        let second_at = middle.find('б').unwrap();
        let (second, after_second) = replace(&middle, second_at..second_at, "let ");

        let mut sync = DocumentSync::new(uri(), "typescript", Rope::from(start));
        let params = sync
            .did_change(&[(first, after_first), (second, after_second.clone())])
            .unwrap();
        assert_eq!(params.content_changes.len(), 2);
        assert_eq!(params.text_document.version, 2, "one change, one version");

        let mut server = start.to_string();
        apply_changes(&mut server, &params.content_changes);
        assert_eq!(server, "let а = 1;\nlet б = 2;\n");
        assert_eq!(server, after_second.to_string());
    }

    #[test]
    fn nav_2_an_edit_that_does_not_fit_the_tracked_text_becomes_a_full_sync() {
        let tracked = "const a = 1;\n";
        let mut sync = DocumentSync::new(uri(), "typescript", Rope::from(tracked));

        // The edit was made against some other text (we missed a change).
        let other = "const a = 1; // привет 👋\n";
        let (edit, after) = replace(other, other.len()..other.len(), "x");
        let params = sync.did_change(&[(edit, after.clone())]).unwrap();

        assert_eq!(params.content_changes.len(), 1);
        assert_eq!(params.content_changes[0].range, None);
        assert_eq!(params.content_changes[0].text, after.to_string());
        assert_eq!(sync.version(), 2);

        // Offsets inside a character are refused the same way.
        let text = "👋";
        let mut sync = DocumentSync::new(uri(), "typescript", Rope::from(text));
        let broken = InputEdit {
            start_byte: 1,
            old_end_byte: 1,
            new_end_byte: 2,
            start_position: Point::new(0, 1),
            old_end_position: Point::new(0, 1),
            new_end_position: Point::new(0, 2),
        };
        let params = sync.did_change(&[(broken, Rope::from("x👋"))]).unwrap();
        assert_eq!(params.content_changes[0].range, None);
    }

    #[test]
    fn nav_2_an_empty_change_sends_nothing() {
        let mut sync = DocumentSync::new(uri(), "typescript", Rope::from("x"));
        assert!(sync.did_change(&[]).is_none());
        assert_eq!(sync.version(), 1);
    }
}
