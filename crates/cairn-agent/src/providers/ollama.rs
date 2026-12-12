//! Ollama adapter: a model that runs on this machine, no account.
//!
//! Checked against the Ollama documentation on 2026-12-12:
//! [chat](https://docs.ollama.com/api/chat),
//! [list models](https://docs.ollama.com/api/tags).
//!
//! - Server: `http://127.0.0.1:11434`. Only a loopback IP address is ever
//!   contacted: [`Ollama::at`] and `CAIRN_OLLAMA_ADDR` refuse anything else,
//!   and the HTTP client follows no redirect and uses no proxy.
//! - Installed models: `GET /api/tags` returns `{"models":[{"name":...}]}`.
//!   Detect is `Ready` when the server answers and lists at least one model.
//! - Call: `POST /api/chat` with `{"model", "messages", "stream": false,
//!   "format": <JSON Schema>}`; the answer is `message.content`, a JSON text
//!   that is parsed and checked against the schema's `type` and `required`.
//! - Model: [`Request::model`] (the caller reads it from `.cairn/config.toml`),
//!   else the first model in `/api/tags`.
//! - Effort and the repository are ignored: nothing runs in a directory.

use std::net::{IpAddr, SocketAddr};
use std::time::Duration;

use serde_json::{Value, json};

use crate::{
    AgentError, BoxFuture, Detection, MAX_PROMPT_BYTES, Provider, Request, Response, Status,
};

/// Provider id.
pub const ID: &str = "ollama";
/// Provider name.
pub const NAME: &str = "Ollama";
/// Environment variable that overrides the address; it must be a loopback
/// `ip:port`.
pub const ADDR_ENV: &str = "CAIRN_OLLAMA_ADDR";
/// Default server address.
pub const DEFAULT_ADDR: &str = "127.0.0.1:11434";
/// Largest context window Cairn asks Ollama for, in tokens.
pub const MAX_NUM_CTX: usize = 131_072;
/// Time allowed for listing models.
pub const DETECT_TIMEOUT: Duration = Duration::from_secs(5);

/// The Ollama provider at [`DEFAULT_ADDR`], or at `CAIRN_OLLAMA_ADDR` when it
/// is set. A non-loopback value is not used: detect reports it as an error.
pub fn provider() -> Box<dyn Provider> {
    let addr = match std::env::var(ADDR_ENV) {
        Ok(v) => Ollama::at(&v),
        Err(_) => Ollama::at(DEFAULT_ADDR),
    };
    Box::new(addr.unwrap_or_else(|e| Ollama { addr: Err(e) }))
}

/// Calls to Ollama run one at a time across the process.
static GATE: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// Why an Ollama address was refused.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum AddrError {
    /// Not an IP address and port.
    #[error("the Ollama address must be an IP address and port")]
    NotIpPort,
    /// An address that is not on this machine.
    #[error("Cairn only talks to Ollama on a loopback address")]
    NotLoopback,
}

/// The Ollama provider. Calls run one at a time.
#[derive(Debug, Clone)]
pub struct Ollama {
    addr: Result<SocketAddr, AddrError>,
}

impl Ollama {
    /// A provider at `addr`, an `ip:port` whose IP is a loopback address.
    /// Host names are refused so that no lookup can lead off the machine.
    pub fn at(addr: &str) -> Result<Self, AddrError> {
        let sock: SocketAddr = addr.trim().parse().map_err(|_| AddrError::NotIpPort)?;
        if !is_loopback(sock.ip()) {
            return Err(AddrError::NotLoopback);
        }
        Ok(Ollama { addr: Ok(sock) })
    }
}

fn is_loopback(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => v4.is_loopback(),
        IpAddr::V6(v6) => v6.is_loopback() || v6.to_ipv4_mapped().is_some_and(|v| v.is_loopback()),
    }
}

/// What a failed HTTP exchange was.
enum HttpError {
    Unreachable,
    Timeout,
    Other(String),
}

fn agent(timeout: Duration) -> ureq::Agent {
    ureq::Agent::config_builder()
        .proxy(None)
        .max_redirects(0)
        .http_status_as_error(false)
        .timeout_global(Some(timeout))
        .build()
        .into()
}

