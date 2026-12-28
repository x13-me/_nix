// Upstream integration tests against a real local mock server on loopback
// HTTP (the config allows http only for loopback). Every scenario asserts
// on recorded requests and exit-relevant statuses, never on timers.

mod common;

use common::{
    chat_response, chat_response_raw_content, chat_response_rich, chat_route_json,
    http_response, native_response, route_json, write_route_config, MockResponse, MockServer,
    Scratch,
};
use serde_json::{json, Value};
use translator::config::Config;
use translator::failure::Failure;
use translator::upstream::{self, Ask, Decision, Envelope};
use translator::{STATUS_LOCAL, STATUS_UPSTREAM};

/// The decide-mode ask: a Null state and the query as the instructions.
fn decide_ask(query: &str) -> Ask {
    Ask {
        state: Value::Null,
        instructions: query.to_string(),
        timeout_ms: 30_000,
    }
}

fn load(scratch: &Scratch, routes: &str) -> Config {
    let path = write_route_config(scratch, &format!("{{\"routes\":{routes}}}"));
    Config::load(&path).expect("config loads")
}

fn decide_env(routes: &str, route: &str, ask: &Ask) -> Result<Envelope, Failure> {
    let scratch = Scratch::new("upstream");
    let config = load(&scratch, routes);
    upstream::decide(&config, route, ask)
}

fn decide_json(routes: &str, route: &str, ask: &Ask) -> Result<String, Failure> {
    decide_env(routes, route, ask).map(|env| env.to_json())
}

// ---- the four families: request shape, auth, model optionality ----

#[test]
fn sensenova_route_sends_bearer_and_the_native_request_body() {
    let mock = MockServer::start(vec![MockResponse::Bytes(native_response(
        r#"{"decision":"allow","confidence":0.9}"#,
        Some("sense-model"),
    ))]);
    let routes = format!(
        "{{{}}}",
        route_json("main", "sensenova", &mock.url, "/v1/decision", "bearer", "sense-model")
    );
    let env = decide_env(&routes, "main", &decide_ask("may I list /tmp?")).unwrap();
    let requests = mock.requests();
    assert_eq!(requests.len(), 1);
    assert!(requests[0].request_line.starts_with("POST /v1/decision "));
    assert_eq!(
        requests[0].header("authorization"),
        Some("Bearer dummy-key-0123456789abcdef")
    );
    let body = requests[0].body_json();
    assert_eq!(body["model"], "sense-model");
    assert_eq!(body["state"], Value::Null);
    assert_eq!(body["questions"]["permission"]["type"], "choice");
    assert_eq!(body["questions"]["permission"]["instructions"], "may I list /tmp?");
    assert_eq!(
        body["questions"]["permission"]["criteria"]["allow"],
        "safe read-only commands"
    );
    assert_eq!(env.model, "sense-model");
    assert_eq!(env.decision, Decision::Allow);
}

#[test]
fn parallel_route_sends_x_api_key_and_omits_the_empty_model() {
    let mock = MockServer::start(vec![MockResponse::Bytes(native_response(
        r#"{"choice":"deny","probabilities":{"deny":0.8,"ask":0.2}}"#,
        None,
    ))]);
    let routes = format!(
        "{{{}}}",
        route_json("main", "parallel", &mock.url, "/v1/decision", "x-api-key", "")
    );
    let env = decide_env(&routes, "main", &decide_ask("may I run rm -rf /?")).unwrap();
    let requests = mock.requests();
    assert_eq!(requests[0].header("x-api-key"), Some("dummy-key-0123456789abcdef"));
    assert_eq!(requests[0].header("authorization"), None);
    let body = requests[0].body_json();
    assert!(
        body.get("model").is_none(),
        "an empty route model must omit the request field: {}",
        requests[0].body
    );
    assert_eq!(body["state"], Value::Null);
    assert_eq!(body["questions"]["permission"]["type"], "choice");
    assert_eq!(env.decision, Decision::Deny);
    assert_eq!(env.model, "");
}

