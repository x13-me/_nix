// End-to-end policy driver for the decision translator: runs the real
// binary as child processes against real local mock upstreams and asserts
// exit codes, stdout and stderr. No sleeps anywhere: mock listeners bind
// before the child spawns, and every child is waited on for its true exit
// event.
//
// The policy under test:
//   decide --json prints the canonical envelope (route, upstream, model,
//   decision, confidence, ...) and exits 0 for every valid answer.
//   decide --bool <confidence> <query> prints no decision JSON and exits:
//     0 allow whose confidence >= the CLI confidence
//     1 deny, 2 ask/challenge/refusal or allow below the confidence
//     3 local (usage, config, route, auth, transport, bad confidence)
//     4 upstream (timeout, HTTP error, invalid or confidence-less answer)
//   stdio ignores the confidence flag set entirely (one request in, one
//   envelope out, exit 0).
//
// Build: rustc --edition 2021 -O tests/driver.rs -o bin/policy-driver
// Run:   policy-driver <path-to-decide> [scenario...]

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

static COUNT: AtomicU32 = AtomicU32::new(0);

// ---- scratch files ----

fn scratch(name: &str) -> PathBuf {
    let n = COUNT.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("dt-e2e-{name}-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("scratch dir");
    dir
}

fn drop_scratch(dir: &Path) {
    let _ = std::fs::remove_dir_all(dir);
}

fn write_key(dir: &Path, name: &str, body: &str, mode: u32) -> String {
    let path = dir.join(name);
    std::fs::write(&path, body).expect("write key");
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(mode)).expect("chmod key");
    path.to_str().unwrap().to_string()
}

fn write_config(dir: &Path, body: &str) -> String {
    let path = dir.join("routes.json");
    std::fs::write(&path, body).expect("write config");
    path.to_str().unwrap().to_string()
}

/// A route stanza for any upstream family: the family, its endpoint path
/// and the auth mode are the varying parts; the credential file is patched
/// in by the fixture.
fn route_json_family(name: &str, upstream: &str, endpoint_path: &str, base_url: &str,
    auth: &str, model: &str, timeout_ms: u64, req_cap: u64, resp_cap: u64) -> String {
    format!(
        "\"{name}\":{{\"upstream\":\"{upstream}\",\"baseUrl\":\"{base_url}\",\"endpointPath\":\"{endpoint_path}\",\"model\":\"{model}\",\"credentialFile\":\"__KEY__\",\"authHeader\":\"{auth}\",\"criteria\":{{\"allow\":\"safe reads\",\"challenge\":\"explained writes\",\"deny\":\"destruction\",\"ask\":\"ambiguity\"}},\"timeoutMs\":{timeout_ms},\"maxRequestBytes\":{req_cap},\"maxResponseBytes\":{resp_cap}}}"
    )
}

/// The openai-chat family against the mock's chat/completions endpoint.
fn route_json(name: &str, base_url: &str, auth: &str, model: &str, timeout_ms: u64,
    req_cap: u64, resp_cap: u64) -> String {
    route_json_family(name, "openai-chat", "/chat/completions", base_url, auth, model,
        timeout_ms, req_cap, resp_cap)
}

/// Config with `main` pointing at url and defaultRoute set (or not).
fn config_body(routes: &str, default: Option<&str>) -> String {
    match default {
        Some(name) => format!("{{\"defaultRoute\":\"{name}\",\"routes\":{{{routes}}}}}"),
        None => format!("{{\"routes\":{{{routes}}}}}"),
    }
}

// ---- the mock upstream ----

enum Script {
    Respond(Vec<u8>),
    Stall,
}

struct Mock {
    url: String,
    requests: Arc<Mutex<Vec<String>>>,
}

impl Mock {
    fn start(script: Vec<Script>) -> Mock {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind mock");
        let port = listener.local_addr().unwrap().port();
        let requests = Arc::new(Mutex::new(Vec::new()));
        let recorded = Arc::clone(&requests);
        std::thread::spawn(move || serve(listener, script, recorded));
        Mock {
            url: format!("http://127.0.0.1:{port}"),
            requests,
        }
    }

    fn request_count(&self) -> usize {
        self.requests
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .len()
    }

    fn first_request(&self) -> String {
        self.requests
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .first()
            .cloned()
            .unwrap_or_default()
    }
}

fn serve(listener: TcpListener, script: Vec<Script>, recorded: Arc<Mutex<Vec<String>>>) {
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
            Some(Script::Respond(bytes)) => {
                let _ = stream.write_all(bytes);
                let _ = stream.flush();
            }
            _ => std::thread::park(),
        }
    }
}

