//! Skill routes (spec 0025d R38): the catalog for a working directory, one
//! skill's body, and rendering an activation through the SDK catalog.

use std::path::PathBuf;
use std::sync::Arc;

use axum::extract::rejection::{JsonRejection, QueryRejection};
use axum::extract::{Path as AxumPath, Query, State};
use axum::response::Response;
use axum::{Extension, Json};
use omnicode_sdk::skills::catalog::SkillSummary;
use omnicode_sdk::skills::{ActivateError, Skill};

use crate::admission::RequestId;
use crate::auth::{AuthExtract, Grant};
use crate::envelope;
use crate::error::{ApiError, ApiErrorCode};
use crate::models::{
    CwdQuery, SkillActivateBody, SkillActivation, SkillDetail, SkillView, SkillsResponse,
};
use crate::routes::{parse_query, require};
use crate::service::map_sdk_error;
use crate::state::DaemonState;

fn skill_view(summary: SkillSummary) -> SkillView {
    SkillView {
        name: summary.name,
        description: summary.description,
        when_to_use: summary.when_to_use,
        source: summary.source,
        trust: summary.trust,
        path: summary.path,
        disable_model_invocation: summary.disable_model_invocation,
    }
}

fn view_of(skill: &Skill) -> SkillView {
    skill_view(SkillSummary::from(skill))
}

fn resolve_cwd(state: &DaemonState, cwd: Option<String>) -> Result<PathBuf, ApiError> {
    let cwd = cwd
        .filter(|cwd| !cwd.trim().is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| state.home.clone());
    if !cwd.is_dir() {
        return Err(ApiError::new(
            ApiErrorCode::InvalidRequest,
            format!("cwd is not a directory: {}", cwd.display()),
        ));
    }
    Ok(cwd)
}

fn catalog(
    state: &DaemonState,
    cwd: &std::path::Path,
) -> Result<omnicode_sdk::skills::Catalog, ApiError> {
    state
        .sessions
        .harness()
        .skills_catalog(cwd)
        .map_err(map_sdk_error)
}

/// `GET /api/v1/skills?cwd=…` (read): the policy-filtered catalog.
pub async fn list(
    State(state): State<Arc<DaemonState>>,
    Extension(req_id): Extension<RequestId>,
    AuthExtract(auth): AuthExtract,
    query: Result<Query<CwdQuery>, QueryRejection>,
) -> Response {
    if let Err(response) = require(&auth, &req_id.0, Grant::Read) {
        return response;
    }
    let query = match parse_query(query, &req_id.0) {
        Ok(query) => query,
        Err(response) => return response,
    };
    let cwd = match resolve_cwd(&state, query.cwd) {
        Ok(cwd) => cwd,
        Err(error) => return error.response(&req_id.0),
    };
    match catalog(&state, &cwd) {
        Ok(catalog) => {
            let skills = catalog.list().iter().map(view_of).collect();
            envelope::ok(
                SkillsResponse {
                    skills,
                    cwd: cwd.display().to_string(),
                },
                &req_id.0,
            )
        }
        Err(error) => error.response(&req_id.0),
    }
}

/// `GET /api/v1/skills/{name}?cwd=…` (read): one skill with its body.
pub async fn detail(
    State(state): State<Arc<DaemonState>>,
    Extension(req_id): Extension<RequestId>,
    AuthExtract(auth): AuthExtract,
    AxumPath(name): AxumPath<String>,
    query: Result<Query<CwdQuery>, QueryRejection>,
) -> Response {
    if let Err(response) = require(&auth, &req_id.0, Grant::Read) {
        return response;
    }
    let query = match parse_query(query, &req_id.0) {
        Ok(query) => query,
        Err(response) => return response,
    };
    let cwd = match resolve_cwd(&state, query.cwd) {
        Ok(cwd) => cwd,
        Err(error) => return error.response(&req_id.0),
    };
    let catalog = match catalog(&state, &cwd) {
        Ok(catalog) => catalog,
        Err(error) => return error.response(&req_id.0),
    };
    let Some(skill) = catalog.get(&name) else {
        return ApiError::new(ApiErrorCode::NotFound, format!("unknown skill '{name}'"))
            .response(&req_id.0);
    };
    envelope::ok(
        SkillDetail {
            skill: view_of(skill),
            body: skill.body.clone(),
        },
        &req_id.0,
    )
}

/// `POST /api/v1/skills/{name}/activate` (interactive): render an activation
/// as the user-slash trigger; nothing is persisted.
pub async fn activate(
    State(state): State<Arc<DaemonState>>,
    Extension(req_id): Extension<RequestId>,
    AuthExtract(auth): AuthExtract,
    AxumPath(name): AxumPath<String>,
    payload: Result<Json<SkillActivateBody>, JsonRejection>,
) -> Response {
    if let Err(response) = require(&auth, &req_id.0, Grant::Interactive) {
        return response;
    }
    let body = match envelope::parse_json(payload, &req_id.0) {
        Ok(body) => body,
        Err(response) => return response,
    };
    let cwd = match resolve_cwd(&state, body.cwd) {
        Ok(cwd) => cwd,
        Err(error) => return error.response(&req_id.0),
    };
    let catalog = match catalog(&state, &cwd) {
        Ok(catalog) => catalog,
        Err(error) => return error.response(&req_id.0),
    };
    match catalog.try_activate(&name, &body.args, "user-slash") {
        Ok(activation) => envelope::ok(
            SkillActivation {
                activation: activation.record,
                text: activation.block,
            },
            &req_id.0,
        ),
        Err(ActivateError::NotFound(_)) => {
            ApiError::new(ApiErrorCode::NotFound, format!("unknown skill '{name}'"))
                .response(&req_id.0)
        }
        Err(ActivateError::ModelInvocationDisabled(_)) => ApiError::new(
            ApiErrorCode::InvalidRequest,
            format!("skill '{name}' cannot be triggered by the model"),
        )
        .response(&req_id.0),
    }
}
