//! Protocol simulation helper: drive scripted HTTP + WebSocket flows against
//! a live daemon and capture the redacted transcript as a cassette.

use std::collections::HashMap;
use std::time::Duration;

use serde_json::Value;

use super::cassette::{CASSETTE_VERSION, Cassette, Redactor, Step};
use super::ws::WsClient;
use super::{HttpRequest, TestDaemon, send, start_daemon};

const WAIT: Duration = Duration::from_secs(3);
/// Silence window that ends a `ws_drain`.
const QUIET: Duration = Duration::from_millis(400);

pub struct Sim {
    pub daemon: TestDaemon,
    redactor: Redactor,
    cassette: Cassette,
    sockets: HashMap<String, WsClient>,
}

impl Sim {
    pub async fn start(name: &str) -> Self {
        let daemon = start_daemon().await;
        let redactor = Redactor::new(daemon.token(), &daemon.home_dir());
        Self {
            daemon,
            redactor,
            cassette: Cassette {
                version: CASSETTE_VERSION,
                name: name.into(),
                steps: Vec::new(),
            },
            sockets: HashMap::new(),
        }
    }

    /// Real session id for the n-th session (recorded as `<session:n>`).
    pub fn session(&self, n: usize) -> &str {
        &self.redactor.sessions()[n - 1]
    }

    /// Authenticated HTTP request as `client`; records the exchange and
    /// returns the envelope `data` (or `error`) object.
    pub async fn http(
        &mut self,
        client: &str,
        method: &str,
        path: &str,
        body: Option<Value>,
    ) -> Value {
        let mut request = HttpRequest::new(method, path)
            .bearer(self.daemon.token())
            .header("x-omnicode-client-id", client)
            .header("x-omnicode-client-name", client)
            .header("x-omnicode-client-ui-mode", "web");
        if let Some(body) = &body {
            request = request.json_body(body);
        }
        let response = send(&self.daemon, request).await;
        let envelope = response.json();
        let payload = if envelope["ok"] == Value::Bool(true) {
            envelope["data"].clone()
        } else {
            envelope["error"].clone()
        };
        self.redactor.learn(&payload);
        self.cassette.steps.push(Step::Http {
            client: client.into(),
            method: method.into(),
            path: self.redactor.normalize(path),
            body: body.map(|body| self.redactor.redact(&body)),
            status: response.status,
            response: self.redactor.redact(&payload),
        });
        payload
    }

    /// Open a ticket-authenticated WebSocket as `client`.
    pub async fn ws_connect(&mut self, client: &str) {
        let ticket = WsClient::ticket(&self.daemon, self.daemon.token(), Some(client)).await;
        let mut socket = WsClient::connect_ticket(&self.daemon, &ticket)
            .await
            .expect("ws upgrade");
        socket.ready().await;
        self.sockets.insert(client.into(), socket);
    }

    pub async fn ws_send(&mut self, client: &str, frame: Value) {
        let redacted = self.redactor.redact(&frame);
        self.cassette.steps.push(Step::WsSend {
            client: client.into(),
            frame: redacted,
        });
        self.socket(client).send_json(&frame).await;
    }

    /// Receive one frame (or `None` after `timeout`), recording it.
    pub async fn ws_recv(&mut self, client: &str, timeout: Duration) -> Option<Value> {
        let frame = self.socket(client).recv_json(timeout).await?;
        let redacted = self.redactor.redact(&frame);
        self.cassette.steps.push(Step::WsRecv {
            client: client.into(),
            frame: redacted,
        });
        Some(frame)
    }

    /// Receive until a frame of `frame_type`; intermediate frames are recorded.
    pub async fn ws_expect(&mut self, client: &str, frame_type: &str) -> Value {
        loop {
            let frame = self
                .ws_recv(client, WAIT)
                .await
                .unwrap_or_else(|| panic!("expected a '{frame_type}' frame"));
            if frame["type"] == frame_type {
                return frame;
            }
        }
    }

    /// Receive until an `event` frame of `kind`.
    pub async fn ws_expect_event(&mut self, client: &str, kind: &str) -> Value {
        loop {
            let frame = self
                .ws_recv(client, WAIT)
                .await
                .unwrap_or_else(|| panic!("expected a '{kind}' event"));
            if frame["type"] == "event" && frame["event"]["kind"] == kind {
                return frame;
            }
        }
    }

    /// Record every frame until the stream is quiet for a short window.
    pub async fn ws_drain(&mut self, client: &str) {
        while self.ws_recv(client, QUIET).await.is_some() {}
    }

    pub fn finish(self) -> Cassette {
        self.cassette
    }

    fn socket(&mut self, client: &str) -> &mut WsClient {
        self.sockets
            .get_mut(client)
            .unwrap_or_else(|| panic!("no WebSocket for client '{client}'"))
    }
}
