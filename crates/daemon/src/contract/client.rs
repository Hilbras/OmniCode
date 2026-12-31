//! Client → server WebSocket frames and their parser: strict structs, the
//! allowed-key table and the JSON-pointer path of any rejected key.

use std::collections::BTreeMap;

use omnicode_sdk::approvals::{ApprovalDecision, QuestionAnswer};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::Value;

use super::{ErrorFrame, ServerFrame};

/// `{"type":"ping","id"?:…}` — liveness probe.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PingFrame {
    #[serde(default)]
    pub id: Option<Value>,
}

/// `{"type":"subscribe","session_id","after"?:N,"kinds"?:[…]}`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SubscribeFrame {
    pub session_id: String,
    #[serde(default)]
    pub after: Option<u64>,
    #[serde(default)]
    pub kinds: Option<Vec<String>>,
}

/// `{"type":"unsubscribe","session_id"}`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct UnsubscribeFrame {
    pub session_id: String,
}

/// `{"type":"approval_decision","id","decision","reason"?}`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ApprovalDecisionFrame {
    #[serde(alias = "approval_id")]
    pub id: String,
    pub decision: ApprovalDecision,
    #[serde(default)]
    pub reason: Option<String>,
}

/// `{"type":"question_answer","id","answers"?:{…},"dismissed"?:true}`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct QuestionAnswerFrame {
    pub id: String,
    #[serde(default)]
    pub answers: Option<Value>,
    #[serde(default)]
    pub dismissed: Option<bool>,
}

/// A parsed client frame.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClientFrame {
    Ping {
        id: Option<Value>,
    },
    Subscribe {
        session_id: String,
        after: u64,
        kinds: Vec<String>,
    },
    Unsubscribe {
        session_id: String,
    },
    ApprovalDecision {
        id: String,
        decision: ApprovalDecision,
        reason: Option<String>,
    },
    QuestionAnswer {
        id: String,
        answer: QuestionAnswer,
    },
}

/// Allowed keys per client frame type; `approval_response` is a legacy alias.
const CLIENT_KEYS: &[(&str, &[&str])] = &[
    ("ping", &["type", "id"]),
    ("subscribe", &["type", "session_id", "after", "kinds"]),
    ("unsubscribe", &["type", "session_id"]),
    (
        "approval_decision",
        &["type", "id", "approval_id", "decision", "reason"],
    ),
    (
        "approval_response",
        &["type", "id", "approval_id", "decision", "reason"],
    ),
    ("question_answer", &["type", "id", "answers", "dismissed"]),
];

/// Allowed keys per client frame type (pinned against the struct schemas).
pub fn client_frame_types() -> &'static [(&'static str, &'static [&'static str])] {
    CLIENT_KEYS
}

/// Why a client frame was rejected (rendered as an `error` frame).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FrameError {
    pub code: &'static str,
    pub message: String,
    /// JSON pointer to the offending key, when known.
    pub path: Option<String>,
}

impl FrameError {
    pub fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            path: None,
        }
    }

    pub fn at(code: &'static str, message: impl Into<String>, path: String) -> Self {
        Self {
            code,
            message: message.into(),
            path: Some(path),
        }
    }

    pub fn to_error_frame(&self) -> ServerFrame {
        ServerFrame::Error(ErrorFrame {
            code: self.code.to_string(),
            message: self.message.clone(),
            path: self.path.clone(),
        })
    }
}

/// Escape a key for use in a JSON pointer (RFC 6901).
pub fn pointer_escape(key: &str) -> String {
    key.replace('~', "~0").replace('/', "~1")
}

fn field_path(message: &str, allowed: &[&str]) -> Option<String> {
    allowed
        .iter()
        .find(|key| message.contains(&format!("`{key}`")))
        .map(|key| format!("/{key}"))
}

/// JSON Schema type name of a value.
fn json_type(value: &Value) -> &'static str {
    match value {
        Value::Null => "null",
        Value::Bool(_) => "boolean",
        Value::Number(number) if number.is_i64() || number.is_u64() => "integer",
        Value::Number(_) => "number",
        Value::String(_) => "string",
        Value::Array(_) => "array",
        Value::Object(_) => "object",
    }
}

