//! RFC 8259 JSON Value, Deterministic Insertion-Ordered Serializer, and Path Mutation Engine.
//!
//! Backed by audited `serde` + `serde_json` while preserving exact object key insertion order
//! (`Vec<(String, JsonValue)>`) for clean declarative manifest roundtrips and diffs.

use serde::de::{self, MapAccess, SeqAccess, Visitor};
use serde::ser::{SerializeMap, SerializeSeq};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::fmt;

#[derive(Clone, Debug, PartialEq)]
pub enum JsonValue {
    Null,
    Bool(bool),
    Number(f64),
    String(String),
    Array(Vec<JsonValue>),
    Object(Vec<(String, JsonValue)>),
}

#[derive(Clone, Debug, PartialEq)]
pub struct JsonError {
    pub message: String,
    pub position: usize,
}

impl fmt::Display for JsonError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "JSON parse error at byte {}: {}",
            self.position, self.message
        )
    }
}

impl std::error::Error for JsonError {}

impl Serialize for JsonValue {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        match self {
            JsonValue::Null => serializer.serialize_unit(),
            JsonValue::Bool(b) => serializer.serialize_bool(*b),
            JsonValue::Number(n) => {
                if !n.is_finite() {
                    serializer.serialize_unit()
                } else if n.fract() == 0.0 && *n >= (i64::MIN as f64) && *n < (i64::MAX as f64) {
                    serializer.serialize_i64(*n as i64)
                } else {
                    serializer.serialize_f64(*n)
                }
            }
            JsonValue::String(s) => serializer.serialize_str(s),
            JsonValue::Array(items) => {
                let mut seq = serializer.serialize_seq(Some(items.len()))?;
                for item in items {
                    seq.serialize_element(item)?;
                }
                seq.end()
            }
            JsonValue::Object(entries) => {
                let mut map = serializer.serialize_map(Some(entries.len()))?;
                for (k, v) in entries {
                    map.serialize_entry(k, v)?;
                }
                map.end()
            }
        }
    }
}

impl<'de> Deserialize<'de> for JsonValue {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        struct JsonValueVisitor;

        impl<'de> Visitor<'de> for JsonValueVisitor {
            type Value = JsonValue;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("any valid JSON value")
            }

            fn visit_unit<E>(self) -> Result<Self::Value, E> {
                Ok(JsonValue::Null)
            }

            fn visit_none<E>(self) -> Result<Self::Value, E> {
                Ok(JsonValue::Null)
            }

            fn visit_bool<E>(self, v: bool) -> Result<Self::Value, E> {
                Ok(JsonValue::Bool(v))
            }

            fn visit_i64<E>(self, v: i64) -> Result<Self::Value, E> {
                Ok(JsonValue::Number(v as f64))
            }

            fn visit_u64<E>(self, v: u64) -> Result<Self::Value, E> {
                Ok(JsonValue::Number(v as f64))
            }

            fn visit_f64<E>(self, v: f64) -> Result<Self::Value, E>
            where
                E: de::Error,
            {
                if !v.is_finite() {
                    return Err(E::custom("number literal overflows finite f64 range"));
                }
                Ok(JsonValue::Number(v))
            }

            fn visit_str<E>(self, v: &str) -> Result<Self::Value, E> {
                Ok(JsonValue::String(v.to_string()))
            }

            fn visit_string<E>(self, v: String) -> Result<Self::Value, E> {
                Ok(JsonValue::String(v))
            }

            fn visit_seq<A>(self, mut seq: A) -> Result<Self::Value, A::Error>
            where
                A: SeqAccess<'de>,
            {
                let mut items = Vec::with_capacity(seq.size_hint().unwrap_or(0));
                while let Some(elem) = seq.next_element()? {
                    items.push(elem);
                }
                Ok(JsonValue::Array(items))
            }

