//! The lines of a recording where its calls begin: the place of a difference names the line, and an agent opens the
//! file there (AG-11, AG-6). A recording as WebCyclone writes it has each call of a service on a line of its own; one
//! an agent formatted otherwise still gets the line where each call begins.

/// For each element of `calls` of the JSON text, the line where it begins, and the lines where the elements of its
/// `host` begin; lines from 1. The text is JSON already checked; a text that is not gives what was found.
pub(crate) fn of_calls(text: &str) -> Vec<(u32, Vec<u32>)> {
    let mut found: Vec<(u32, Vec<u32>)> = Vec::new();
    let mut stack: Vec<Frame> = Vec::new();
    let mut line: u32 = 1;
    let mut chars = text.chars();
    while let Some(char) = chars.next() {
        match char {
            '\n' => line += 1,
            '"' => {
                let string = read_string(&mut chars, &mut line);
                if let Some(Frame::Object { key, expects_key }) = stack.last_mut()
                    && *expects_key
                {
                    *key = Some(string);
                    *expects_key = false;
                }
            }
            '{' | '[' => {
                if char == '{' {
                    note(&stack, line, &mut found);
                }
                stack.push(match char {
                    '{' => Frame::Object {
                        key: None,
                        expects_key: true,
                    },
                    _ => Frame::Array { index: 0 },
                });
            }
            '}' | ']' => {
                stack.pop();
            }
            ',' => match stack.last_mut() {
                Some(Frame::Array { index }) => *index += 1,
                Some(Frame::Object { expects_key, .. }) => *expects_key = true,
                None => {}
            },
            _ => {}
        }
    }
    found
}

enum Frame {
    Object {
        key: Option<String>,
        expects_key: bool,
    },
    Array {
        index: usize,
    },
}

/// An object begins at `line`: where it is says whether it is a call or a call of a service.
fn note(stack: &[Frame], line: u32, found: &mut Vec<(u32, Vec<u32>)>) {
    fn key(frame: &Frame) -> Option<&str> {
        match frame {
            Frame::Object { key, .. } => key.as_deref(),
            Frame::Array { .. } => None,
        }
    }
    fn index(frame: &Frame) -> Option<usize> {
        match frame {
            Frame::Array { index } => Some(*index),
            Frame::Object { .. } => None,
        }
    }
    match stack {
        [top, calls] if key(top) == Some("calls") => {
            if let Some(entry) = index(calls) {
                if found.len() <= entry {
                    found.resize(entry + 1, (0, Vec::new()));
                }
                found[entry].0 = line;
            }
        }
        [top, calls, call, host] if key(top) == Some("calls") && key(call) == Some("host") => {
            if let (Some(entry), Some(service)) = (index(calls), index(host))
                && let Some((_, hosts)) = found.get_mut(entry)
            {
                if hosts.len() <= service {
                    hosts.resize(service + 1, 0);
                }
                hosts[service] = line;
            }
        }
        _ => {}
    }
}

/// The rest of a string after its opening quote; its escapes are not decoded, only `\"` and `\\` matter here.
fn read_string(chars: &mut std::str::Chars<'_>, line: &mut u32) -> String {
    let mut string = String::new();
    while let Some(char) = chars.next() {
        match char {
            '"' => break,
            '\\' => {
                if let Some(escaped) = chars.next() {
                    string.push(escaped);
                }
            }
            '\n' => {
                *line += 1;
                string.push(char);
            }
            char => string.push(char),
        }
    }
    string
}

#[cfg(test)]
mod tests {
    use super::*;

    /// AG-11: the line of each call and of each call of a service, also in a file formatted otherwise.
    #[test]
    fn ag11_the_lines_of_the_calls_of_a_recording() {
        let text = "{\n  \"format\": \"x\",\n  \"calls\": [\n    {\n      \"call\": \"activate\",\n      \"host\": [],\n      \
                    \"answer\": {\"ok\":null}\n    },\n    {\n      \"call\": \"command-handler.run\",\n      \"args\": \
                    {\"command\":\"a \\\"}{\",\"args\":[]},\n      \"host\": [\n        {\"fn\":\"settings.get\",\"args\":{}},\n        \
                    {\"fn\":\"storage.get\",\"args\":{\"host\":[{}]}}\n      ],\n      \"answer\": {\"ok\":null}\n    }\n  ]\n}\n";
        assert_eq!(of_calls(text), vec![(4, Vec::new()), (9, vec![13, 14])]);
        let one_line = r#"{"calls":[{"call":"activate","host":[{"fn":"a"}]},{"call":"b"}]}"#;
        assert_eq!(of_calls(one_line), vec![(1, vec![1]), (1, Vec::new())]);
    }
}
