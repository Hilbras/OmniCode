//! Route table for the generated OpenAPI document: daemon, auth and session
//! lifecycle routes (prompt/paging/approval routes live in `openapi_routes_actions`).
//! Grants, bodies, queries and response models mirror the handlers in `routes/`;
//! `tests/contract.rs` checks each typed response against the live daemon.

use crate::auth::Grant;
use crate::models::*;
use crate::openapi::{Access, Register, RouteSpec, register};
use crate::openapi_routes_actions::ACTION_ROUTES;
use crate::openapi_routes_parity::PARITY_ROUTES;
use crate::openapi_routes_plugins::PLUGIN_ROUTES;
use crate::openapi_routes_settings::SETTINGS_ROUTES;
use crate::openapi_routes_surfaces::SURFACE_ROUTES;
use crate::openapi_routes_terminals::TERMINAL_ROUTES;
use crate::routes::auth::ExchangeBody;
use crate::routes::sessions::{CreateBody, ForkBody, ListQuery, PatchBody};
use schemars::JsonSchema;

pub(crate) const NONE: Option<Register> = None;
pub(crate) const NO_ALT: Option<(u16, Register)> = None;
pub(crate) const CONFLICT: &[u16] = &[409];
pub(crate) const PUBLIC: Access = Access::Public;
pub(crate) const READ: Access = Access::Grant(Grant::Read);
pub(crate) const WRITE: Access = Access::Grant(Grant::Interactive);
pub(crate) const ADMIN: Access = Access::Grant(Grant::Admin);
pub(crate) const GET: &str = "get";
pub(crate) const POST: &str = "post";

pub(crate) const fn some<T: JsonSchema>() -> Option<Register> {
    Some(register::<T>)
}

// Positional builder for the const route table; each call mirrors one row.
#[allow(clippy::too_many_arguments)]
pub(crate) const fn r(
    method: &'static str,
    path: &'static str,
    summary: &'static str,
    access: Access,
    success: u16,
    body: Option<Register>,
    query: Option<Register>,
    response: Option<Register>,
    alt: Option<(u16, Register)>,
    errors: &'static [u16],
) -> RouteSpec {
    RouteSpec {
        method,
        path,
        summary,
        access,
        success,
        body,
        query,
        response,
        alt,
        errors,
    }
}