/// JSON Schema type names a property accepts: its own `type` and those under
/// `anyOf` (how schemars renders `Option<T>`); empty when unconstrained.
fn accepted_types(property: &Value) -> Vec<&str> {
    let alternatives = match property.get("anyOf").and_then(Value::as_array) {
        Some(alternatives) if alternatives.iter().any(Value::is_boolean) => Vec::new(),
        Some(alternatives) => alternatives.iter().collect(),
        None => vec![property],
    };
    let mut types = Vec::new();
    for schema in alternatives {
        match schema.get("type") {
            Some(Value::String(name)) => types.push(name.as_str()),
            Some(Value::Array(names)) => types.extend(names.iter().filter_map(Value::as_str)),
            _ => {}
        }
    }
    types
}

/// The first payload key whose value does not fit its property schema (JSON
/// type or enum variant), for the errors whose serde message names no field.
fn mistyped_key<T: JsonSchema>(payload: &Value) -> Option<String> {
    let generator = schemars::generate::SchemaSettings::draft2020_12().into_generator();
    let schema = serde_json::to_value(generator.into_root_schema_for::<T>()).ok()?;
    let properties = schema.get("properties")?.as_object()?;
    payload.as_object()?.iter().find_map(|(key, value)| {
        let property = properties.get(key)?;
        let types = accepted_types(property);
        let wrong_type = !types.is_empty() && !types.contains(&json_type(value));
        let outside_enum = property
            .get("enum")
            .and_then(Value::as_array)
            .is_some_and(|variants| !variants.contains(value));
        (wrong_type || outside_enum).then(|| format!("/{key}"))
    })
}

/// Deserialize a client frame into its struct. `type` has been consumed by the
/// dispatcher, so it is removed first: the struct schemas describe the payload
/// only and still refuse every other unknown key. A rejection names the
/// offending key: from serde's message (unknown or missing field) or, for a
/// mistyped value, from the property schema.
fn parse_typed<T>(kind: &str, frame: &Value, allowed: &[&str]) -> Result<T, FrameError>
where
    T: serde::de::DeserializeOwned + JsonSchema,
{
    let mut payload = frame.clone();
    if let Some(object) = payload.as_object_mut() {
        object.remove("type");
    }
    match serde_json::from_value::<T>(payload.clone()) {
        Ok(parsed) => Ok(parsed),
        Err(error) => {
            let text = error.to_string();
            let path = field_path(&text, allowed).or_else(|| mistyped_key::<T>(&payload));
            Err(match path {
                Some(path) => FrameError::at(
                    "invalid_request",
                    format!("invalid {kind} frame: {text}"),
                    path,
                ),
                None => FrameError::new("invalid_request", format!("invalid {kind} frame: {text}")),
            })
        }
    }
}

