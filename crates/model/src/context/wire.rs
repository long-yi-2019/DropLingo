//! Keep shared instructions, approved names and story snapshots ahead of
//! varying input. Never change the JSON shape or move game data to system.
use serde::{ser::SerializeMap, Serialize, Serializer};
use serde_json::Value;

struct Ordered<'a>(&'a Value, &'static [&'static str]);

const BODY: &[&str] = &["context", "task", "candidates", "items"];
const CONTEXT: &[&str] = &[
    "style",
    "language",
    "prompt",
    "world",
    "core",
    "chapter",
    "terms",
    "branch",
    "routes",
    "references",
    "issues",
];

impl Serialize for Ordered<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let Some(obj) = self.0.as_object() else {
            return self.0.serialize(serializer);
        };
        let mut out = serializer.serialize_map(Some(obj.len()))?;
        // All unknown fields must survive, including provider/test extensions.
        let mut pairs: Vec<_> = obj.iter().collect();
        pairs.sort_unstable_by_key(|(key, _)| {
            (
                self.1.iter().position(|&k| k == *key).unwrap_or(usize::MAX),
                *key,
            )
        });
        for (key, value) in pairs {
            if key == "context" {
                out.serialize_entry(key, &Ordered(value, CONTEXT))?;
            } else {
                out.serialize_entry(key, value)?;
            }
        }
        out.end()
    }
}

pub(crate) fn wire(data: &Value) -> String {
    serde_json::to_string(&Ordered(data, BODY)).expect("JSON data has string keys")
}
