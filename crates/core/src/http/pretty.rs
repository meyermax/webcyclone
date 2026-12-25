//! JSON for reading: a server sends it in one line. The words stay as they are — the order of the names, the form of the
//! numbers —, only the spaces between them change.

use serde_json::Value;

/// `None`: it is no JSON.
pub fn pretty_json(text: &str) -> Option<String> {
    let _: Value = serde_json::from_str(text).ok()?;
    let mut pretty = String::with_capacity(text.len() * 2);
    let mut depth = 0_usize;
    let mut letters = text.chars().peekable();
    let line = |pretty: &mut String, depth: usize| {
        pretty.push('\n');
        pretty.extend(std::iter::repeat_n("  ", depth));
    };
    while let Some(letter) = letters.next() {
        match letter {
            '"' => {
                pretty.push('"');
                while let Some(letter) = letters.next() {
                    pretty.push(letter);
                    match letter {
                        '\\' => pretty.extend(letters.next()),
                        '"' => break,
                        _ => {}
                    }
                }
            }
            '{' | '[' => {
                pretty.push(letter);
                while letters.next_if(|next| next.is_ascii_whitespace()).is_some() {}
                // Nothing is inside: it stays on its line.
                if let Some(end) = letters.next_if(|next| matches!(next, '}' | ']')) {
                    pretty.push(end);
                } else {
                    depth += 1;
                    line(&mut pretty, depth);
                }
            }
            '}' | ']' => {
                depth = depth.saturating_sub(1);
                line(&mut pretty, depth);
                pretty.push(letter);
            }
            ',' => {
                pretty.push(',');
                line(&mut pretty, depth);
            }
            ':' => pretty.push_str(": "),
            letter if letter.is_ascii_whitespace() => {}
            letter => pretty.push(letter),
        }
    }
    Some(pretty)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// R27, RN-97: the names keep their order and the numbers their form, a text keeps its spaces and its brackets.
    #[test]
    fn r27_rn97_json_is_written_for_reading() {
        let text = r#"{"b":1.50,"a":[ ],"c":{"d, e":"x: {\"y\"} "},"f":[true,null]}"#;
        let expected = "\
{
  \"b\": 1.50,
  \"a\": [],
  \"c\": {
    \"d, e\": \"x: {\\\"y\\\"} \"
  },
  \"f\": [
    true,
    null
  ]
}";
        assert_eq!(pretty_json(text).as_deref(), Some(expected));
        assert_eq!(
            pretty_json(expected).as_deref(),
            Some(expected),
            "once more is the same"
        );
        assert_eq!(pretty_json("{a: 1}"), None);
        assert_eq!(pretty_json(" 3 ").as_deref(), Some("3"));
    }
}