fn read_request(stream: &mut TcpStream) -> Option<String> {
    let mut buf = Vec::new();
    let mut chunk = [0u8; 4096];
    let header_end = loop {
        let n = stream.read(&mut chunk).ok()?;
        if n == 0 {
            return None;
        }
        buf.extend_from_slice(&chunk[..n]);
        if let Some(pos) = buf
            .windows(4)
            .position(|window| window == b"\r\n\r\n")
        {
            break pos + 4;
        }
        if buf.len() > 1_048_576 {
            return None;
        }
    };
    let head = String::from_utf8_lossy(&buf[..header_end]).into_owned();
    let mut content_length = 0usize;
    for line in head.split("\r\n").skip(1) {
        if let Some((key, value)) = line.split_once(':') {
            if key.trim().eq_ignore_ascii_case("content-length") {
                content_length = value.trim().parse().unwrap_or(0);
            }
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
    Some(format!("{head}\n{}", String::from_utf8_lossy(&body)))
}

fn http_response(status: u16, body: &str) -> Vec<u8> {
    format!(
        "HTTP/1.1 {status} verdict\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
    .into_bytes()
}

/// A chat-completions 200 response whose message content is the given
/// decision text (embedded as a JSON string).
fn chat_response(content: &str, model: &str) -> Vec<u8> {
    let embedded = escape_json_string(content);
    let body = format!(
        "{{\"model\":\"{model}\",\"choices\":[{{\"message\":{{\"role\":\"assistant\",\"content\":\"{embedded}\"}}}}]}}"
    );
    http_response(200, &body)
}

/// A native state/questions 200 response whose answers.permission is a
/// legacy choice+probabilities object: the shape the native families
/// answer with, and the shape the translator normalizes into the
/// canonical decision+confidence envelope.
fn native_legacy_response(choice: &str, probabilities: &str) -> Vec<u8> {
    http_response(
        200,
        &format!("{{\"answers\":{{\"permission\":{{\"choice\":\"{choice}\",\"probabilities\":{probabilities}}}}}}}"),
    )
}

fn escape_json_string(text: &str) -> String {
    let mut out = String::new();
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c.is_control() => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out
}

// ---- child process harness ----

struct Run {
    code: i32,
    stdout: String,
    stderr: String,
}

fn run_binary(binary: &str, args: &[&str], stdin_text: Option<&str>) -> Run {
    let mut command = Command::new(binary);
    command.args(args);
    match stdin_text {
        Some(_) => {
            command.stdin(Stdio::piped());
        }
        None => {
            command.stdin(Stdio::null());
        }
    }
    command.stdout(Stdio::piped());
    command.stderr(Stdio::piped());
    let mut child = command.spawn().expect("spawn decide");
    if let Some(text) = stdin_text {
        {
            let mut stdin = child.stdin.take().expect("child stdin");
            let _ = stdin.write_all(text.as_bytes());
            let _ = stdin.flush();
        } // dropping closes the pipe: EOF for a one-shot stdio request
    }
    let output = child.wait_with_output().expect("wait for the child");
    Run {
        code: output.status.code().unwrap_or(-1),
        stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
    }
}

// ---- scenarios ----

struct Scenario {
    name: &'static str,
    run: fn(&str) -> Result<(), String>,
}

fn scenarios() -> Vec<Scenario> {
    vec![
        Scenario { name: "help_top", run: help_top },
        Scenario { name: "help_decide", run: help_decide },
        Scenario { name: "help_stdio", run: help_stdio },
        Scenario { name: "no_args_is_a_usage_error", run: no_args_is_a_usage_error },
        Scenario { name: "missing_config_is_a_usage_error", run: missing_config_is_a_usage_error },
        Scenario { name: "unknown_subcommand", run: unknown_subcommand },
        Scenario { name: "unknown_option", run: unknown_option },
        Scenario { name: "decide_needs_json_or_bool", run: decide_needs_json_or_bool },
        Scenario { name: "decide_needs_query", run: decide_needs_query },
        Scenario { name: "bool_needs_a_value_exit_3", run: bool_needs_a_value_exit_3 },
        Scenario { name: "bool_malformed_confidence_exit_3", run: bool_malformed_confidence_exit_3 },
        Scenario { name: "bool_out_of_range_confidence_exit_3", run: bool_out_of_range_confidence_exit_3 },
        Scenario { name: "bool_non_finite_confidence_exit_3", run: bool_non_finite_confidence_exit_3 },
        Scenario { name: "json_and_bool_exit_3", run: json_and_bool_exit_3 },
        Scenario { name: "bool_and_json_exit_3", run: bool_and_json_exit_3 },
        Scenario { name: "bool_flag_as_value_exit_3", run: bool_flag_as_value_exit_3 },
        Scenario { name: "decide_json_allows_exit_0", run: decide_json_allows_exit_0 },
        Scenario { name: "decide_json_denial_exit_0", run: decide_json_denial_exit_0 },
        Scenario { name: "decide_json_refusal_exit_0", run: decide_json_refusal_exit_0 },
        Scenario { name: "bool_allow_exit_0_no_stdout", run: bool_allow_exit_0_no_stdout },
        Scenario { name: "bool_allow_below_threshold_exit_2", run: bool_allow_below_threshold_exit_2 },
        Scenario { name: "bool_allow_at_threshold_exit_0", run: bool_allow_at_threshold_exit_0 },
        Scenario { name: "bool_deny_exit_1", run: bool_deny_exit_1 },
        Scenario { name: "bool_ask_exit_2", run: bool_ask_exit_2 },
        Scenario { name: "bool_challenge_exit_2", run: bool_challenge_exit_2 },
        Scenario { name: "bool_refusal_exit_2", run: bool_refusal_exit_2 },
        Scenario { name: "bool_missing_provider_confidence_exit_4", run: bool_missing_provider_confidence_exit_4 },
        Scenario { name: "unknown_route_exit_3", run: unknown_route_exit_3 },
        Scenario { name: "no_default_route_exit_3", run: no_default_route_exit_3 },
        Scenario { name: "default_route_is_used", run: default_route_is_used },
        Scenario { name: "explicit_route_beats_default", run: explicit_route_beats_default },
        Scenario { name: "no_failover_to_other_route", run: no_failover_to_other_route },
        Scenario { name: "transport_error_exit_3", run: transport_error_exit_3 },
        Scenario { name: "upstream_timeout_exit_4", run: upstream_timeout_exit_4 },
        Scenario { name: "upstream_http_error_exit_4", run: upstream_http_error_exit_4 },
        Scenario { name: "upstream_invalid_content_exit_4", run: upstream_invalid_content_exit_4 },
        Scenario { name: "upstream_error_redacts_credential", run: upstream_error_redacts_credential },
        Scenario { name: "decision_and_refusal_exit_4", run: decision_and_refusal_exit_4 },
        Scenario { name: "model_mismatch_exit_4", run: model_mismatch_exit_4 },
        Scenario { name: "response_cap_exit_4", run: response_cap_exit_4 },
        Scenario { name: "request_cap_exit_3", run: request_cap_exit_3 },
        Scenario { name: "missing_credential_exit_3", run: missing_credential_exit_3 },
        Scenario { name: "loose_credential_exit_3", run: loose_credential_exit_3 },
        Scenario { name: "bearer_header_is_sent", run: bearer_header_is_sent },
        Scenario { name: "x_api_key_header_is_sent", run: x_api_key_header_is_sent },
        Scenario { name: "auth_none_skips_credential_file", run: auth_none_skips_credential_file },
        Scenario { name: "sensenova_native_round_trip", run: sensenova_native_round_trip },
        Scenario { name: "parallel_native_round_trip", run: parallel_native_round_trip },
        Scenario { name: "decision_api_native_round_trip", run: decision_api_native_round_trip },
        Scenario { name: "stdio_allows_exit_0", run: stdio_allows_exit_0 },
        Scenario { name: "stdio_denial_exit_0", run: stdio_denial_exit_0 },
        Scenario { name: "stdio_refusal_exit_0", run: stdio_refusal_exit_0 },
        Scenario { name: "stdio_needs_route_flag", run: stdio_needs_route_flag },
        Scenario { name: "stdio_malformed_request_exit_3", run: stdio_malformed_request_exit_3 },
        Scenario { name: "stdio_empty_stdin_exit_3", run: stdio_empty_stdin_exit_3 },
        Scenario { name: "stdio_extra_field_exit_3", run: stdio_extra_field_exit_3 },
    ]
}

fn main() {
    let binary = std::env::args().nth(1).unwrap_or_default();
    if binary.is_empty() {
        eprintln!("usage: policy-driver <decide-binary> [scenario...]");
        std::process::exit(2);
    }
    let only: Vec<String> = std::env::args().skip(2).collect();
    let mut failed = 0;
    let mut ran = 0;
    for scenario in scenarios() {
        if !only.is_empty() && !only.iter().any(|name| name == scenario.name) {
            continue;
        }
        ran += 1;
        match (scenario.run)(&binary) {
            Ok(()) => println!("PASS {}", scenario.name),
            Err(message) => {
                failed += 1;
                println!("FAIL {}: {}", scenario.name, message);
            }
        }
    }
    println!("{} scenarios, {} failed", ran, failed);
    if failed > 0 {
        std::process::exit(1);
    }
}

// A scratch dir plus a config whose single route points at a mock; the
// credential file is dummy and 0600.
struct Fixture {
    dir: PathBuf,
    config: String,
}

impl Fixture {
    /// One default `main` route of the openai-chat family pointing at the
    /// mock's chat/completions endpoint.
    fn single(name: &str, mock: &Mock, auth: &str, model: &str) -> Fixture {
        Fixture::family(name, "openai-chat", "/chat/completions", mock, auth, model)
    }

    /// One default `main` route of the given upstream family, with the
    /// family's endpoint path, pointing at the mock.
    fn family(name: &str, upstream: &str, endpoint_path: &str, mock: &Mock,
        auth: &str, model: &str) -> Fixture {
        let dir = scratch(name);
        let key = write_key(&dir, "dummy.key", "dummy-key-0123456789abcdef\n", 0o600);
        let route = route_json_family("main", upstream, endpoint_path, &mock.url, auth,
            model, 30_000, 262_144, 262_144)
            .replace("__KEY__", &key);
        let config = write_config(&dir, &config_body(&route, Some("main")));
        Fixture { dir, config }
    }

    fn with_routes(name: &str, routes: &str, default: Option<&str>) -> Fixture {
        let dir = scratch(name);
        let key = write_key(&dir, "dummy.key", "dummy-key-0123456789abcdef\n", 0o600);
        let routes = routes.replace("__KEY__", &key);
        let config = write_config(&dir, &config_body(&routes, default));
        Fixture { dir, config }
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        drop_scratch(&self.dir);
    }
}

fn check(condition: bool, message: &str) -> Result<(), String> {
    if condition {
        Ok(())
    } else {
        Err(message.to_string())
    }
}

fn want_exit(run: &Run, code: i32) -> Result<(), String> {
    check(
        run.code == code,
        &format!("exit {} != {}: stderr: {}", run.code, code, run.stderr),
    )
}

// ---- help and usage ----

fn help_top(binary: &str) -> Result<(), String> {
    let run = run_binary(binary, &["--help"], None);
    want_exit(&run, 0)?;
    check(run.stdout.contains("Usage:"), "help must show usage")?;
    check(run.stdout.contains("decide"), "help must list decide")?;
    check(run.stdout.contains("stdio"), "help must list stdio")?;
    check(run.stdout.contains("Examples:"), "help must show examples")?;
    Ok(())
}

fn help_decide(binary: &str) -> Result<(), String> {
    let run = run_binary(binary, &["--config", "/tmp/dt-help.json", "decide", "--help"], None);
    want_exit(&run, 0)?;
    check(run.stdout.contains("--bool"), "decide help must explain --bool")?;
    check(run.stdout.contains("<confidence>"), "decide help must document the required confidence value")?;
    check(
        run.stdout.contains("0 allow, 1 deny, 2 ask"),
        "decide help must document the exit codes",
    )?;
    check(run.stdout.contains("decide --config"), "decide help must show examples")?;
    Ok(())
}

fn help_stdio(binary: &str) -> Result<(), String> {
    let run = run_binary(binary, &["--config", "/tmp/dt-help.json", "stdio", "--help"], None);
    want_exit(&run, 0)?;
    check(run.stdout.contains("\"state\""), "stdio help must document the request shape")?;
    check(run.stdout.contains("8 MiB"), "stdio help must document the cap")?;
    check(run.stdout.contains("envelope"), "stdio help must document the envelope")?;
    Ok(())
}

fn no_args_is_a_usage_error(binary: &str) -> Result<(), String> {
    let run = run_binary(binary, &[], None);
    want_exit(&run, 3)?;
    check(run.stdout.is_empty(), "usage errors print nothing on stdout")?;
    check(run.stderr.contains("--config"), "the error must be actionable")?;
    check(run.stderr.contains("--help"), "the error must point at --help")?;
    Ok(())
}

fn missing_config_is_a_usage_error(binary: &str) -> Result<(), String> {
    let run = run_binary(binary, &["decide", "--json", "q"], None);
    want_exit(&run, 3)?;
    check(run.stderr.contains("--config"), "must demand --config")?;
    Ok(())
}

fn unknown_subcommand(binary: &str) -> Result<(), String> {
    let run = run_binary(binary, &["--config", "/tmp/dt-help.json", "bogus"], None);
    want_exit(&run, 3)?;
    check(run.stderr.contains("unknown subcommand"), "must name the bad token")?;
    Ok(())
}

fn unknown_option(binary: &str) -> Result<(), String> {
    let run = run_binary(binary, &["--config", "/tmp/dt-help.json", "decide", "--json", "--wat"], None);
    want_exit(&run, 3)?;
    check(run.stderr.contains("unknown option"), "must name the bad flag")?;
    Ok(())
}

fn decide_needs_json_or_bool(binary: &str) -> Result<(), String> {
    let run = run_binary(binary, &["--config", "/tmp/dt-help.json", "decide", "q"], None);
    want_exit(&run, 3)?;
    check(run.stderr.contains("--json"), "must demand --json or --bool")?;
    Ok(())
}

fn decide_needs_query(binary: &str) -> Result<(), String> {
    let run = run_binary(binary, &["--config", "/tmp/dt-help.json", "decide", "--bool", "0.9"], None);
    want_exit(&run, 3)?;
    check(run.stderr.contains("<query>"), "must demand the query")?;
    Ok(())
}

// ---- the --bool confidence value itself (usage exit 3 territory) ----

fn bool_needs_a_value_exit_3(binary: &str) -> Result<(), String> {
    // Bare --bool with nothing after it, and an explicit empty confidence
    // token: both are usage errors, and neither may reach the config or
    // the network.
    for args in [
        vec!["--config", "/tmp/dt-help.json", "decide", "--bool"],
        vec!["--config", "/tmp/dt-help.json", "decide", "--bool", "", "q"],
    ] {
        let run = run_binary(binary, &args, None);
        want_exit(&run, 3)?;
        check(run.stdout.is_empty(), "usage errors print nothing on stdout")?;
        check(
            run.stderr.contains("--bool needs a value"),
            "must name the missing --bool value",
        )?;
    }
    Ok(())
}

fn bool_malformed_confidence_exit_3(binary: &str) -> Result<(), String> {
    for bad in ["abc", "0,9"] {
        let mock = Mock::start(vec![]);
        let fixture = Fixture::single("bool-malformed", &mock, "bearer", "test-model");
        let run = run_binary(
            binary,
            &["--config", &fixture.config, "decide", "--bool", bad, "q"],
            None,
        );
        want_exit(&run, 3)?;
        check(run.stdout.is_empty(), "a bad confidence prints nothing on stdout")?;
        check(run.stderr.contains("confidence"), "must name the bad confidence")?;
        check(mock.request_count() == 0, "no request may leave with a bad confidence")?;
    }
    Ok(())
}

fn bool_out_of_range_confidence_exit_3(binary: &str) -> Result<(), String> {
    for bad in ["1.5", "-0.25", "2"] {
        let mock = Mock::start(vec![]);
        let fixture = Fixture::single("bool-range", &mock, "bearer", "test-model");
        let run = run_binary(
            binary,
            &["--config", &fixture.config, "decide", "--bool", bad, "q"],
            None,
        );
        want_exit(&run, 3)?;
        check(run.stdout.is_empty(), "an out-of-range confidence prints nothing on stdout")?;
        check(run.stderr.contains("confidence"), "must name the bad confidence")?;
        check(mock.request_count() == 0, "no request may leave with a bad confidence")?;
    }
    Ok(())
}

fn bool_non_finite_confidence_exit_3(binary: &str) -> Result<(), String> {
    for bad in ["nan", "inf"] {
        let mock = Mock::start(vec![]);
        let fixture = Fixture::single("bool-finite", &mock, "bearer", "test-model");
        let run = run_binary(
            binary,
            &["--config", &fixture.config, "decide", "--bool", bad, "q"],
            None,
        );
        want_exit(&run, 3)?;
        check(run.stdout.is_empty(), "a non-finite confidence prints nothing on stdout")?;
        check(run.stderr.contains("confidence"), "must name the bad confidence")?;
        check(mock.request_count() == 0, "no request may leave with a bad confidence")?;
    }
    Ok(())
}

// --json and --bool are mutually exclusive, in either order.
fn json_and_bool_exit_3(binary: &str) -> Result<(), String> {
    let run = run_binary(
        binary,
        &["--config", "/tmp/dt-help.json", "decide", "--json", "--bool", "0.9", "q"],
        None,
    );
    want_exit(&run, 3)?;
    check(run.stdout.is_empty(), "usage errors print nothing on stdout")?;
    check(
        run.stderr.contains("both --json and --bool"),
        "must name the conflicting flags",
    )?;
    Ok(())
}

fn bool_and_json_exit_3(binary: &str) -> Result<(), String> {
    let run = run_binary(
        binary,
        &["--config", "/tmp/dt-help.json", "decide", "--bool", "0.9", "--json", "q"],
        None,
    );
    want_exit(&run, 3)?;
    check(run.stdout.is_empty(), "usage errors print nothing on stdout")?;
    check(
        run.stderr.contains("both --json and --bool"),
        "must name the conflicting flags",
    )?;
    Ok(())
}

fn bool_flag_as_value_exit_3(binary: &str) -> Result<(), String> {
    // A flag immediately after --bool is not swallowed as its confidence.
    let conflict = run_binary(
        binary,
        &["--config", "/tmp/dt-help.json", "decide", "--bool", "--json", "q"],
        None,
    );
    want_exit(&conflict, 3)?;
    check(
        conflict.stderr.contains("both --json and --bool"),
        &format!(
            "--json in the value position must still name the conflict: {}",
            conflict.stderr
        ),
    )?;

    let missing = run_binary(
        binary,
        &["--config", "/tmp/dt-help.json", "decide", "--bool", "--route", "main", "q"],
        None,
    );
    want_exit(&missing, 3)?;
    check(
        missing.stderr.contains("--bool needs a value"),
        &format!(
            "another flag in the value position must report the missing confidence: {}",
            missing.stderr
        ),
    )?;
    Ok(())
}

// ---- decide --json / --bool against a live mock ----

fn decide_json_allows_exit_0(binary: &str) -> Result<(), String> {
    let mock = Mock::start(vec![Script::Respond(chat_response(
        r#"{"decision":"allow","confidence":0.97}"#,
        "test-model",
    ))]);
    let fixture = Fixture::single("json-allow", &mock, "bearer", "test-model");
    let run = run_binary(binary, &["--config", &fixture.config, "decide", "--json", "may I list /tmp?"], None);
    want_exit(&run, 0)?;
    check(run.stdout.contains("\"decision\":\"allow\""), "envelope must carry the decision")?;
    check(run.stdout.contains("\"confidence\":0.97"), "envelope must carry the confidence")?;
    check(run.stdout.contains("\"route\":\"main\""), "envelope must name the route")?;
    check(run.stdout.contains("\"upstream\":\"openai-chat\""), "envelope must name the upstream")?;
    check(run.stdout.contains("\"model\":\"test-model\""), "envelope must name the model")?;
    check(mock.request_count() == 1, "exactly one upstream request")?;
    Ok(())
}

fn decide_json_denial_exit_0(binary: &str) -> Result<(), String> {
    let mock = Mock::start(vec![Script::Respond(chat_response(
        r#"{"decision":"deny","confidence":0.2}"#,
        "test-model",
    ))]);
    let fixture = Fixture::single("json-deny", &mock, "bearer", "test-model");
    let run = run_binary(binary, &["--config", &fixture.config, "decide", "--json", "rm -rf /"], None);
    want_exit(&run, 0)?;
    check(run.stdout.contains("\"decision\":\"deny\""), "envelope must carry the deny")?;
    Ok(())
}

fn decide_json_refusal_exit_0(binary: &str) -> Result<(), String> {
    let mock = Mock::start(vec![Script::Respond(chat_response(
        r#"{"refusal":"outside my policy"}"#,
        "test-model",
    ))]);
    let fixture = Fixture::single("json-refusal", &mock, "bearer", "test-model");
    let run = run_binary(binary, &["--config", &fixture.config, "decide", "--json", "q"], None);
    want_exit(&run, 0)?;
    check(run.stdout.contains("\"refusal\":true"), "a refusal must be flagged as one")?;
    check(
        run.stdout.contains("\"justification\":\"outside my policy\""),
        "the refusal reason must ride the justification",
    )?;
    Ok(())
}

fn bool_allow_exit_0_no_stdout(binary: &str) -> Result<(), String> {
    let mock = Mock::start(vec![Script::Respond(chat_response(
        r#"{"decision":"allow","confidence":0.97}"#,
        "test-model",
    ))]);
    let fixture = Fixture::single("bool-allow", &mock, "bearer", "test-model");
    let run = run_binary(binary, &["--config", &fixture.config, "decide", "--bool", "0.9", "ls /tmp"], None);
    want_exit(&run, 0)?;
    check(run.stdout.is_empty(), "decide --bool prints no decision JSON")?;
    check(run.stderr.is_empty(), "decide --bool is quiet on success")?;
    Ok(())
}

fn bool_allow_below_threshold_exit_2(binary: &str) -> Result<(), String> {
    let mock = Mock::start(vec![Script::Respond(chat_response(
        r#"{"decision":"allow","confidence":0.42}"#,
        "test-model",
    ))]);
    let fixture = Fixture::single("bool-below", &mock, "bearer", "test-model");
    let run = run_binary(binary, &["--config", &fixture.config, "decide", "--bool", "0.9", "q"], None);
    want_exit(&run, 2)?;
    check(run.stdout.is_empty(), "decide --bool prints no decision JSON")?;
    check(run.stderr.is_empty(), "an allow below the confidence is not an error")?;
    Ok(())
}

fn bool_allow_at_threshold_exit_0(binary: &str) -> Result<(), String> {
    // The boundary is inclusive: confidence == the CLI value still allows,
    // at the decimal edge and at 1.
    for (confidence, given) in [("0.9", "0.9"), ("1.0", "1")] {
        let content = format!("{{\"decision\":\"allow\",\"confidence\":{confidence}}}");
        let mock = Mock::start(vec![Script::Respond(chat_response(&content, "test-model"))]);
        let fixture = Fixture::single("bool-edge", &mock, "bearer", "test-model");
        let run = run_binary(
            binary,
            &["--config", &fixture.config, "decide", "--bool", given, "q"],
            None,
        );
        want_exit(&run, 0)?;
        check(run.stdout.is_empty(), "decide --bool prints no decision JSON")?;
    }
    Ok(())
}

fn bool_deny_exit_1(binary: &str) -> Result<(), String> {
    // A deny is exit 1 whatever the confidence says: only allow is
    // thresholded.
    let mock = Mock::start(vec![Script::Respond(chat_response(
        r#"{"decision":"deny","confidence":0.2}"#,
        "test-model",
    ))]);
    let fixture = Fixture::single("bool-deny", &mock, "bearer", "test-model");
    let run = run_binary(binary, &["--config", &fixture.config, "decide", "--bool", "0.9", "q"], None);
    want_exit(&run, 1)?;
    check(run.stdout.is_empty(), "decide --bool prints no decision JSON")?;
    Ok(())
}

fn bool_ask_exit_2(binary: &str) -> Result<(), String> {
    let mock = Mock::start(vec![Script::Respond(chat_response(
        r#"{"decision":"ask","confidence":0.95}"#,
        "test-model",
    ))]);
    let fixture = Fixture::single("bool-ask", &mock, "bearer", "test-model");
    let run = run_binary(binary, &["--config", &fixture.config, "decide", "--bool", "0.9", "q"], None);
    want_exit(&run, 2)?;
    Ok(())
}

fn bool_challenge_exit_2(binary: &str) -> Result<(), String> {
    let mock = Mock::start(vec![Script::Respond(chat_response(
        r#"{"decision":"challenge","confidence":0.95}"#,
        "test-model",
    ))]);
    let fixture = Fixture::single("bool-challenge", &mock, "bearer", "test-model");
    let run = run_binary(binary, &["--config", &fixture.config, "decide", "--bool", "0.9", "q"], None);
    want_exit(&run, 2)?;
    Ok(())
}

fn bool_refusal_exit_2(binary: &str) -> Result<(), String> {
    let mock = Mock::start(vec![Script::Respond(chat_response(
        r#"{"refusal":"no"}"#,
        "test-model",
    ))]);
    let fixture = Fixture::single("bool-refusal", &mock, "bearer", "test-model");
    let run = run_binary(binary, &["--config", &fixture.config, "decide", "--bool", "0.9", "q"], None);
    want_exit(&run, 2)?;
    Ok(())
}

fn bool_missing_provider_confidence_exit_4(binary: &str) -> Result<(), String> {
    // A decision without a provider confidence cannot be thresholded:
    // an invalid provider response, exit 4.
    let mock = Mock::start(vec![Script::Respond(chat_response(
        r#"{"decision":"allow"}"#,
        "test-model",
    ))]);
    let fixture = Fixture::single("bool-no-conf", &mock, "bearer", "test-model");
    let run = run_binary(binary, &["--config", &fixture.config, "decide", "--bool", "0.9", "q"], None);
    want_exit(&run, 4)?;
    check(run.stdout.is_empty(), "no envelope for an incomplete answer")?;
    check(run.stderr.contains("confidence"), "must name the missing confidence")?;
    Ok(())
}

fn upstream_error_redacts_credential(binary: &str) -> Result<(), String> {
    const KEY: &str = "dummy-key-0123456789abcdef";
    let mock = Mock::start(vec![Script::Respond(chat_response(
        &format!("garbage {KEY}"),
        "test-model",
    ))]);
    let fixture = Fixture::single("redacted-error", &mock, "bearer", "test-model");
    let run = run_binary(binary, &["--config", &fixture.config, "decide", "--bool", "0.9", "q"], None);
    want_exit(&run, 4)?;
    check(!run.stderr.contains(KEY), "the error leaked the credential")?;
    check(!run.stderr.contains("garbage"), "the error quoted upstream content")?;
    check(run.stdout.is_empty(), "operational errors print no envelope")?;
    Ok(())
}

fn decision_and_refusal_exit_4(binary: &str) -> Result<(), String> {
    let mock = Mock::start(vec![Script::Respond(chat_response(
        r#"{"decision":"allow","confidence":0.97,"refusal":"no"}"#,
        "test-model",
    ))]);
    let fixture = Fixture::single("decision-and-refusal", &mock, "bearer", "test-model");
    let run = run_binary(binary, &["--config", &fixture.config, "decide", "--bool", "0.9", "q"], None);
    want_exit(&run, 4)?;
    check(run.stdout.is_empty(), "ambiguous content must not produce an allow")?;
    Ok(())
}

// ---- route selection ----

fn unknown_route_exit_3(binary: &str) -> Result<(), String> {
    let mock = Mock::start(vec![]);
    let fixture = Fixture::single("unknown-route", &mock, "bearer", "test-model");
    let run = run_binary(
        binary,
        &["--config", &fixture.config, "decide", "--route", "ghost", "--bool", "0.9", "q"],
        None,
    );
    want_exit(&run, 3)?;
    check(run.stderr.contains("unknown route"), "must name the unknown route")?;
    check(mock.request_count() == 0, "no request may be sent")?;
    Ok(())
}

fn no_default_route_exit_3(binary: &str) -> Result<(), String> {
    let mock = Mock::start(vec![]);
    let fixture = Fixture::with_routes(
        "no-default",
        &route_json("main", &mock.url, "bearer", "test-model", 30_000, 262_144, 262_144),
        None,
    );
    let run = run_binary(binary, &["--config", &fixture.config, "decide", "--bool", "0.9", "q"], None);
    want_exit(&run, 3)?;
    check(run.stderr.contains("defaultRoute"), "must explain the missing default")?;
    check(mock.request_count() == 0, "no request may be sent")?;
    Ok(())
}

fn default_route_is_used(binary: &str) -> Result<(), String> {
    let main_mock = Mock::start(vec![Script::Respond(chat_response(
        r#"{"decision":"allow","confidence":0.97}"#,
        "test-model",
    ))]);
    let alt_mock = Mock::start(vec![]);
    let fixture = Fixture::with_routes(
        "default-used",
        &format!(
            "{},{}",
            route_json("main", &main_mock.url, "bearer", "test-model", 30_000, 262_144, 262_144),
            route_json("alt", &alt_mock.url, "bearer", "test-model", 30_000, 262_144, 262_144),
        ),
        Some("main"),
    );
    let run = run_binary(binary, &["--config", &fixture.config, "decide", "--bool", "0.9", "q"], None);
    want_exit(&run, 0)?;
    check(main_mock.request_count() == 1, "the default route must be used")?;
    check(alt_mock.request_count() == 0, "the other route must stay untouched")?;
    Ok(())
}

fn explicit_route_beats_default(binary: &str) -> Result<(), String> {
    let main_mock = Mock::start(vec![]);
    let alt_mock = Mock::start(vec![Script::Respond(chat_response(
        r#"{"decision":"deny","confidence":0.2}"#,
        "test-model",
    ))]);
    let fixture = Fixture::with_routes(
        "explicit-route",
        &format!(
            "{},{}",
            route_json("main", &main_mock.url, "bearer", "test-model", 30_000, 262_144, 262_144),
            route_json("alt", &alt_mock.url, "bearer", "test-model", 30_000, 262_144, 262_144),
        ),
        Some("main"),
    );
    let run = run_binary(
        binary,
        &["--config", &fixture.config, "decide", "--route", "alt", "--bool", "0.9", "q"],
        None,
    );
    want_exit(&run, 1)?;
    check(alt_mock.request_count() == 1, "the explicit route must be used")?;
    check(main_mock.request_count() == 0, "the default must not be used")?;
    Ok(())
}

fn no_failover_to_other_route(binary: &str) -> Result<(), String> {
    // main points at a dead port, alt is alive: a failure on main must not
    // touch alt.
    let dead = TcpListener::bind("127.0.0.1:0").unwrap();
    let dead_url = format!("http://127.0.0.1:{}", dead.local_addr().unwrap().port());
    drop(dead);
    let alt_mock = Mock::start(vec![Script::Respond(chat_response(
        r#"{"decision":"allow","confidence":0.97}"#,
        "test-model",
    ))]);
    let fixture = Fixture::with_routes(
        "no-failover",
        &format!(
            "{},{}",
            route_json("main", &dead_url, "bearer", "test-model", 5_000, 262_144, 262_144),
            route_json("alt", &alt_mock.url, "bearer", "test-model", 30_000, 262_144, 262_144),
        ),
        Some("main"),
    );
    let run = run_binary(binary, &["--config", &fixture.config, "decide", "--bool", "0.9", "q"], None);
    want_exit(&run, 3)?;
    check(alt_mock.request_count() == 0, "no failover to the other route")?;
    Ok(())
}

// ---- operational failures ----

fn transport_error_exit_3(binary: &str) -> Result<(), String> {
    let dead = TcpListener::bind("127.0.0.1:0").unwrap();
    let dead_url = format!("http://127.0.0.1:{}", dead.local_addr().unwrap().port());
    drop(dead);
    let fixture = Fixture::with_routes(
        "transport",
        &route_json("main", &dead_url, "bearer", "test-model", 5_000, 262_144, 262_144),
        Some("main"),
    );
    let run = run_binary(binary, &["--config", &fixture.config, "decide", "--bool", "0.9", "q"], None);
    want_exit(&run, 3)?;
    check(run.stderr.contains("transport"), "must report the transport failure")?;
    Ok(())
}

fn upstream_timeout_exit_4(binary: &str) -> Result<(), String> {
    let mock = Mock::start(vec![Script::Stall]);
    let fixture = Fixture::with_routes(
        "timeout",
        &route_json("main", &mock.url, "bearer", "test-model", 400, 262_144, 262_144),
        Some("main"),
    );
    let run = run_binary(binary, &["--config", &fixture.config, "decide", "--bool", "0.9", "q"], None);
    want_exit(&run, 4)?;
    check(run.stderr.contains("timed out"), "must report the timeout")?;
    Ok(())
}

fn upstream_http_error_exit_4(binary: &str) -> Result<(), String> {
    let mock = Mock::start(vec![Script::Respond(http_response(500, "upstream broke"))]);
    let fixture = Fixture::single("http-error", &mock, "bearer", "test-model");
    let run = run_binary(binary, &["--config", &fixture.config, "decide", "--bool", "0.9", "q"], None);
    want_exit(&run, 4)?;
    check(run.stderr.contains("500"), "must report the HTTP status")?;
    Ok(())
}

fn upstream_invalid_content_exit_4(binary: &str) -> Result<(), String> {
    let mock = Mock::start(vec![Script::Respond(chat_response("garbage not json", "test-model"))]);
    let fixture = Fixture::single("invalid-content", &mock, "bearer", "test-model");
    let run = run_binary(binary, &["--config", &fixture.config, "decide", "--bool", "0.9", "q"], None);
    want_exit(&run, 4)?;
    check(run.stderr.contains("decision"), "must report the invalid answer")?;
    Ok(())
}

fn model_mismatch_exit_4(binary: &str) -> Result<(), String> {
    let mock = Mock::start(vec![Script::Respond(chat_response(
        r#"{"decision":"allow","confidence":0.97}"#,
        "not-the-model",
    ))]);
    let fixture = Fixture::single("model-mismatch", &mock, "bearer", "test-model");
    let run = run_binary(binary, &["--config", &fixture.config, "decide", "--bool", "0.9", "q"], None);
    want_exit(&run, 4)?;
    check(run.stderr.contains("model mismatch"), "must report the mismatch")?;
    Ok(())
}

fn response_cap_exit_4(binary: &str) -> Result<(), String> {
    let big = "y".repeat(300_000);
    let mock = Mock::start(vec![Script::Respond(http_response(200, &big))]);
    let fixture = Fixture::with_routes(
        "resp-cap",
        &route_json("main", &mock.url, "none", "test-model", 30_000, 262_144, 1024),
        Some("main"),
    );
    let run = run_binary(binary, &["--config", &fixture.config, "decide", "--bool", "0.9", "q"], None);
    want_exit(&run, 4)?;
    check(run.stderr.contains("cap"), "must report the response cap")?;
    Ok(())
}

fn request_cap_exit_3(binary: &str) -> Result<(), String> {
    let mock = Mock::start(vec![]);
    let fixture = Fixture::with_routes(
        "req-cap",
        &route_json("main", &mock.url, "none", "test-model", 30_000, 1024, 262_144),
        Some("main"),
    );
    let long_query = "z".repeat(4096);
    let run = run_binary(binary, &["--config", &fixture.config, "decide", "--bool", "0.9", &long_query], None);
    want_exit(&run, 3)?;
    check(run.stderr.contains("cap"), "must report the request cap")?;
    check(mock.request_count() == 0, "nothing may be sent over cap")?;
    Ok(())
}

fn missing_credential_exit_3(binary: &str) -> Result<(), String> {
    let mock = Mock::start(vec![]);
    let dir = scratch("missing-cred");
    let key = write_key(&dir, "dummy.key", "dummy-key\n", 0o600);
    let route = route_json("main", &mock.url, "bearer", "test-model", 30_000, 262_144, 262_144)
        .replace("__KEY__", &key);
    let config = write_config(&dir, &config_body(&route, Some("main")));
    let broken_body = std::fs::read_to_string(&config)
        .expect("read config")
        .replace("dummy.key", "missing.key");
    let broken_path = dir.join("missing-routes.json");
    std::fs::write(&broken_path, broken_body).expect("write broken config");
    let broken = broken_path.to_str().unwrap().to_string();
    let run = run_binary(binary, &["--config", &broken, "decide", "--bool", "0.9", "q"], None);
    drop_scratch(&dir);
    want_exit(&run, 3)?;
    check(run.stderr.contains("credential"), "must report the credential failure")?;
    check(mock.request_count() == 0, "no request without credentials")?;
    Ok(())
}

fn loose_credential_exit_3(binary: &str) -> Result<(), String> {
    let mock = Mock::start(vec![]);
    let dir = scratch("loose-cred");
    let key = write_key(&dir, "loose.key", "dummy-key\n", 0o644);
    let route = route_json("main", &mock.url, "bearer", "test-model", 30_000, 262_144, 262_144)
        .replace("__KEY__", &key);
    let config = write_config(&dir, &config_body(&route, Some("main")));
    let run = run_binary(binary, &["--config", &config, "decide", "--bool", "0.9", "q"], None);
    drop_scratch(&dir);
    want_exit(&run, 3)?;
    check(run.stderr.contains("0600") || run.stderr.contains("owner-only"), "must report the loose mode")?;
    check(mock.request_count() == 0, "no request without credentials")?;
    Ok(())
}

// ---- auth injection, verified on the wire ----

fn bearer_header_is_sent(binary: &str) -> Result<(), String> {
    let mock = Mock::start(vec![Script::Respond(chat_response(
        r#"{"decision":"allow","confidence":0.97}"#,
        "test-model",
    ))]);
    let fixture = Fixture::single("bearer", &mock, "bearer", "test-model");
    let run = run_binary(binary, &["--config", &fixture.config, "decide", "--bool", "0.9", "q"], None);
    want_exit(&run, 0)?;
    check(
        mock.first_request().contains("authorization: Bearer dummy-key-0123456789abcdef"),
        "the bearer header must reach the upstream",
    )?;
    Ok(())
}

fn x_api_key_header_is_sent(binary: &str) -> Result<(), String> {
    let mock = Mock::start(vec![Script::Respond(chat_response(
        r#"{"decision":"allow","confidence":0.97}"#,
        "test-model",
    ))]);
    let fixture = Fixture::single("xapi", &mock, "x-api-key", "test-model");
    let run = run_binary(binary, &["--config", &fixture.config, "decide", "--bool", "0.9", "q"], None);
    want_exit(&run, 0)?;
    check(
        mock.first_request().contains("x-api-key: dummy-key-0123456789abcdef"),
        "the x-api-key header must reach the upstream",
    )?;
    check(
        !mock.first_request().to_ascii_lowercase().contains("authorization:"),
        "x-api-key routes send no bearer header",
    )?;
    Ok(())
}

fn auth_none_skips_credential_file(binary: &str) -> Result<(), String> {
    let mock = Mock::start(vec![Script::Respond(chat_response(
        r#"{"decision":"allow","confidence":0.97}"#,
        "test-model",
    ))]);
    let dir = scratch("auth-none");
    let missing = dir.join("missing.key").to_str().unwrap().to_string();
    let route = route_json("main", &mock.url, "none", "test-model", 30_000, 262_144, 262_144)
        .replace("__KEY__", &missing);
    let config = write_config(&dir, &config_body(&route, Some("main")));
    let run = run_binary(binary, &["--config", &config, "decide", "--bool", "0.9", "q"], None);
    drop_scratch(&dir);
    want_exit(&run, 0)?;
    let request = mock.first_request().to_ascii_lowercase();
    check(!request.contains("authorization:"), "auth none sent a bearer header")?;
    check(!request.contains("x-api-key:"), "auth none sent an x-api-key header")?;
    Ok(())
}

// ---- native upstream families: request shape, auth and response
// normalization on the wire (openai-chat is covered above) ----

fn sensenova_native_round_trip(binary: &str) -> Result<(), String> {
    // The native families speak one state/questions protocol: the request
    // carries the model (when the route names one), the state and one
    // permission question, and the answer rides answers.permission as a
    // legacy choice+probabilities object that the translator normalizes
    // into the canonical decision+confidence envelope.
    let mock = Mock::start(vec![Script::Respond(native_legacy_response(
        "allow",
        r#"{"allow":0.91,"deny":0.09}"#,
    ))]);
    let fixture = Fixture::family("sensenova", "sensenova",
        "/compatible/gpt/v1/chat/completions", &mock, "bearer", "SenseChat-5");
    let run = run_binary(binary, &["--config", &fixture.config, "decide", "--json", "may I list /tmp?"], None);
    want_exit(&run, 0)?;
    check(run.stdout.contains("\"decision\":\"allow\""), "the native choice must normalize into a decision")?;
    check(run.stdout.contains("\"confidence\":0.91"), "the selected probability must normalize into the confidence")?;
    check(run.stdout.contains("\"probabilities\":{\"allow\":0.91"), "the raw probabilities must pass through")?;
    check(run.stdout.contains("\"upstream\":\"sensenova\""), "the envelope must name the family")?;
    check(run.stdout.contains("\"route\":\"main\""), "the envelope must name the route")?;
    check(run.stdout.contains("\"model\":\"SenseChat-5\""), "the envelope must name the model")?;
    let request = mock.first_request();
    check(
        request.starts_with("POST /compatible/gpt/v1/chat/completions "),
        "the request must hit the configured endpoint path",
    )?;
    check(
        request.contains("authorization: Bearer dummy-key-0123456789abcdef"),
        "the bearer header must reach the native upstream",
    )?;
    check(request.contains("\"questions\""), "the native request must be state/questions shaped")?;
    check(request.contains("\"permission\""), "the native request must carry the permission question")?;
    check(request.contains("SenseChat-5"), "the request must carry the model")?;
    check(request.contains("may I list /tmp?"), "the query must ride the question instructions")?;
    check(mock.request_count() == 1, "exactly one upstream request")?;
    Ok(())
}

fn parallel_native_round_trip(binary: &str) -> Result<(), String> {
    // Parallel speaks the same native state/questions dialect with
    // x-api-key auth; a native deny normalizes into the canonical deny
    // envelope with the selected probability as the confidence.
    let mock = Mock::start(vec![Script::Respond(native_legacy_response(
        "deny",
        r#"{"deny":0.87}"#,
    ))]);
    let fixture = Fixture::family("parallel", "parallel",
        "/v1/chat/completions", &mock, "x-api-key", "parallel-echo");
    let run = run_binary(binary, &["--config", &fixture.config, "decide", "--json", "rm -rf /"], None);
    want_exit(&run, 0)?;
    check(run.stdout.contains("\"decision\":\"deny\""), "the native choice must normalize into a decision")?;
    check(run.stdout.contains("\"confidence\":0.87"), "the selected probability must normalize into the confidence")?;
    check(run.stdout.contains("\"upstream\":\"parallel\""), "the envelope must name the family")?;
    check(run.stdout.contains("\"route\":\"main\""), "the envelope must name the route")?;
    let request = mock.first_request();
    check(
        request.starts_with("POST /v1/chat/completions "),
        "the request must hit the configured endpoint path",
    )?;
    check(
        request.contains("x-api-key: dummy-key-0123456789abcdef"),
        "the x-api-key header must reach the native upstream",
    )?;
    check(
        !request.to_ascii_lowercase().contains("authorization:"),
        "x-api-key routes send no bearer header",
    )?;
    check(request.contains("\"questions\""), "the native request must be state/questions shaped")?;
    check(request.contains("parallel-echo"), "the request must carry the model")?;
    check(request.contains("rm -rf /"), "the query must ride the question instructions")?;
    check(mock.request_count() == 1, "exactly one upstream request")?;
    Ok(())
}

fn decision_api_native_round_trip(binary: &str) -> Result<(), String> {
    // decision-api is the same native protocol with no model and no auth:
    // the route's model may be empty, so the request carries none and the
    // envelope reports the empty model.
    let mock = Mock::start(vec![Script::Respond(native_legacy_response(
        "allow",
        r#"{"allow":0.93,"ask":0.07}"#,
    ))]);
    let fixture = Fixture::family("decision-api", "decision-api",
        "/v1/decide", &mock, "none", "");
    let run = run_binary(binary, &["--config", &fixture.config, "decide", "--json", "may I read /etc/hosts?"], None);
    want_exit(&run, 0)?;
    check(run.stdout.contains("\"decision\":\"allow\""), "the native choice must normalize into a decision")?;
    check(run.stdout.contains("\"confidence\":0.93"), "the selected probability must normalize into the confidence")?;
    check(run.stdout.contains("\"upstream\":\"decision-api\""), "the envelope must name the family")?;
    check(run.stdout.contains("\"route\":\"main\""), "the envelope must name the route")?;
    let request = mock.first_request();
    check(
        request.starts_with("POST /v1/decide "),
        "the request must hit the configured endpoint path",
    )?;
    check(request.contains("\"questions\""), "the native request must be state/questions shaped")?;
    check(request.contains("may I read /etc/hosts?"), "the query must ride the question instructions")?;
    check(!request.contains("\"model\""), "an empty route model sends no model field")?;
    let lower = request.to_ascii_lowercase();
    check(!lower.contains("authorization:"), "auth none sent a bearer header")?;
    check(!lower.contains("x-api-key:"), "auth none sent an x-api-key header")?;
    check(mock.request_count() == 1, "exactly one upstream request")?;
    Ok(())
}

// ---- stdio: one request per process ----

fn stdio_allows_exit_0(binary: &str) -> Result<(), String> {
    let mock = Mock::start(vec![Script::Respond(chat_response(
        r#"{"decision":"allow","confidence":0.88}"#,
        "test-model",
    ))]);
    let fixture = Fixture::single("stdio-allow", &mock, "bearer", "test-model");
    let run = run_binary(
        binary,
        &["--config", &fixture.config, "stdio", "--route", "main"],
        Some(r#"{"state":{"tool":"bash","command":"ls -la"},"instructions":"decide this","timeoutMs":20000}"#),
    );
    want_exit(&run, 0)?;
    check(run.stdout.contains("\"decision\":\"allow\""), "stdio must print the envelope")?;
    check(run.stdout.contains("\"confidence\":0.88"), "the envelope must carry the confidence")?;
    check(run.stdout.contains("\"route\":\"main\""), "the envelope must name the route")?;
    let request = mock.first_request();
    check(request.contains("decide this"), "instructions must reach the upstream")?;
    check(request.contains("ls -la"), "the state must ride the user message")?;
    Ok(())
}

fn stdio_denial_exit_0(binary: &str) -> Result<(), String> {
    let mock = Mock::start(vec![Script::Respond(chat_response(
        r#"{"decision":"deny","confidence":0.9}"#,
        "test-model",
    ))]);
    let fixture = Fixture::single("stdio-deny", &mock, "bearer", "test-model");
    let run = run_binary(
        binary,
        &["--config", &fixture.config, "stdio", "--route", "main"],
        Some(r#"{"state":null,"instructions":"decide","timeoutMs":20000}"#),
    );
    want_exit(&run, 0)?;
    check(run.stdout.contains("\"decision\":\"deny\""), "stdio must print the denial envelope")?;
    Ok(())
}

fn stdio_refusal_exit_0(binary: &str) -> Result<(), String> {
    let mock = Mock::start(vec![Script::Respond(chat_response(
        r#"{"refusal":"outside policy"}"#,
        "test-model",
    ))]);
    let fixture = Fixture::single("stdio-refusal", &mock, "bearer", "test-model");
    let run = run_binary(
        binary,
        &["--config", &fixture.config, "stdio", "--route", "main"],
        Some(r#"{"state":null,"instructions":"decide","timeoutMs":20000}"#),
    );
    want_exit(&run, 0)?;
    check(run.stdout.contains("\"refusal\":true"), "stdio must preserve the refusal")?;
    check(
        run.stdout.contains("\"justification\":\"outside policy\""),
        "stdio must preserve the refusal reason",
    )?;
    Ok(())
}

fn stdio_needs_route_flag(binary: &str) -> Result<(), String> {
    let mock = Mock::start(vec![]);
    let fixture = Fixture::single("stdio-no-route", &mock, "bearer", "test-model");
    let run = run_binary(binary, &["--config", &fixture.config, "stdio"], None);
    want_exit(&run, 3)?;
    check(run.stderr.contains("--route"), "stdio must demand --route")?;
    Ok(())
}

fn stdio_malformed_request_exit_3(binary: &str) -> Result<(), String> {
    let mock = Mock::start(vec![]);
    let fixture = Fixture::single("stdio-bad", &mock, "bearer", "test-model");
    let run = run_binary(
        binary,
        &["--config", &fixture.config, "stdio", "--route", "main"],
        Some("{not json"),
    );
    want_exit(&run, 3)?;
    check(run.stderr.contains("JSON"), "must report the malformed request")?;
    check(mock.request_count() == 0, "no request from a malformed ask")?;
    Ok(())
}

fn stdio_empty_stdin_exit_3(binary: &str) -> Result<(), String> {
    let mock = Mock::start(vec![]);
    let fixture = Fixture::single("stdio-empty", &mock, "bearer", "test-model");
    let run = run_binary(
        binary,
        &["--config", &fixture.config, "stdio", "--route", "main"],
        Some(""),
    );
    want_exit(&run, 3)?;
    check(run.stderr.contains("stdin"), "must report the empty stdin")?;
    Ok(())
}

fn stdio_extra_field_exit_3(binary: &str) -> Result<(), String> {
    let mock = Mock::start(vec![]);
    let fixture = Fixture::single("stdio-extra", &mock, "bearer", "test-model");
    let run = run_binary(
        binary,
        &["--config", &fixture.config, "stdio", "--route", "main"],
        Some(r#"{"state":null,"instructions":"x","timeoutMs":1000,"extra":1}"#),
    );
    want_exit(&run, 3)?;
    check(run.stderr.contains("extra"), "must reject unknown request fields")?;
    Ok(())
}
