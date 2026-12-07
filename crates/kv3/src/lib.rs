//! KeyValues3 (KV3) text format — the format Source 2 tools use for `.vmap`,
//! `.vmat`, `.vmdl` and friends.
//!
//! ```text
//! <!-- kv3 encoding:text:version{...} format:generic:version{...} -->
//! {
//!     key = "value"
//!     list = [ 1, 2, 3 ]
//!     model = resource:"models/props/crate.vmdl"
//! }
//! ```
//!
//! Objects keep insertion order, which matters for diffing against files saved by Hammer.

mod parse;
mod write;

pub use parse::{parse, ParseError};
pub use write::write;

/// The standard KV3 text encoding GUID.
pub const ENCODING_TEXT: &str = "e21c7f3c-8a33-41c5-9977-a76d3a32aa0d";
/// The "generic" format GUID used by most tool files.
pub const FORMAT_GENERIC: &str = "7412167c-06e9-4698-aff2-e63eb59037e7";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Header {
    pub encoding: String,
    pub encoding_version: String,
    pub format: String,
    pub format_version: String,
}

impl Default for Header {
    fn default() -> Self {
        Self {
            encoding: "text".into(),
            encoding_version: ENCODING_TEXT.into(),
            format: "generic".into(),
            format_version: FORMAT_GENERIC.into(),
        }
    }
}

impl Header {
    pub fn to_line(&self) -> String {
        format!(
            "<!-- kv3 encoding:{}:version{{{}}} format:{}:version{{{}}} -->",
            self.encoding, self.encoding_version, self.format, self.format_version
        )
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Null,
    Bool(bool),
    Int(i64),
    Double(f64),
    String(String),
    /// `resource:"path"` and similar flagged strings (`soundevent:`, `panorama:` ...).
    Flagged(String, String),
    Binary(Vec<u8>),
    Array(Vec<Value>),
    Object(Object),
}

/// An ordered list of key/value pairs.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Object(pub Vec<(String, Value)>);

impl Object {
    pub fn new() -> Self {
        Self::default()
    }

    /// Builder-style insert; keeps order. Replaces an existing key in place.
    pub fn with(mut self, key: impl Into<String>, value: impl Into<Value>) -> Self {
        self.insert(key, value);
        self
    }

    pub fn insert(&mut self, key: impl Into<String>, value: impl Into<Value>) {
        let key = key.into();
        let value = value.into();
        match self.0.iter_mut().find(|(k, _)| *k == key) {
            Some(slot) => slot.1 = value,
            None => self.0.push((key, value)),
        }
    }

    pub fn get(&self, key: &str) -> Option<&Value> {
        self.0.iter().find(|(k, _)| k == key).map(|(_, v)| v)
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl Value {
    pub fn resource(path: impl Into<String>) -> Self {
        Value::Flagged("resource".into(), path.into())
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            Value::String(s) | Value::Flagged(_, s) => Some(s),
            _ => None,
        }
    }

    pub fn as_object(&self) -> Option<&Object> {
        match self {
            Value::Object(o) => Some(o),
            _ => None,
        }
    }

    pub fn as_array(&self) -> Option<&[Value]> {
        match self {
            Value::Array(a) => Some(a),
            _ => None,
        }
    }

    /// Follows a `/`-separated path of object keys and array indices.
    pub fn pointer(&self, path: &str) -> Option<&Value> {
        path.split('/').filter(|s| !s.is_empty()).try_fold(self, |v, seg| match v {
            Value::Object(o) => o.get(seg),
            Value::Array(a) => seg.parse::<usize>().ok().and_then(|i| a.get(i)),
            _ => None,
        })
    }
}

macro_rules! from_impl {
    ($t:ty, $v:ident, $conv:expr) => {
        impl From<$t> for Value {
            fn from($v: $t) -> Self {
                $conv
            }
        }
    };
}
from_impl!(bool, v, Value::Bool(v));
from_impl!(i32, v, Value::Int(v as i64));
from_impl!(i64, v, Value::Int(v));
from_impl!(u32, v, Value::Int(v as i64));
from_impl!(usize, v, Value::Int(v as i64));
from_impl!(f32, v, Value::Double(v as f64));
from_impl!(f64, v, Value::Double(v));
from_impl!(&str, v, Value::String(v.to_owned()));
from_impl!(String, v, Value::String(v));
from_impl!(Object, v, Value::Object(v));
from_impl!(Vec<Value>, v, Value::Array(v));

/// A parsed or to-be-written KV3 document.
#[derive(Debug, Clone, PartialEq)]
pub struct Document {
    pub header: Header,
    pub root: Value,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Document {
        let root = Object::new()
            .with("name", "de_test")
            .with("enabled", true)
            .with("count", 3)
            .with("scale", 1.5)
            .with("neg", -0.25f64)
            .with("model", Value::resource("models/props/crate.vmdl"))
            .with("escaped", "quote \" backslash \\ tab\t")
            .with("multiline", "line one\nline two")
            .with("nothing", Value::Null)
            .with("blob", Value::Binary(vec![0x00, 0xAB, 0xFF]))
            .with("empty_list", Value::Array(vec![]))
            .with("empty_obj", Object::new())
            .with(
                "children",
                vec![
                    Value::Object(Object::new().with("_class", "CMapEntity").with("id", 7)),
                    Value::Array(vec![1.into(), 2.into()]),
                ],
            )
            .with("key with spaces", 1);
        Document { header: Header::default(), root: Value::Object(root) }
    }

    #[test]
    fn roundtrip() {
        let doc = sample();
        let text = write(&doc);
        let back = parse(&text).unwrap_or_else(|e| panic!("{e}\n---\n{text}"));
        assert_eq!(back, doc, "\n{text}");
    }

    #[test]
    fn pointer_lookup() {
        let doc = sample();
        assert_eq!(doc.root.pointer("children/0/_class").and_then(Value::as_str), Some("CMapEntity"));
        assert_eq!(doc.root.pointer("children/1/1"), Some(&Value::Int(2)));
        assert_eq!(doc.root.pointer("missing/x"), None);
    }

    #[test]
    fn header_line() {
        let text = write(&sample());
        assert!(text.starts_with(
            "<!-- kv3 encoding:text:version{e21c7f3c-8a33-41c5-9977-a76d3a32aa0d} format:generic:version{7412167c-06e9-4698-aff2-e63eb59037e7} -->\n"
        ));
    }

    #[test]
    fn parses_hand_written_text_with_comments() {
        let text = r#"<!-- kv3 encoding:text:version{e21c7f3c-8a33-41c5-9977-a76d3a32aa0d} format:vmap:version{00000000-0000-0000-0000-000000000000} -->
{
    // line comment
    a = 1 /* block */ b = 2.0
    c = [ "x", "y", ]
    d = """
multi
line
"""
    e = soundevent:"Weapon.Fire"
    f = #[ 01 02 FF ]
}"#;
        let doc = parse(text).unwrap();
        assert_eq!(doc.header.format, "vmap");
        let o = doc.root.as_object().unwrap();
        assert_eq!(o.get("a"), Some(&Value::Int(1)));
        assert_eq!(o.get("b"), Some(&Value::Double(2.0)));
        assert_eq!(o.get("c").unwrap().as_array().unwrap().len(), 2);
        assert_eq!(o.get("d").and_then(Value::as_str), Some("multi\nline"));
        assert_eq!(o.get("e"), Some(&Value::Flagged("soundevent".into(), "Weapon.Fire".into())));
        assert_eq!(o.get("f"), Some(&Value::Binary(vec![1, 2, 255])));
    }
}
