// Shared integration-test scaffolding: a throwaway directory per test and
// a plain-TCP mock upstream that records real requests. The listener is
// bound before the client connects, so readiness needs no sleeps, and
// every assertion reads recorded requests, not timers.

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

use serde_json::Value;

static COUNT: AtomicU32 = AtomicU32::new(0);

pub struct Scratch {
    pub dir: PathBuf,
}

impl Scratch {
    pub fn new(name: &str) -> Scratch {
        let n = COUNT.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("dt-it-{name}-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("create scratch directory");
        Scratch { dir }
    }

    pub fn path_str(&self, file: &str) -> String {
        self.dir
            .join(file)
            .to_str()
            .expect("utf-8 temp path")
            .to_string()
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// Writes a 0600 dummy credential file and returns its absolute path.
pub fn write_dummy_key(scratch: &Scratch) -> String {
    let path = scratch.dir.join("dummy.key");
    std::fs::write(&path, "dummy-key-0123456789abcdef\n").expect("write dummy key");
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).expect("chmod 0600");
    path.to_str().expect("utf-8 temp path").to_string()
}

/// Writes a route config pointing one route at `base_url` and returns its path.
pub fn write_route_config(
    scratch: &Scratch,
    routes_json: &str,
) -> String {
    let key_path = write_dummy_key(scratch);
    let body = routes_json.replace("__KEY_FILE__", &key_path);
    let path = scratch.dir.join("routes.json");
    std::fs::write(&path, body).expect("write config");
    path.to_str().expect("utf-8 temp path").to_string()
}

/// One route as config JSON. The family is one of sensenova, parallel,
/// decision-api or openai-chat; `endpoint` is the fixed endpointPath.
pub fn route_json(name: &str, family: &str, base_url: &str, endpoint: &str, auth: &str, model: &str) -> String {
    format!(
        r#""{name}":{{"upstream":"{family}","baseUrl":"{base_url}","endpointPath":"{endpoint}","model":"{model}","credentialFile":"__KEY_FILE__","authHeader":"{auth}","criteria":{{"allow":"safe read-only commands","challenge":"writes outside the workspace","deny":"destructive commands","ask":"anything ambiguous"}},"timeoutMs":{timeout},"maxRequestBytes":{req_cap},"maxResponseBytes":{resp_cap}}}"#,
        timeout = 30_000,
        req_cap = 262_144,
        resp_cap = 262_144,
    )
}

/// A convenience route with the family's usual endpoint.
pub fn chat_route_json(name: &str, base_url: &str, auth: &str, model: &str) -> String {
    route_json(name, "openai-chat", base_url, "/chat/completions", auth, model)
}

pub enum MockResponse {
    /// A canned full HTTP response, written and flushed.
    Bytes(Vec<u8>),
    /// Holds the connection open without answering (an upstream timeout).
    Stall,
}

#[derive(Clone)]
pub struct Recorded {
    pub request_line: String,
    pub headers: Vec<(String, String)>,
    pub body: String,
}

impl Recorded {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.as_str())
    }

    /// The recorded request body parsed as JSON.
    pub fn body_json(&self) -> Value {
        serde_json::from_str(&self.body).expect("request body is JSON")
    }
}

pub struct MockServer {
    pub url: String,
    requests: Arc<Mutex<Vec<Recorded>>>,
}

impl MockServer {
    /// Binds before returning, so the client can connect immediately.
    pub fn start(script: Vec<MockResponse>) -> MockServer {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind mock upstream");
        let addr: SocketAddr = listener.local_addr().expect("mock local addr");
        let requests = Arc::new(Mutex::new(Vec::new()));
        let recorded = Arc::clone(&requests);
        std::thread::spawn(move || serve(listener, script, recorded));
        MockServer {
            url: format!("http://127.0.0.1:{}", addr.port()),
            requests,
        }
    }

    pub fn requests(&self) -> Vec<Recorded> {
        self.requests
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }
}

