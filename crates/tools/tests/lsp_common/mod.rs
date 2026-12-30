//! Shared helpers and fake LSP ports for the tools `Lsp` tests.

#![allow(dead_code)]

use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use omnicode_tools::contract::{CallRequest, LspPort, LspRequest, LspResult, ToolContext};
use omnicode_tools::{Registry, Scheduler, builtins};
use serde_json::Value;

pub struct FakePort {
    pub seen: Mutex<Vec<LspRequest>>,
    pub response: Result<LspResult, String>,
}

#[async_trait]
impl LspPort for FakePort {
    async fn request(&self, request: LspRequest) -> Result<LspResult, String> {
        self.seen.lock().unwrap().push(request);
        self.response.clone()
    }
}

pub struct PendingPort;

#[async_trait]
impl LspPort for PendingPort {
    async fn request(&self, _request: LspRequest) -> Result<LspResult, String> {
        std::future::pending::<()>().await;
        Ok(LspResult {
            text: String::new(),
            server: String::new(),
            language: String::new(),
            count: 0,
            truncated: false,
        })
    }
}

pub fn registry() -> Arc<Registry> {
    Arc::new(builtins::registry())
}

pub async fn run(ctx: &ToolContext, args: Value) -> omnicode_tools::ToolResult {
    Scheduler::new()
        .run_one(
            &registry(),
            &CallRequest {
                call_id: "lsp-1".into(),
                name: "Lsp".into(),
                args,
            },
            ctx,
        )
        .await
}

pub fn fixture() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join("src")).unwrap();
    std::fs::write(dir.path().join("src/lib.rs"), "fn main() {}\n").unwrap();
    std::fs::write(dir.path().join(".env"), "SECRET=1\n").unwrap();
    dir
}

pub fn ok_port() -> (Arc<FakePort>, ToolContext, tempfile::TempDir) {
    let dir = fixture();
    let port = Arc::new(FakePort {
        seen: Mutex::new(Vec::new()),
        response: Ok(LspResult {
            text: "Diagnostics for src/lib.rs (1):\n  1:1 error: fake [rust E1]".into(),
            server: "rust".into(),
            language: "rust".into(),
            count: 1,
            truncated: false,
        }),
    });
    let ctx = ToolContext::new(dir.path()).with_lsp_port(port.clone());
    (port, ctx, dir)
}