fn classify(e: ureq::Error) -> HttpError {
    match e {
        ureq::Error::Timeout(_) => HttpError::Timeout,
        ureq::Error::ConnectionFailed => HttpError::Unreachable,
        ureq::Error::Io(io) if io.kind() == std::io::ErrorKind::ConnectionRefused => {
            HttpError::Unreachable
        }
        other => HttpError::Other(other.to_string()),
    }
}

/// Sends the request and returns the status and parsed JSON body.
fn exchange(
    addr: SocketAddr,
    path: &str,
    body: Option<&Value>,
    timeout: Duration,
) -> Result<(u16, Value), HttpError> {
    let url = format!("http://{addr}{path}");
    let agent = agent(timeout);
    let mut resp = match body {
        Some(b) => agent.post(&url).send_json(b),
        None => agent.get(&url).call(),
    }
    .map_err(classify)?;
    let status = resp.status().as_u16();
    let text = resp.body_mut().read_to_string().map_err(classify)?;
    let value = match serde_json::from_str(&text) {
        Ok(v) => v,
        Err(_) if status == 200 => {
            return Err(HttpError::Other(
                "the server did not answer like Ollama (not JSON)".into(),
            ));
        }
        Err(_) => Value::Null,
    };
    Ok((status, value))
}

/// Chat-capable names from a `/api/tags` body: embedding-only models are
/// left out.
fn model_names(v: &Value) -> Vec<String> {
    v["models"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|m| m["name"].as_str())
                .filter(|n| !n.to_lowercase().contains("embed"))
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

async fn blocking<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> Result<T, String> {
    tokio::task::spawn_blocking(f)
        .await
        .map_err(|e| e.to_string())
}

fn bad(message: impl Into<String>) -> AgentError {
    AgentError::BadOutput {
        provider: ID,
        message: message.into(),
    }
}

/// Checks `v` against the parts of a schema Cairn relies on: the top-level
/// `type` and `required` keys.
fn check_schema(schema: &Value, v: &Value) -> Result<(), AgentError> {
    let ok = match schema["type"].as_str() {
        Some("object") => v.is_object(),
        Some("array") => v.is_array(),
        Some("string") => v.is_string(),
        Some("number") => v.is_number(),
        Some("integer") => v.is_i64() || v.is_u64() || v.as_f64().is_some_and(|f| f.fract() == 0.0),
        Some("boolean") => v.is_boolean(),
        _ => true,
    };
    if !ok {
        return Err(bad("the answer does not match the schema type"));
    }
    if let (Some(req), Some(obj)) = (schema["required"].as_array(), v.as_object()) {
        for k in req.iter().filter_map(Value::as_str) {
            if !obj.contains_key(k) {
                return Err(bad(format!("the answer lacks the required field `{k}`")));
            }
        }
    }
    Ok(())
}

impl Provider for Ollama {
    fn id(&self) -> &'static str {
        ID
    }

    fn name(&self) -> &'static str {
        NAME
    }

    fn detect(&self) -> BoxFuture<'_, Detection> {
        Box::pin(async move {
            let d = |s| Detection::new(ID, NAME, s);
            let addr = match &self.addr {
                Ok(a) => *a,
                Err(m) => return d(Status::Error).with_detail(m.to_string()),
            };
            let res = blocking(move || exchange(addr, "/api/tags", None, DETECT_TIMEOUT)).await;
            match res {
                Err(m) => d(Status::Error).with_detail(m),
                Ok(Err(HttpError::Unreachable)) => d(Status::NotInstalled)
                    .with_detail(format!("no Ollama server answers on {addr}")),
                Ok(Err(HttpError::Timeout)) => {
                    d(Status::Error).with_detail(format!("Ollama on {addr} did not answer"))
                }
                Ok(Err(HttpError::Other(m))) => d(Status::Error).with_detail(m),
                Ok(Ok((200, v))) if !v["models"].is_array() => d(Status::Error)
                    .with_detail("the server did not answer like Ollama (no model list)"),
                Ok(Ok((200, v))) => {
                    let names = model_names(&v);
                    if names.is_empty() {
                        d(Status::Error).with_detail(
                            "Ollama has no chat model installed; run `ollama pull <model>`",
                        )
                    } else {
                        d(Status::Ready)
                    }
                }
                Ok(Ok((code, _))) => {
                    d(Status::Error).with_detail(format!("Ollama answered HTTP {code}"))
                }
            }
        })
    }

    fn complete(&self, req: Request) -> BoxFuture<'_, Result<Response, AgentError>> {
        Box::pin(async move {
            let addr = self.addr.clone().map_err(|e| AgentError::Io {
                provider: ID,
                message: e.to_string(),
            })?;
            let bytes = req.prompt.len() + req.system.as_ref().map_or(0, String::len);
            if bytes > MAX_PROMPT_BYTES {
                return Err(AgentError::InputTooLarge {
                    provider: ID,
                    bytes,
                    limit: MAX_PROMPT_BYTES,
                });
            }
            // Ollama cuts a prompt that exceeds `num_ctx` without an error, so
            // ask for a window that holds it (about 3 bytes a token), in power-of-two steps so the model is
            // not reloaded for every prompt length.
            let num_ctx = (bytes / 3 + 2048).next_power_of_two().max(4096);
            if num_ctx > MAX_NUM_CTX {
                return Err(AgentError::InputTooLarge {
                    provider: ID,
                    bytes,
                    limit: MAX_NUM_CTX / 2 * 3,
                });
            }
            let started = std::time::Instant::now();
            let turn = tokio::time::timeout(req.timeout, GATE.lock())
                .await
                .map_err(|_| AgentError::Timeout {
                    provider: ID,
                    after: req.timeout,
                })?;
            let io = |message: String| AgentError::Io {
                provider: ID,
                message,
            };
            let map = |e: HttpError| match e {
                HttpError::Unreachable => AgentError::NotInstalled { provider: ID },
                HttpError::Timeout => AgentError::Timeout {
                    provider: ID,
                    after: req.timeout,
                },
                HttpError::Other(m) => io(m),
            };
            let model = match req.model.clone() {
                Some(m) => m,
                None => {
                    let (code, v) =
                        blocking(move || exchange(addr, "/api/tags", None, DETECT_TIMEOUT))
                            .await
                            .map_err(io)?
                            .map_err(map)?;
                    if code != 200 {
                        return Err(AgentError::Failed {
                            provider: ID,
                            message: format!("listing models gave HTTP {code}"),
                        });
                    }
                    model_names(&v)
                        .into_iter()
                        .next()
                        .ok_or_else(|| AgentError::Failed {
                            provider: ID,
                            message: "no model is installed; run `ollama pull <model>`".into(),
                        })?
                }
            };
            let mut messages = Vec::new();
            if let Some(s) = &req.system {
                messages.push(json!({"role": "system", "content": s}));
            }
            messages.push(json!({"role": "user", "content": req.prompt}));
            let body = json!({
                "model": model,
                "messages": messages,
                "stream": false,
                "format": req.schema,
                "options": {"num_ctx": num_ctx},
            });
            let timeout = req.timeout.saturating_sub(started.elapsed());
            // The gate stays held until the HTTP call really ends, even if
            // this future is dropped.
            let (code, v) = blocking(move || {
                let r = exchange(addr, "/api/chat", Some(&body), timeout);
                drop(turn);
                r
            })
            .await
            .map_err(io)?
            .map_err(map)?;
            if code != 200 {
                let message = v["error"]
                    .as_str()
                    .map(str::to_string)
                    .unwrap_or_else(|| format!("HTTP {code}"));
                return Err(AgentError::Failed {
                    provider: ID,
                    message,
                });
            }
            let content = v["message"]["content"]
                .as_str()
                .ok_or_else(|| bad("the reply has no message content"))?;
            if v["done_reason"] == "length" {
                return Err(bad("the answer was cut off at the model's length limit"));
            }
            let output: Value =
                serde_json::from_str(content).map_err(|_| bad("the reply is not JSON"))?;
            check_schema(&req.schema, &output)?;
            let mut resp = Response::new(ID, output);
            resp.model = v["model"].as_str().map(str::to_string).or(Some(model));
            Ok(resp)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::{Arc, Mutex};

    type Seen = Arc<Mutex<Vec<(String, String)>>>;

    /// Serves canned `(status, body)` per path on 127.0.0.1; records
    /// `(request line, body)`.
    fn stub(routes: Vec<(&'static str, u16, String)>) -> (SocketAddr, Seen) {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = l.local_addr().unwrap();
        let seen: Seen = Arc::default();
        let s2 = seen.clone();
        std::thread::spawn(move || {
            for stream in l.incoming() {
                let Ok(mut st) = stream else { break };
                let mut buf = Vec::new();
                let mut chunk = [0u8; 4096];
                let (head, body) = loop {
                    let n = st.read(&mut chunk).unwrap_or(0);
                    buf.extend_from_slice(&chunk[..n]);
                    let text = String::from_utf8_lossy(&buf).to_string();
                    if let Some(i) = text.find("\r\n\r\n") {
                        let head = text[..i].to_string();
                        let want = head
                            .lines()
                            .find_map(|l| {
                                l.to_lowercase()
                                    .strip_prefix("content-length:")
                                    .map(|v| v.trim().parse::<usize>().unwrap())
                            })
                            .unwrap_or(0);
                        if buf.len() >= i + 4 + want || n == 0 {
                            break (head, text[i + 4..].to_string());
                        }
                    } else if n == 0 {
                        break (text, String::new());
                    }
                };
                let line = head.lines().next().unwrap_or("").to_string();
                s2.lock().unwrap().push((line.clone(), body));
                let (code, out) = routes
                    .iter()
                    .find(|(p, _, _)| line.contains(&format!(" {p} ")))
                    .map(|(_, c, b)| (*c, b.clone()))
                    .unwrap_or((404, "{}".into()));
                let _ = write!(
                    st,
                    "HTTP/1.1 {code} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{out}",
                    out.len()
                );
            }
        });
        (addr, seen)
    }

    fn at(addr: SocketAddr) -> Ollama {
        Ollama::at(&addr.to_string()).unwrap()
    }

    fn schema() -> Value {
        json!({"type":"object","properties":{"a":{"type":"string"}},"required":["a"]})
    }

    fn tags(names: &[&str]) -> String {
        json!({"models": names.iter().map(|n| json!({"name": n})).collect::<Vec<_>>()}).to_string()
    }

    fn chat(content: &str) -> String {
        json!({"model":"m1","message":{"role":"assistant","content":content},"done":true})
            .to_string()
    }

    #[test]
    fn only_loopback_addresses_are_accepted() {
        assert!(Ollama::at("127.0.0.1:11434").is_ok());
        assert!(Ollama::at("127.5.5.5:1").is_ok());
        assert!(Ollama::at("[::1]:11434").is_ok());
        for bad in [
            "192.168.1.2:11434",
            "8.8.8.8:80",
            "localhost:11434",
            "example.com:80",
            "0.0.0.0:1",
            "[::ffff:10.0.0.1]:1",
            "127.0.0.1",
        ] {
            assert!(Ollama::at(bad).is_err(), "{bad}");
        }
    }

    #[tokio::test]
    async fn non_loopback_provider_never_connects() {
        let p = Ollama {
            addr: Err(Ollama::at("10.0.0.5:11434").unwrap_err()),
        };
        assert_eq!(p.detect().await.status, Status::Error);
        let r = p.complete(Request::new("hi", schema())).await;
        assert!(matches!(r, Err(AgentError::Io { .. })));
    }

    #[tokio::test]
    async fn detect_ready_with_a_model() {
        let (addr, _) = stub(vec![("/api/tags", 200, tags(&["m1", "m2"]))]);
        assert_eq!(at(addr).detect().await.status, Status::Ready);
    }

    #[tokio::test]
    async fn embedding_only_models_do_not_count() {
        let (addr, _) = stub(vec![("/api/tags", 200, tags(&["nomic-embed-text:latest"]))]);
        assert_eq!(at(addr).detect().await.status, Status::Error);
        let (addr, _) = stub(vec![("/api/tags", 200, tags(&["nomic-embed-text", "m1"]))]);
        assert_eq!(at(addr).detect().await.status, Status::Ready);
    }

    #[tokio::test]
    async fn detect_without_models_is_an_error() {
        let (addr, _) = stub(vec![("/api/tags", 200, tags(&[]))]);
        let d = at(addr).detect().await;
        assert_eq!(d.status, Status::Error);
        assert!(d.detail.unwrap().contains("ollama pull"));
    }

    #[tokio::test]
    async fn detect_without_server_is_not_installed() {
        let port = TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap();
        // The listener is dropped, so nothing listens on `port`.
        assert_eq!(at(port).detect().await.status, Status::NotInstalled);
        let r = at(port).complete(Request::new("hi", schema())).await;
        assert!(matches!(r, Err(AgentError::NotInstalled { .. })));
    }

    #[tokio::test]
    async fn complete_uses_first_installed_model_and_sends_schema() {
        let (addr, seen) = stub(vec![
            ("/api/tags", 200, tags(&["m1", "m2"])),
            ("/api/chat", 200, chat(r#"{"a":"x"}"#)),
        ]);
        let r = at(addr)
            .complete(Request::new("question", schema()).system("sys"))
            .await
            .unwrap();
        assert_eq!(r.output, json!({"a":"x"}));
        assert_eq!(r.provider, ID);
        assert_eq!(r.model.as_deref(), Some("m1"));
        let seen = seen.lock().unwrap();
        let (line, body) = seen.last().unwrap();
        assert!(line.starts_with("POST /api/chat"));
        let b: Value = serde_json::from_str(body).unwrap();
        assert_eq!(b["model"], "m1");
        assert_eq!(b["stream"], false);
        assert_eq!(b["options"]["num_ctx"], 4096);
        assert_eq!(b["format"], schema());
        assert_eq!(b["messages"][0], json!({"role":"system","content":"sys"}));
        assert_eq!(
            b["messages"][1],
            json!({"role":"user","content":"question"})
        );
    }

    #[tokio::test]
    async fn complete_uses_the_requested_model_without_listing() {
        let (addr, seen) = stub(vec![("/api/chat", 200, chat(r#"{"a":"x"}"#))]);
        at(addr)
            .complete(Request::new("q", schema()).model("custom"))
            .await
            .unwrap();
        let seen = seen.lock().unwrap();
        assert_eq!(seen.len(), 1);
        let b: Value = serde_json::from_str(&seen[0].1).unwrap();
        assert_eq!(b["model"], "custom");
    }

    #[tokio::test]
    async fn bad_outputs_are_reported() {
        for content in ["not json", r#"{"b":1}"#, "[1]"] {
            let (addr, _) = stub(vec![("/api/chat", 200, chat(content))]);
            let r = at(addr)
                .complete(Request::new("q", schema()).model("m"))
                .await;
            assert!(matches!(r, Err(AgentError::BadOutput { .. })), "{content}");
        }
    }

    #[tokio::test]
    async fn server_error_keeps_its_text() {
        let (addr, _) = stub(vec![(
            "/api/chat",
            404,
            r#"{"error":"model 'zz' not found"}"#.into(),
        )]);
        let r = at(addr)
            .complete(Request::new("q", schema()).model("zz"))
            .await;
        match r {
            Err(AgentError::Failed { message, .. }) => assert!(message.contains("not found")),
            other => panic!("{other:?}"),
        }
    }

    #[tokio::test]
    async fn no_installed_model_fails_clearly() {
        let (addr, _) = stub(vec![("/api/tags", 200, tags(&[]))]);
        let r = at(addr).complete(Request::new("q", schema())).await;
        assert!(matches!(r, Err(AgentError::Failed { .. })));
    }

    #[tokio::test]
    async fn redirects_are_not_followed() {
        // A 302 to another host must end as a failure, not a connection.
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = l.local_addr().unwrap();
        std::thread::spawn(move || {
            if let Ok((mut st, _)) = l.accept() {
                let mut b = [0u8; 2048];
                let _ = st.read(&mut b);
                let _ = st.write_all(b"HTTP/1.1 302 Found\r\nLocation: http://192.0.2.1:1/\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
            }
        });
        assert_eq!(at(addr).detect().await.status, Status::Error);
    }

    #[tokio::test]
    async fn oversized_prompt_is_refused() {
        let r = Ollama::at(DEFAULT_ADDR)
            .unwrap()
            .complete(Request::new("x".repeat(MAX_PROMPT_BYTES + 1), schema()))
            .await;
        assert!(matches!(r, Err(AgentError::InputTooLarge { .. })));
    }
}