            fn visit_map<A>(self, mut map: A) -> Result<Self::Value, A::Error>
            where
                A: MapAccess<'de>,
            {
                let mut entries: Vec<(String, JsonValue)> =
                    Vec::with_capacity(map.size_hint().unwrap_or(0));
                while let Some((key, val)) = map.next_entry::<String, JsonValue>()? {
                    if let Some((_, existing)) = entries.iter_mut().find(|(k, _)| *k == key) {
                        *existing = val;
                    } else {
                        entries.push((key, val));
                    }
                }
                Ok(JsonValue::Object(entries))
            }
        }

        deserializer.deserialize_any(JsonValueVisitor)
    }
}

impl JsonValue {
    pub fn parse(input: &str) -> Result<JsonValue, JsonError> {
        serde_json::from_str(input).map_err(|e| JsonError {
            message: e.to_string(),
            position: e.column().saturating_sub(1),
        })
    }

    pub fn is_null(&self) -> bool {
        matches!(self, JsonValue::Null)
    }

    pub fn is_object(&self) -> bool {
        matches!(self, JsonValue::Object(_))
    }

    pub(crate) fn bool_at(&self, path: &[&str]) -> Option<bool> {
        self.get_path(path).and_then(Self::as_bool)
    }

    pub(crate) fn str_at(&self, path: &[&str]) -> Option<&str> {
        self.get_path(path).and_then(Self::as_str)
    }

    pub(crate) fn i64_at(&self, path: &[&str]) -> Option<i64> {
        self.get_path(path).and_then(Self::as_i64)
    }

