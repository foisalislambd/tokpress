//! Compressor for JSON and JSON Lines.
//!
//! This is lossless: we validate the document and then remove insignificant
//! whitespace outside strings. Raw whitespace inside string values is kept,
//! and anything that does not validate as JSON is left alone (the caller then
//! passes the original text through).

const MAX_DEPTH: usize = 256;

/// Whether `text` is a JSON document or JSON Lines stream.
pub fn looks_like(text: &str) -> bool {
    let trimmed = text.trim();
    if !trimmed.is_empty() && is_valid_json(trimmed) {
        return true;
    }
    let mut any = false;
    for line in text.lines() {
        let t = line.trim();
        if t.is_empty() {
            continue;
        }
        if !(t.starts_with('{') || t.starts_with('[')) || !is_valid_json(t) {
            return false;
        }
        any = true;
    }
    any
}

/// Minify JSON. Returns `None` if no valid JSON can be found, so callers can
/// pass the original through unchanged.
pub fn compress(input: &str) -> Option<String> {
    let trimmed = input.trim();
    if is_valid_json(trimmed) {
        return Some(minify(trimmed));
    }
    compress_lines(input)
}

fn compress_lines(input: &str) -> Option<String> {
    let mut out: Vec<String> = Vec::new();
    let mut any = false;
    let mut changed = false;
    for line in input.split('\n') {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            out.push(String::new());
            continue;
        }
        if is_valid_json(trimmed) {
            any = true;
            let compact = minify(trimmed);
            if compact != trimmed {
                changed = true;
            }
            out.push(compact);
        } else {
            out.push(line.to_string());
        }
    }
    if any && changed {
        Some(out.join("\n"))
    } else {
        None
    }
}

fn minify(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut in_string = false;
    let mut escaped = false;
    for ch in text.chars() {
        if in_string {
            out.push(ch);
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_string = false;
            }
        } else {
            match ch {
                '"' => {
                    in_string = true;
                    out.push(ch);
                }
                ' ' | '\t' | '\r' | '\n' => {}
                _ => out.push(ch),
            }
        }
    }
    out
}

fn is_valid_json(text: &str) -> bool {
    let mut parser = Parser::new(text);
    if !parser.value(0) {
        return false;
    }
    parser.skip_ws();
    parser.pos == parser.bytes.len()
}

struct Parser<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> Parser<'a> {
    fn new(text: &'a str) -> Self {
        Self {
            bytes: text.as_bytes(),
            pos: 0,
        }
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    fn skip_ws(&mut self) {
        while matches!(self.peek(), Some(b' ' | b'\t' | b'\r' | b'\n')) {
            self.pos += 1;
        }
    }

    fn value(&mut self, depth: usize) -> bool {
        if depth > MAX_DEPTH {
            return false;
        }
        self.skip_ws();
        match self.peek() {
            Some(b'{') => self.object(depth),
            Some(b'[') => self.array(depth),
            Some(b'"') => self.string(),
            Some(b't') => self.literal(b"true"),
            Some(b'f') => self.literal(b"false"),
            Some(b'n') => self.literal(b"null"),
            Some(b'-' | b'0'..=b'9') => self.number(),
            _ => false,
        }
    }

    fn object(&mut self, depth: usize) -> bool {
        self.pos += 1; // '{'
        self.skip_ws();
        if self.peek() == Some(b'}') {
            self.pos += 1;
            return true;
        }
        loop {
            self.skip_ws();
            if !self.string() {
                return false;
            }
            self.skip_ws();
            if self.peek() != Some(b':') {
                return false;
            }
            self.pos += 1;
            if !self.value(depth + 1) {
                return false;
            }
            self.skip_ws();
            match self.peek() {
                Some(b',') => self.pos += 1,
                Some(b'}') => {
                    self.pos += 1;
                    return true;
                }
                _ => return false,
            }
        }
    }

    fn array(&mut self, depth: usize) -> bool {
        self.pos += 1; // '['
        self.skip_ws();
        if self.peek() == Some(b']') {
            self.pos += 1;
            return true;
        }
        loop {
            if !self.value(depth + 1) {
                return false;
            }
            self.skip_ws();
            match self.peek() {
                Some(b',') => self.pos += 1,
                Some(b']') => {
                    self.pos += 1;
                    return true;
                }
                _ => return false,
            }
        }
    }

    fn string(&mut self) -> bool {
        if self.peek() != Some(b'"') {
            return false;
        }
        self.pos += 1;
        while let Some(byte) = self.peek() {
            match byte {
                b'"' => {
                    self.pos += 1;
                    return true;
                }
                b'\\' => {
                    self.pos += 1;
                    let Some(escape) = self.peek() else {
                        return false;
                    };
                    match escape {
                        b'"' | b'\\' | b'/' | b'b' | b'f' | b'n' | b'r' | b't' => self.pos += 1,
                        b'u' => {
                            self.pos += 1;
                            for _ in 0..4 {
                                match self.peek() {
                                    Some(h) if h.is_ascii_hexdigit() => self.pos += 1,
                                    _ => return false,
                                }
                            }
                        }
                        _ => return false,
                    }
                }
                0x00..=0x1f => return false,
                _ => self.pos += 1,
            }
        }
        false
    }

    fn number(&mut self) -> bool {
        if self.peek() == Some(b'-') {
            self.pos += 1;
        }
        match self.peek() {
            Some(b'0') => {
                self.pos += 1;
                if matches!(self.peek(), Some(b'0'..=b'9')) {
                    return false;
                }
            }
            Some(b'1'..=b'9') => {
                while matches!(self.peek(), Some(b'0'..=b'9')) {
                    self.pos += 1;
                }
            }
            _ => return false,
        }
        if self.peek() == Some(b'.') {
            self.pos += 1;
            let start = self.pos;
            while matches!(self.peek(), Some(b'0'..=b'9')) {
                self.pos += 1;
            }
            if self.pos == start {
                return false;
            }
        }
        if matches!(self.peek(), Some(b'e' | b'E')) {
            self.pos += 1;
            if matches!(self.peek(), Some(b'+' | b'-')) {
                self.pos += 1;
            }
            let start = self.pos;
            while matches!(self.peek(), Some(b'0'..=b'9')) {
                self.pos += 1;
            }
            if self.pos == start {
                return false;
            }
        }
        true
    }

    fn literal(&mut self, literal: &[u8]) -> bool {
        if self.bytes[self.pos..].starts_with(literal) {
            self.pos += literal.len();
            true
        } else {
            false
        }
    }
}

