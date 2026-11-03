//! Minimal Valve binary-VDF reader/writer used to edit Steam's
//! `shortcuts.vdf` without an external crate.
//!
//! The format is a tree of type-tagged key/value pairs:
//!
//! | tag  | payload                                            |
//! | ---- | -------------------------------------------------- |
//! | 0x00 | object: key, then nested values, then 0x08         |
//! | 0x01 | string: key, UTF-8 bytes, then a NUL terminator    |
//! | 0x02 | int32 little-endian                                |
//! | 0x07 | uint64 little-endian                               |
//! | 0x08 | end of the enclosing object                        |
//!
//! Documents are parsed into a [`Value`] tree that preserves property order,
//! so fields this port does not know about survive a read/modify/write cycle.
//!
//! Strings are **raw, NUL-terminated bytes**: binary VDF has no escape
//! processing (unlike the text format). Steam itself stores Windows paths with
//! single backslashes and the reference `steam-shortcut-editor` writes values
//! such as `"C:\Program Files\Game\game.exe"` — quotes included — verbatim.
//! Escaping quotes here would corrupt those values when a shortcut is added or
//! removed, so this writer only rejects embedded NULs.

use crate::error::{AppError, AppResult};

pub const TYPE_OBJECT: u8 = 0x00;
pub const TYPE_STRING: u8 = 0x01;
pub const TYPE_INT32: u8 = 0x02;
pub const TYPE_UINT64: u8 = 0x07;
pub const TYPE_END: u8 = 0x08;

/// Guards against stack exhaustion on malformed/hostile input.
const MAX_DEPTH: usize = 64;

/// A binary-VDF value. Object entries keep their file order so unknown fields
/// round-trip byte-for-byte.
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Object(Vec<(String, Value)>),
    String(String),
    Int(i32),
    UInt64(u64),
}

impl Value {
    pub fn empty_object() -> Self {
        Value::Object(Vec::new())
    }

    pub fn get(&self, key: &str) -> Option<&Value> {
        match self {
            Value::Object(entries) => entries
                .iter()
                .find(|(entry_key, _)| entry_key == key)
                .map(|(_, value)| value),
            _ => None,
        }
    }

    pub fn get_mut(&mut self, key: &str) -> Option<&mut Value> {
        match self {
            Value::Object(entries) => entries
                .iter_mut()
                .find(|(entry_key, _)| entry_key == key)
                .map(|(_, value)| value),
            _ => None,
        }
    }

    pub fn as_object(&self) -> Option<&Vec<(String, Value)>> {
        match self {
            Value::Object(entries) => Some(entries),
            _ => None,
        }
    }

    pub fn as_object_mut(&mut self) -> Option<&mut Vec<(String, Value)>> {
        match self {
            Value::Object(entries) => Some(entries),
            _ => None,
        }
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            Value::String(value) => Some(value),
            _ => None,
        }
    }

    pub fn as_i32(&self) -> Option<i32> {
        match self {
            Value::Int(value) => Some(*value),
            _ => None,
        }
    }

    /// Reads an integer the way Steam stores app ids: as a *signed* int32 whose
    /// bit pattern is really the `u32` app id (the high bit is always set).
    pub fn as_u32(&self) -> Option<u32> {
        match self {
            Value::Int(value) => Some(*value as u32),
            Value::UInt64(value) => Some(*value as u32),
            _ => None,
        }
    }
}

fn parse_error(detail: impl Into<String>) -> AppError {
    AppError::unknown("Could not parse binary VDF data").with_detail(detail.into())
}

