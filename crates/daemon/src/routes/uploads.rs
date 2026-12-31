//! Session upload routes (spec 0025e R44): base64 upload with a bounded store,
//! a listing, and an octet-stream download by id.

use std::sync::Arc;

use axum::extract::rejection::JsonRejection;
use axum::extract::{Path as AxumPath, State};
use axum::http::header;
use axum::response::{IntoResponse, Response};
use axum::{Extension, Json};

use crate::admission::RequestId;
use crate::auth::{AuthExtract, Grant};
use crate::envelope;
use crate::error::{ApiError, ApiErrorCode};
use crate::models::{UploadBody, UploadView, UploadsResponse};

/// Build the API view of one stored upload entry.
fn upload_view(session_id: &str, entry: &serde_json::Value) -> Option<UploadView> {
    let id = entry.get("id")?.as_str()?.to_string();
    Some(UploadView {
        path: format!("/api/v1/sessions/{session_id}/uploads/{id}"),
        name: entry.get("name")?.as_str()?.to_string(),
        bytes: entry.get("bytes")?.as_u64()? as usize,
        id,
    })
}
use crate::routes::require;
use crate::service::uploads;
use crate::state::DaemonState;

/// Decoded bytes that fit the daemon's request-body limit once base64-encoded
/// (plus room for the JSON envelope and name).
fn upload_cap(max_body_bytes: usize) -> usize {
    max_body_bytes
        .saturating_sub(4096)
        .saturating_mul(3)
        .checked_div(4)
        .unwrap_or(0)
        .min(uploads::MAX_UPLOAD_BYTES)
}

/// `POST /api/v1/sessions/{id}/uploads` (interactive): store a base64 file.
pub async fn add(
    State(state): State<Arc<DaemonState>>,
    Extension(req_id): Extension<RequestId>,
    AuthExtract(auth): AuthExtract,
    AxumPath(id): AxumPath<String>,
    payload: Result<Json<UploadBody>, JsonRejection>,
) -> Response {
    if let Err(response) = require(&auth, &req_id.0, Grant::Interactive) {
        return response;
    }
    let body = match envelope::parse_json(payload, &req_id.0) {
        Ok(body) => body,
        Err(response) => return response,
    };
    // Uploads belong to a real session.
    if let Err(error) = state.sessions.runtime(&id) {
        return error.response(&req_id.0);
    }
    let cap = upload_cap(state.max_body_bytes);
    if cap == 0 {
        return ApiError::new(
            ApiErrorCode::InvalidRequest,
            "daemon max_body_bytes is too small for uploads",
        )
        .response(&req_id.0);
    }
    // base64 decodes to 3/4 of its length; refuse here so the response is a
    // clean 400 instead of the admission layer closing the socket.
    if body.data_base64.len() / 4 * 3 > cap + 3 {
        return ApiError::new(
            ApiErrorCode::InvalidRequest,
            format!("upload is larger than {cap} bytes (raise [daemon].max_body_bytes)"),
        )
        .response(&req_id.0);
    }
    match uploads::add(&state.home, &id, &body.name, &body.data_base64) {
        Ok(entry) => match upload_view(&id, &entry) {
            Some(view) => envelope::ok(view, &req_id.0),
            None => ApiError::new(ApiErrorCode::Internal, "stored upload is malformed")
                .response(&req_id.0),
        },
        Err(error) => error.response(&req_id.0),
    }
}

/// `GET /api/v1/sessions/{id}/uploads` (read): stored uploads.
pub async fn list(
    State(state): State<Arc<DaemonState>>,
    Extension(req_id): Extension<RequestId>,
    AuthExtract(auth): AuthExtract,
    AxumPath(id): AxumPath<String>,
) -> Response {
    if let Err(response) = require(&auth, &req_id.0, Grant::Read) {
        return response;
    }
    if let Err(error) = state.sessions.runtime(&id) {
        return error.response(&req_id.0);
    }
    let uploads: Vec<UploadView> = uploads::list(&state.home, &id)
        .iter()
        .filter_map(|entry| upload_view(&id, entry))
        .collect();
    envelope::ok(UploadsResponse { uploads }, &req_id.0)
}

/// `GET /api/v1/sessions/{id}/uploads/{upload}` (read): the raw bytes.
pub async fn download(
    State(state): State<Arc<DaemonState>>,
    Extension(req_id): Extension<RequestId>,
    AuthExtract(auth): AuthExtract,
    AxumPath((id, upload)): AxumPath<(String, String)>,
) -> Response {
    if let Err(response) = require(&auth, &req_id.0, Grant::Read) {
        return response;
    }
    if let Err(error) = state.sessions.runtime(&id) {
        return error.response(&req_id.0);
    }
    match uploads::read(&state.home, &id, &upload) {
        Some((name, bytes)) => {
            let disposition = format!("attachment; filename=\"{}\"", name.replace('"', ""));
            (
                [
                    (header::CONTENT_TYPE, "application/octet-stream"),
                    (header::CONTENT_DISPOSITION, disposition.as_str()),
                ],
                bytes,
            )
                .into_response()
        }
        None => ApiError::new(ApiErrorCode::NotFound, format!("unknown upload '{upload}'"))
            .response(&req_id.0),
    }
}
