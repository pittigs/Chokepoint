use std::fmt::Write;

use crate::{Document, Value};

/// Serializes a document as KV3 text, tab-indented like Valve's tools.
pub fn write(doc: &Document) -> String {
    let mut out = doc.header.to_line();
    out.push('\n');
    write_value(&mut out, &doc.root, 0);
    out.push('\n');
    out
}

fn indent(out: &mut String, depth: usize) {
    for _ in 0..depth {
        out.push('\t');
    }
}

fn is_identifier(key: &str) -> bool {
    let mut chars = key.chars();
    matches!(chars.next(), Some(c) if c.is_ascii_alphabetic() || c == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '.')
}

fn write_string(out: &mut String, s: &str) {
    if s.contains('\n') && !s.contains("\"\"\"") {
        out.push_str("\"\"\"\n");
        out.push_str(s);
        out.push_str("\n\"\"\"");
        return;
    }
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            c => out.push(c),
        }
    }
    out.push('"');
}

fn write_double(out: &mut String, d: f64) {
    if d.is_finite() && d.fract() == 0.0 && d.abs() < 1e15 {
        let _ = write!(out, "{d:.1}");
    } else {
        let _ = write!(out, "{d}");
    }
}

fn is_scalar(v: &Value) -> bool {
    !matches!(v, Value::Array(_) | Value::Object(_) | Value::Binary(_))
}

fn write_value(out: &mut String, v: &Value, depth: usize) {
    match v {
        Value::Null => out.push_str("null"),
        Value::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        Value::Int(i) => {
            let _ = write!(out, "{i}");
        }
        Value::Double(d) => write_double(out, *d),
        Value::String(s) => write_string(out, s),
        Value::Flagged(flag, s) => {
            out.push_str(flag);
            out.push(':');
            write_string(out, s);
        }
        Value::Binary(bytes) => {
            out.push_str("#[");
            for b in bytes {
                let _ = write!(out, " {b:02X}");
            }
            out.push_str(" ]");
        }
        Value::Array(items) if items.is_empty() => out.push_str("[  ]"),
        // Short scalar arrays (vectors, colors) stay on one line, like Hammer writes them.
        Value::Array(items) if items.len() <= 16 && items.iter().all(is_scalar) => {
            out.push_str("[ ");
            for (i, item) in items.iter().enumerate() {
                if i > 0 {
                    out.push_str(", ");
                }
                write_value(out, item, depth);
            }
            out.push_str(" ]");
        }
        Value::Array(items) => {
            out.push('\n');
            indent(out, depth);
            out.push_str("[\n");
            for item in items {
                indent(out, depth + 1);
                write_value(out, item, depth + 1);
                out.push_str(",\n");
            }
            indent(out, depth);
            out.push(']');
        }
        Value::Object(obj) => {
            if depth > 0 {
                out.push('\n');
                indent(out, depth);
            }
            out.push_str("{\n");
            for (k, val) in &obj.0 {
                indent(out, depth + 1);
                if is_identifier(k) {
                    out.push_str(k);
                } else {
                    write_string(out, k);
                }
                out.push_str(" = ");
                write_value(out, val, depth + 1);
                out.push('\n');
            }
            indent(out, depth);
            out.push('}');
        }
    }
}
