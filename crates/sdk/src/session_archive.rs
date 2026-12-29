//! SDK session archive/transfer surface (spec 0023d): ZIP export/import,
//! debug ZIP, encrypted export, transfer export/import/apply and revert.

use std::path::Path;

use omnicode_protocol::SessionMeta;
use omnicode_session::{
    ApplyTransferReport, ExportOptions, ExportResult, ImportOptions, ImportResult, SessionTransfer,
    SessionTransferError,
};

use crate::errors::{ErrorCategory, SdkError, SdkResult};
use crate::harness::Harness;
use crate::session::SessionHandle;

pub use omnicode_session::{ImportConflictError, MessageConflictError, RevertBoundary, RevertPlan};

fn transfer_error(error: SessionTransferError) -> SdkError {
    let code = match &error {
        SessionTransferError::ImportConflict(_) => "import_conflict",
        SessionTransferError::MessageConflict(_) => "message_conflict",
        SessionTransferError::PasswordRequired => "password_required",
        SessionTransferError::WrongPassword => "wrong_password",
        SessionTransferError::SessionNotFound(_) => "session_not_found",
        SessionTransferError::InvalidArchive(_) | SessionTransferError::HashMismatch { .. } => {
            "invalid_archive"
        }
        SessionTransferError::Unsupported(_) => "unsupported",
        _ => "archive_error",
    };
    SdkError::new(code, ErrorCategory::Runtime, error.to_string())
}

impl Harness {
    /// Export a session as a ZIP archive.
    pub fn export_session_zip(&self, id: &str, options: &ExportOptions) -> SdkResult<ExportResult> {
        let store = self
            .store
            .lock()
            .map_err(|error| SdkError::internal(error.to_string()))?;
        store.export_archive(id, options).map_err(transfer_error)
    }

    /// Export a debug ZIP (redacted config/logs/environment summary).
    pub fn export_debug_zip(&self, id: &str, options: &ExportOptions) -> SdkResult<ExportResult> {
        let store = self
            .store
            .lock()
            .map_err(|error| SdkError::internal(error.to_string()))?;
        omnicode_session::export_debug_zip(&store, id, options).map_err(transfer_error)
    }

    /// Import a session ZIP archive from a path.
    pub fn import_session_zip(
        &self,
        path: &Path,
        options: &ImportOptions,
    ) -> SdkResult<ImportResult> {
        let store = self
            .store
            .lock()
            .map_err(|error| SdkError::internal(error.to_string()))?;
        store.import_archive(path, options).map_err(transfer_error)
    }

    /// Import a session ZIP archive from raw bytes.
    pub fn import_session_zip_bytes(
        &self,
        bytes: &[u8],
        options: &ImportOptions,
    ) -> SdkResult<ImportResult> {
        let store = self
            .store
            .lock()
            .map_err(|error| SdkError::internal(error.to_string()))?;
        store
            .import_archive_bytes(bytes, options)
            .map_err(transfer_error)
    }

    /// Export a portable transfer document (session/tool/skill metadata).
    pub fn export_session_transfer(&self, id: &str, sanitize: bool) -> SdkResult<SessionTransfer> {
        let store = self
            .store
            .lock()
            .map_err(|error| SdkError::internal(error.to_string()))?;
        store.export_transfer(id, sanitize).map_err(transfer_error)
    }

    /// Import a transfer as a new session.
    pub fn import_session_transfer(
        &self,
        transfer: &SessionTransfer,
        target_id: Option<&str>,
        force: bool,
    ) -> SdkResult<SessionMeta> {
        let store = self
            .store
            .lock()
            .map_err(|error| SdkError::internal(error.to_string()))?;
        store
            .import_transfer(transfer, target_id, force)
            .map_err(transfer_error)
    }

    /// Apply/merge a transfer into an existing session.
    pub fn apply_session_transfer(
        &self,
        target_id: &str,
        transfer: &SessionTransfer,
    ) -> SdkResult<ApplyTransferReport> {
        let store = self
            .store
            .lock()
            .map_err(|error| SdkError::internal(error.to_string()))?;
        store
            .apply_transfer(target_id, transfer)
            .map_err(transfer_error)
    }

    /// Revert a session to a plan/turn boundary with staged snapshot, file
    /// restore and diff.
    pub fn revert_session(
        &self,
        id: &str,
        request: crate::revert::RevertRequest,
    ) -> SdkResult<crate::revert::RevertReport> {
        self.get_session(id)?.revert(request)
    }
}

impl SessionHandle {
    /// Export this session as a ZIP archive.
    pub fn export_zip(&self, options: &ExportOptions) -> SdkResult<ExportResult> {
        let id = self.id();
        self.with_store(|store| store.export_archive(&id, options).map_err(transfer_error))
    }

    /// Export this session as a debug ZIP.
    pub fn export_debug_zip(&self, options: &ExportOptions) -> SdkResult<ExportResult> {
        let id = self.id();
        self.with_store(|store| {
            omnicode_session::export_debug_zip(store, &id, options).map_err(transfer_error)
        })
    }

    /// Export this session as a portable transfer document.
    pub fn export_transfer(&self, sanitize: bool) -> SdkResult<SessionTransfer> {
        let id = self.id();
        self.with_store(|store| store.export_transfer(&id, sanitize).map_err(transfer_error))
    }
}