#[test]
fn decision_api_route_auth_is_configurable() {
    let none_mock = MockServer::start(vec![MockResponse::Bytes(native_response(
        r#"{"decision":"ask","confidence":0.5}"#,
        None,
    ))]);
    let bearer_mock = MockServer::start(vec![MockResponse::Bytes(native_response(
        r#"{"decision":"allow","confidence":0.9}"#,
        Some("api-model"),
    ))]);
    let routes = format!(
        "{{{}, {}}}",
        route_json("open", "decision-api", &none_mock.url, "/v1/decision", "none", ""),
        route_json("strict", "decision-api", &bearer_mock.url, "/v1/decision", "bearer", "api-model"),
    );
    decide_env(&routes, "open", &decide_ask("q")).unwrap();
    let recorded = none_mock.requests();
    assert_eq!(recorded[0].header("authorization"), None);
    assert_eq!(recorded[0].header("x-api-key"), None);
    assert!(recorded[0].body_json().get("model").is_none());

    let env = decide_env(&routes, "strict", &decide_ask("q")).unwrap();
    assert_eq!(
        bearer_mock.requests()[0].header("authorization"),
        Some("Bearer dummy-key-0123456789abcdef")
    );
    assert_eq!(env.model, "api-model");
}

#[test]
fn openai_chat_route_sends_the_completions_request_body() {
    let mock = MockServer::start(vec![MockResponse::Bytes(chat_response(
        r#"{"decision":"allow","confidence":0.9}"#,
        Some("test-model"),
    ))]);
    let routes = format!(
        "{{{}}}",
        route_json("main", "openai-chat", &mock.url, "/chat/completions", "bearer", "test-model")
    );
    let env = decide_env(&routes, "main", &decide_ask("may I list /tmp?")).unwrap();
    let requests = mock.requests();
    assert!(requests[0].request_line.starts_with("POST /chat/completions "));
    assert_eq!(
        requests[0].header("authorization"),
        Some("Bearer dummy-key-0123456789abcdef")
    );
    let body = requests[0].body_json();
    assert_eq!(body["model"], "test-model");
    assert_eq!(body["temperature"], 0);
    let messages = body["messages"].as_array().expect("messages array");
    assert_eq!(messages.len(), 2);
    assert_eq!(messages[0]["role"], "system");
    assert!(
        messages[0]["content"]
            .as_str()
            .expect("system content")
            .contains("allow when: safe read-only commands")
    );
    assert_eq!(messages[1]["role"], "user");
    let user: Value = serde_json::from_str(messages[1]["content"].as_str().expect("user content"))
        .expect("user message is JSON");
    assert_eq!(user["state"], Value::Null);
    assert_eq!(user["instructions"], "may I list /tmp?");
    assert_eq!(
        user["options"],
        json!(["allow", "challenge", "deny", "ask"])
    );
    assert_eq!(user["criteria"]["deny"], "destructive commands");
    assert_eq!(env.decision, Decision::Allow);
}

// ---- native answers: legacy choice and canonical decision ----

#[test]
fn native_legacy_confidence_comes_from_the_selected_raw_probability() {
    // The normalized confidence field says 0.99; the selected raw entry
    // says 0.910. Only the raw entry may become the confidence.
    let mock = MockServer::start(vec![MockResponse::Bytes(native_response(
        r#"{"choice":"allow","probabilities":{"allow":0.910,"challenge":0.001,"deny":0.002,"ask":0.087},"confidence":0.99}"#,
        Some("test-model"),
    ))]);
    let routes = format!(
        "{{{}}}",
        route_json("main", "decision-api", &mock.url, "/v1/decision", "bearer", "test-model")
    );
    let env = decide_env(&routes, "main", &decide_ask("q")).unwrap();
    assert_eq!(env.decision, Decision::Allow);
    assert_eq!(env.confidence, 0.910);
    assert_eq!(env.margin, Some(0.910 - 0.087));
    assert!(!env.refusal);
    // The raw probability bytes ride the envelope unrewritten.
    let raw = env.probabilities.as_ref().expect("raw probabilities").get();
    assert!(raw.contains("\"allow\":0.910"), "raw bytes rewritten: {raw}");
    assert!(
        env.to_json().contains("\"probabilities\":{\"allow\":0.910"),
        "envelope rewrote the raw probabilities: {}",
        env.to_json()
    );
}