/// Pretty-print a JSON document with two-space indentation.
///
/// Used by tests and future tooling; kept small on purpose.
#[cfg(test)]
fn pretty(text: &str) -> String {
    let mut out = String::new();
    let mut depth = 0usize;
    let mut in_string = false;
    let mut escaped = false;
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let ch = chars[i];
        if in_string {
            out.push(ch);
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_string = false;
            }
            i += 1;
            continue;
        }
        match ch {
            '"' => {
                in_string = true;
                out.push(ch);
            }
            '{' | '[' => {
                out.push(ch);
                depth += 1;
                out.push('\n');
                for _ in 0..depth {
                    out.push_str("  ");
                }
            }
            '}' | ']' => {
                depth = depth.saturating_sub(1);
                out.push('\n');
                for _ in 0..depth {
                    out.push_str("  ");
                }
                out.push(ch);
            }
            ',' => {
                out.push(ch);
                out.push('\n');
                for _ in 0..depth {
                    out.push_str("  ");
                }
            }
            ':' => out.push_str(": "),
            _ => out.push(ch),
        }
        i += 1;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_json_and_json_lines() {
        assert!(looks_like("{ \"a\": 1 }\n"));
        assert!(looks_like("[]"));
        assert!(looks_like("{\"a\":1}\n{\"b\":2}\n"));
        assert!(looks_like("true"));
        assert!(looks_like("\"a scalar JSON string\""));
        assert!(!looks_like("INFO {\"a\":1}\n"));
        assert!(!looks_like("{not json}"));
    }

    #[test]
    fn minifies_pretty_json_losslessly() {
        let input =
            "{\n  \"message\": \"bad request\",\n  \"code\": 400,\n  \"items\": [1, 2, 3]\n}\n";
        let out = compress(input).expect("valid JSON");
        assert_eq!(
            out,
            "{\"message\":\"bad request\",\"code\":400,\"items\":[1,2,3]}"
        );
    }

    #[test]
    fn keeps_whitespace_inside_strings() {
        let input = "{ \"s\": \"a  b\\n c\", \"t\": \"brace { } and comma ,\" }";
        let out = compress(input).expect("valid JSON");
        assert_eq!(out, "{\"s\":\"a  b\\n c\",\"t\":\"brace { } and comma ,\"}");
    }

    #[test]
    fn handles_escaped_quotes() {
        let input = "{ \"s\": \"he said \\\"hi\\\"\" }";
        let out = compress(input).expect("valid JSON");
        assert_eq!(out, "{\"s\":\"he said \\\"hi\\\"\"}");
    }

    #[test]
    fn rejects_invalid_documents() {
        assert!(compress("{\"a\": 1,}").is_none());
        assert!(compress("{\"a\": 01}").is_none());
        assert!(compress("{\"a\" 1}").is_none());
        assert!(compress("{\"a\": 1} trailing").is_none());
        assert!(compress("").is_none());
    }

    #[test]
    fn minifies_json_lines_individually() {
        let input = "{ \"a\": 1 }\n{ \"b\": 2 }\n";
        let out = compress(input).expect("valid JSON lines");
        assert_eq!(out, "{\"a\":1}\n{\"b\":2}\n");
    }

    #[test]
    fn round_trip_pretty_then_minify_is_stable() {
        let input = "{\"a\":[1,2,{\"b\":true}],\"c\":null,\"d\":\"x\"}";
        let p = pretty(input);
        let out = compress(&p).expect("valid pretty JSON");
        assert_eq!(out, input);
    }
}
