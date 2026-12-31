//! Recorded HTTP/WS cassettes (http-recorder style): a deterministic JSON
//! transcript of a scripted protocol flow. Volatile values are redacted while
//! recording so a replay against a fresh daemon compares structurally.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

pub const CASSETTE_VERSION: u32 = 1;
const TICKET_PREFIX: &str = "wt-";

/// Keys whose values are never stable between runs (clocks, hashes, ids).
const VOLATILE_KEYS: &[&str] = &[
    "ts",
    "created_at",
    "updated_at",
    "started_at_ms",
    "requested_at_ms",
    "expires_at_ms",
    "request_id",
    "hash",
    "lease_id",
    "turn_id",
];

/// One recorded exchange.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Step {
    /// HTTP request and its envelope `data` (or `error` object).
    Http {
        client: String,
        method: String,
        path: String,
        body: Option<Value>,
        status: u16,
        response: Value,
    },
    /// Frame sent by a WebSocket client.
    WsSend { client: String, frame: Value },
    /// Frame received by a WebSocket client.
    WsRecv { client: String, frame: Value },
}

/// A whole recorded flow.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cassette {
    pub version: u32,
    pub name: String,
    pub steps: Vec<Step>,
}

impl Cassette {
    /// Structural comparison; the first difference names its step index.
    pub fn compare(&self, other: &Cassette) -> Result<(), String> {
        let mut mine = self.steps.iter().enumerate();
        let mut theirs = other.steps.iter();
        let mut index = 0;
        loop {
            match (mine.next(), theirs.next()) {
                (Some((i, expected)), Some(actual)) => {
                    if expected != actual {
                        return Err(format!(
                            "step {i} differs\n  expected: {}\n  actual:   {}",
                            pretty(expected),
                            pretty(actual)
                        ));
                    }
                    index = i + 1;
                }
                (None, None) => return Ok(()),
                (Some((i, step)), None) => {
                    return Err(format!("step {i} missing in replay: {}", pretty(step)));
                }
                (None, Some(step)) => {
                    return Err(format!(
                        "unexpected step {index} in replay: {}",
                        pretty(step)
                    ));
                }
            }
        }
    }
}

pub fn pretty<T: Serialize>(value: &T) -> String {
    serde_json::to_string_pretty(value).unwrap_or_else(|_| "<unserializable>".into())
}

/// Replaces run-specific values with stable placeholders.
#[derive(Debug, Clone)]
pub struct Redactor {
    secrets: Vec<(String, String)>,
    sessions: Vec<String>,
}

impl Redactor {
    pub fn new(token: &str, home: &std::path::Path) -> Self {
        Self {
            secrets: vec![
                (home.display().to_string(), "<home>".into()),
                (token.to_string(), "<token>".into()),
            ],
            sessions: Vec::new(),
        }
    }

    /// Remember session ids seen in a response so later mentions normalize.
    pub fn learn(&mut self, value: &Value) {
        let mut candidates: Vec<&Value> = Vec::new();
        if let Some(session) = value.get("session") {
            candidates.push(session);
        }
        if let Some(list) = value.get("sessions").and_then(Value::as_array) {
            candidates.extend(list);
        }
        for candidate in candidates {
            if let Some(id) = candidate.get("id").and_then(Value::as_str)
                && !id.is_empty()
                && !self.sessions.iter().any(|known| known == id)
            {
                self.sessions.push(id.to_string());
            }
        }
    }

    /// Session ids learned so far, in first-seen order.
    pub fn sessions(&self) -> &[String] {
        &self.sessions
    }

    pub fn session_placeholder(&self, index: usize) -> String {
        format!("<session:{}>", index + 1)
    }

    /// Apply every replacement to one string (paths, frames, messages).
    pub fn normalize(&self, text: &str) -> String {
        self.normalize_text(text)
    }

    fn normalize_text(&self, text: &str) -> String {
        let mut out = text.to_string();
        // Longest first so overlapping ids never replace inside each other.
        let mut replacements: Vec<(String, String)> = self.secrets.clone();
        replacements.extend(
            self.sessions
                .iter()
                .enumerate()
                .map(|(index, id)| (id.clone(), self.session_placeholder(index))),
        );
        replacements.sort_by_key(|(from, _)| std::cmp::Reverse(from.len()));
        for (from, to) in replacements {
            if !from.is_empty() {
                out = out.replace(&from, &to);
            }
        }
        if out.starts_with(TICKET_PREFIX) && out.len() > TICKET_PREFIX.len() + 4 {
            out = "<ticket>".into();
        }
        out
    }

    /// Recursively redact a JSON value.
    pub fn redact(&self, value: &Value) -> Value {
        match value {
            Value::String(text) => Value::String(self.normalize_text(text)),
            Value::Array(items) => {
                Value::Array(items.iter().map(|item| self.redact(item)).collect())
            }
            Value::Object(map) => Value::Object(
                map.iter()
                    .map(|(key, value)| {
                        let redacted = if VOLATILE_KEYS.contains(&key.as_str()) && !value.is_null()
                        {
                            json!(format!("<{key}>"))
                        } else {
                            self.redact(value)
                        };
                        (self.normalize_text(key), redacted)
                    })
                    .collect(),
            ),
            other => other.clone(),
        }
    }
}

/// `crates/daemon/tests/fixtures`.
pub fn fixtures_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures")
}

/// `OMNICODE_DAEMON_RECORD=1` re-records cassettes instead of comparing.
pub fn record_mode() -> bool {
    std::env::var("OMNICODE_DAEMON_RECORD").is_ok_and(|value| value == "1")
}

/// Compare `recorded` with the committed cassette of the same name, or write
/// it when recording. Returns the fixture path.
pub fn replay_or_record(recorded: &Cassette) -> Result<PathBuf, String> {
    let path = fixtures_dir().join(format!("{}.json", recorded.name));
    if record_mode() {
        std::fs::create_dir_all(fixtures_dir()).map_err(|error| error.to_string())?;
        std::fs::write(&path, format!("{}\n", pretty(recorded)))
            .map_err(|error| format!("{}: {error}", path.display()))?;
        eprintln!("recorded cassette {}", path.display());
        return Ok(path);
    }
    let committed = std::fs::read_to_string(&path).unwrap_or_else(|error| {
        panic!(
            "missing cassette {} ({error}); run with OMNICODE_DAEMON_RECORD=1 to record",
            path.display()
        )
    });
    let expected: Cassette =
        serde_json::from_str(&committed).unwrap_or_else(|error| panic!("bad cassette: {error}"));
    expected.compare(recorded).map(|()| path)
}
