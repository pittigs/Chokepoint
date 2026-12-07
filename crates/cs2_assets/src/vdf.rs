//! Minimal KeyValues1 / VDF text parser (enough for Steam's `libraryfolders.vdf`).

#[derive(Debug, Clone, PartialEq)]
pub enum Vdf {
    Str(String),
    Obj(Vec<(String, Vdf)>),
}

impl Vdf {
    pub fn get(&self, key: &str) -> Option<&Vdf> {
        match self {
            Vdf::Obj(items) => items.iter().find(|(k, _)| k.eq_ignore_ascii_case(key)).map(|(_, v)| v),
            Vdf::Str(_) => None,
        }
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            Vdf::Str(s) => Some(s),
            Vdf::Obj(_) => None,
        }
    }

    pub fn entries(&self) -> &[(String, Vdf)] {
        match self {
            Vdf::Obj(items) => items,
            Vdf::Str(_) => &[],
        }
    }
}

/// Parses a VDF document into a root object. Returns `None` on malformed input.
pub fn parse(text: &str) -> Option<Vdf> {
    let tokens = tokenize(text)?;
    let mut pos = 0;
    let root = parse_object(&tokens, &mut pos, false)?;
    Some(root)
}

#[derive(Debug, PartialEq)]
enum Tok {
    Str(String),
    Open,
    Close,
}

fn tokenize(text: &str) -> Option<Vec<Tok>> {
    let mut out = Vec::new();
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '{' => out.push(Tok::Open),
            '}' => out.push(Tok::Close),
            '"' => {
                let mut s = String::new();
                loop {
                    match chars.next()? {
                        '"' => break,
                        '\\' => match chars.next()? {
                            'n' => s.push('\n'),
                            't' => s.push('\t'),
                            other => s.push(other),
                        },
                        ch => s.push(ch),
                    }
                }
                out.push(Tok::Str(s));
            }
            '/' if chars.peek() == Some(&'/') => {
                for ch in chars.by_ref() {
                    if ch == '\n' {
                        break;
                    }
                }
            }
            c if c.is_whitespace() => {}
            _ => {
                // unquoted token
                let mut s = String::from(c);
                while let Some(&ch) = chars.peek() {
                    if ch.is_whitespace() || ch == '{' || ch == '}' || ch == '"' {
                        break;
                    }
                    s.push(ch);
                    chars.next();
                }
                out.push(Tok::Str(s));
            }
        }
    }
    Some(out)
}

fn parse_object(tokens: &[Tok], pos: &mut usize, nested: bool) -> Option<Vdf> {
    let mut items = Vec::new();
    while *pos < tokens.len() {
        match &tokens[*pos] {
            Tok::Close if nested => {
                *pos += 1;
                return Some(Vdf::Obj(items));
            }
            Tok::Str(key) => {
                *pos += 1;
                let value = match tokens.get(*pos)? {
                    Tok::Str(v) => {
                        *pos += 1;
                        Vdf::Str(v.clone())
                    }
                    Tok::Open => {
                        *pos += 1;
                        parse_object(tokens, pos, true)?
                    }
                    Tok::Close => return None,
                };
                items.push((key.clone(), value));
            }
            _ => return None,
        }
    }
    if nested { None } else { Some(Vdf::Obj(items)) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_library_folders() {
        let text = r#"
"libraryfolders"
{
    "0"
    {
        "path"      "C:\\Program Files (x86)\\Steam"
        "apps" { "228980" "123" }
    }
    "1"
    {
        "path"      "D:\\SteamLibrary"
        "apps" { "730" "456" }
    }
}"#;
        let v = parse(text).unwrap();
        let lf = v.get("libraryfolders").unwrap();
        assert_eq!(lf.entries().len(), 2);
        let second = lf.get("1").unwrap();
        assert_eq!(second.get("path").and_then(Vdf::as_str), Some("D:\\SteamLibrary"));
        assert!(second.get("apps").unwrap().get("730").is_some());
    }

    #[test]
    fn malformed_returns_none() {
        assert!(parse("\"a\" { \"b\" \"c\"").is_none());
    }
}
