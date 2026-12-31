//! Success envelope `{ok, data, request_id}` and JSON body parsing that maps
//! axum rejections to the structured error envelope.

use axum::extract::rejection::JsonRejection;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Map, Value};

use crate::error::{ApiError, ApiErrorCode};

/// `200 OK` success envelope.
pub fn ok<T: Serialize>(data: T, request_id: &str) -> Response {
    ok_status(StatusCode::OK, data, request_id)
}

/// Success envelope with an explicit status code.
pub fn ok_status<T: Serialize>(status: StatusCode, data: T, request_id: &str) -> Response {
    let mut body = Map::new();
    body.insert("ok".to_string(), Value::Bool(true));
    body.insert(
        "data".to_string(),
        serde_json::to_value(data).unwrap_or(Value::Null),
    );
    body.insert(
        "request_id".to_string(),
        Value::String(request_id.to_string()),
    );
    let mut response = axum::Json(Value::Object(body)).into_response();
    *response.status_mut() = status;
    response
}

/// Parse a JSON body, mapping axum rejections to the error envelope.
pub fn parse_json<T: DeserializeOwned>(
    payload: Result<axum::Json<T>, JsonRejection>,
    request_id: &str,
) -> Result<T, Response> {
    match payload {
        Ok(axum::Json(value)) => Ok(value),
        Err(rejection) => {
            let status = rejection.status();
            let error = if status == StatusCode::PAYLOAD_TOO_LARGE {
                ApiError::new(ApiErrorCode::BodyTooLarge, "request body is too large")
            } else if status == StatusCode::UNSUPPORTED_MEDIA_TYPE {
                ApiError::new(
                    ApiErrorCode::InvalidRequest,
                    "expected a JSON request body (content-type: application/json)",
                )
            } else {
                ApiError::new(ApiErrorCode::InvalidJson, "invalid JSON request body")
            };
            Err(error.response(request_id))
        }
    }
}
