//! Task lifecycle event payloads emitted by supervised tasks (spec 0020a/b).

use serde_json::json;

use crate::process::{EventSink, ManagedTask};
use crate::record::TaskRecord;

impl ManagedTask {
    pub(crate) fn emit_created(&self, record: &TaskRecord) {
        self.emit(
            "task_created",
            json!({
                "task_id": record.id,
                "kind": record.kind.as_str(),
                "status": record.status.as_str(),
                "description": record.description,
                "output_path": record.output_path,
                "command": record.command,
                "detached": record.detached,
                "started_at": record.started_at,
            }),
        );
    }

    pub(crate) fn emit_completed(&self, record: &TaskRecord) {
        self.emit(
            "task_completed",
            json!({
                "task_id": record.id,
                "kind": record.kind.as_str(),
                "status": record.status.as_str(),
                "exit_code": record.exit_code,
                "description": record.description,
                "output_path": record.output_path,
                "error": record.error,
                "detached": record.detached,
            }),
        );
    }

    pub(crate) fn emit_updated(&self, record: &TaskRecord, change: &str) {
        self.emit(
            "task_updated",
            json!({
                "task_id": record.id,
                "status": record.status.as_str(),
                "change": change,
                "detached": record.detached,
            }),
        );
    }

    pub(crate) fn emit(&self, kind: &str, payload: serde_json::Value) {
        if let Some(sink) = &self.event_sink {
            sink(kind, payload);
        }
    }
}

#[allow(dead_code)]
fn _event_sink_ref(_: Option<&EventSink>) {}
