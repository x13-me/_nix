// End-to-end policy driver for the decision translator: runs the real
// binary as child processes against a real local mock upstream on the
// built-in `decision-api` loopback route and asserts exit codes, stdout
// and stderr. No sleeps anywhere: the mock listener binds before any child
// spawns, and every child is waited on for its true exit event.
//
// The policy under test:
//   decide --json prints the canonical envelope (route, upstream, model,
//   decision, confidence, ...) and exits 0 for every valid answer.
//   decide --bool <confidence> <query> prints no decision JSON and exits:
//     0 allow whose confidence >= the CLI confidence
//     1 deny, 2 ask/challenge/refusal or allow below the confidence
//     3 local (usage, route, auth, transport, bad confidence)
//     4 upstream (timeout, HTTP error, invalid or confidence-less answer)
//   routes --json lists the built-in route table.
//   stdio ignores the confidence flag set entirely (one request in, one
//   envelope out, exit 0).
//
// Build: rustc --edition 2021 -O tests/driver.rs -o bin/policy-driver
// Run:   policy-driver <path-to-decide> [scenario...]

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::os::unix::process::CommandExt;
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};

/// The built-in `decision-api` route points here; the mock owns the port
/// for the whole driver run so rebinding never races TIME_WAIT.
const DECISION_API_PORT: u16 = 18777;

enum Script {
    Respond(Vec<u8>),
}

struct MockState {
    script: Vec<Script>,
    index: usize,
    requests: Vec<String>,
}

struct Mock {
    state: Arc<Mutex<MockState>>,
}

