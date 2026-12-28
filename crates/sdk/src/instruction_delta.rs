//! Instructions as value deltas + epochs (spec 0042d).
//!
//! Instruction sources (identity, AGENTS.md section, skills listing, plugins)
//! are content-addressed by BLAKE3 hash and committed as one atomic
//! `instructions_updated` event before delivery:
//! - the first event (`"initial": true`) establishes the baseline; values live
//!   in the kernel CAS blob store (key -> blob hash, no chronological text);
//! - later changes emit one delta (`key -> hash | "removed"`) with `text`
//!   frozen once into the event, rendered chronologically as a system-role
//!   message by [`crate::runtime_history`];
//! - request assembly renders the baseline from stored blob values instead of
//!   live sources, keeping the cached system prefix stable until an epoch reset;
//! - `compaction_completed` starts a new epoch at its end (baseline = current),
//!   `session_moved` retains state, undo/revert drops an update only when it
//!   removed that turn, and `session_forked` adopts the newest values as
//!   baseline.

use std::collections::BTreeMap;
use std::path::Path;

use omnicode_config::Config;
use omnicode_prompt::agents_md;
use omnicode_providers::{Message, Role};
use serde_json::{Value, json};

use crate::errors::{SdkError, SdkResult};
use crate::events::SdkEvent;
use crate::session::SessionHandle;

/// Durable event kind for instruction value updates.
pub const EVENT_KIND: &str = "instructions_updated";
/// Sentinel delta value meaning the key no longer applies.
pub const REMOVED: &str = "removed";

pub const KEY_IDENTITY: &str = "identity";
pub const KEY_AGENTS: &str = "agents";
pub const KEY_SKILLS: &str = "skills";
pub const KEY_PLUGINS: &str = "plugins";

/// Stable content hash (BLAKE3 hex, 64 chars) for instruction values.
pub fn content_hash(content: &str) -> String {
    blake3::hash(content.as_bytes()).to_hex().to_string()
}

/// One rendered instruction source.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceValue {
    pub key: String,
    pub content: String,
}

impl SourceValue {
    pub fn hash(&self) -> String {
        content_hash(&self.content)
    }
}

/// Fold result for one session log: the epoch baseline and current values.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct InstructionState {
    /// Sequence number where the current epoch started (baseline or compaction/fork end).
    pub epoch_start: u64,
    /// Baseline values (key -> content hash) rendered into the request prefix.
    pub baseline: BTreeMap<String, String>,
    /// Current values (key -> content hash) after applying deltas.
    pub current: BTreeMap<String, String>,
}

/// Collect the prompt-runtime instruction sources with stable keys.
pub fn observe_sources(
    config: &Config,
    cwd: &Path,
    skills_listing: Option<&str>,
    plugin_sections: Option<&str>,
) -> Vec<SourceValue> {
    let identity = config.identity.resolve();
    let mut out = vec![SourceValue {
        key: KEY_IDENTITY.into(),
        content: format!("{}\n{}", identity.name, identity.slug),
    }];
    let agents = agents_md::discover(cwd);
    let section = agents_md::render_section(&agents);
    let section = section.trim();
    if !section.is_empty() {
        out.push(SourceValue {
            key: KEY_AGENTS.into(),
            content: section.to_string(),
        });
    }
    if let Some(skills) = skills_listing.map(str::trim).filter(|s| !s.is_empty()) {
        out.push(SourceValue {
            key: KEY_SKILLS.into(),
            content: skills.to_string(),
        });
    }
    if let Some(plugins) = plugin_sections.map(str::trim).filter(|s| !s.is_empty()) {
        out.push(SourceValue {
            key: KEY_PLUGINS.into(),
            content: plugins.to_string(),
        });
    }
    out
}

/// Compute a sorted value delta between previous and current hash maps.
/// Reordering alone (same keys and hashes) yields an empty delta.
pub fn observe_delta(
    previous: &BTreeMap<String, String>,
    current: &BTreeMap<String, String>,
) -> BTreeMap<String, String> {
    let mut delta = BTreeMap::new();
    for (key, hash) in current {
        if previous.get(key) != Some(hash) {
            delta.insert(key.clone(), hash.clone());
        }
    }
    for key in previous.keys() {
        if !current.contains_key(key) {
            delta.insert(key.clone(), REMOVED.to_string());
        }
    }
    delta
}

/// Render the chronological update text once (frozen into the event).
pub fn render_update_text(
    previous: &BTreeMap<String, String>,
    delta: &BTreeMap<String, String>,
    new_values: &BTreeMap<String, String>,
) -> String {
    let mut parts = Vec::new();
    for (key, value) in delta {
        if value == REMOVED {
            parts.push(format!(
                "The instructions for \"{key}\" were removed. Disregard the earlier instructions for \"{key}\"."
            ));
        } else if let Some(content) = new_values.get(key) {
            if previous.contains_key(key) {
                parts.push(format!(
                    "The instructions for \"{key}\" were updated:\n{content}"
                ));
            } else {
                parts.push(format!("New instructions for \"{key}\":\n{content}"));
            }
        }
    }
    parts.join("\n\n")
}

/// The chronological system message text for a durable event, if any.
pub fn update_notice(event: &SdkEvent) -> Option<String> {
    if event.kind != EVENT_KIND {
        return None;
    }
    if event.payload.get("initial").and_then(Value::as_bool) == Some(true) {
        return None;
    }
    event
        .payload
        .get("text")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(str::to_string)
}

