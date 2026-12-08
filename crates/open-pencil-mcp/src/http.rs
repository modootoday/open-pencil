use std::io::Read;
use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::{self, JoinHandle};

use open_pencil_core::DocumentEngine;
use open_pencil_lua::PluginHostApi;
use serde_json::{Value, json};
use tiny_http_dh::{Header, Method, Request, Response, Server, StatusCode};

use crate::McpServer;

const MAX_HTTP_BODY_BYTES: usize = 4 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TokenScope {
    Mcp,
    Rpc,
    Files,
}

impl TokenScope {
    /// Parses a comma-separated or single token scope identifier (`mcp`, `rpc`, `files`).
    pub fn parse(raw: &str) -> Result<Self, String> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "mcp" => Ok(Self::Mcp),
            "rpc" => Ok(Self::Rpc),
            "files" => Ok(Self::Files),
            other => Err(format!("unknown token scope `{other}`")),
        }
    }
}

#[derive(Debug, Clone)]
pub struct ScopedToken {
    pub token: String,
    pub scopes: Vec<TokenScope>,
}

#[derive(Debug, Clone)]
pub struct HttpServerConfig {
    pub bind_addr: SocketAddr,
    pub allow_non_loopback: bool,
    pub tokens: Vec<ScopedToken>,
}

impl HttpServerConfig {
    #[must_use]
    pub fn loopback_default(port: u16) -> Self {
        Self {
            bind_addr: SocketAddr::from(([127, 0, 0, 1], port)),
            allow_non_loopback: false,
            tokens: Vec::new(),
        }
    }
}

#[derive(Debug)]
pub enum HttpServerError {
    NonLoopbackForbidden(SocketAddr),
    Bind(String),
}

impl core::fmt::Display for HttpServerError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::NonLoopbackForbidden(addr) => {
                write!(f, "non-loopback HTTP bind forbidden without opt-in: {addr}")
            }
            Self::Bind(msg) => write!(f, "failed to bind HTTP MCP server: {msg}"),
        }
    }
}

impl std::error::Error for HttpServerError {}

pub struct HttpServerHandle {
    addr: SocketAddr,
    stop: Arc<AtomicBool>,
    server: Arc<Server>,
    join: Option<JoinHandle<()>>,
}

impl HttpServerHandle {
    #[must_use]
    pub const fn addr(&self) -> SocketAddr {
        self.addr
    }