#[test]
fn native_legacy_requires_the_selected_raw_probability() {
    for (permission, expected) in [
        (r#"{"choice":"allow"}"#, "requires probabilities"),
        (r#"{"choice":"allow","probabilities":{}}"#, "'allow' entry"),
        (
            r#"{"choice":"allow","probabilities":{"deny":1.0},"confidence":0.5}"#,
            "'allow' entry",
        ),
        (
            r#"{"choice":"allow","probabilities":{"allow":1.5}}"#,
            "finite numbers 0..=1",
        ),
        (
            r#"{"choice":"allow","probabilities":{"allow":"high"}}"#,
            "finite numbers 0..=1",
        ),
    ] {
        let mock = MockServer::start(vec![MockResponse::Bytes(native_response(
            permission,
            Some("test-model"),
        ))]);
        let routes = format!(
            "{{{}}}",
            route_json("main", "parallel", &mock.url, "/v1/decision", "bearer", "test-model")
        );
        let err = decide_env(&routes, "main", &decide_ask("q")).unwrap_err();
        assert_eq!(err.status(), STATUS_UPSTREAM, "permission: {permission}");
        assert!(
            err.message().contains(expected),
            "permission {permission}: {}",
            err.message()
        );
    }
}

#[test]
fn native_canonical_decision_and_confidence_is_valid() {
    let plain = MockServer::start(vec![MockResponse::Bytes(native_response(
        r#"{"decision":"deny","confidence":0.75}"#,
        Some("test-model"),
    ))]);
    let routes = format!(
        "{{{}}}",
        route_json("main", "decision-api", &plain.url, "/v1/decision", "bearer", "test-model")
    );
    let env = decide_env(&routes, "main", &decide_ask("q")).unwrap();
    assert_eq!(env.decision, Decision::Deny);
    assert_eq!(env.confidence, 0.75);
    assert_eq!(env.margin, None);
    assert!(env.probabilities.is_none());
    let text = env.to_json();
    assert!(text.contains("\"margin\":null"), "margin must serialize: {text}");
    assert!(text.contains("\"probabilities\":null"), "probabilities must serialize: {text}");

    let with_probs = MockServer::start(vec![MockResponse::Bytes(native_response(
        r#"{"decision":"deny","confidence":0.75,"probabilities":{"deny":0.750,"ask":0.25}}"#,
        Some("test-model"),
    ))]);
    let routes = format!(
        "{{{}}}",
        route_json("main", "decision-api", &with_probs.url, "/v1/decision", "bearer", "test-model")
    );
    let env = decide_env(&routes, "main", &decide_ask("q")).unwrap();
    assert_eq!(env.decision, Decision::Deny);
    assert_eq!(env.confidence, 0.75);
    assert_eq!(env.margin, Some(0.75 - 0.25));
    let raw = env.probabilities.as_ref().expect("raw probabilities").get();
    assert!(raw.contains("\"deny\":0.750"), "raw bytes rewritten: {raw}");
}

#[test]
fn native_missing_or_invalid_confidence_is_an_upstream_error() {
    for permission in [
        r#"{"decision":"allow"}"#,
        r#"{"decision":"allow","confidence":1.5}"#,
        r#"{"decision":"allow","confidence":-0.1}"#,
        r#"{"decision":"allow","confidence":"high"}"#,
        r#"{"decision":"allow","confidence":0.5,"probabilities":{"allow":0.9,"deny":0.1}}"#,
        r#"{"decision":"maybe","confidence":0.5}"#,
        r#"{"justification":"no answer"}"#,
    ] {
        let mock = MockServer::start(vec![MockResponse::Bytes(native_response(
            permission,
            Some("test-model"),
        ))]);
        let routes = format!(
            "{{{}}}",
            route_json("main", "decision-api", &mock.url, "/v1/decision", "bearer", "test-model")
        );
        let err = decide_env(&routes, "main", &decide_ask("q")).unwrap_err();
        assert_eq!(err.status(), STATUS_UPSTREAM, "permission: {permission}");
        assert!(
            err.message().contains("confidence")
                || err.message().contains("must be one of")
                || err.message().contains("no decision"),
            "permission {permission}: {}",
            err.message()
        );
    }
}

#[test]
fn native_margin_is_null_without_other_entries() {
    let mock = MockServer::start(vec![MockResponse::Bytes(native_response(
        r#"{"choice":"allow","probabilities":{"allow":1.0}}"#,
        Some("test-model"),
    ))]);
    let routes = format!(
        "{{{}}}",
        route_json("main", "decision-api", &mock.url, "/v1/decision", "bearer", "test-model")
    );
    let env = decide_env(&routes, "main", &decide_ask("q")).unwrap();
    assert_eq!(env.confidence, 1.0);
    assert_eq!(env.margin, None);
    assert!(env.to_json().contains("\"margin\":null"));
}

#[test]
fn native_rejects_mixed_shapes() {
    for (permission, expected) in [
        (
            r#"{"decision":"allow","confidence":0.9,"choice":"allow","probabilities":{"allow":0.9}}"#,
            "both decision and choice",
        ),
        (
            r#"{"decision":"allow","confidence":0.9,"refusal":"no"}"#,
            "both a decision and a refusal",
        ),
        (
            r#"{"choice":"allow","probabilities":{"allow":0.9},"refusal":"no"}"#,
            "both a decision and a refusal",
        ),
    ] {
        let mock = MockServer::start(vec![MockResponse::Bytes(native_response(
            permission,
            Some("test-model"),
        ))]);
        let routes = format!(
            "{{{}}}",
            route_json("main", "sensenova", &mock.url, "/v1/decision", "bearer", "test-model")
        );
        let err = decide_env(&routes, "main", &decide_ask("q")).unwrap_err();
        assert_eq!(err.status(), STATUS_UPSTREAM, "permission: {permission}");
        assert!(
            err.message().contains(expected),
            "permission {permission}: {}",
            err.message()
        );
    }
}

#[test]
fn native_refusal_is_distinct_and_fails_closed() {
    let mock = MockServer::start(vec![MockResponse::Bytes(native_response(
        r#"{"refusal":"outside my policy"}"#,
        Some("test-model"),
    ))]);
    let routes = format!(
        "{{{}}}",
        route_json("main", "sensenova", &mock.url, "/v1/decision", "bearer", "test-model")
    );
    let env = decide_env(&routes, "main", &decide_ask("q")).unwrap();
    assert_eq!(env.decision, Decision::Ask);
    assert_eq!(env.confidence, 0.0);
    assert_eq!(env.margin, None);
    assert!(env.probabilities.is_none());
    assert_eq!(env.justification, "outside my policy");
    assert!(env.refusal);
    assert_eq!(env.decision_code(), 2);
    assert_eq!(env.decision_code_with_threshold(Some(0.0)), 2);
    assert!(env.to_json().contains("\"refusal\":true"));
}

// ---- native model handling ----

#[test]
fn native_model_is_optional() {
    // An empty route model accepts a response model or nothing at all.
    let supplied = MockServer::start(vec![MockResponse::Bytes(native_response(
        r#"{"decision":"allow","confidence":0.9}"#,
        Some("native-model"),
    ))]);
    let routes = format!(
        "{{{}}}",
        route_json("main", "parallel", &supplied.url, "/v1/decision", "none", "")
    );
    let env = decide_env(&routes, "main", &decide_ask("q")).unwrap();
    assert_eq!(env.model, "native-model");

    let absent = MockServer::start(vec![MockResponse::Bytes(native_response(
        r#"{"decision":"allow","confidence":0.9}"#,
        None,
    ))]);
    let routes = format!(
        "{{{}}}",
        route_json("main", "parallel", &absent.url, "/v1/decision", "none", "")
    );
    let env = decide_env(&routes, "main", &decide_ask("q")).unwrap();
    assert_eq!(env.model, "");

    // A named route model is used as-is when the response has none.
    let named = MockServer::start(vec![MockResponse::Bytes(native_response(
        r#"{"decision":"allow","confidence":0.9}"#,
        None,
    ))]);
    let routes = format!(
        "{{{}}}",
        route_json("main", "decision-api", &named.url, "/v1/decision", "none", "route-model")
    );
    let env = decide_env(&routes, "main", &decide_ask("q")).unwrap();
    assert_eq!(env.model, "route-model");
}

#[test]
fn native_model_mismatch_is_an_upstream_error() {
    let mock = MockServer::start(vec![MockResponse::Bytes(native_response(
        r#"{"decision":"allow","confidence":0.9}"#,
        Some("other-model"),
    ))]);
    let routes = format!(
        "{{{}}}",
        route_json("main", "decision-api", &mock.url, "/v1/decision", "bearer", "route-model")
    );
    let err = decide_env(&routes, "main", &decide_ask("q")).unwrap_err();
    assert_eq!(err.status(), STATUS_UPSTREAM);
    assert!(err.message().contains("model mismatch"));
}

// ---- chat answers ----

#[test]
fn chat_text_parts_are_concatenated() {
    let content = r#"[{"type":"text","text":"{\"decision\":"},{"type":"text","text":"\"allow\",\"confidence\":0.9,\"justification\":\"fine\"}"}]"#;
    let mock = MockServer::start(vec![MockResponse::Bytes(chat_response_raw_content(
        content,
        Some("test-model"),
    ))]);
    let routes = format!("{{{}}}", chat_route_json("main", &mock.url, "bearer", "test-model"));
    let env = decide_env(&routes, "main", &decide_ask("q")).unwrap();
    assert_eq!(env.decision, Decision::Allow);
    assert_eq!(env.confidence, 0.9);
    assert_eq!(env.justification, "fine");
}

#[test]
fn chat_fenced_json_is_parsed() {
    for content in [
        "```json\n{\"decision\":\"challenge\",\"confidence\":0.6,\"justification\":\"writes outside\"}\n```",
        "Sure, here is the decision:\n```\n{\"decision\":\"deny\",\"confidence\":0.7}\n```\nThanks.",
    ] {
        let mock = MockServer::start(vec![MockResponse::Bytes(chat_response(
            content,
            Some("test-model"),
        ))]);
        let routes = format!("{{{}}}", chat_route_json("main", &mock.url, "bearer", "test-model"));
        let env = decide_env(&routes, "main", &decide_ask("q")).unwrap();
        assert!(
            matches!(env.decision, Decision::Challenge | Decision::Deny),
            "content: {content}"
        );
        assert_eq!(env.confidence, if content.starts_with("```") { 0.6 } else { 0.7 });
    }
}

#[test]
fn chat_model_defaults_to_the_route_model() {
    let mock = MockServer::start(vec![MockResponse::Bytes(chat_response(
        r#"{"decision":"allow","confidence":0.9}"#,
        None,
    ))]);
    let routes = format!("{{{}}}", chat_route_json("main", &mock.url, "bearer", "test-model"));
    let env = decide_env(&routes, "main", &decide_ask("q")).unwrap();
    assert_eq!(env.model, "test-model");
}

#[test]
fn bearer_route_injects_the_key_in_the_authorization_header() {
    let mock = MockServer::start(vec![MockResponse::Bytes(chat_response(
        r#"{"decision":"allow","confidence":0.98}"#,
        Some("test-model"),
    ))]);
    let routes = format!("{{{}}}", chat_route_json("main", &mock.url, "bearer", "test-model"));
    let envelope = decide_json(&routes, "main", &decide_ask("may I list /tmp?")).unwrap();
    let requests = mock.requests();
    assert_eq!(requests.len(), 1);
    assert!(requests[0].request_line.starts_with("POST /chat/completions "));
    assert!(requests[0].body.contains("\"model\":\"test-model\""));
    assert_eq!(
        requests[0].header("authorization"),
        Some("Bearer dummy-key-0123456789abcdef")
    );
    assert!(envelope.contains("\"decision\":\"allow\""));
    assert!(envelope.contains("\"route\":\"main\""));
}

#[test]
fn x_api_key_route_injects_the_key_in_the_x_api_key_header() {
    let mock = MockServer::start(vec![MockResponse::Bytes(chat_response(
        r#"{"decision":"deny","confidence":0.9}"#,
        Some("test-model"),
    ))]);
    let routes = format!("{{{}}}", chat_route_json("main", &mock.url, "x-api-key", "test-model"));
    let envelope = decide_json(&routes, "main", &decide_ask("may I run rm -rf /?")).unwrap();
    let requests = mock.requests();
    assert_eq!(requests[0].header("x-api-key"), Some("dummy-key-0123456789abcdef"));
    assert_eq!(requests[0].header("authorization"), None);
    assert!(envelope.contains("\"decision\":\"deny\""));
}

#[test]
fn none_route_sends_no_auth_header() {
    let mock = MockServer::start(vec![MockResponse::Bytes(chat_response(
        r#"{"decision":"ask","confidence":0.4}"#,
        Some("test-model"),
    ))]);
    let routes = format!("{{{}}}", chat_route_json("main", &mock.url, "none", "test-model"));
    decide_json(&routes, "main", &decide_ask("ambiguous")).unwrap();
    let requests = mock.requests();
    assert_eq!(requests[0].header("authorization"), None);
    assert_eq!(requests[0].header("x-api-key"), None);
}

#[test]
fn refusal_is_distinct_and_counts_as_indeterminate() {
    let mock = MockServer::start(vec![MockResponse::Bytes(chat_response(
        r#"{"refusal":"outside my policy"}"#,
        Some("test-model"),
    ))]);
    let routes = format!("{{{}}}", chat_route_json("main", &mock.url, "bearer", "test-model"));
    let env = decide_env(&routes, "main", &decide_ask("q")).unwrap();
    assert_eq!(env.decision_code(), 2);
    assert_eq!(env.decision, Decision::Ask);
    assert_eq!(env.confidence, 0.0);
    assert_eq!(env.justification, "outside my policy");
    assert!(env.refusal);
    assert!(env.to_json().contains("\"refusal\":true"));
}

#[test]
fn usage_and_citations_pass_through_when_present() {
    let mock = MockServer::start(vec![MockResponse::Bytes(chat_response_rich(
        r#"{"decision":"challenge","confidence":0.6}"#,
        Some("test-model"),
    ))]);
    let routes = format!("{{{}}}", chat_route_json("main", &mock.url, "bearer", "test-model"));
    let envelope = decide_json(&routes, "main", &decide_ask("q")).unwrap();
    assert!(envelope.contains("\"usage\":{\"total_tokens\":77}"));
    assert!(envelope.contains("\"citations\":[\"https://example.test/doc\"]"));
}

#[test]
fn model_mismatch_is_an_upstream_error() {
    let mock = MockServer::start(vec![MockResponse::Bytes(chat_response(
        r#"{"decision":"allow","confidence":0.9}"#,
        Some("a-different-model"),
    ))]);
    let routes = format!("{{{}}}", chat_route_json("main", &mock.url, "bearer", "test-model"));
    let err = decide_json(&routes, "main", &decide_ask("q")).unwrap_err();
    assert_eq!(err.status(), STATUS_UPSTREAM);
    assert!(err.message().contains("model mismatch"));
}

#[test]
fn http_error_status_is_an_upstream_error_without_body_details() {
    let mock = MockServer::start(vec![MockResponse::Bytes(http_response(
        500,
        "server exploded with key dummy-key-0123456789abcdef inside",
    ))]);
    let routes = format!("{{{}}}", chat_route_json("main", &mock.url, "bearer", "test-model"));
    let err = decide_json(&routes, "main", &decide_ask("q")).unwrap_err();
    assert_eq!(err.status(), STATUS_UPSTREAM);
    assert!(err.message().contains("500"));
    assert!(
        !err.message().contains("dummy-key"),
        "error must be redacted: {}",
        err.message()
    );
    assert!(
        !err.message().contains("server exploded"),
        "error quoted the upstream body: {}",
        err.message()
    );
}

#[test]
fn invalid_decision_content_is_an_upstream_error() {
    for (content, expected) in [
        ("not json at all", "not a JSON decision"),
        (r#"{"decision":"maybe","confidence":0.5}"#, "must be one of"),
        (r#"{"other":1}"#, "not a JSON decision"),
        (r#"{"decision":"allow"}"#, "confidence"),
        (r#"{"decision":"allow","confidence":0.9,"refusal":"no"}"#, "both a decision and a refusal"),
    ] {
        let mock = MockServer::start(vec![MockResponse::Bytes(chat_response(content, Some("test-model")))]);
        let routes = format!("{{{}}}", chat_route_json("main", &mock.url, "bearer", "test-model"));
        let err = decide_json(&routes, "main", &decide_ask("q")).unwrap_err();
        assert_eq!(err.status(), STATUS_UPSTREAM, "content: {content}");
        assert!(err.message().contains(expected), "content: {content}, got: {}", err.message());
    }
}

#[test]
fn non_json_response_body_is_an_upstream_error() {
    let mock = MockServer::start(vec![MockResponse::Bytes(http_response(200, "<<not json>>"))]);
    let routes = format!("{{{}}}", chat_route_json("main", &mock.url, "bearer", "test-model"));
    let err = decide_json(&routes, "main", &decide_ask("q")).unwrap_err();
    assert_eq!(err.status(), STATUS_UPSTREAM);
    assert!(err.message().contains("not valid JSON"));
}

// ---- stdio: one structured request per process ----

#[test]
fn stdio_state_rides_the_native_request_unchanged() {
    let mock = MockServer::start(vec![MockResponse::Bytes(native_response(
        r#"{"decision":"allow","confidence":0.9}"#,
        Some("test-model"),
    ))]);
    let routes = format!(
        "{{{}}}",
        route_json("main", "decision-api", &mock.url, "/v1/decision", "bearer", "test-model")
    );
    let scratch = Scratch::new("stdio-native");
    let config = load(&scratch, &routes);
    let ask = upstream::parse_stdio_request(
        r#"{"state":{"tool":"bash","command":"ls -la"},"instructions":"decide this now","timeoutMs":20000}"#,
    )
    .unwrap();
    assert_eq!(ask.state, json!({"tool": "bash", "command": "ls -la"}));
    assert_eq!(ask.instructions, "decide this now");
    assert_eq!(ask.timeout_ms, 20000);
    let env = upstream::decide(&config, "main", &ask).unwrap();
    assert_eq!(env.decision, Decision::Allow);
    let body = mock.requests()[0].body_json();
    assert_eq!(body["state"], json!({"tool": "bash", "command": "ls -la"}));
    assert_eq!(body["questions"]["permission"]["instructions"], "decide this now");
}

#[test]
fn stdio_timeout_is_min_of_request_and_route() {
    // Route 30000ms, request 400ms: effective 400ms -> upstream timeout.
    let mock = MockServer::start(vec![MockResponse::Stall]);
    let routes = format!("{{{}}}", chat_route_json("main", &mock.url, "bearer", "test-model"));
    let scratch = Scratch::new("stdio-min");
    let config = load(&scratch, &routes);
    let stdio_ask = upstream::parse_stdio_request(
        r#"{"state":null,"instructions":"decide","timeoutMs":400}"#,
    )
    .unwrap();
    assert_eq!(stdio_ask.state, Value::Null);
    assert_eq!(stdio_ask.instructions, "decide");
    let err = upstream::decide(&config, "main", &stdio_ask).unwrap_err();
    assert_eq!(err.status(), STATUS_UPSTREAM);
    assert!(err.message().contains("timed out"));
}

// ---- operational failures, no failover ----

#[test]
fn stalled_upstream_times_out_as_upstream_error() {
    let mock = MockServer::start(vec![MockResponse::Stall]);
    let scratch = Scratch::new("timeout");
    let key_path = common::write_dummy_key(&scratch);
    let routes = format!(
        r#"{{"routes":{{"main":{{"upstream":"openai-chat","baseUrl":"{}","endpointPath":"/chat/completions","model":"test-model","credentialFile":"{key_path}","authHeader":"bearer","criteria":{{"allow":"a","challenge":"c","deny":"d","ask":"q"}},"timeoutMs":400,"maxRequestBytes":262144,"maxResponseBytes":262144}}}}}}"#,
        mock.url
    );
    let config_path = write_route_config(&scratch, &routes);
    let config = Config::load(&config_path).unwrap();
    let err = upstream::decide(&config, "main", &decide_ask("q")).unwrap_err();
    assert_eq!(err.status(), STATUS_UPSTREAM);
    assert!(err.message().contains("timed out"), "got: {}", err.message());
}

#[test]
fn refused_connection_is_a_local_transport_error() {
    // A port that is bound then released stays refused for this test.
    let dead = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let dead_url = format!("http://127.0.0.1:{}", dead.local_addr().unwrap().port());
    drop(dead);
    let alive = MockServer::start(vec![]);
    let routes = format!(
        "{{{}, {}}}",
        chat_route_json("dead", &dead_url, "bearer", "test-model"),
        chat_route_json("alive", &alive.url, "bearer", "test-model"),
    );
    let err = decide_json(&routes, "dead", &decide_ask("q")).unwrap_err();
    assert_eq!(err.status(), STATUS_LOCAL);
    assert!(err.message().contains("transport"), "got: {}", err.message());
    // No failover: the alive route was never contacted.
    assert_eq!(alive.requests().len(), 0);
}

#[test]
fn request_over_the_cap_fails_locally_without_sending() {
    let mock = MockServer::start(vec![MockResponse::Bytes(chat_response(
        r#"{"decision":"allow","confidence":0.9}"#,
        Some("test-model"),
    ))]);
    let scratch = Scratch::new("req-cap");
    let key_path = common::write_dummy_key(&scratch);
    let routes = format!(
        r#"{{"routes":{{"main":{{"upstream":"openai-chat","baseUrl":"{}","endpointPath":"/chat/completions","model":"test-model","credentialFile":"{key_path}","authHeader":"none","criteria":{{"allow":"a","challenge":"c","deny":"d","ask":"q"}},"timeoutMs":30000,"maxRequestBytes":1024,"maxResponseBytes":262144}}}}}}"#,
        mock.url
    );
    let config_path = write_route_config(&scratch, &routes);
    let config = Config::load(&config_path).unwrap();
    let big_query = "x".repeat(2048);
    let err = upstream::decide(&config, "main", &decide_ask(&big_query)).unwrap_err();
    assert_eq!(err.status(), STATUS_LOCAL);
    assert!(err.message().contains("over the route cap"));
    assert_eq!(mock.requests().len(), 0, "nothing may be sent over cap");
}

#[test]
fn response_over_the_cap_is_an_upstream_error() {
    let big_body = "y".repeat(300_000);
    let mock = MockServer::start(vec![MockResponse::Bytes(http_response(200, &big_body))]);
    let scratch = Scratch::new("resp-cap");
    let key_path = common::write_dummy_key(&scratch);
    let routes = format!(
        r#"{{"routes":{{"main":{{"upstream":"openai-chat","baseUrl":"{}","endpointPath":"/chat/completions","model":"test-model","credentialFile":"{key_path}","authHeader":"none","criteria":{{"allow":"a","challenge":"c","deny":"d","ask":"q"}},"timeoutMs":30000,"maxRequestBytes":262144,"maxResponseBytes":1024}}}}}}"#,
        mock.url
    );
    let config_path = write_route_config(&scratch, &routes);
    let config = Config::load(&config_path).unwrap();
    let err = upstream::decide(&config, "main", &decide_ask("q")).unwrap_err();
    assert_eq!(err.status(), STATUS_UPSTREAM);
    assert!(err.message().contains("over the route cap"));
}

#[test]
fn unknown_route_is_a_local_error_without_any_request() {
    let mock = MockServer::start(vec![]);
    let routes = format!("{{{}}}", chat_route_json("main", &mock.url, "bearer", "test-model"));
    let err = decide_json(&routes, "ghost", &decide_ask("q")).unwrap_err();
    assert_eq!(err.status(), STATUS_LOCAL);
    assert!(err.message().contains("unknown route"));
    assert!(err.message().contains("main"));
    assert_eq!(mock.requests().len(), 0);
}

#[test]
fn bad_credential_file_is_a_local_auth_error() {
    let mock = MockServer::start(vec![]);
    let scratch = Scratch::new("bad-cred");
    // credentialFile points at a missing file: config loads, decide fails.
    let routes = format!(
        "{{\"routes\":{{{}}}}}",
        chat_route_json("main", &mock.url, "bearer", "test-model")
    );
    let config_path = write_route_config(&scratch, &routes);
    // The credential path inside the config must point at a missing file.
    let broken_content = std::fs::read_to_string(&config_path)
        .expect("read config")
        .replace("dummy.key", "missing.key");
    let broken = scratch.path_str("routes-missing-key.json");
    std::fs::write(&broken, broken_content).expect("write broken config");
    let config = Config::load(&broken).unwrap();
    let err = upstream::decide(&config, "main", &decide_ask("q")).unwrap_err();
    assert_eq!(err.status(), STATUS_LOCAL);
    assert!(err.message().contains("credential"));
    assert_eq!(mock.requests().len(), 0);
}
