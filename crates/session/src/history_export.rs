//! Optional file-history inclusion in session export (spec 0023a).

use std::collections::BTreeSet;
use std::fs;

use omnicode_kernel::Result;
use omnicode_protocol::SessionId;
use serde_json::{Map, Value, json};

use crate::SessionStore;

fn hex_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        use std::fmt::Write as _;
        let _ = write!(out, "{byte:02x}");
    }
    out
}

impl SessionStore {
    /// Export a session as JSON. When `include_history` is true, include the
    /// session's `history/turns.jsonl` records and referenced snapshot blobs
    /// (hex encoded) under `"history": {records, blobs}`.
    pub fn export_with_history(&self, session_id: &str, include_history: bool) -> Result<Value> {
        let mut doc = self.export(session_id)?;
        if !include_history {
            return Ok(doc);
        }
        let sid = SessionId::parse(session_id)?;
        let turns_path = self.session_dir(&sid).join("history").join("turns.jsonl");
        let mut records: Vec<Value> = Vec::new();
        let mut hashes: BTreeSet<String> = BTreeSet::new();
        if let Ok(text) = fs::read_to_string(&turns_path) {
            for line in text.lines() {
                let line = line.trim();
                if line.is_empty() {
                    continue;
                }
                let value: Value = serde_json::from_str(line)?;
                if let Some(files) = value.get("files").and_then(Value::as_array) {
                    for file in files {
                        for key in ["before_hash", "after_hash"] {
                            if let Some(hash) = file.get(key).and_then(Value::as_str) {
                                hashes.insert(hash.to_string());
                            }
                        }
                    }
                }
                records.push(value);
            }
        }
        let blobs = self.blobs();
        let mut blob_map = Map::new();
        for hash in hashes {
            let bytes = blobs.get(&hash)?;
            blob_map.insert(hash, Value::String(hex_encode(&bytes)));
        }
        if let Some(object) = doc.as_object_mut() {
            object.insert(
                "history".into(),
                json!({ "records": records, "blobs": Value::Object(blob_map) }),
            );
        }
        Ok(doc)
    }
}
