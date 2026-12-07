use crate::{Document, Header, Object, Value};

#[derive(Debug, thiserror::Error)]
#[error("kv3 parse error at line {line}, column {col}: {msg}")]
pub struct ParseError {
    pub line: usize,
    pub col: usize,
    pub msg: String,
}

/// Parses KV3 text (header comment + root value).
pub fn parse(text: &str) -> Result<Document, ParseError> {
    let mut p = Parser { src: text, pos: 0 };
    let header = p.header()?;
    let root = p.value()?;
    p.skip_ws();
    if p.pos < p.src.len() {
        return Err(p.err("trailing data after root value"));
    }
    Ok(Document { header, root })
}

struct Parser<'a> {
    src: &'a str,
    pos: usize,
}

impl<'a> Parser<'a> {
    fn err(&self, msg: impl Into<String>) -> ParseError {
        let before = &self.src[..self.pos];
        let line = before.matches('\n').count() + 1;
        let col = before.len() - before.rfind('\n').map_or(0, |i| i + 1) + 1;
        ParseError { line, col, msg: msg.into() }
    }

    fn rest(&self) -> &'a str {
        &self.src[self.pos..]
    }

    fn peek(&self) -> Option<char> {
        self.rest().chars().next()
    }

    fn eat(&mut self, s: &str) -> bool {
        if self.rest().starts_with(s) {
            self.pos += s.len();
            true
        } else {
            false
        }
    }

    fn expect(&mut self, s: &str) -> Result<(), ParseError> {
        if self.eat(s) { Ok(()) } else { Err(self.err(format!("expected `{s}`"))) }
    }

    fn skip_ws(&mut self) {
        loop {
            let trimmed = self.rest().trim_start();
            self.pos = self.src.len() - trimmed.len();
            if self.eat("//") {
                self.pos += self.rest().find('\n').unwrap_or(self.rest().len());
            } else if self.eat("/*") {
                self.pos += self.rest().find("*/").map_or(self.rest().len(), |i| i + 2);
            } else {
                break;
            }
        }
    }

    fn header(&mut self) -> Result<Header, ParseError> {
        self.skip_ws_only();
        self.expect("<!--")?;
        let end = self.rest().find("-->").ok_or_else(|| self.err("unterminated header"))?;
        let body = &self.rest()[..end];
        self.pos += end + 3;

        let mut header = Header::default();
        for part in body.split_whitespace() {
            // e.g. `encoding:text:version{GUID}`
            let mut it = part.splitn(3, ':');
            let (Some(kind), Some(name)) = (it.next(), it.next()) else { continue };
            let version = it
                .next()
                .and_then(|v| v.strip_prefix("version{"))
                .and_then(|v| v.strip_suffix('}'))
                .unwrap_or_default()
                .to_owned();
            match kind {
                "encoding" => {
                    header.encoding = name.into();
                    header.encoding_version = version;
                }
                "format" => {
                    header.format = name.into();
                    header.format_version = version;
                }
                _ => {}
            }
        }
        Ok(header)
    }

    fn skip_ws_only(&mut self) {
        let trimmed = self.rest().trim_start();
        self.pos = self.src.len() - trimmed.len();
    }

    fn value(&mut self) -> Result<Value, ParseError> {
        self.skip_ws();
        match self.peek() {
            Some('{') => self.object(),
            Some('[') => self.array(),
            Some('"') => Ok(Value::String(self.string()?)),
            Some('#') => self.binary(),
            Some(c) if c == '-' || c == '+' || c == '.' || c.is_ascii_digit() => self.number(),
            Some(c) if c.is_ascii_alphabetic() || c == '_' => {
                let word = self.identifier();
                match word {
                    "null" => Ok(Value::Null),
                    "true" => Ok(Value::Bool(true)),
                    "false" => Ok(Value::Bool(false)),
                    flag if self.eat(":") => Ok(Value::Flagged(flag.to_owned(), self.string()?)),
                    other => Err(self.err(format!("unexpected word `{other}`"))),
                }
            }
            _ => Err(self.err("expected a value")),
        }
    }

    fn identifier(&mut self) -> &'a str {
        let rest = self.rest();
        let len = rest
            .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_' || c == '.'))
            .unwrap_or(rest.len());
        self.pos += len;
        &rest[..len]
    }

    fn object(&mut self) -> Result<Value, ParseError> {
        self.expect("{")?;
        let mut obj = Object::new();
        loop {
            self.skip_ws();
            if self.eat("}") {
                return Ok(Value::Object(obj));
            }
            let key = if self.peek() == Some('"') {
                self.string()?
            } else {
                let k = self.identifier();
                if k.is_empty() {
                    return Err(self.err("expected a key"));
                }
                k.to_owned()
            };
            self.skip_ws();
            self.expect("=")?;
            let v = self.value()?;
            obj.0.push((key, v));
            self.skip_ws();
            self.eat(",");
        }
    }

    fn array(&mut self) -> Result<Value, ParseError> {
        self.expect("[")?;
        let mut items = Vec::new();
        loop {
            self.skip_ws();
            if self.eat("]") {
                return Ok(Value::Array(items));
            }
            items.push(self.value()?);
            self.skip_ws();
            if !self.eat(",") {
                self.skip_ws();
                self.expect("]")?;
                return Ok(Value::Array(items));
            }
        }
    }

    fn string(&mut self) -> Result<String, ParseError> {
        if self.eat("\"\"\"") {
            // Multi-line string: content between the newline after the opening
            // quotes and the newline before the closing quotes.
            self.eat("\r");
            self.eat("\n");
            let end = self.rest().find("\"\"\"").ok_or_else(|| self.err("unterminated \"\"\" string"))?;
            let raw = &self.rest()[..end];
            self.pos += end + 3;
            let raw = raw.strip_suffix('\n').unwrap_or(raw);
            let raw = raw.strip_suffix('\r').unwrap_or(raw);
            return Ok(raw.to_owned());
        }
        self.expect("\"")?;
        let mut s = String::new();
        let mut chars = self.rest().char_indices();
        while let Some((i, c)) = chars.next() {
            match c {
                '"' => {
                    self.pos += i + 1;
                    return Ok(s);
                }
                '\\' => match chars.next() {
                    Some((_, 'n')) => s.push('\n'),
                    Some((_, 't')) => s.push('\t'),
                    Some((_, 'r')) => s.push('\r'),
                    Some((_, other)) => s.push(other),
                    None => break,
                },
                c => s.push(c),
            }
        }
        Err(self.err("unterminated string"))
    }

    fn number(&mut self) -> Result<Value, ParseError> {
        let rest = self.rest();
        let len = rest
            .find(|c: char| !(c.is_ascii_digit() || matches!(c, '-' | '+' | '.' | 'e' | 'E')))
            .unwrap_or(rest.len());
        let text = &rest[..len];
        let value = if text.contains(['.', 'e', 'E']) {
            text.parse::<f64>().map(Value::Double).ok()
        } else {
            text.parse::<i64>()
                .map(Value::Int)
                .ok()
                // u64 values beyond i64 (rare, e.g. hashes) degrade to double.
                .or_else(|| text.parse::<u64>().ok().map(|u| Value::Double(u as f64)))
        };
        match value {
            Some(v) => {
                self.pos += len;
                Ok(v)
            }
            None => Err(self.err(format!("invalid number `{text}`"))),
        }
    }

    fn binary(&mut self) -> Result<Value, ParseError> {
        self.expect("#[")?;
        let end = self.rest().find(']').ok_or_else(|| self.err("unterminated binary blob"))?;
        let body = &self.rest()[..end];
        let bytes = body
            .split_whitespace()
            .map(|h| u8::from_str_radix(h, 16))
            .collect::<Result<Vec<_>, _>>()
            .map_err(|_| self.err("invalid hex byte in binary blob"))?;
        self.pos += end + 1;
        Ok(Value::Binary(bytes))
    }
}