/// System-role message for a frozen instruction update notice.
pub fn notice_message(text: impl Into<String>) -> Message {
    Message::system(text)
}

/// Fold instruction state over the durable event log.
pub fn state_from_events(events: &[SdkEvent]) -> Option<InstructionState> {
    let mut state: Option<InstructionState> = None;
    let mut checkpoints: Vec<Option<InstructionState>> = Vec::new();
    for event in events {
        match event.kind.as_str() {
            EVENT_KIND => {
                let initial = event
                    .payload
                    .get("initial")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                let delta = parse_delta(event.payload.get("delta"));
                if initial || state.is_none() {
                    let mut values = BTreeMap::new();
                    for (key, value) in delta {
                        if value != REMOVED {
                            values.insert(key, value);
                        }
                    }
                    state = Some(InstructionState {
                        epoch_start: event.seq,
                        baseline: values.clone(),
                        current: values,
                    });
                } else if let Some(current) = state.as_mut() {
                    for (key, value) in delta {
                        if value == REMOVED {
                            current.current.remove(&key);
                        } else {
                            current.current.insert(key, value);
                        }
                    }
                }
            }
            "compaction_completed" | "session_forked" => {
                if let Some(current) = state.as_mut() {
                    current.baseline = current.current.clone();
                    current.epoch_start = event.seq;
                }
            }
            "prompt_submitted" | "prompt_steered" => checkpoints.push(state.clone()),
            "session_undone" => {
                if let Some(checkpoint) = checkpoints.pop() {
                    state = checkpoint;
                }
            }
            // `session_moved` and every other event retain instruction state.
            _ => {}
        }
    }
    state
}

fn parse_delta(value: Option<&Value>) -> BTreeMap<String, String> {
    let mut delta = BTreeMap::new();
    if let Some(object) = value.and_then(Value::as_object) {
        for (key, value) in object {
            if let Some(text) = value.as_str() {
                delta.insert(key.clone(), text.to_string());
            }
        }
    }
    delta
}

/// Observe current instruction sources, commit one atomic delta event before
/// delivery, and return it when anything changed (or on the initial baseline).
pub fn sync_before_delivery(
    handle: &SessionHandle,
    config: &Config,
    cwd: &Path,
    skills_listing: Option<&str>,
) -> SdkResult<Option<SdkEvent>> {
    let events = handle.events()?;
    let state = state_from_events(&events);
    let plugin_text = crate::plugins_runtime::instruction_text(handle.home(), config);
    let sources = observe_sources(config, cwd, skills_listing, plugin_text.as_deref());
    let current: BTreeMap<String, String> = sources
        .iter()
        .map(|source| (source.key.clone(), source.hash()))
        .collect();
    let values: BTreeMap<String, String> = sources
        .into_iter()
        .map(|source| (source.key, source.content))
        .collect();

    let payload = match &state {
        None => {
            for content in values.values() {
                put_blob(handle, content)?;
            }
            json!({ "initial": true, "delta": current })
        }
        Some(state) => {
            let delta = observe_delta(&state.current, &current);
            if delta.is_empty() {
                return Ok(None);
            }
            let previous = load_values(handle, &state.current);
            let mut new_values = BTreeMap::new();
            for (key, value) in &delta {
                if value != REMOVED
                    && let Some(content) = values.get(key)
                {
                    put_blob(handle, content)?;
                    new_values.insert(key.clone(), content.clone());
                }
            }
            let text = render_update_text(&previous, &delta, &new_values);
            json!({ "delta": delta, "text": text })
        }
    };
    let event = handle.append_event(EVENT_KIND, payload)?;
    Ok(Some(event))
}

/// Load baseline values (key -> content) from CAS blobs for request assembly.
pub fn baseline_values(
    handle: &SessionHandle,
    events: &[SdkEvent],
) -> SdkResult<Option<BTreeMap<String, String>>> {
    let Some(state) = state_from_events(events) else {
        return Ok(None);
    };
    Ok(Some(load_values(handle, &state.baseline)))
}

fn load_values(
    handle: &SessionHandle,
    hashes: &BTreeMap<String, String>,
) -> BTreeMap<String, String> {
    let mut values = BTreeMap::new();
    for (key, hash) in hashes {
        if let Some(content) = read_blob(handle, hash) {
            values.insert(key.clone(), content);
        }
    }
    values
}

fn put_blob(handle: &SessionHandle, content: &str) -> SdkResult<String> {
    let store = handle
        .store
        .lock()
        .map_err(|e| SdkError::internal(e.to_string()))?;
    store
        .blobs()
        .put(content.as_bytes())
        .map_err(|e| SdkError::internal(e.to_string()))
}

fn read_blob(handle: &SessionHandle, hash: &str) -> Option<String> {
    let store = handle.store.lock().ok()?;
    let bytes = store.blobs().get(hash).ok()?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

/// Extract the baseline-aware prompt inputs from a baseline map.
pub fn baseline_identity(value: &str) -> (Option<String>, Option<String>) {
    let mut lines = value.lines().map(str::trim);
    let name = lines.next().filter(|s| !s.is_empty()).map(str::to_string);
    let slug = lines.next().filter(|s| !s.is_empty()).map(str::to_string);
    (name, slug)
}

/// System-role message role check helper (kept for tests/readability).
pub fn is_system_message(message: &Message) -> bool {
    message.role == Role::System
}