/// Daemon, auth and session lifecycle routes.
pub static ROUTES: &[RouteSpec] = &[
    r(
        GET,
        "/",
        "Bootstrap page exchanging the URL-fragment token (text/html)",
        PUBLIC,
        200,
        NONE,
        NONE,
        None,
        NO_ALT,
        &[],
    ),
    r(
        GET,
        "/healthz",
        "Health probe",
        PUBLIC,
        200,
        NONE,
        NONE,
        Some(register::<Health>),
        NO_ALT,
        &[],
    ),
    r(
        GET,
        "/api/v1/health",
        "Health probe (API path)",
        PUBLIC,
        200,
        NONE,
        NONE,
        Some(register::<Health>),
        NO_ALT,
        &[],
    ),
    r(
        POST,
        "/api/v1/auth/exchange",
        "Exchange a secret for a session cookie (read or interactive grant)",
        PUBLIC,
        200,
        some::<ExchangeBody>(),
        NONE,
        Some(register::<ExchangeResponse>),
        NO_ALT,
        &[401],
    ),
    r(
        GET,
        "/api/v1/auth/session",
        "Current identity, grant and credential kind",
        READ,
        200,
        NONE,
        NONE,
        Some(register::<SessionAuth>),
        NO_ALT,
        &[],
    ),
    r(
        POST,
        "/api/v1/auth/logout",
        "Revoke the session cookie",
        WRITE,
        200,
        NONE,
        NONE,
        Some(register::<LogoutResponse>),
        NO_ALT,
        &[],
    ),
    r(
        GET,
        "/api/v1/version",
        "Package, protocol and wire versions",
        READ,
        200,
        NONE,
        NONE,
        Some(register::<Version>),
        NO_ALT,
        &[],
    ),
    r(
        GET,
        "/api/v1/meta",
        "Versions, API flags, home, identity, grant",
        READ,
        200,
        NONE,
        NONE,
        Some(register::<Meta>),
        NO_ALT,
        &[],
    ),
    r(
        GET,
        "/api/v2/meta",
        "v2 routing skeleton metadata",
        READ,
        200,
        NONE,
        NONE,
        Some(register::<MetaV2>),
        NO_ALT,
        &[],
    ),
    r(
        POST,
        "/api/v1/shutdown",
        "Stop both listeners gracefully",
        ADMIN,
        202,
        NONE,
        NONE,
        Some(register::<Shutdown>),
        NO_ALT,
        &[],
    ),
    r(
        GET,
        "/api/v1/sessions",
        "List sessions (archived hidden unless include_archived)",
        READ,
        200,
        NONE,
        some::<ListQuery>(),
        Some(register::<SessionListResponse>),
        NO_ALT,
        &[],
    ),
    r(
        GET,
        "/api/v2/sessions",
        "List sessions (v2)",
        READ,
        200,
        NONE,
        some::<ListQuery>(),
        Some(register::<SessionListResponse>),
        NO_ALT,
        &[],
    ),
    r(
        POST,
        "/api/v1/sessions",
        "Create a session",
        WRITE,
        201,
        some::<CreateBody>(),
        NONE,
        Some(register::<SessionResponse>),
        NO_ALT,
        &[],
    ),
    r(
        GET,
        "/api/v1/sessions/{id}",
        "Session view (meta + runtime state)",
        READ,
        200,
        NONE,
        NONE,
        Some(register::<SessionResponse>),
        NO_ALT,
        &[],
    ),
    r(
        "patch",
        "/api/v1/sessions/{id}",
        "Patch title, profile, model, permission or plan mode",
        WRITE,
        200,
        some::<PatchBody>(),
        NONE,
        Some(register::<SessionResponse>),
        NO_ALT,
        &[],
    ),
    r(
        "delete",
        "/api/v1/sessions/{id}",
        "Delete a session directory",
        WRITE,
        200,
        NONE,
        NONE,
        Some(register::<DeletedResponse>),
        NO_ALT,
        CONFLICT,
    ),
    r(
        POST,
        "/api/v1/sessions/{id}/archive",
        "Archive a session (durable note)",
        WRITE,
        200,
        NONE,
        NONE,
        Some(register::<SessionEventResponse>),
        NO_ALT,
        &[],
    ),
    r(
        POST,
        "/api/v1/sessions/{id}/restore",
        "Restore an archived session",
        WRITE,
        200,
        NONE,
        NONE,
        Some(register::<SessionEventResponse>),
        NO_ALT,
        &[],
    ),
    r(
        POST,
        "/api/v2/sessions/{id}/archive",
        "Archive a session (v2)",
        WRITE,
        200,
        NONE,
        NONE,
        Some(register::<SessionEventResponse>),
        NO_ALT,
        &[],
    ),
    r(
        POST,
        "/api/v2/sessions/{id}/restore",
        "Restore an archived session (v2)",
        WRITE,
        200,
        NONE,
        NONE,
        Some(register::<SessionEventResponse>),
        NO_ALT,
        &[],
    ),
    r(
        POST,
        "/api/v1/sessions/{id}/fork",
        "Fork a session at a sequence",
        WRITE,
        200,
        some::<ForkBody>(),
        NONE,
        Some(register::<SessionResponse>),
        NO_ALT,
        &[],
    ),
    r(
        POST,
        "/api/v1/sessions/{id}/undo",
        "Undo the last turn",
        WRITE,
        200,
        NONE,
        NONE,
        Some(register::<UndoResponse>),
        NO_ALT,
        &[],
    ),
];

/// Every route, in table order.
pub fn routes() -> impl Iterator<Item = &'static RouteSpec> {
    ROUTES
        .iter()
        .chain(ACTION_ROUTES)
        .chain(SETTINGS_ROUTES)
        .chain(SURFACE_ROUTES)
        .chain(PLUGIN_ROUTES)
        .chain(TERMINAL_ROUTES)
        .chain(PARITY_ROUTES)
}