/// Parse and validate a client text frame.
pub fn parse_client_frame(frame: &Value) -> Result<ClientFrame, FrameError> {
    let Some(object) = frame.as_object() else {
        return Err(FrameError::new(
            "invalid_request",
            "frame must be a JSON object",
        ));
    };
    let Some(kind) = object.get("type").and_then(Value::as_str) else {
        return Err(FrameError::at(
            "invalid_request",
            "frame missing 'type'",
            "/type".into(),
        ));
    };
    let Some((_, allowed)) = CLIENT_KEYS.iter().find(|(name, _)| *name == kind) else {
        return Err(FrameError::new(
            "invalid_request",
            format!("unknown frame type '{kind}'"),
        ));
    };
    if let Some(key) = object.keys().find(|key| !allowed.contains(&key.as_str())) {
        return Err(FrameError::at(
            "invalid_request",
            format!("unknown key '{key}' in {kind} frame"),
            format!("/{}", pointer_escape(key)),
        ));
    }
    match kind {
        "ping" => {
            let ping: PingFrame = parse_typed(kind, frame, allowed)?;
            Ok(ClientFrame::Ping { id: ping.id })
        }
        "subscribe" => {
            let sub: SubscribeFrame = parse_typed(kind, frame, allowed)?;
            Ok(ClientFrame::Subscribe {
                session_id: sub.session_id,
                after: sub.after.unwrap_or(0),
                kinds: sub.kinds.unwrap_or_default(),
            })
        }
        "unsubscribe" => {
            let unsub: UnsubscribeFrame = parse_typed(kind, frame, allowed)?;
            Ok(ClientFrame::Unsubscribe {
                session_id: unsub.session_id,
            })
        }
        "approval_decision" | "approval_response" => {
            let decision: ApprovalDecisionFrame = parse_typed(kind, frame, allowed)?;
            Ok(ClientFrame::ApprovalDecision {
                id: decision.id,
                decision: decision.decision,
                reason: decision.reason,
            })
        }
        _ => {
            let answer: QuestionAnswerFrame = parse_typed(kind, frame, allowed)?;
            let (id, answer) = resolve_answer(answer)?;
            Ok(ClientFrame::QuestionAnswer { id, answer })
        }
    }
}

/// Turn `answers`/`dismissed` into a `QuestionAnswer`, naming bad answer keys.
fn resolve_answer(frame: QuestionAnswerFrame) -> Result<(String, QuestionAnswer), FrameError> {
    if frame.dismissed == Some(true) {
        return Ok((frame.id, QuestionAnswer::Dismissed));
    }
    let Some(answers) = frame.answers else {
        return Err(FrameError::at(
            "invalid_request",
            "question answer requires 'answers' or 'dismissed: true'",
            "/answers".into(),
        ));
    };
    let Some(map) = answers.as_object() else {
        return Err(FrameError::at(
            "invalid_request",
            "answers must be a JSON object",
            "/answers".into(),
        ));
    };
    let mut out = BTreeMap::new();
    for (question, answer) in map {
        let Some(text) = answer.as_str() else {
            return Err(FrameError::at(
                "invalid_request",
                format!("answer for '{question}' must be a string"),
                format!("/answers/{}", pointer_escape(question)),
            ));
        };
        out.insert(question.clone(), text.to_string());
    }
    Ok((frame.id, QuestionAnswer::Answered(out)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// Valid frames carry `type`, which the dispatcher consumes before the
    /// typed parse; the payload structs still reject any other unknown key.
    #[test]
    fn typed_frames_parse_with_the_type_tag_and_reject_unknown_keys() {
        assert_eq!(
            parse_client_frame(&json!({ "type": "ping", "id": "ready" })).unwrap(),
            ClientFrame::Ping {
                id: Some(json!("ready"))
            }
        );
        let subscribe = parse_client_frame(&json!({
            "type": "subscribe",
            "session_id": "s-1",
            "after": 4,
            "kinds": ["log_sync"],
        }))
        .unwrap();
        assert_eq!(
            subscribe,
            ClientFrame::Subscribe {
                session_id: "s-1".into(),
                after: 4,
                kinds: vec!["log_sync".into()],
            }
        );
        let error =
            parse_client_frame(&json!({ "type": "ping", "id": 1, "bogus": true })).unwrap_err();
        assert_eq!(
            (error.code, error.path.as_deref()),
            ("invalid_request", Some("/bogus"))
        );
        // A missing payload field is named, and so is a mistyped one (from
        // the property schema, since serde's type message names no field).
        let error = parse_client_frame(&json!({ "type": "subscribe" })).unwrap_err();
        assert_eq!(error.path.as_deref(), Some("/session_id"));
        let error =
            parse_client_frame(&json!({ "type": "subscribe", "session_id": 7 })).unwrap_err();
        assert_eq!(error.path.as_deref(), Some("/session_id"));
        let error = parse_client_frame(&json!(
            { "type": "subscribe", "session_id": "s", "kinds": "log_sync" }
        ))
        .unwrap_err();
        assert_eq!(error.path.as_deref(), Some("/kinds"));
    }
}