    pub fn get_string_list(&self, path: &[&str]) -> Vec<String> {
        self.get_path(path)
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|x| x.as_str().map(|s| s.to_string()))
                    .collect()
            })
            .unwrap_or_default()
    }

    pub fn as_bool(&self) -> Option<bool> {
        match self {
            JsonValue::Bool(b) => Some(*b),
            _ => None,
        }
    }

    pub fn as_f64(&self) -> Option<f64> {
        match self {
            JsonValue::Number(n) => Some(*n),
            _ => None,
        }
    }

    pub fn as_i64(&self) -> Option<i64> {
        match self {
            JsonValue::Number(n)
                if n.is_finite()
                    && n.fract() == 0.0
                    && *n >= (i64::MIN as f64)
                    && *n < (i64::MAX as f64) =>
            {
                Some(*n as i64)
            }
            _ => None,
        }
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            JsonValue::String(s) => Some(s.as_str()),
            _ => None,
        }
    }

    pub fn as_array(&self) -> Option<&Vec<JsonValue>> {
        match self {
            JsonValue::Array(a) => Some(a),
            _ => None,
        }
    }

    pub fn as_array_mut(&mut self) -> Option<&mut Vec<JsonValue>> {
        match self {
            JsonValue::Array(a) => Some(a),
            _ => None,
        }
    }

    pub fn as_object(&self) -> Option<&Vec<(String, JsonValue)>> {
        match self {
            JsonValue::Object(o) => Some(o),
            _ => None,
        }
    }

    pub fn as_object_mut(&mut self) -> Option<&mut Vec<(String, JsonValue)>> {
        match self {
            JsonValue::Object(o) => Some(o),
            _ => None,
        }
    }

    pub fn get(&self, key: &str) -> Option<&JsonValue> {
        match self {
            JsonValue::Object(entries) => entries.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }

    pub fn get_mut(&mut self, key: &str) -> Option<&mut JsonValue> {
        match self {
            JsonValue::Object(entries) => {
                entries.iter_mut().find(|(k, _)| k == key).map(|(_, v)| v)
            }
            _ => None,
        }
    }

    pub fn get_path(&self, path: &[&str]) -> Option<&JsonValue> {
        let mut cur = self;
        for segment in path {
            cur = cur.get(segment)?;
        }
        Some(cur)
    }

    pub fn set(&mut self, key: &str, value: JsonValue) -> bool {
        if let JsonValue::Object(entries) = self {
            for (k, v) in entries.iter_mut() {
                if k == key {
                    *v = value;
                    return true;
                }
            }
            entries.push((key.to_string(), value));
            true
        } else {
            false
        }
    }

    pub fn set_path(&mut self, path: &[&str], value: JsonValue) -> bool {
        if path.is_empty() {
            return false;
        }
        if path.len() == 1 {
            return self.set(path[0], value);
        }
        if !matches!(self, JsonValue::Object(_)) {
            return false;
        }
        if self.get(path[0]).map(|v| matches!(v, JsonValue::Object(_))) != Some(true) {
            self.set(path[0], JsonValue::Object(Vec::new()));
        }
        if let Some(child) = self.get_mut(path[0]) {
            child.set_path(&path[1..], value)
        } else {
            false
        }
    }

    pub fn remove(&mut self, key: &str) -> Option<JsonValue> {
        if let JsonValue::Object(entries) = self {
            if let Some(idx) = entries.iter().position(|(k, _)| k == key) {
                return Some(entries.remove(idx).1);
            }
        }
        None
    }

    pub fn to_string_compact(&self) -> String {
        serde_json::to_string(self).unwrap_or_else(|_| "null".to_string())
    }

    pub fn to_string_pretty(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_else(|_| "null".to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_and_roundtrip() {
        let src = r#"{
  "schemaVersion": 2,
  "hostname": "strata-box",
  "features": {
    "gaming": true,
    "containers": false
  },
  "extraPackages": [
    "htop",
    "jq"
  ]
}"#;
        let parsed = JsonValue::parse(src).expect("should parse valid json");
        assert_eq!(
            parsed.get("schemaVersion").and_then(|v| v.as_i64()),
            Some(2)
        );
        assert_eq!(
            parsed.get("hostname").and_then(|v| v.as_str()),
            Some("strata-box")
        );
        assert_eq!(
            parsed
                .get_path(&["features", "gaming"])
                .and_then(|v| v.as_bool()),
            Some(true)
        );
        let pretty = parsed.to_string_pretty();
        assert_eq!(pretty, src);
    }

    #[test]
    fn test_path_mutation() {
        let mut obj = JsonValue::parse(r#"{"a":{"b":1}}"#).unwrap();
        assert!(obj.set_path(&["a", "c"], JsonValue::String("hello".into())));
        assert!(obj.set_path(&["x", "y"], JsonValue::Bool(true)));
        assert_eq!(obj.get_path(&["a", "b"]).and_then(|v| v.as_i64()), Some(1));
        assert_eq!(
            obj.get_path(&["a", "c"]).and_then(|v| v.as_str()),
            Some("hello")
        );
        assert_eq!(
            obj.get_path(&["x", "y"]).and_then(|v| v.as_bool()),
            Some(true)
        );
    }

    #[test]
    fn test_unicode_and_escapes() {
        let s = r#"{"msg":"line1\nline2\t\"quote\"\u0041\uD83D\uDE80"}"#;
        let val = JsonValue::parse(s).unwrap();
        assert_eq!(
            val.get("msg").and_then(|v| v.as_str()),
            Some("line1\nline2\t\"quote\"A🚀")
        );
    }

    #[test]
    fn test_reject_invalid_json() {
        assert!(JsonValue::parse("{bad}").is_err());
        assert!(JsonValue::parse("[1, 2,]").is_err());
        assert!(JsonValue::parse("\"unterminated").is_err());
        assert!(JsonValue::parse("\"\\u000é\"").is_err());
        assert!(JsonValue::parse("\"\\u+041\"").is_err());
        assert!(JsonValue::parse("1e400").is_err());
        let deep = format!("{}{}", "[".repeat(200), "]".repeat(200));
        assert!(JsonValue::parse(&deep).is_err());
    }

    #[test]
    fn test_is_object_and_get_string_list() {
        let doc = JsonValue::parse(r#"{"obj":{"items":["a",1,"b"]},"arr":[1,2]}"#).unwrap();
        assert!(doc.is_object());
        assert!(doc.get("obj").unwrap().is_object());
        assert!(!doc.get("arr").unwrap().is_object());
        assert_eq!(doc.get_string_list(&["obj", "items"]), vec!["a", "b"]);
        assert!(doc.get_string_list(&["missing", "path"]).is_empty());
    }
}
