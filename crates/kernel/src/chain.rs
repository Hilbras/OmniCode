//! Canonical hashing for wire records.

use omnicode_protocol::EventRecord;

/// Compute the BLAKE3 hex hash of a record (including `prev`).
pub fn hash_record(record: &EventRecord) -> String {
    blake3::hash(&record.hash_input()).to_hex().to_string()
}

/// Fill `seq`, `prev` and `hash` for the next record of a chain.
pub fn seal(record: &mut EventRecord, seq: u64, prev_hash: &str) {
    record.seq = seq;
    record.prev = prev_hash.to_string();
    record.hash = hash_record(record);
}

/// Whether `record` continues `prev_hash` at `seq` with a valid hash.
pub fn links(record: &EventRecord, seq: u64, prev_hash: &str) -> bool {
    record.seq == seq && record.prev == prev_hash && record.hash == hash_record(record)
}
