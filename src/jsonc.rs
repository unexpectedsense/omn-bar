//! JSONC: JSON with `//` and `/* */` comments and trailing commas.
//!
//! The configuration files are meant to be edited by hand, so they accept the same extensions a
//! JSONC editor does: comments, and the comma a list or object may leave before its closing
//! bracket. [`normalize`] turns either file into the plain JSON `serde_json` reads, keeping every
//! newline in place so an error still points at the line the user wrote.

/// `text` as plain JSON: comments and trailing commas removed.
pub fn normalize(text: &str) -> String {
    strip_trailing_commas(&strip_comments(text))
}

/// `text` without its `//` and `/* */` comments. Both are only comments outside strings, and a
/// newline is kept in place of a removed one so line numbers still mean something. An
/// unterminated block comment is left in the text, so `serde_json` reports it instead of silently
/// dropping every key after it.
fn strip_comments(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.char_indices().peekable();
    let mut in_string = false;
    while let Some((index, c)) = chars.next() {
        if in_string {
            out.push(c);
            match c {
                '\\' => {
                    if let Some((_, escaped)) = chars.next() {
                        out.push(escaped);
                    }
                }
                '"' => in_string = false,
                _ => {}
            }
            continue;
        }
        match c {
            '"' => {
                in_string = true;
                out.push(c);
            }
            '/' if chars.peek().is_some_and(|(_, c)| *c == '/') => {
                chars.next();
                while let Some((_, c)) = chars.peek() {
                    if *c == '\n' {
                        break;
                    }
                    chars.next();
                }
            }
            '/' if chars.peek().is_some_and(|(_, c)| *c == '*') => {
                chars.next();
                let mut body = String::new();
                let mut closed = false;
                while let Some((_, c)) = chars.next() {
                    if c == '*' && chars.peek().is_some_and(|(_, next)| *next == '/') {
                        chars.next();
                        closed = true;
                        break;
                    }
                    body.push(c);
                }
                if closed {
                    out.extend(body.chars().filter(|c| *c == '\n'));
                } else {
                    out.push_str(&text[index..]);
                }
            }
            _ => out.push(c),
        }
    }
    out
}

/// `text` without the comma that may sit before a closing `]` or `}`, which JSONC allows and JSON
/// does not. Only commas outside strings count.
fn strip_trailing_commas(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut in_string = false;
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if in_string {
            out.push(c);
            match c {
                '\\' if i + 1 < chars.len() => {
                    out.push(chars[i + 1]);
                    i += 2;
                    continue;
                }
                '"' => in_string = false,
                _ => {}
            }
            i += 1;
            continue;
        }
        if c == '"' {
            in_string = true;
            out.push(c);
            i += 1;
            continue;
        }
        if c == ',' {
            let mut j = i + 1;
            while j < chars.len() && chars[j].is_whitespace() {
                j += 1;
            }
            if matches!(chars.get(j).copied(), Some(']') | Some('}')) {
                i += 1;
                continue;
            }
        }
        out.push(c);
        i += 1;
    }
    out
}

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::*;

    #[test]
    fn line_and_block_comments_are_removed() {
        let text = "{\n  // a line comment\n  \"a\": 1, /* one\n  block */\n  \"b\": 2\n}";
        let value: Value = serde_json::from_str(&normalize(text)).expect("valid JSON");
        assert_eq!(value["a"], 1);
        assert_eq!(value["b"], 2);
    }

    #[test]
    fn comment_markers_inside_strings_stay() {
        let text = r##"{"url": "https://example.com/a/*b*/", "note": "// not a comment"}"##;
        let value: Value = serde_json::from_str(&normalize(text)).expect("valid JSON");
        assert_eq!(value["url"], "https://example.com/a/*b*/");
        assert_eq!(value["note"], "// not a comment");
    }

    #[test]
    fn trailing_commas_are_removed() {
        let text = r##"{"a": [1, 2,], "b": {"c": 3,},}"##;
        let value: Value = serde_json::from_str(&normalize(text)).expect("valid JSON");
        assert_eq!(value["a"][1], 2);
        assert_eq!(value["b"]["c"], 3);
    }

    #[test]
    fn non_ascii_text_survives() {
        let text = "{\"name\": \"café ☕\", // añadido a mano\n /* nota */ \"x\": 1}";
        let value: Value = serde_json::from_str(&normalize(text)).expect("valid JSON");
        assert_eq!(value["name"], "café ☕");
        assert_eq!(value["x"], 1);
    }

    #[test]
    fn removed_comments_keep_the_line_count() {
        let text = "{\n// one\n\"a\": 1, /* two\nthree */\n\"b\": 2\n}";
        assert_eq!(normalize(text).lines().count(), text.lines().count());
    }

    #[test]
    fn an_unterminated_block_comment_is_still_an_error() {
        assert!(serde_json::from_str::<Value>(&normalize("{\"a\": 1 /* oops")).is_err());
    }
}
