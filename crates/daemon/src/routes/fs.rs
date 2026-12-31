//! Filesystem routes (spec 0025e R42): list, read and write inside a
//! session's workspace under the same path policy the agent tools enforce.

use std::sync::Arc;

use axum::extract::rejection::{JsonRejection, QueryRejection};
use axum::extract::{Path as AxumPath, Query, State};
use axum::response::Response;
use axum::{Extension, Json};
use omnicode_config::layered::Layered;

use crate::admission::RequestId;
use crate::auth::{AuthExtract, Grant};
use crate::envelope;
use crate::error::{ApiError, ApiErrorCode};
use crate::models::{
    FsEntry, FsListQuery, FsListResponse, FsReadQuery, FsReadResponse, FsWriteBody, FsWriteResponse,
};
use crate::routes::{parse_query, require};
use crate::service::fs::{self, MAX_LIST_ENTRIES, MAX_READ_BYTES, MAX_WRITE_BYTES};
use crate::state::DaemonState;

/// The session's workspace, policy and contents state in one place.
struct Scope {
    work_dir: std::path::PathBuf,
    policy: omnicode_sdk::tools::PathPolicy,
    _config: Layered,
}

fn scope(state: &DaemonState, id: &str) -> Result<Scope, ApiError> {
    let runtime = state.sessions.runtime(id)?;
    let work_dir = fs::workspace_dir(&runtime.handle.meta().work_dir, &state.home);
    if !work_dir.is_dir() {
        return Err(ApiError::new(
            ApiErrorCode::NotFound,
            format!("workspace directory does not exist: {}", work_dir.display()),
        ));
    }
    let config = crate::service::settings::load_config(&state.home)?;
    let policy = fs::policy_for(&state.home, &config.effective, &work_dir);
    Ok(Scope {
        work_dir,
        policy,
        _config: config,
    })
}

fn kind(metadata: &std::fs::Metadata) -> &'static str {
    if metadata.is_dir() {
        "dir"
    } else if metadata.file_type().is_symlink() {
        "symlink"
    } else if metadata.is_file() {
        "file"
    } else {
        "other"
    }
}

/// `GET /api/v1/sessions/{id}/fs?path=` (read): one directory listing.
pub async fn list(
    State(state): State<Arc<DaemonState>>,
    Extension(req_id): Extension<RequestId>,
    AuthExtract(auth): AuthExtract,
    AxumPath(id): AxumPath<String>,
    query: Result<Query<FsListQuery>, QueryRejection>,
) -> Response {
    if let Err(response) = require(&auth, &req_id.0, Grant::Read) {
        return response;
    }
    let query = match parse_query(query, &req_id.0) {
        Ok(query) => query,
        Err(response) => return response,
    };
    let scope = match scope(&state, &id) {
        Ok(scope) => scope,
        Err(error) => return error.response(&req_id.0),
    };
    let raw = query.path.as_deref().unwrap_or(".");
    let resolved = match fs::allowed(&scope.policy, raw) {
        Ok(path) => path,
        Err(error) => return error.response(&req_id.0),
    };
    let read_dir = match std::fs::read_dir(&resolved) {
        Ok(read_dir) => read_dir,
        Err(error) => {
            return ApiError::new(
                ApiErrorCode::InvalidRequest,
                format!("\"{raw}\" is not a readable directory: {error}"),
            )
            .response(&req_id.0);
        }
    };
    let mut entries = Vec::new();
    let mut truncated = false;
    for entry in read_dir.flatten() {
        if entries.len() >= MAX_LIST_ENTRIES {
            truncated = true;
            break;
        }
        let path = entry.path();
        let metadata = match std::fs::symlink_metadata(&path) {
            Ok(metadata) => metadata,
            Err(_) => continue,
        };
        let name = entry.file_name().to_string_lossy().into_owned();
        let relative = fs::display_path(&scope.work_dir, &path);
        entries.push(FsEntry {
            name,
            path: relative,
            kind: kind(&metadata).to_string(),
            size: metadata.len(),
            sensitive: omnicode_sdk::tools::is_sensitive_file(&path),
        });
    }
    entries.sort_by(|a, b| match (a.kind.as_str(), b.kind.as_str()) {
        ("dir", "dir") => a.name.cmp(&b.name),
        ("dir", _) => std::cmp::Ordering::Less,
        (_, "dir") => std::cmp::Ordering::Greater,
        _ => a.name.cmp(&b.name),
    });
    envelope::ok(
        FsListResponse {
            path: fs::display_path(&scope.work_dir, &resolved),
            entries,
            truncated,
        },
        &req_id.0,
    )
}