    pub fn shutdown(mut self) {
        self.stop.store(true, Ordering::SeqCst);
        self.server.unblock();
        if let Some(handle) = self.join.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for HttpServerHandle {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        self.server.unblock();
        if let Some(handle) = self.join.take() {
            let _ = handle.join();
        }
    }
}

/// Starts a background synchronous Streamable HTTP server for `GET /health` and `POST /mcp`.
pub fn start_http_server<D: DocumentEngine + 'static, P: PluginHostApi + 'static>(
    mcp: Arc<McpServer<D, P>>,
    config: HttpServerConfig,
) -> Result<HttpServerHandle, HttpServerError> {
    if !config.allow_non_loopback && !config.bind_addr.ip().is_loopback() {
        return Err(HttpServerError::NonLoopbackForbidden(config.bind_addr));
    }

    let server = Arc::new(
        Server::http(config.bind_addr).map_err(|err| HttpServerError::Bind(err.to_string()))?,
    );
    let addr = server.server_addr().to_ip().unwrap_or(config.bind_addr);
    let stop = Arc::new(AtomicBool::new(false));
    let tokens = Arc::new(config.tokens);

    let loop_server = Arc::clone(&server);
    let loop_stop = Arc::clone(&stop);
    let loop_tokens = Arc::clone(&tokens);

    let join = thread::spawn(move || {
        while !loop_stop.load(Ordering::SeqCst) {
            match loop_server.recv() {
                Ok(req) => {
                    if loop_stop.load(Ordering::SeqCst) {
                        let _ = req.respond(Response::empty(StatusCode(503)));
                        break;
                    }
                    handle_single_request(req, &mcp, &loop_tokens);
                }
                Err(_) => break,
            }
        }
    });

    Ok(HttpServerHandle {
        addr,
        stop,
        server,
        join: Some(join),
    })
}

/// Runs the synchronous Streamable HTTP server on the current thread until unblocked/stopped.
pub fn serve_http_blocking<D: DocumentEngine + 'static, P: PluginHostApi + 'static>(
    mcp: Arc<McpServer<D, P>>,
    config: HttpServerConfig,
) -> Result<(), HttpServerError> {
    let mut handle = start_http_server(mcp, config)?;
    if let Some(join) = handle.join.take() {
        let _ = join.join();
    }
    Ok(())
}

fn handle_single_request<D: DocumentEngine, P: PluginHostApi>(
    mut req: Request,
    mcp: &McpServer<D, P>,
    tokens: &[ScopedToken],
) {
    let url = req.url().split('?').next().unwrap_or("").to_owned();
    if url == "/health" {
        if req.method() != &Method::Get {
            let _ = req.respond(json_error_response(
                405,
                "method not allowed (use GET /health)",
            ));
            return;
        }
        let body = json!({
            "status": "ok",
            "version": env!("CARGO_PKG_VERSION"),
        })
        .to_string();
        let mut resp = Response::from_string(body).with_status_code(StatusCode(200));
        if let Ok(header) = Header::from_bytes("Content-Type", "application/json") {
            resp = resp.with_header(header);
        }
        let _ = req.respond(resp);
        return;
    }
    if url != "/mcp" {
        let _ = req.respond(json_error_response(404, "not found"));
        return;
    }
    if req.method() != &Method::Post {
        let _ = req.respond(json_error_response(
            405,
            "method not allowed (use POST /mcp)",
        ));
        return;
    }

    let authed_scopes = if !tokens.is_empty() {
        let auth_header = req
            .headers()
            .iter()
            .find(|h| h.field.equiv("Authorization"))
            .map(|h| h.value.as_str());
        let Some(token_entry) = authorize_bearer(auth_header, tokens) else {
            let _ = req.respond(json_error_response(401, "unauthorized"));
            return;
        };
        if !token_entry.scopes.contains(&TokenScope::Mcp)
            && !token_entry.scopes.contains(&TokenScope::Rpc)
        {
            let _ = req.respond(json_error_response(
                403,
                "insufficient token scope (`mcp` or `rpc` required)",
            ));
            return;
        }
        Some(token_entry.scopes.as_slice())
    } else {
        None
    };

    let body = match read_limited_body(&mut req, MAX_HTTP_BODY_BYTES) {
        Ok(b) => b,
        Err(BodyReadError::TooLarge) => {
            let _ = req.respond(json_error_response(413, "request body too large"));
            return;
        }
        Err(BodyReadError::Io(msg)) => {
            let _ = req.respond(json_error_response(400, &msg));
            return;
        }
    };

    if let Some(scopes) = authed_scopes
        && let Ok(parsed) = serde_json::from_str::<Value>(&body)
        && parsed.get("method").and_then(Value::as_str) == Some("resources/read")
        && !scopes.contains(&TokenScope::Files)
        && !scopes.contains(&TokenScope::Mcp)
    {
        let _ = req.respond(json_error_response(
            403,
            "insufficient token scope (`files` or `mcp` required for resources/read)",
        ));
        return;
    }

    match mcp.handle_line(&body) {
        Some(reply) => {
            let mut r = Response::from_string(reply).with_status_code(StatusCode(200));
            if let Ok(header) = Header::from_bytes("Content-Type", "application/json") {
                r = r.with_header(header);
            }
            let _ = req.respond(r);
        }
        None => {
            let _ = req.respond(Response::empty(StatusCode(202)));
        }
    }
}

enum BodyReadError {
    TooLarge,
    Io(String),
}

fn read_limited_body(req: &mut Request, limit: usize) -> Result<String, BodyReadError> {
    let reader = req.as_reader();
    let mut limited = reader.take((limit + 1) as u64);
    let mut buf = Vec::new();
    limited
        .read_to_end(&mut buf)
        .map_err(|err| BodyReadError::Io(err.to_string()))?;
    if buf.len() > limit {
        return Err(BodyReadError::TooLarge);
    }
    String::from_utf8(buf).map_err(|err| BodyReadError::Io(format!("invalid UTF-8 body: {err}")))
}

fn json_error_response(code: u16, message: &str) -> Response<std::io::Cursor<Vec<u8>>> {
    let body = json!({ "error": message }).to_string();
    let mut resp = Response::from_string(body).with_status_code(StatusCode(code));
    if let Ok(header) = Header::from_bytes("Content-Type", "application/json") {
        resp = resp.with_header(header);
    }
    resp
}

fn authorize_bearer<'a>(
    header: Option<&str>,
    tokens: &'a [ScopedToken],
) -> Option<&'a ScopedToken> {
    let raw = header?;
    let provided = raw.strip_prefix("Bearer ")?.trim();
    tokens
        .iter()
        .find(|entry| constant_time_eq(provided.as_bytes(), entry.token.as_bytes()))
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (&x, &y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}