struct Reader<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self { data, pos: 0 }
    }

    fn read_u8(&mut self) -> AppResult<u8> {
        let byte = *self
            .data
            .get(self.pos)
            .ok_or_else(|| parse_error("unexpected end of data"))?;
        self.pos += 1;
        Ok(byte)
    }

    fn read_bytes(&mut self, len: usize) -> AppResult<&'a [u8]> {
        let end = self
            .pos
            .checked_add(len)
            .filter(|end| *end <= self.data.len())
            .ok_or_else(|| parse_error("unexpected end of data"))?;
        let bytes = &self.data[self.pos..end];
        self.pos = end;
        Ok(bytes)
    }

    fn read_i32(&mut self) -> AppResult<i32> {
        let bytes = self.read_bytes(4)?;
        let mut array = [0u8; 4];
        array.copy_from_slice(bytes);
        Ok(i32::from_le_bytes(array))
    }

    fn read_u64(&mut self) -> AppResult<u64> {
        let bytes = self.read_bytes(8)?;
        let mut array = [0u8; 8];
        array.copy_from_slice(bytes);
        Ok(u64::from_le_bytes(array))
    }

    /// Property names are plain NUL-terminated strings (never escaped).
    fn read_key(&mut self) -> AppResult<String> {
        let start = self.pos;
        while self.pos < self.data.len() && self.data[self.pos] != 0 {
            self.pos += 1;
        }
        if self.pos >= self.data.len() {
            return Err(parse_error("unterminated property name"));
        }
        let bytes = &self.data[start..self.pos];
        self.pos += 1;
        String::from_utf8(bytes.to_vec())
            .map_err(|_| parse_error("property name is not valid UTF-8"))
    }

    /// Reads a string value: raw bytes up to the NUL terminator, no unescaping.
    fn read_string(&mut self) -> AppResult<String> {
        let mut bytes = Vec::new();
        loop {
            let byte = self.read_u8()?;
            if byte == 0 {
                break;
            }
            bytes.push(byte);
        }
        String::from_utf8(bytes).map_err(|_| parse_error("string value is not valid UTF-8"))
    }

    fn read_object(&mut self, depth: usize) -> AppResult<Value> {
        if depth > MAX_DEPTH {
            return Err(parse_error("objects are nested too deeply"));
        }
        let mut entries = Vec::new();
        loop {
            let type_byte = self.read_u8()?;
            if type_byte == TYPE_END {
                break;
            }
            let key = self.read_key()?;
            let value = match type_byte {
                TYPE_OBJECT => self.read_object(depth + 1)?,
                TYPE_STRING => Value::String(self.read_string()?),
                TYPE_INT32 => Value::Int(self.read_i32()?),
                TYPE_UINT64 => Value::UInt64(self.read_u64()?),
                other => {
                    return Err(parse_error(format!(
                        "unsupported value type 0x{other:02x} for property {key:?}"
                    )))
                }
            };
            entries.push((key, value));
        }
        Ok(Value::Object(entries))
    }
}

/// Parses a complete binary-VDF document (an unnamed top-level object).
pub fn parse(data: &[u8]) -> AppResult<Value> {
    if data.is_empty() {
        return Err(parse_error("empty buffer"));
    }
    let mut reader = Reader::new(data);
    let root = reader.read_object(0)?;
    // Steam's files end exactly at the root object's 0x08; tolerate trailing
    // padding instead of failing on otherwise-readable data.
    Ok(root)
}

fn write_error(detail: impl Into<String>) -> AppError {
    AppError::unknown("Could not encode binary VDF data").with_detail(detail.into())
}

fn write_cstring(value: &str, out: &mut Vec<u8>) -> AppResult<()> {
    if value.as_bytes().contains(&0) {
        return Err(write_error(
            "strings containing NUL bytes are not supported",
        ));
    }
    out.extend_from_slice(value.as_bytes());
    out.push(0);
    Ok(())
}

/// Writes string *values* as raw, NUL-terminated bytes (binary VDF has no
/// escaping — see the module docs).
fn write_string(value: &str, out: &mut Vec<u8>) -> AppResult<()> {
    if value.as_bytes().contains(&0) {
        return Err(write_error(
            "strings containing NUL bytes are not supported",
        ));
    }
    out.extend_from_slice(value.as_bytes());
    out.push(0);
    Ok(())
}