fn serve(listener: TcpListener, script: Vec<MockResponse>, recorded: Arc<Mutex<Vec<Recorded>>>) {
    // One-shot upstream: the script answers each connection in order; a
    // Stall (or an exhausted script) parks holding the stream open.
    for (index, stream) in listener.incoming().enumerate() {
        let mut stream = match stream {
            Ok(stream) => stream,
            Err(_) => continue,
        };
        let Some(request) = read_request(&mut stream) else {
            continue;
        };
        recorded
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .push(request);
        match script.get(index) {
            Some(MockResponse::Bytes(bytes)) => {
                let _ = stream.write_all(bytes);
                let _ = stream.flush();
            }
            _ => std::thread::park(),
        }
    }
}

fn read_request(stream: &mut TcpStream) -> Option<Recorded> {
    let mut buf = Vec::new();
    let mut chunk = [0u8; 4096];
    let header_end = loop {
        let n = stream.read(&mut chunk).ok()?;
        if n == 0 {
            return None;
        }
        buf.extend_from_slice(&chunk[..n]);
        if let Some(pos) = find_header_end(&buf) {
            break pos;
        }
        if buf.len() > 1_048_576 {
            return None;
        }
    };
    let header_text = String::from_utf8_lossy(&buf[..header_end]).into_owned();
    let mut lines = header_text.split("\r\n");
    let request_line = lines.next()?.to_string();
    let mut headers = Vec::new();
    let mut content_length = 0usize;
    for line in lines {
        if line.is_empty() {
            continue;
        }
        if let Some((key, value)) = line.split_once(':') {
            let key = key.trim().to_ascii_lowercase();
            let value = value.trim().to_string();
            if key == "content-length" {
                content_length = value.parse().unwrap_or(0);
            }
            headers.push((key, value));
        }
    }
    let mut body = buf[header_end..].to_vec();
    while body.len() < content_length {
        let n = stream.read(&mut chunk).ok()?;
        if n == 0 {
            break;
        }
        body.extend_from_slice(&chunk[..n]);
    }
    body.truncate(content_length);
    Some(Recorded {
        request_line,
        headers,
        body: String::from_utf8_lossy(&body).into_owned(),
    })
}

fn find_header_end(buf: &[u8]) -> Option<usize> {
    buf.windows(4)
        .position(|window| window == b"\r\n\r\n")
        .map(|position| position + 4)
}

/// A full HTTP response with a JSON body.
pub fn http_response(status: u16, body: &str) -> Vec<u8> {
    format!(
        "HTTP/1.1 {status} verdict\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
    .into_bytes()
}

/// A native 200 response whose answers.permission is the given JSON
/// object, with an optional model.
pub fn native_response(permission_json: &str, model: Option<&str>) -> Vec<u8> {
    let model_field = match model {
        Some(model) => format!("\"model\":\"{model}\","),
        None => String::new(),
    };
    let body = format!(r#"{{{model_field}"answers":{{"permission":{permission_json}}}}}"#);
    http_response(200, &body)
}

/// An openai-chat 200 response whose message content is the given decision
/// text (embedded as a JSON string).
pub fn chat_response(content: &str, model: Option<&str>) -> Vec<u8> {
    let embedded = serde_json::to_string(content).expect("content embed");
    let model_field = match model {
        Some(model) => format!("\"model\":\"{model}\","),
        None => String::new(),
    };
    let body = format!(
        r#"{{{model_field}"choices":[{{"message":{{"role":"assistant","content":{embedded}}}}}]}}"#
    );
    http_response(200, &body)
}

/// A chat response whose message content is raw JSON: a string or an
/// array of text parts.
pub fn chat_response_raw_content(content_json: &str, model: Option<&str>) -> Vec<u8> {
    let model_field = match model {
        Some(model) => format!("\"model\":\"{model}\","),
        None => String::new(),
    };
    let body = format!(
        r#"{{{model_field}"choices":[{{"message":{{"role":"assistant","content":{content_json}}}}}]}}"#
    );
    http_response(200, &body)
}

/// A chat response that also carries usage and citations (passthrough).
pub fn chat_response_rich(content: &str, model: Option<&str>) -> Vec<u8> {
    let embedded = serde_json::to_string(content).expect("content embed");
    let model_field = match model {
        Some(model) => format!("\"model\":\"{model}\","),
        None => String::new(),
    };
    let body = format!(
        r#"{{{model_field}"choices":[{{"message":{{"role":"assistant","content":{embedded}}}}}],"usage":{{"total_tokens":77}},"citations":["https://example.test/doc"]}}"#
    );
    http_response(200, &body)
}
