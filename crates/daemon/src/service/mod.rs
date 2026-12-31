//! Daemon service layer: session runtimes and the approval/question broker.

pub mod broker;
mod broker_respond;
mod broker_wait;
pub mod connections;
pub mod debug;
pub mod fs;
pub mod gui_store;
pub mod mcp;
pub mod mcp_auth;
pub mod plugins;
pub mod providers;
pub mod providers_edit;
pub mod providers_view;
pub mod sessions;
pub mod sessions_actions;
pub mod settings;
pub mod surfaces;
pub mod terminals;
pub mod uploads;
pub mod workspaces;

pub use broker::{ApprovalView, Broker, QuestionView, RespondError, parse_answers};
pub use sessions::{SessionRuntime, SessionService, ask_question_recorded, map_sdk_error};
pub use sessions_actions::{PromptResult, WriterLease};