fn write_object(entries: &[(String, Value)], out: &mut Vec<u8>, depth: usize) -> AppResult<()> {
    if depth > MAX_DEPTH {
        return Err(write_error("objects are nested too deeply"));
    }
    for (key, value) in entries {
        match value {
            Value::Object(child_entries) => {
                out.push(TYPE_OBJECT);
                write_cstring(key, out)?;
                write_object(child_entries, out, depth + 1)?;
            }
            Value::String(value) => {
                out.push(TYPE_STRING);
                write_cstring(key, out)?;
                write_string(value, out)?;
            }
            Value::Int(value) => {
                out.push(TYPE_INT32);
                write_cstring(key, out)?;
                out.extend_from_slice(&value.to_le_bytes());
            }
            Value::UInt64(value) => {
                out.push(TYPE_UINT64);
                write_cstring(key, out)?;
                out.extend_from_slice(&value.to_le_bytes());
            }
        }
    }
    out.push(TYPE_END);
    Ok(())
}

/// Serialises a [`Value`] tree back into binary-VDF bytes.
pub fn write(value: &Value) -> AppResult<Vec<u8>> {
    let Value::Object(entries) = value else {
        return Err(write_error("the top-level value must be an object"));
    };
    let mut out = Vec::new();
    write_object(entries, &mut out, 0)?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Builds a small `shortcuts.vdf`-shaped buffer by hand.
    fn sample_buffer() -> Vec<u8> {
        let mut bytes = Vec::new();
        // Top-level object: { shortcuts: { "0": { appid, AppName, exe, tags } } }
        bytes.push(TYPE_OBJECT);
        bytes.extend_from_slice(b"shortcuts\0");
        bytes.push(TYPE_OBJECT);
        bytes.extend_from_slice(b"0\0");
        bytes.push(TYPE_INT32);
        bytes.extend_from_slice(b"appid\0");
        // 0xAF2F8268 as stored by Steam: a signed int32 bit pattern.
        bytes.extend_from_slice(&(-1_355_840_920i32).to_le_bytes());
        bytes.push(TYPE_STRING);
        bytes.extend_from_slice(b"AppName\0");
        bytes.extend_from_slice(b"My Game\0");
        bytes.push(TYPE_STRING);
        bytes.extend_from_slice(b"exe\0");
        bytes.extend_from_slice(b"C:\\Games\\My Game\\game.exe\0");
        bytes.push(TYPE_OBJECT);
        bytes.extend_from_slice(b"tags\0");
        bytes.push(TYPE_END); // end tags
        bytes.push(TYPE_END); // end shortcut "0"
        bytes.push(TYPE_END); // end shortcuts
        bytes.push(TYPE_END); // end root
        bytes
    }

    #[test]
    fn parses_a_shortcut_document() {
        let value = parse(&sample_buffer()).expect("parse");
        let shortcuts = value
            .get("shortcuts")
            .and_then(Value::as_object)
            .expect("shortcuts object");
        assert_eq!(shortcuts.len(), 1);
        let (index, shortcut) = &shortcuts[0];
        assert_eq!(index, "0");
        assert_eq!(
            shortcut.get("appid").and_then(Value::as_u32),
            Some(0xAF2F_8268)
        );
        assert_eq!(
            shortcut.get("AppName").and_then(Value::as_str),
            Some("My Game")
        );
        assert_eq!(
            shortcut.get("exe").and_then(Value::as_str),
            Some("C:\\Games\\My Game\\game.exe")
        );
        assert_eq!(
            shortcut
                .get("tags")
                .and_then(Value::as_object)
                .map(|tags| tags.len()),
            Some(0)
        );
    }

    #[test]
    fn round_trips_a_shortcut_document_byte_for_byte() {
        let original = sample_buffer();
        let parsed = parse(&original).expect("parse");
        let written = write(&parsed).expect("write");
        assert_eq!(written, original);
    }

    #[test]
    fn preserves_raw_quotes_and_backslashes() {
        // Steam/steam-shortcut-editor store paths (quoted when they contain
        // spaces) and backslashes verbatim; binary VDF has no escaping. A
        // read/modify/write cycle must not introduce backslashes before quotes.
        let mut original = Vec::new();
        original.push(TYPE_OBJECT);
        original.extend_from_slice(b"shortcuts\0");
        original.push(TYPE_OBJECT);
        original.extend_from_slice(b"0\0");
        original.push(TYPE_STRING);
        original.extend_from_slice(b"AppName\0");
        original.extend_from_slice(b"My \"Quoted\" Game\0");
        original.push(TYPE_STRING);
        original.extend_from_slice(b"exe\0");
        original.extend_from_slice(b"\"C:\\Program Files\\Game\\game.exe\"\0");
        original.push(TYPE_END); // shortcut
        original.push(TYPE_END); // shortcuts
        original.push(TYPE_END); // root

        let parsed = parse(&original).expect("parse");
        let shortcut = parsed
            .get("shortcuts")
            .and_then(Value::as_object)
            .and_then(|shortcuts| shortcuts[0].1.get("exe"))
            .and_then(Value::as_str);
        assert_eq!(shortcut, Some("\"C:\\Program Files\\Game\\game.exe\""));
        let written = write(&parsed).expect("write");
        assert_eq!(written, original);
        assert!(
            !written.windows(2).any(|pair| pair == b"\\\""),
            "quotes must stay raw"
        );
    }

    #[test]
    fn supports_uint64_values() {
        let mut original = Vec::new();
        original.push(TYPE_UINT64);
        original.extend_from_slice(b"counter\0");
        original.extend_from_slice(&0x1122_3344_5566_7788u64.to_le_bytes());
        original.push(TYPE_END);

        let parsed = parse(&original).expect("parse");
        assert!(matches!(
            parsed.get("counter"),
            Some(Value::UInt64(value)) if *value == 0x1122_3344_5566_7788
        ));
        assert_eq!(write(&parsed).expect("write"), original);
    }

    #[test]
    fn preserves_unknown_properties() {
        let mut original = Vec::new();
        original.push(TYPE_OBJECT);
        original.extend_from_slice(b"shortcuts\0");
        original.push(TYPE_OBJECT);
        original.extend_from_slice(b"0\0");
        original.push(TYPE_STRING);
        original.extend_from_slice(b"SomethingNew\0");
        original.extend_from_slice(b"kept\0");
        original.push(TYPE_INT32);
        original.extend_from_slice(b"AlsoNew\0");
        original.extend_from_slice(&7i32.to_le_bytes());
        original.push(TYPE_END);
        original.push(TYPE_END);
        original.push(TYPE_END);

        let parsed = parse(&original).expect("parse");
        let mut mutable = parsed.clone();
        let shortcuts = mutable
            .get_mut("shortcuts")
            .and_then(Value::as_object_mut)
            .expect("shortcuts");
        shortcuts.push(("1".to_owned(), Value::empty_object()));
        let reencoded = write(&mutable).expect("write");
        let reparsed = parse(&reencoded).expect("parse");
        assert_eq!(
            reparsed
                .get("shortcuts")
                .and_then(Value::as_object)
                .and_then(|shortcuts| shortcuts[0].1.get("SomethingNew"))
                .and_then(Value::as_str),
            Some("kept")
        );
        assert_eq!(
            reparsed
                .get("shortcuts")
                .and_then(Value::as_object)
                .map(|shortcuts| shortcuts.len()),
            Some(2)
        );
    }

    #[test]
    fn rejects_unknown_value_types() {
        let mut bytes = Vec::new();
        bytes.push(TYPE_OBJECT);
        bytes.extend_from_slice(b"x\0");
        bytes.push(0x05); // wide string, unsupported here
        bytes.extend_from_slice(b"y\0");
        bytes.extend_from_slice(b"nope\0");
        bytes.push(TYPE_END);
        let error = parse(&bytes).expect_err("must reject");
        assert_eq!(error.code(), crate::error::ErrorCode::Unknown);
    }

    #[test]
    fn rejects_truncated_input() {
        let bytes = sample_buffer();
        let error = parse(&bytes[..bytes.len() - 3]).expect_err("must reject");
        assert_eq!(error.code(), crate::error::ErrorCode::Unknown);
        assert!(parse(&[]).is_err());
    }

    #[test]
    fn rejects_non_object_documents_when_writing() {
        assert!(write(&Value::String("nope".to_owned())).is_err());
    }
}
