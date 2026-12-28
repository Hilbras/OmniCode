//! Protocol contract tests: kind table completeness, round-trips, id validation.

use omnicode_protocol::{
    EventKind, EventRecord, INBOX_KIND_NAMES, InboxKind, KIND_NAMES, SessionId,
};

#[test]
fn kind_table_roundtrips_and_is_unique() {
    let mut unique = KIND_NAMES.to_vec();
    unique.sort_unstable();
    unique.dedup();
    assert_eq!(unique.len(), KIND_NAMES.len(), "kind names must be unique");
    for name in KIND_NAMES {
        let kind = EventKind::parse(name).expect("every name parses");
        assert_eq!(kind.as_str(), *name);
    }
    assert!(EventKind::parse("future_unknown_kind").is_none());
}

#[test]
fn record_roundtrips_through_json() {
    let r = EventRecord::new("s-1", "main", "note", 123, serde_json::json!({"a": 1}));
    let json = serde_json::to_string(&r).unwrap();
    let back: EventRecord = serde_json::from_str(&json).unwrap();
    assert_eq!(r, back);
}

#[test]
fn session_id_length_bounds() {
    assert!(SessionId::parse("a".repeat(128)).is_ok());
    assert!(SessionId::parse("a".repeat(129)).is_err());
    assert!(SessionId::parse("").is_err());
    assert!(SessionId::parse("s-abc_123.def").is_ok());
}

#[test]
fn inbox_kind_table_roundtrips_and_classifies_controls() {
    for name in INBOX_KIND_NAMES {
        let kind = InboxKind::parse(name).expect("every inbox kind parses");
        assert_eq!(kind.as_str(), *name);
    }
    assert_eq!(InboxKind::parse("future_kind"), None);
    assert!(InboxKind::CompactionControl.is_control());
    assert!(InboxKind::MoveControl.is_control());
    assert!(!InboxKind::CompactionControl.is_visible());
    assert!(InboxKind::User.is_visible());
    assert!(InboxKind::Synthetic.is_visible());
    assert!(InboxKind::Steer.is_visible());
    assert!(InboxKind::Queue.is_visible());
}