impl Mock {
    fn start() -> Mock {
        let listener = TcpListener::bind(("127.0.0.1", DECISION_API_PORT)).expect("bind mock");
        let state = Arc::new(Mutex::new(MockState {
            script: Vec::new(),
            index: 0,
            requests: Vec::new(),
        }));
        let recorded = Arc::clone(&state);
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let mut stream = match stream {
                    Ok(stream) => stream,
                    Err(_) => continue,
                };
                let Some(request) = read_request(&mut stream) else {
                    continue;
                };
                let response = {
                    let mut state = recorded
                        .lock()
                        .unwrap_or_else(|poisoned| poisoned.into_inner());
                    state.requests.push(request);
                    let response = match state.script.get(state.index) {
                        Some(Script::Respond(bytes)) => Some(bytes.clone()),
                        None => None,
                    };
                    state.index += 1;
                    response
                };
                if let Some(bytes) = response {
                    let _ = stream.write_all(&bytes);
                    let _ = stream.flush();
                }
            }
        });
        Mock { state }
    }

    fn set_script(&self, script: Vec<Script>) {
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        state.script = script;
        state.index = 0;
        state.requests.clear();
    }

    fn request_count(&self) -> usize {
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .requests
            .len()
    }

    fn first_request(&self) -> String {
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .requests
            .first()
            .cloned()
            .unwrap_or_default()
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

/// A native decision-api 200 response for the built-in route's model.
fn native_response(permission: &str) -> Vec<u8> {
    http_response(
        200,
        &format!(
            "{{\"model\":\"SenseNova-Decision\",\"answers\":{{\"permission\":{permission}}}}}"
        ),
    )
}

fn native_legacy(choice: &str, probabilities: &str) -> Vec<u8> {
    native_response(&format!(
        "{{\"choice\":\"{choice}\",\"probabilities\":{probabilities}}}"
    ))
}

// ---- child process harness ----

struct Run {
    code: i32,
    stdout: String,
    stderr: String,
}

fn run_binary(binary: &str, args: &[&str], stdin_text: Option<&str>) -> Run {
    run_named("decide", binary, args, stdin_text)
}

/// Runs the binary with a chosen argv[0], the way a multi-call symlink
/// (`decide-stdio`, `decide-routes`) selects its applet.
fn run_named(applet: &str, binary: &str, args: &[&str], stdin_text: Option<&str>) -> Run {
    let mut command = Command::new(binary);
    command.arg0(applet);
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
    run: fn(&str, &Mock) -> Result<(), String>,
}

fn scenarios() -> Vec<Scenario> {
    vec![
        Scenario { name: "help_top", run: help_top },
        Scenario { name: "help_decide", run: help_decide },
        Scenario { name: "help_stdio", run: help_stdio },
        Scenario { name: "help_routes", run: help_routes },
        Scenario { name: "no_args_is_a_usage_error", run: no_args_is_a_usage_error },
        Scenario { name: "unknown_subcommand", run: unknown_subcommand },
        Scenario { name: "unknown_option", run: unknown_option },
        Scenario { name: "config_flag_is_gone", run: config_flag_is_gone },
        Scenario { name: "routes_lists_builtin_routes", run: routes_lists_builtin_routes },
        Scenario { name: "routes_requires_json", run: routes_requires_json },
        Scenario { name: "routes_rejects_route", run: routes_rejects_route },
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
        Scenario { name: "upstream_http_error_exit_4", run: upstream_http_error_exit_4 },
        Scenario { name: "upstream_invalid_content_exit_4", run: upstream_invalid_content_exit_4 },
        Scenario { name: "decision_and_refusal_exit_4", run: decision_and_refusal_exit_4 },
        Scenario { name: "model_mismatch_exit_4", run: model_mismatch_exit_4 },
        Scenario { name: "response_cap_exit_4", run: response_cap_exit_4 },
        Scenario { name: "request_cap_exit_3", run: request_cap_exit_3 },
        Scenario { name: "auth_none_skips_credential_file", run: auth_none_skips_credential_file },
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
    let mock = Mock::start();
    let only: Vec<String> = std::env::args().skip(2).collect();
    let mut failed = 0;
    let mut ran = 0;
    for scenario in scenarios() {
        if !only.is_empty() && !only.iter().any(|name| name == scenario.name) {
            continue;
        }
        mock.set_script(Vec::new());
        ran += 1;
        match (scenario.run)(&binary, &mock) {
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

fn help_top(binary: &str, _mock: &Mock) -> Result<(), String> {
    let run = run_binary(binary, &["--help"], None);
    want_exit(&run, 0)?;
    check(run.stdout.contains("Usage:"), "help must show usage")?;
    check(run.stdout.contains("decide-stdio"), "help must list the stdio companion name")?;
    check(run.stdout.contains("decide-routes"), "help must list the routes companion name")?;
    check(run.stdout.contains("Examples:"), "help must show examples")?;
    check(!run.stdout.contains("--config"), "help must not mention --config")?;
    Ok(())
}

fn help_decide(binary: &str, _mock: &Mock) -> Result<(), String> {
    let run = run_binary(binary, &["--help"], None);
    want_exit(&run, 0)?;
    check(run.stdout.contains("--bool"), "decide help must explain --bool")?;
    check(run.stdout.contains("<confidence>"), "decide help must document the required confidence value")?;
    check(
        run.stdout.contains("0 allow, 1 deny, 2 ask"),
        "decide help must document the exit codes",
    )?;
    check(!run.stdout.contains("--config"), "decide help must not mention --config")?;
    Ok(())
}

fn help_stdio(binary: &str, _mock: &Mock) -> Result<(), String> {
    let run = run_named("decide-stdio", binary, &["--help"], None);
    want_exit(&run, 0)?;
    check(run.stdout.contains("\"state\""), "stdio help must document the request shape")?;
    check(run.stdout.contains("8 MiB"), "stdio help must document the cap")?;
    check(run.stdout.contains("envelope"), "stdio help must document the envelope")?;
    Ok(())
}

fn help_routes(binary: &str, _mock: &Mock) -> Result<(), String> {
    let run = run_named("decide-routes", binary, &["--help"], None);
    want_exit(&run, 0)?;
    check(run.stdout.contains("defaultRoute"), "routes help must document the output")?;
    Ok(())
}

fn no_args_is_a_usage_error(binary: &str, _mock: &Mock) -> Result<(), String> {
    let run = run_binary(binary, &[], None);
    want_exit(&run, 3)?;
    check(run.stdout.is_empty(), "usage errors print nothing on stdout")?;
    check(run.stderr.contains("--json"), "the error must be actionable")?;
    check(run.stderr.contains("--help"), "the error must point at --help")?;
    Ok(())
}

fn unknown_subcommand(binary: &str, _mock: &Mock) -> Result<(), String> {
    let run = run_named("decide-stdio", binary, &["bogus"], None);
    want_exit(&run, 3)?;
    check(run.stderr.contains("decide-stdio takes no <query>"), "must reject positional arguments")?;
    Ok(())
}

fn unknown_option(binary: &str, _mock: &Mock) -> Result<(), String> {
    let run = run_binary(binary, &["--json", "--wat"], None);
    want_exit(&run, 3)?;
    check(run.stderr.contains("unknown option"), "must name the bad flag")?;
    Ok(())
}

fn config_flag_is_gone(binary: &str, _mock: &Mock) -> Result<(), String> {
    let run = run_binary(binary, &["--config", "/etc/decide/routes.json", "--json", "q"], None);
    want_exit(&run, 3)?;
    check(run.stderr.contains("unknown option"), "routes must be hard-coded, not configured")?;
    Ok(())
}

fn routes_lists_builtin_routes(binary: &str, _mock: &Mock) -> Result<(), String> {
    let run = run_named("decide-routes", binary, &["--json"], None);
    want_exit(&run, 0)?;
    check(run.stdout.contains("\"defaultRoute\":\"sensenova\""), "default route must be sensenova")?;
    for route in [
        "sensenova",
        "parallel",
        "subq",
        "decision-api",
        "openai-chat",
        "nvidia-pplx-decider",
        "nvidia-nemotron-decision",
        "nvidia-nemotron-super",
    ] {
        check(run.stdout.contains(&format!("\"name\":\"{route}\"")), &format!("routes must list {route}"))?;
    }
    check(run.stdout.contains("perplexity-ai/pplx-decider-v1.3"), "routes must list the pplx model")?;
    check(run.stdout.contains("nvidia/nemotron-3.5-decision-8b"), "routes must list the nemotron decision model")?;
    check(run.stdout.contains("nvidia/nemotron-3.5-super-vl-120b-a12b"), "routes must list the nemotron chat model")?;
    Ok(())
}

fn routes_requires_json(binary: &str, _mock: &Mock) -> Result<(), String> {
    let run = run_named("decide-routes", binary, &[], None);
    want_exit(&run, 3)?;
    check(run.stderr.contains("--json"), "routes must demand --json")?;
    Ok(())
}

fn routes_rejects_route(binary: &str, _mock: &Mock) -> Result<(), String> {
    let run = run_named("decide-routes", binary, &["--json", "--route", "subq"], None);
    want_exit(&run, 3)?;
    check(run.stderr.contains("--route"), "routes must reject --route")?;
    Ok(())
}

fn decide_needs_json_or_bool(binary: &str, _mock: &Mock) -> Result<(), String> {
    let run = run_binary(binary, &["q"], None);
    want_exit(&run, 3)?;
    check(run.stderr.contains("--json"), "must demand --json or --bool")?;
    Ok(())
}

fn decide_needs_query(binary: &str, _mock: &Mock) -> Result<(), String> {
    let run = run_binary(binary, &["--bool", "0.9"], None);
    want_exit(&run, 3)?;
    check(run.stderr.contains("<query>"), "must demand the query")?;
    Ok(())
}

// ---- the --bool confidence value itself (usage exit 3 territory) ----

fn bool_needs_a_value_exit_3(binary: &str, mock: &Mock) -> Result<(), String> {
    for args in [
        vec!["--route", "decision-api", "--bool"],
        vec!["--route", "decision-api", "--bool", "", "q"],
    ] {
        let run = run_binary(binary, &args, None);
        want_exit(&run, 3)?;
        check(run.stdout.is_empty(), "usage errors print nothing on stdout")?;
        check(
            run.stderr.contains("--bool needs a value"),
            "must name the missing --bool value",
        )?;
    }
    check(mock.request_count() == 0, "no request may leave for a usage error")?;
    Ok(())
}

fn bool_malformed_confidence_exit_3(binary: &str, mock: &Mock) -> Result<(), String> {
    for bad in ["abc", "0,9"] {
        mock.set_script(Vec::new());
        let run = run_binary(
            binary,
            &["--route", "decision-api", "--bool", bad, "q"],
            None,
        );
        want_exit(&run, 3)?;
        check(run.stdout.is_empty(), "a bad confidence prints nothing on stdout")?;
        check(run.stderr.contains("confidence"), "must name the bad confidence")?;
        check(mock.request_count() == 0, "no request may leave with a bad confidence")?;
    }
    Ok(())
}

fn bool_out_of_range_confidence_exit_3(binary: &str, mock: &Mock) -> Result<(), String> {
    for bad in ["1.5", "-0.25", "2"] {
        mock.set_script(Vec::new());
        let run = run_binary(
            binary,
            &["--route", "decision-api", "--bool", bad, "q"],
            None,
        );
        want_exit(&run, 3)?;
        check(run.stdout.is_empty(), "an out-of-range confidence prints nothing on stdout")?;
        check(run.stderr.contains("confidence"), "must name the bad confidence")?;
        check(mock.request_count() == 0, "no request may leave with a bad confidence")?;
    }
    Ok(())
}

fn bool_non_finite_confidence_exit_3(binary: &str, mock: &Mock) -> Result<(), String> {
    for bad in ["nan", "inf"] {
        mock.set_script(Vec::new());
        let run = run_binary(
            binary,
            &["--route", "decision-api", "--bool", bad, "q"],
            None,
        );
        want_exit(&run, 3)?;
        check(run.stdout.is_empty(), "a non-finite confidence prints nothing on stdout")?;
        check(run.stderr.contains("confidence"), "must name the bad confidence")?;
        check(mock.request_count() == 0, "no request may leave with a bad confidence")?;
    }
    Ok(())
}

fn json_and_bool_exit_3(binary: &str, _mock: &Mock) -> Result<(), String> {
    let run = run_binary(
        binary,
        &["--json", "--bool", "0.9", "q"],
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

fn bool_and_json_exit_3(binary: &str, _mock: &Mock) -> Result<(), String> {
    let run = run_binary(
        binary,
        &["--bool", "0.9", "--json", "q"],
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

fn bool_flag_as_value_exit_3(binary: &str, _mock: &Mock) -> Result<(), String> {
    let conflict = run_binary(
        binary,
        &["--bool", "--json", "q"],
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
        &["--bool", "--route", "decision-api", "q"],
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

// ---- decide --json / --bool against the loopback mock ----

fn decide_json_allows_exit_0(binary: &str, mock: &Mock) -> Result<(), String> {
    mock.set_script(vec![Script::Respond(native_legacy(
        "allow",
        r#"{"allow":0.97,"deny":0.03}"#,
    ))]);
    let run = run_binary(
        binary,
        &["--route", "decision-api", "--json", "may I list /tmp?"],
        None,
    );
    want_exit(&run, 0)?;
    check(run.stdout.contains("\"decision\":\"allow\""), "envelope must carry the decision")?;
    check(run.stdout.contains("\"confidence\":0.97"), "envelope must carry the confidence")?;
    check(run.stdout.contains("\"route\":\"decision-api\""), "envelope must name the route")?;
    check(run.stdout.contains("\"upstream\":\"decision-api\""), "envelope must name the upstream")?;
    check(run.stdout.contains("\"model\":\"SenseNova-Decision\""), "envelope must name the model")?;
    check(mock.request_count() == 1, "exactly one upstream request")?;
    let request = mock.first_request();
    check(request.starts_with("POST /v1/decisions "), "request must hit the route endpoint")?;
    check(request.contains("\"questions\""), "native request must be state/questions shaped")?;
    check(request.contains("may I list /tmp?"), "query must ride the question instructions")?;
    Ok(())
}

fn decide_json_denial_exit_0(binary: &str, mock: &Mock) -> Result<(), String> {
    mock.set_script(vec![Script::Respond(native_legacy(
        "deny",
        r#"{"deny":0.2,"allow":0.8}"#,
    ))]);
    let run = run_binary(
        binary,
        &["--route", "decision-api", "--json", "rm -rf /"],
        None,
    );
    want_exit(&run, 0)?;
    check(run.stdout.contains("\"decision\":\"deny\""), "envelope must carry the deny")?;
    Ok(())
}

fn decide_json_refusal_exit_0(binary: &str, mock: &Mock) -> Result<(), String> {
    mock.set_script(vec![Script::Respond(native_response(
        r#"{"refusal":"outside my policy"}"#,
    ))]);
    let run = run_binary(
        binary,
        &["--route", "decision-api", "--json", "q"],
        None,
    );
    want_exit(&run, 0)?;
    check(run.stdout.contains("\"refusal\":true"), "a refusal must be flagged as one")?;
    check(
        run.stdout.contains("\"justification\":\"outside my policy\""),
        "the refusal reason must ride the justification",
    )?;
    Ok(())
}

fn bool_allow_exit_0_no_stdout(binary: &str, mock: &Mock) -> Result<(), String> {
    mock.set_script(vec![Script::Respond(native_legacy(
        "allow",
        r#"{"allow":0.97,"deny":0.03}"#,
    ))]);
    let run = run_binary(
        binary,
        &["--route", "decision-api", "--bool", "0.9", "ls /tmp"],
        None,
    );
    want_exit(&run, 0)?;
    check(run.stdout.is_empty(), "decide --bool prints no decision JSON")?;
    check(run.stderr.is_empty(), "decide --bool is quiet on success")?;
    Ok(())
}

fn bool_allow_below_threshold_exit_2(binary: &str, mock: &Mock) -> Result<(), String> {
    mock.set_script(vec![Script::Respond(native_legacy(
        "allow",
        r#"{"allow":0.42,"deny":0.58}"#,
    ))]);
    let run = run_binary(
        binary,
        &["--route", "decision-api", "--bool", "0.9", "q"],
        None,
    );
    want_exit(&run, 2)?;
    check(run.stdout.is_empty(), "decide --bool prints no decision JSON")?;
    check(run.stderr.is_empty(), "an allow below the confidence is not an error")?;
    Ok(())
}

fn bool_allow_at_threshold_exit_0(binary: &str, mock: &Mock) -> Result<(), String> {
    for (confidence, given) in [("0.9", "0.9"), ("1.0", "1")] {
        let probabilities = format!("{{\"allow\":{confidence}}}");
        mock.set_script(vec![Script::Respond(native_legacy("allow", &probabilities))]);
        let run = run_binary(
            binary,
            &["--route", "decision-api", "--bool", given, "q"],
            None,
        );
        want_exit(&run, 0)?;
        check(run.stdout.is_empty(), "decide --bool prints no decision JSON")?;
    }
    Ok(())
}

fn bool_deny_exit_1(binary: &str, mock: &Mock) -> Result<(), String> {
    mock.set_script(vec![Script::Respond(native_legacy(
        "deny",
        r#"{"deny":0.2,"allow":0.8}"#,
    ))]);
    let run = run_binary(
        binary,
        &["--route", "decision-api", "--bool", "0.9", "q"],
        None,
    );
    want_exit(&run, 1)?;
    check(run.stdout.is_empty(), "decide --bool prints no decision JSON")?;
    Ok(())
}

fn bool_ask_exit_2(binary: &str, mock: &Mock) -> Result<(), String> {
    mock.set_script(vec![Script::Respond(native_legacy(
        "ask",
        r#"{"ask":0.95,"allow":0.05}"#,
    ))]);
    let run = run_binary(
        binary,
        &["--route", "decision-api", "--bool", "0.9", "q"],
        None,
    );
    want_exit(&run, 2)?;
    Ok(())
}

fn bool_challenge_exit_2(binary: &str, mock: &Mock) -> Result<(), String> {
    mock.set_script(vec![Script::Respond(native_legacy(
        "challenge",
        r#"{"challenge":0.95,"allow":0.05}"#,
    ))]);
    let run = run_binary(
        binary,
        &["--route", "decision-api", "--bool", "0.9", "q"],
        None,
    );
    want_exit(&run, 2)?;
    Ok(())
}

fn bool_refusal_exit_2(binary: &str, mock: &Mock) -> Result<(), String> {
    mock.set_script(vec![Script::Respond(native_response(
        r#"{"refusal":"no"}"#,
    ))]);
    let run = run_binary(
        binary,
        &["--route", "decision-api", "--bool", "0.9", "q"],
        None,
    );
    want_exit(&run, 2)?;
    Ok(())
}

fn bool_missing_provider_confidence_exit_4(binary: &str, mock: &Mock) -> Result<(), String> {
    mock.set_script(vec![Script::Respond(native_response(
        r#"{"decision":"allow"}"#,
    ))]);
    let run = run_binary(
        binary,
        &["--route", "decision-api", "--bool", "0.9", "q"],
        None,
    );
    want_exit(&run, 4)?;
    check(run.stdout.is_empty(), "no envelope for an incomplete answer")?;
    check(run.stderr.contains("confidence"), "must name the missing confidence")?;
    Ok(())
}

fn unknown_route_exit_3(binary: &str, mock: &Mock) -> Result<(), String> {
    let run = run_binary(
        binary,
        &["--route", "ghost", "--bool", "0.9", "q"],
        None,
    );
    want_exit(&run, 3)?;
    check(run.stderr.contains("unknown route"), "must name the unknown route")?;
    check(mock.request_count() == 0, "no request may be sent")?;
    Ok(())
}

// ---- operational failures ----

fn upstream_http_error_exit_4(binary: &str, mock: &Mock) -> Result<(), String> {
    mock.set_script(vec![Script::Respond(http_response(500, "upstream broke"))]);
    let run = run_binary(
        binary,
        &["--route", "decision-api", "--bool", "0.9", "q"],
        None,
    );
    want_exit(&run, 4)?;
    check(run.stderr.contains("500"), "must report the HTTP status")?;
    Ok(())
}

fn upstream_invalid_content_exit_4(binary: &str, mock: &Mock) -> Result<(), String> {
    mock.set_script(vec![Script::Respond(http_response(200, "garbage not json"))]);
    let run = run_binary(
        binary,
        &["--route", "decision-api", "--bool", "0.9", "q"],
        None,
    );
    want_exit(&run, 4)?;
    check(run.stderr.contains("upstream"), "must report the invalid answer")?;
    Ok(())
}

fn decision_and_refusal_exit_4(binary: &str, mock: &Mock) -> Result<(), String> {
    mock.set_script(vec![Script::Respond(native_response(
        r#"{"decision":"allow","confidence":0.97,"refusal":"no"}"#,
    ))]);
    let run = run_binary(
        binary,
        &["--route", "decision-api", "--bool", "0.9", "q"],
        None,
    );
    want_exit(&run, 4)?;
    check(run.stdout.is_empty(), "ambiguous content must not produce an allow")?;
    Ok(())
}

fn model_mismatch_exit_4(binary: &str, mock: &Mock) -> Result<(), String> {
    let body = "{\"model\":\"not-the-model\",\"answers\":{\"permission\":{\"decision\":\"allow\",\"confidence\":0.97}}}";
    mock.set_script(vec![Script::Respond(http_response(200, body))]);
    let run = run_binary(
        binary,
        &["--route", "decision-api", "--bool", "0.9", "q"],
        None,
    );
    want_exit(&run, 4)?;
    check(run.stderr.contains("model mismatch"), "must report the mismatch")?;
    Ok(())
}

fn response_cap_exit_4(binary: &str, mock: &Mock) -> Result<(), String> {
    let big = "y".repeat(300_000);
    mock.set_script(vec![Script::Respond(http_response(200, &big))]);
    let run = run_binary(
        binary,
        &["--route", "decision-api", "--bool", "0.9", "q"],
        None,
    );
    want_exit(&run, 4)?;
    check(run.stderr.contains("cap"), "must report the response cap")?;
    Ok(())
}

fn request_cap_exit_3(binary: &str, mock: &Mock) -> Result<(), String> {
    // A 300 KiB state rides stdin (argv cannot carry it); the assembled
    // request exceeds the built-in route's 256 KiB request cap.
    let payload = format!(
        "{{\"state\":\"{}\",\"instructions\":\"q\",\"timeoutMs\":20000}}",
        "z".repeat(300_000)
    );
    let run = run_named(
        "decide-stdio",
        binary,
        &["--route", "decision-api"],
        Some(&payload),
    );
    want_exit(&run, 3)?;
    check(run.stderr.contains("cap"), "must report the request cap")?;
    check(mock.request_count() == 0, "nothing may be sent over cap")?;
    Ok(())
}

fn auth_none_skips_credential_file(binary: &str, mock: &Mock) -> Result<(), String> {
    mock.set_script(vec![Script::Respond(native_legacy(
        "allow",
        r#"{"allow":0.97,"deny":0.03}"#,
    ))]);
    let run = run_binary(
        binary,
        &["--route", "decision-api", "--bool", "0.9", "q"],
        None,
    );
    want_exit(&run, 0)?;
    let request = mock.first_request().to_ascii_lowercase();
    check(!request.contains("authorization:"), "auth none sent a bearer header")?;
    check(!request.contains("x-api-key:"), "auth none sent an x-api-key header")?;
    Ok(())
}

// ---- stdio: one request per process ----

fn stdio_allows_exit_0(binary: &str, mock: &Mock) -> Result<(), String> {
    mock.set_script(vec![Script::Respond(native_legacy(
        "allow",
        r#"{"allow":0.88,"deny":0.12}"#,
    ))]);
    let run = run_named(
        "decide-stdio",
        binary,
        &["--route", "decision-api"],
        Some(r#"{"state":{"tool":"bash","command":"ls -la"},"instructions":"decide this","timeoutMs":20000}"#),
    );
    want_exit(&run, 0)?;
    check(run.stdout.contains("\"decision\":\"allow\""), "stdio must print the envelope")?;
    check(run.stdout.contains("\"confidence\":0.88"), "the envelope must carry the confidence")?;
    check(run.stdout.contains("\"route\":\"decision-api\""), "the envelope must name the route")?;
    let request = mock.first_request();
    check(request.contains("decide this"), "instructions must reach the upstream")?;
    check(request.contains("ls -la"), "the state must ride the request")?;
    Ok(())
}

fn stdio_denial_exit_0(binary: &str, mock: &Mock) -> Result<(), String> {
    mock.set_script(vec![Script::Respond(native_legacy(
        "deny",
        r#"{"deny":0.9,"allow":0.1}"#,
    ))]);
    let run = run_named(
        "decide-stdio",
        binary,
        &["--route", "decision-api"],
        Some(r#"{"state":null,"instructions":"decide","timeoutMs":20000}"#),
    );
    want_exit(&run, 0)?;
    check(run.stdout.contains("\"decision\":\"deny\""), "stdio must print the denial envelope")?;
    Ok(())
}

fn stdio_refusal_exit_0(binary: &str, mock: &Mock) -> Result<(), String> {
    mock.set_script(vec![Script::Respond(native_response(
        r#"{"refusal":"outside policy"}"#,
    ))]);
    let run = run_named(
        "decide-stdio",
        binary,
        &["--route", "decision-api"],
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

fn stdio_needs_route_flag(binary: &str, mock: &Mock) -> Result<(), String> {
    let run = run_named("decide-stdio", binary, &[], None);
    want_exit(&run, 3)?;
    check(run.stderr.contains("--route"), "stdio must demand --route")?;
    check(mock.request_count() == 0, "no request without a route")?;
    Ok(())
}

fn stdio_malformed_request_exit_3(binary: &str, mock: &Mock) -> Result<(), String> {
    let run = run_named(
        "decide-stdio",
        binary,
        &["--route", "decision-api"],
        Some("{not json"),
    );
    want_exit(&run, 3)?;
    check(run.stderr.contains("JSON"), "must report the malformed request")?;
    check(mock.request_count() == 0, "no request from a malformed ask")?;
    Ok(())
}

fn stdio_empty_stdin_exit_3(binary: &str, mock: &Mock) -> Result<(), String> {
    let run = run_named(
        "decide-stdio",
        binary,
        &["--route", "decision-api"],
        Some(""),
    );
    want_exit(&run, 3)?;
    check(run.stderr.contains("stdin"), "must report the empty stdin")?;
    check(mock.request_count() == 0, "no request from empty stdin")?;
    Ok(())
}

fn stdio_extra_field_exit_3(binary: &str, mock: &Mock) -> Result<(), String> {
    let run = run_named(
        "decide-stdio",
        binary,
        &["--route", "decision-api"],
        Some(r#"{"state":null,"instructions":"x","timeoutMs":1000,"extra":1}"#),
    );
    want_exit(&run, 3)?;
    check(run.stderr.contains("extra"), "must reject unknown request fields")?;
    check(mock.request_count() == 0, "no request from a malformed ask")?;
    Ok(())
}