/// `GET /api/v1/sessions/{id}/fs/file?path=` (read): one UTF-8 file.
pub async fn read(
    State(state): State<Arc<DaemonState>>,
    Extension(req_id): Extension<RequestId>,
    AuthExtract(auth): AuthExtract,
    AxumPath(id): AxumPath<String>,
    query: Result<Query<FsReadQuery>, QueryRejection>,
) -> Response {
    if let Err(response) = require(&auth, &req_id.0, Grant::Read) {
        return response;
    }
    let query = match parse_query(query, &req_id.0) {
        Ok(query) => query,
        Err(response) => return response,
    };
    let scope = match scope(&state, &id) {
        Ok(scope) => scope,
        Err(error) => return error.response(&req_id.0),
    };
    let resolved = match fs::allowed(&scope.policy, &query.path) {
        Ok(path) => path,
        Err(error) => return error.response(&req_id.0),
    };
    let metadata = match std::fs::metadata(&resolved) {
        Ok(metadata) => metadata,
        Err(error) => {
            return ApiError::new(
                ApiErrorCode::NotFound,
                format!("\"{}\": {error}", query.path),
            )
            .response(&req_id.0);
        }
    };
    if !metadata.is_file() {
        return ApiError::new(ApiErrorCode::InvalidRequest, "path is not a file")
            .response(&req_id.0);
    }
    if metadata.len() > MAX_READ_BYTES {
        return ApiError::new(
            ApiErrorCode::InvalidRequest,
            format!("file is larger than {MAX_READ_BYTES} bytes"),
        )
        .response(&req_id.0);
    }
    let bytes = match std::fs::read(&resolved) {
        Ok(bytes) => bytes,
        Err(error) => {
            return ApiError::new(
                ApiErrorCode::InvalidRequest,
                format!("read failed: {error}"),
            )
            .response(&req_id.0);
        }
    };
    let Ok(content) = String::from_utf8(bytes) else {
        return ApiError::new(
            ApiErrorCode::InvalidRequest,
            "file is not valid UTF-8 text (binary files are not served)",
        )
        .response(&req_id.0);
    };
    envelope::ok(
        FsReadResponse {
            path: fs::display_path(&scope.work_dir, &resolved),
            bytes: content.len(),
            content,
        },
        &req_id.0,
    )
}

/// `PUT /api/v1/sessions/{id}/fs/file` (interactive): write one UTF-8 file
/// atomically (temp file + rename).
pub async fn write(
    State(state): State<Arc<DaemonState>>,
    Extension(req_id): Extension<RequestId>,
    AuthExtract(auth): AuthExtract,
    AxumPath(id): AxumPath<String>,
    payload: Result<Json<FsWriteBody>, JsonRejection>,
) -> Response {
    if let Err(response) = require(&auth, &req_id.0, Grant::Interactive) {
        return response;
    }
    let body = match envelope::parse_json(payload, &req_id.0) {
        Ok(body) => body,
        Err(response) => return response,
    };
    if body.content.len() > MAX_WRITE_BYTES {
        return ApiError::new(
            ApiErrorCode::InvalidRequest,
            format!("content is larger than {MAX_WRITE_BYTES} bytes"),
        )
        .response(&req_id.0);
    }
    let scope = match scope(&state, &id) {
        Ok(scope) => scope,
        Err(error) => return error.response(&req_id.0),
    };
    let resolved = match fs::allowed(&scope.policy, &body.path) {
        Ok(path) => path,
        Err(error) => return error.response(&req_id.0),
    };
    if resolved.exists() && !body.overwrite {
        return ApiError::new(ApiErrorCode::Conflict, "file exists (send overwrite: true)")
            .response(&req_id.0);
    }
    if let Some(parent) = resolved.parent()
        && let Err(error) = std::fs::create_dir_all(parent)
    {
        return ApiError::new(
            ApiErrorCode::InvalidRequest,
            format!("cannot create parent directory: {error}"),
        )
        .response(&req_id.0);
    }
    let tmp = resolved.with_extension(format!("tmp-{}", std::process::id()));
    if let Err(error) = std::fs::write(&tmp, &body.content) {
        return ApiError::new(ApiErrorCode::Internal, format!("write failed: {error}"))
            .response(&req_id.0);
    }
    if let Err(error) = std::fs::rename(&tmp, &resolved) {
        let _ = std::fs::remove_file(&tmp);
        return ApiError::new(ApiErrorCode::Internal, format!("write failed: {error}"))
            .response(&req_id.0);
    }
    envelope::ok(
        FsWriteResponse {
            path: fs::display_path(&scope.work_dir, &resolved),
            bytes: body.content.len(),
        },
        &req_id.0,
    )
}
