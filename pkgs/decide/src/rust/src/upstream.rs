// The upstream half: builds the decision ask for the route's one family,
// performs one blocking HTTPS request per process against the fixed
// route, enforces the timeouts and byte caps, and turns a valid upstream
// answer into the canonical envelope.
//
// Four families, named by the route config, with no failover and no
// dynamic selection (see config::SUPPORTED_FAMILIES):
//   sensenova, parallel, decision-api   the native state/questions decision
//                                      APIs: one structured request, and a
//                                      legacy answer (choice plus raw
//                                      probabilities, whose selected entry
//                                      is the confidence) or a canonical one
//                                      (decision plus confidence).
//   openai-chat                        chat completions: a criteria system
//                                      prompt, a user JSON message, and a
//                                      decision JSON answer (plain, fenced
//                                      or split across text parts).

use std::collections::BTreeMap;
use std::io::Read;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::value::RawValue;
use serde_json::{json, Map, Value};

use crate::config::{AuthHeader, Config, Route, FAMILY_OPENAI_CHAT};
use crate::failure::{redact_key, Failure};
use crate::{DECISION_ALLOW, DECISION_DENY, DECISION_INDETERMINATE};

/// One decision ask. `state` rides the request verbatim (structured for
/// native routes, embedded in the user JSON for chat) and `timeout_ms` is
/// the ask's bound; the route's timeoutMs still caps it inside `decide`.
#[derive(Debug, Clone)]
pub struct Ask {
    pub state: Value,
    pub instructions: String,
    pub timeout_ms: u64,
}

/// The one decision vocabulary of the translator; the wire names are the
/// route criteria keys. An upstream answer outside these four names is
/// never a decision.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Decision {
    Allow,
    Challenge,
    Deny,
    Ask,
}

impl Decision {
    pub fn parse(text: &str) -> Option<Decision> {
        match text {
            "allow" => Some(Decision::Allow),
            "challenge" => Some(Decision::Challenge),
            "deny" => Some(Decision::Deny),
            "ask" => Some(Decision::Ask),
            _ => None,
        }
    }

    /// The wire name, which is also the probabilities key of this decision.
    pub fn name(self) -> &'static str {
        match self {
            Decision::Allow => "allow",
            Decision::Challenge => "challenge",
            Decision::Deny => "deny",
            Decision::Ask => "ask",
        }
    }

    /// The exit code ignoring any confidence threshold: 0 allow, 1 deny,
    /// 2 ask/challenge.
    fn code(self) -> u32 {
        match self {
            Decision::Allow => DECISION_ALLOW,
            Decision::Deny => DECISION_DENY,
            Decision::Challenge | Decision::Ask => DECISION_INDETERMINATE,
        }
    }
}

/// The canonical success envelope. Every valid answer becomes exactly
/// this shape: there is no answers field, and margin, probabilities and
/// refusal are always serialized.
#[derive(Debug, Serialize)]
pub struct Envelope {
    pub route: String,
    pub upstream: String,
    pub model: String,
    pub decision: Decision,
    pub confidence: f64,
    pub margin: Option<f64>,
    pub probabilities: Option<Box<RawValue>>,
    pub justification: String,
    pub refusal: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub usage: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub citations: Option<Value>,
}

impl Envelope {
    /// The decide --bool exit code without a confidence threshold: 0
    /// allow, 1 deny, 2 ask/challenge/refusal. Kept for compatibility.
    pub fn decision_code(&self) -> u32 {
        self.decision_code_with_threshold(None)
    }

    /// The decide --bool exit code under a confidence threshold: 0 only
    /// for allow with confidence >= threshold, 1 deny, 2 ask/challenge,
    /// refusal, or allow below the threshold. No threshold (the --json
    /// and stdio shapes, whose code Bend never consumes) means every
    /// allow exits 0.
    pub fn decision_code_with_threshold(&self, threshold: Option<f64>) -> u32 {
        match self.decision {
            Decision::Allow => match threshold {
                Some(floor) if self.confidence >= floor => DECISION_ALLOW,
                Some(_) => DECISION_INDETERMINATE,
                None => DECISION_ALLOW,
            },
            other => other.code(),
        }
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string(self).expect("envelope serialization cannot fail")
    }
}

/// The decision core of one valid answer before the envelope wraps it
/// with the route identity. A refusal is distinct: decision ask,
/// confidence 0, no probabilities, and the reason as the justification.
#[derive(Debug)]
struct Verdict {
    decision: Decision,
    confidence: f64,
    margin: Option<f64>,
    probabilities: Option<Box<RawValue>>,
    justification: String,
    refusal: bool,
}

impl Verdict {
    fn refusal(reason: String) -> Verdict {
        Verdict {
            decision: Decision::Ask,
            confidence: 0.0,
            margin: None,
            probabilities: None,
            justification: reason,
            refusal: true,
        }
    }
}

/// Runs one decision turn against the named route and returns the
/// envelope. The route's timeoutMs is a hard ceiling: the effective
/// timeout is the smaller of the ask's and the route's.
pub fn decide(config: &Config, route_name: &str, ask: &Ask) -> Result<Envelope, Failure> {
    let route = config.route(route_name)?;
    // The credential file is the only key source, and only a route that
    // authenticates reads it: an authHeader none route never opens it.
    let key = match route.auth_header {
        AuthHeader::None => String::new(),
        _ => crate::credential::load(&route.credential_file)?,
    };
    let body = request_body(route, ask)?;
    if body.len() as u64 > route.max_request_bytes {
        return Err(Failure::local(format!(
            "assembled request is {} bytes, over the route cap {}",
            body.len(),
            route.max_request_bytes
        )));
    }
    let timeout_ms = ask.timeout_ms.min(route.timeout_ms);
    send(route, route_name, &key, body, timeout_ms).map_err(|failure| {
        // Every message this turn produced is scrubbed of the key before
        // it leaves: send errors, HTTP error bodies, model mismatch and
        // invalid content alike. The Failure status is preserved.
        match failure {
            Failure::Local(message) => Failure::Local(redact_key(&message, &key)),
            Failure::Upstream(message) => Failure::Upstream(redact_key(&message, &key)),
        }
    })
}

fn request_body(route: &Route, ask: &Ask) -> Result<String, Failure> {
    let value = if route.upstream == FAMILY_OPENAI_CHAT {
        chat_request_body(route, ask)
    } else {
        native_request_body(route, ask)
    };
    serde_json::to_string(&value).map_err(|e| Failure::local(format!("cannot serialize request: {e}")))
}

/// The native state/questions decision request: the model only when the
/// route names one, the state verbatim, and one permission question of
/// type choice carrying the instructions and the route criteria.
fn native_request_body(route: &Route, ask: &Ask) -> Value {
    let mut body = Map::new();
    if !route.model.is_empty() {
        body.insert("model".to_string(), Value::String(route.model.clone()));
    }
    body.insert("state".to_string(), ask.state.clone());
    body.insert(
        "questions".to_string(),
        json!({
            "permission": {
                "type": "choice",
                "instructions": ask.instructions,
                "criteria": {
                    "allow": route.criteria.allow,
                    "challenge": route.criteria.challenge,
                    "deny": route.criteria.deny,
                    "ask": route.criteria.ask,
                },
            },
        }),
    );
    Value::Object(body)
}

/// The chat completions request: the model, temperature 0 for a stable
/// classification, the criteria system prompt, and one user message
/// holding the state, instructions, options and criteria as JSON.
fn chat_request_body(route: &Route, ask: &Ask) -> Value {
    json!({
        "model": route.model,
        "temperature": 0,
        "messages": [
            {"role": "system", "content": chat_system_prompt(route)},
            {"role": "user", "content": chat_user_message(route, ask)},
        ],
    })
}

fn chat_user_message(route: &Route, ask: &Ask) -> String {
    json!({
        "state": ask.state,
        "instructions": ask.instructions,
        "options": ["allow", "challenge", "deny", "ask"],
        "criteria": {
            "allow": route.criteria.allow,
            "challenge": route.criteria.challenge,
            "deny": route.criteria.deny,
            "ask": route.criteria.ask,
        },
    })
    .to_string()
}

fn chat_system_prompt(route: &Route) -> String {
    let c = &route.criteria;
    [
        "You are the decision engine of a permission translator. Classify the request described in the user message into exactly one of four decisions: allow, challenge, deny, or ask.".to_string(),
        "Answer with a single strict JSON object and nothing else:".to_string(),
        "{\"decision\": \"<allow|challenge|deny|ask>\", \"confidence\": <number 0..1>, \"justification\": \"<one short sentence>\"}".to_string(),
        "confidence is your raw confidence in the decision: a finite number between 0 and 1.".to_string(),
        "If you cannot or must not answer, reply instead with {\"refusal\": \"<reason>\"}.".to_string(),
        format!("allow when: {}", c.allow),
        format!("challenge when: {}", c.challenge),
        format!("deny when: {}", c.deny),
        format!("ask when: {}", c.ask),
    ]
    .join("\n\n")
}

/// Client-builder failures happen before credentials are attached. Preserve
/// their source chain so TLS store configuration errors are actionable.
fn error_chain(error: &dyn std::error::Error) -> String {
    let mut message = error.to_string();
    let mut source = error.source();
    while let Some(cause) = source {
        message.push_str(&format!(": {cause}"));
        source = cause.source();
    }
    message
}

fn send(
    route: &Route,
    route_name: &str,
    key: &str,
    body: String,
    timeout_ms: u64,
) -> Result<Envelope, Failure> {
    let url = reqwest::Url::parse(&route.endpoint()).map_err(|e| {
        Failure::local(format!("route '{route_name}' endpoint is not a URL: {e}"))
    })?;
    let client = reqwest::blocking::Client::builder()
        .timeout(Duration::from_millis(timeout_ms))
        .redirect(reqwest::redirect::Policy::none())
        .user_agent(format!("decide/{}", crate::TRANSLATOR_VERSION))
        .build()
        .map_err(|e| Failure::local(format!("cannot build HTTP client: {}", error_chain(&e))))?;
    let mut request = client.post(url).header("content-type", "application/json");
    request = match route.auth_header {
        AuthHeader::Bearer => request.header("authorization", format!("Bearer {key}")),
        AuthHeader::XApiKey => request.header("x-api-key", key),
        AuthHeader::None => request,
    };
    let response = request
        .body(body)
        .send()
        .map_err(|e| classify_send_error(route_name, e))?;
    let status = response.status();
    if !status.is_success() {
        return Err(Failure::upstream(format!(
            "upstream {route_name} answered HTTP {} {}",
            status.as_u16(),
            status.canonical_reason().unwrap_or(""),
        )));
    }
    let bytes = read_capped(response, route.max_response_bytes)
        .map_err(|e| redact_key(&e, key))
        .map_err(Failure::upstream)?;
    parse_response(route, route_name, &bytes)
}

fn classify_send_error(route_name: &str, err: reqwest::Error) -> Failure {
    if err.is_timeout() {
        return Failure::upstream(format!("upstream {route_name} timed out: {err}"));
    }
    if err.is_connect() {
        return Failure::local(format!("transport to route '{route_name}' failed: {err}"));
    }
    if err.is_redirect() {
        return Failure::local(format!(
            "route '{route_name}' redirected; routes must use one fixed endpoint"
        ));
    }
    if err.is_request() {
        return Failure::local(format!("request to route '{route_name}' failed: {err}"));
    }
    Failure::upstream(format!("upstream {route_name} transfer failed: {err}"))
}

/// Reads the success body under the route's response cap.
fn read_capped(response: reqwest::blocking::Response, cap: u64) -> Result<Vec<u8>, String> {
    let mut buf = Vec::new();
    let mut bound = response.take(cap + 1);
    bound
        .read_to_end(&mut buf)
        .map_err(|e| format!("upstream response read failed: {e}"))?;
    if buf.len() as u64 > cap {
        return Err(format!(
            "upstream response is over the route cap of {cap} bytes"
        ));
    }
    Ok(buf)
}

fn parse_response(route: &Route, route_name: &str, bytes: &[u8]) -> Result<Envelope, Failure> {
    if route.upstream == FAMILY_OPENAI_CHAT {
        parse_chat_response(route, route_name, bytes)
    } else {
        parse_native_response(route, route_name, bytes)
    }
}

fn upstream_error(route_name: &str, what: &str) -> Failure {
    Failure::upstream(format!("upstream {route_name} {what}"))
}

/// The model the envelope reports. A response model is always optional:
/// absent means the route's model (which may itself be empty), a supplied
/// one must match a nonempty route model, and an empty route model
/// accepts whatever the response names.
fn resolve_model(route: &Route, route_name: &str, supplied: Option<&Value>) -> Result<String, Failure> {
    let Some(model) = supplied else {
        return Ok(route.model.clone());
    };
    let Value::String(name) = model else {
        return Err(upstream_error(route_name, "model must be a string"));
    };
    if !route.model.is_empty() && name != &route.model {
        return Err(upstream_error(route_name, "model mismatch"));
    }
    Ok(name.clone())
}

fn envelope_of(
    route: &Route,
    route_name: &str,
    model: String,
    verdict: Verdict,
    usage: Option<Value>,
    citations: Option<Value>,
) -> Envelope {
    Envelope {
        route: route_name.to_string(),
        upstream: route.upstream.clone(),
        model,
        decision: verdict.decision,
        confidence: verdict.confidence,
        margin: verdict.margin,
        probabilities: verdict.probabilities,
        justification: verdict.justification,
        refusal: verdict.refusal,
        usage,
        citations,
    }
}

// ---- the native state/questions response ----

/// The top level of a native response. Everything except `answers` is
/// optional and passed through when well formed; the answers bytes stay
/// raw so the probabilities ride the envelope unrewritten.
#[derive(Debug, Deserialize)]
struct NativeResponse<'a> {
    #[serde(default)]
    model: Option<Value>,
    #[serde(borrow, default)]
    answers: Option<&'a RawValue>,
    #[serde(default)]
    usage: Option<Value>,
    #[serde(default)]
    citations: Option<Value>,
}

#[derive(Debug, Deserialize)]
struct NativeAnswers<'a> {
    #[serde(borrow, default)]
    permission: Option<&'a RawValue>,
}

/// One answers.permission object. Unknown fields are fine: the legacy
/// shape carries a normalized confidence this parser deliberately never
/// reads as the confidence.
#[derive(Debug, Deserialize)]
struct NativePermission<'a> {
    #[serde(default)]
    choice: Option<Value>,
    #[serde(default)]
    decision: Option<Value>,
    #[serde(default)]
    confidence: Option<Value>,
    #[serde(default)]
    justification: Option<Value>,
    #[serde(default)]
    refusal: Option<Value>,
    #[serde(borrow, default)]
    probabilities: Option<&'a RawValue>,
}

fn parse_native_response(route: &Route, route_name: &str, bytes: &[u8]) -> Result<Envelope, Failure> {
    let parsed: NativeResponse = serde_json::from_slice(bytes).map_err(|e| {
        Failure::upstream(format!("upstream {route_name} response is not valid JSON: {e}"))
    })?;
    let model = resolve_model(route, route_name, parsed.model.as_ref())?;
    let answers_raw = parsed.answers.ok_or_else(|| {
        upstream_error(route_name, "response has no answers object")
    })?;
    let answers: NativeAnswers = serde_json::from_str(answers_raw.get())
        .map_err(|_| upstream_error(route_name, "answers must be a JSON object"))?;
    let permission_raw = answers
        .permission
        .ok_or_else(|| upstream_error(route_name, "answers has no permission object"))?;
    let permission: NativePermission = serde_json::from_str(permission_raw.get())
        .map_err(|_| upstream_error(route_name, "answers.permission must be a JSON object"))?;
    let verdict = native_verdict(route_name, &permission)?;
    Ok(envelope_of(
        route,
        route_name,
        model,
        verdict,
        parsed.usage.filter(|v| v.is_object()),
        parsed.citations.filter(|v| v.is_array()),
    ))
}

/// The decision core of one answers.permission object: the canonical
/// decision + confidence shape, the legacy choice + raw probabilities
/// shape (whose confidence is the selected raw entry, never the
/// normalized confidence field), or a distinct refusal. A permission
/// naming two shapes is ambiguous and never a result.
fn native_verdict(route_name: &str, permission: &NativePermission<'_>) -> Result<Verdict, Failure> {
    if permission.decision.is_some() && permission.choice.is_some() {
        return Err(upstream_error(route_name, "answers.permission has both decision and choice"));
    }
    if (permission.decision.is_some() || permission.choice.is_some()) && permission.refusal.is_some() {
        return Err(upstream_error(route_name, "answers.permission has both a decision and a refusal"));
    }
    if let Some(decision_value) = permission.decision.as_ref() {
        let decision = want_decision(Some(decision_value), route_name, "answers.permission.decision")?;
        let confidence =
            want_confidence(permission.confidence.as_ref(), route_name, "answers.permission.confidence")?;
        let justification =
            want_optional_text(permission.justification.as_ref(), route_name, "answers.permission.justification")?;
        let (probabilities, margin) = match want_probabilities(
            permission.probabilities,
            route_name,
            "answers.permission.probabilities",
        )? {
            None => (None, None),
            Some(probabilities) => {
                let selected = probabilities.selected_of(decision, route_name)?;
                if selected != confidence {
                    return Err(upstream_error(
                        route_name,
                        "answers.permission.probabilities are inconsistent with the confidence",
                    ));
                }
                let margin = margin_of(&probabilities.values, decision.name());
                (Some(probabilities), margin)
            }
        };
        return Ok(Verdict {
            decision,
            confidence,
            margin,
            probabilities: probabilities.map(|p| p.raw),
            justification,
            refusal: false,
        });
    }
    if let Some(choice_value) = permission.choice.as_ref() {
        // Legacy shape: the confidence is the selected raw entry, so the
        // probabilities are required and the normalized confidence field
        // is ignored entirely.
        let choice = want_decision(Some(choice_value), route_name, "answers.permission.choice")?;
        let justification =
            want_optional_text(permission.justification.as_ref(), route_name, "answers.permission.justification")?;
        let probabilities = want_probabilities(
            permission.probabilities,
            route_name,
            "answers.permission.probabilities",
        )?
        .ok_or_else(|| upstream_error(route_name, "answers.permission.choice requires probabilities"))?;
        let confidence = probabilities.selected_of(choice, route_name)?;
        let margin = margin_of(&probabilities.values, choice.name());
        return Ok(Verdict {
            decision: choice,
            confidence,
            margin,
            probabilities: Some(probabilities.raw),
            justification,
            refusal: false,
        });
    }
    if let Some(refusal) = permission.refusal.as_ref() {
        return Ok(Verdict::refusal(want_refusal_text(
            Some(refusal),
            route_name,
            "answers.permission.refusal",
        )?));
    }
    Err(upstream_error(route_name, "answers.permission has no decision, choice or refusal"))
}

// ---- the chat completions response ----

fn parse_chat_response(route: &Route, route_name: &str, bytes: &[u8]) -> Result<Envelope, Failure> {
    let parsed: Value = serde_json::from_slice(bytes).map_err(|e| {
        Failure::upstream(format!("upstream {route_name} response is not valid JSON: {e}"))
    })?;
    let model = resolve_model(route, route_name, parsed.get("model"))?;
    let content = chat_content(route_name, &parsed)?;
    let verdict = chat_verdict(route_name, &content)?;
    Ok(envelope_of(
        route,
        route_name,
        model,
        verdict,
        parsed.get("usage").filter(|v| v.is_object()).cloned(),
        parsed.get("citations").filter(|v| v.is_array()).cloned(),
    ))
}

/// choices[0].message.content: a plain string, or an array of text parts
/// whose texts are concatenated in order.
fn chat_content(route_name: &str, parsed: &Value) -> Result<String, Failure> {
    let content = parsed
        .get("choices")
        .and_then(Value::as_array)
        .and_then(|choices| choices.first())
        .and_then(|choice| choice.get("message"))
        .and_then(|message| message.get("content"))
        .ok_or_else(|| {
            upstream_error(route_name, "response has no choices[0].message.content")
        })?;
    match content {
        Value::String(text) => Ok(text.clone()),
        Value::Array(parts) => {
            let mut text = String::new();
            for part in parts {
                let object = part
                    .as_object()
                    .ok_or_else(|| upstream_error(route_name, "content parts must be objects"))?;
                if object.get("type").and_then(Value::as_str) != Some("text") {
                    return Err(upstream_error(route_name, "content parts must all have type text"));
                }
                let chunk = object
                    .get("text")
                    .and_then(Value::as_str)
                    .ok_or_else(|| upstream_error(route_name, "text parts need a text string"))?;
                text.push_str(chunk);
            }
            Ok(text)
        }
        _ => Err(upstream_error(
            route_name,
            "content must be a string or an array of text parts",
        )),
    }
}

/// The decision object the model must answer with, and nothing else:
/// unknown fields are rejected, decision needs its confidence, and a
/// content claiming both a decision and a refusal is ambiguous.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ChatDoc {
    #[serde(default)]
    decision: Option<Value>,
    #[serde(default)]
    confidence: Option<Value>,
    #[serde(default)]
    justification: Option<Value>,
    #[serde(default)]
    refusal: Option<Value>,
}

/// The JSON candidate texts of a chat answer: the whole message, then the
/// body of a fenced block when the model wrapped the JSON in one.
fn decision_texts(content: &str) -> Vec<&str> {
    let trimmed = content.trim();
    let mut texts = vec![trimmed];
    if let Some(open) = trimmed.find("```") {
        let after_fence = &trimmed[open + 3..];
        // The opening fence may carry an info string (```json); the JSON
        // starts on the next line. Without a newline there is no body.
        let body = after_fence.split_once('\n').map(|(_, rest)| rest).unwrap_or("");
        let inner = body.rfind("```").map(|end| &body[..end]).unwrap_or(body);
        let inner = inner.trim();
        if inner != trimmed {
            texts.push(inner);
        }
    }
    texts
}

fn chat_verdict(route_name: &str, content: &str) -> Result<Verdict, Failure> {
    let mut failure = upstream_error(route_name, "content is empty");
    for text in decision_texts(content) {
        match parse_chat_doc(route_name, text) {
            Ok(verdict) => return Ok(verdict),
            Err(next) => failure = next,
        }
    }
    Err(failure)
}

fn parse_chat_doc(route_name: &str, text: &str) -> Result<Verdict, Failure> {
    let not_a_decision = || upstream_error(route_name, "content is not a JSON decision");
    // The answer must be a JSON object: serde would otherwise also accept a
    // positional array, which is never a decision.
    let parsed: Value = serde_json::from_str(text).map_err(|_| not_a_decision())?;
    if !parsed.is_object() {
        return Err(not_a_decision());
    }
    let doc: ChatDoc = serde_json::from_value(parsed).map_err(|_| not_a_decision())?;
    if doc.decision.is_some() && doc.refusal.is_some() {
        return Err(upstream_error(route_name, "content has both a decision and a refusal"));
    }
    if let Some(decision_value) = doc.decision.as_ref() {
        let decision = want_decision(Some(decision_value), route_name, "content decision")?;
        let confidence = want_confidence(doc.confidence.as_ref(), route_name, "content confidence")?;
        let justification = want_optional_text(doc.justification.as_ref(), route_name, "content justification")?;
        return Ok(Verdict {
            decision,
            confidence,
            margin: None,
            probabilities: None,
            justification,
            refusal: false,
        });
    }
    if let Some(refusal_value) = doc.refusal.as_ref() {
        return Ok(Verdict::refusal(want_refusal_text(
            Some(refusal_value),
            route_name,
            "content refusal",
        )?));
    }
    Err(upstream_error(route_name, "content has no decision or refusal"))
}

// ---- shared answer validation ----

fn want_decision(value: Option<&Value>, route_name: &str, at: &str) -> Result<Decision, Failure> {
    value
        .and_then(Value::as_str)
        .and_then(Decision::parse)
        .ok_or_else(|| {
            upstream_error(route_name, &format!("{at} must be one of allow, challenge, deny, ask"))
        })
}

fn want_confidence(value: Option<&Value>, route_name: &str, at: &str) -> Result<f64, Failure> {
    value
        .and_then(Value::as_f64)
        .filter(|n| n.is_finite() && (0.0..=1.0).contains(n))
        .ok_or_else(|| upstream_error(route_name, &format!("{at} must be a finite number 0..=1")))
}

fn want_optional_text(value: Option<&Value>, route_name: &str, at: &str) -> Result<String, Failure> {
    match value {
        None => Ok(String::new()),
        Some(Value::String(text)) => Ok(text.clone()),
        Some(_) => Err(upstream_error(route_name, &format!("{at} must be a string"))),
    }
}

fn want_refusal_text(value: Option<&Value>, route_name: &str, at: &str) -> Result<String, Failure> {
    value
        .and_then(Value::as_str)
        .map(str::to_string)
        .ok_or_else(|| upstream_error(route_name, &format!("{at} must be a string")))
}

/// The raw probabilities object plus its parsed values. Every entry must
/// be a finite number 0..=1, whatever its key.
struct Probabilities {
    values: BTreeMap<String, f64>,
    raw: Box<RawValue>,
}

impl Probabilities {
    /// The selected entry, whose absence makes the answer invalid.
    fn selected_of(&self, decision: Decision, route_name: &str) -> Result<f64, Failure> {
        self.values.get(decision.name()).copied().ok_or_else(|| {
            upstream_error(
                route_name,
                &format!("answers.permission.probabilities has no '{}' entry", decision.name()),
            )
        })
    }
}

fn want_probabilities(
    raw: Option<&RawValue>,
    route_name: &str,
    at: &str,
) -> Result<Option<Probabilities>, Failure> {
    let Some(raw) = raw else {
        return Ok(None);
    };
    let parsed: Value = serde_json::from_str(raw.get())
        .map_err(|_| upstream_error(route_name, &format!("{at} must be a JSON object")))?;
    let Some(object) = parsed.as_object() else {
        return Err(upstream_error(route_name, &format!("{at} must be a JSON object")));
    };
    let mut values = BTreeMap::new();
    for (name, value) in object {
        let number = value
            .as_f64()
            .filter(|n| n.is_finite() && (0.0..=1.0).contains(n))
            .ok_or_else(|| {
                upstream_error(route_name, &format!("{at} values must be finite numbers 0..=1"))
            })?;
        values.insert(name.clone(), number);
    }
    Ok(Some(Probabilities {
        values,
        raw: raw.to_owned(),
    }))
}

/// The selected entry minus the strongest other one, or None when the
/// probabilities hold no other entry.
fn margin_of(probabilities: &BTreeMap<String, f64>, selected: &str) -> Option<f64> {
    let selected_confidence = probabilities.get(selected).copied()?;
    let mut strongest_other: Option<f64> = None;
    for (name, value) in probabilities {
        if name == selected {
            continue;
        }
        strongest_other = Some(match strongest_other {
            None => *value,
            Some(current) => current.max(*value),
        });
    }
    strongest_other.map(|other| selected_confidence - other)
}

/// Parses the stdio request: exactly {"state": <any JSON>, "instructions":
/// <string>, "timeoutMs": <integer>}. The state and instructions ride
/// the ask unchanged; the timeout is validated and later min()ed with
/// the route's.
pub fn parse_stdio_request(text: &str) -> Result<Ask, Failure> {
    let parsed: Value = serde_json::from_str(text)
        .map_err(|e| Failure::local(format!("stdin request is not valid JSON: {e}")))?;
    let obj = parsed.as_object().ok_or_else(|| {
        Failure::local("stdin request must be a JSON object with state, instructions and timeoutMs")
    })?;
    let expected = ["instructions", "state", "timeoutMs"];
    for key in obj.keys() {
        if !expected.contains(&key.as_str()) {
            return Err(Failure::local(format!(
                "stdin request has unknown field '{key}' (exactly state, instructions, timeoutMs)"
            )));
        }
    }
    for key in expected {
        if !obj.contains_key(key) {
            return Err(Failure::local(format!(
                "stdin request is missing '{key}' (exactly state, instructions, timeoutMs)"
            )));
        }
    }
    let instructions = obj
        .get("instructions")
        .and_then(Value::as_str)
        .ok_or_else(|| Failure::local("stdin request 'instructions' must be a string"))?;
    let timeout_ms = obj
        .get("timeoutMs")
        .and_then(Value::as_u64)
        .ok_or_else(|| {
            Failure::local("stdin request 'timeoutMs' must be a nonnegative integer")
        })?;
    if !(1..=600_000).contains(&timeout_ms) {
        return Err(Failure::local(format!(
            "stdin request 'timeoutMs' must be 1..=600000, got {timeout_ms}"
        )));
    }
    Ok(Ask {
        state: obj["state"].clone(),
        instructions: instructions.to_string(),
        timeout_ms,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Criteria;
    use crate::testutil::Scratch;
    use crate::{STATUS_LOCAL, STATUS_UPSTREAM};
    use std::collections::BTreeMap;
    use std::io::Write;
    use std::net::TcpListener;
    use std::os::unix::fs::PermissionsExt;

    /// A one-shot loopback mock upstream: the bind happens before the
    /// call returns, so readiness needs no waits; one request is read in
    /// full and answered with the canned response.
    fn mock_upstream(response: String) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind mock upstream");
        let url = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
        std::thread::spawn(move || {
            let Ok((mut stream, _)) = listener.accept() else {
                return;
            };
            let mut buf = Vec::new();
            let mut chunk = [0u8; 4096];
            let header_end = loop {
                let Ok(n) = stream.read(&mut chunk) else {
                    return;
                };
                if n == 0 {
                    return;
                }
                buf.extend_from_slice(&chunk[..n]);
                if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                    break pos + 4;
                }
                if buf.len() > 1_048_576 {
                    return;
                }
            };
            let head = String::from_utf8_lossy(&buf[..header_end]).into_owned();
            let content_length: usize = head
                .split("\r\n")
                .find_map(|line| {
                    line.split_once(':')
                        .filter(|(k, _)| k.trim().eq_ignore_ascii_case("content-length"))
                        .and_then(|(_, v)| v.trim().parse().ok())
                })
                .unwrap_or(0);
            while buf.len() < header_end + content_length {
                match stream.read(&mut chunk) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => buf.extend_from_slice(&chunk[..n]),
                }
            }
            let _ = stream.write_all(response.as_bytes());
            let _ = stream.flush();
        });
        url
    }

    fn route_for(
        upstream: &str,
        url: &str,
        model: &str,
        auth: AuthHeader,
        credential_file: &str,
    ) -> Route {
        let endpoint_path = if upstream == FAMILY_OPENAI_CHAT {
            "/chat/completions"
        } else {
            "/v1/decision"
        };
        Route {
            upstream: upstream.to_string(),
            base_url: url.to_string(),
            endpoint_path: endpoint_path.to_string(),
            model: model.to_string(),
            credential_file: credential_file.to_string(),
            auth_header: auth,
            criteria: Criteria {
                allow: "a".to_string(),
                challenge: "c".to_string(),
                deny: "d".to_string(),
                ask: "q".to_string(),
            },
            timeout_ms: 2000,
            max_request_bytes: 262_144,
            max_response_bytes: 262_144,
        }
    }

    fn config_of(route: Route) -> Config {
        let mut routes = std::collections::BTreeMap::new();
        routes.insert("main".to_string(), route);
        Config {
            default_route: None,
            routes,
        }
    }

    fn write_dummy_key(scratch: &Scratch, body: &str) -> String {
        let path = scratch.path("dummy.key");
        std::fs::write(&path, body).expect("write dummy key");
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600))
            .expect("chmod 0600");
        scratch.path_str("dummy.key")
    }

    fn http_ok(body: &str) -> String {
        format!(
            "HTTP/1.1 200 ok\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
    }

    fn ask(query: &str) -> Ask {
        Ask {
            state: Value::Null,
            instructions: query.to_string(),
            timeout_ms: 2000,
        }
    }

    fn raw(json_text: &str) -> Option<Box<RawValue>> {
        Some(RawValue::from_string(json_text.to_string()).expect("raw value"))
    }

    #[test]
    fn none_route_does_not_read_the_credential_file() {
        // A dead loopback port answers connect with a transport error. If
        // the (nonexistent) credential file were read first, this would
        // fail as a local auth error before any connection attempt.
        let dead = TcpListener::bind("127.0.0.1:0").expect("bind dead port");
        let url = format!("http://127.0.0.1:{}", dead.local_addr().unwrap().port());
        drop(dead);
        let route = route_for(
            FAMILY_OPENAI_CHAT,
            &url,
            "test-model",
            AuthHeader::None,
            "/nonexistent/dummy/missing.key",
        );
        let err = decide(&config_of(route), "main", &ask("q")).unwrap_err();
        assert_eq!(err.status(), STATUS_LOCAL);
        assert!(
            err.message().contains("transport"),
            "the credential file must not be read: {}",
            err.message()
        );
    }

    #[test]
    fn model_mismatch_message_is_redacted() {
        let scratch = Scratch::new("up-redact-model");
        let key_path = write_dummy_key(&scratch, "dummy-key-0123456789abcdef\n");
        let partial: String = "dummy-key-0123456789abcdef".chars().take(20).collect();
        let suffix: String = "dummy-key-0123456789abcdef".chars().skip(13).take(7).collect();
        // The upstream returns only a truncated key. Errors must not repeat
        // any of that untrusted value, including its unmasked suffix.
        let body = json!({
            "model": partial,
            "choices": [{"message": {"role": "assistant", "content": "{\"decision\":\"allow\",\"confidence\":0.9}"}}]
        })
        .to_string();
        let url = mock_upstream(http_ok(&body));
        let route = route_for(FAMILY_OPENAI_CHAT, &url, "test-model", AuthHeader::Bearer, &key_path);
        let err = decide(&config_of(route), "main", &ask("q")).unwrap_err();
        assert_eq!(err.status(), STATUS_UPSTREAM);
        assert!(
            err.message().contains("model mismatch"),
            "got: {}",
            err.message()
        );
        assert!(
            !err.message().contains("dummy-key"),
            "key leaked: {}",
            err.message()
        );
        assert!(
            !err.message().contains(&suffix),
            "truncated key suffix leaked: {}",
            err.message()
        );
    }

    #[test]
    fn invalid_content_message_is_redacted() {
        let scratch = Scratch::new("up-redact-content");
        let key_path = write_dummy_key(&scratch, "dummy-key-0123456789abcdef\n");
        // Not JSON, and it embeds the key. Errors must not quote any of
        // the upstream content, even after credential redaction.
        let body = json!({
            "model": "test-model",
            "choices": [{"message": {"role": "assistant",
                "content": "leaked dummy-key-0123456789abcdef raw text"}}]
        })
        .to_string();
        let url = mock_upstream(http_ok(&body));
        let route = route_for(FAMILY_OPENAI_CHAT, &url, "test-model", AuthHeader::Bearer, &key_path);
        let err = decide(&config_of(route), "main", &ask("q")).unwrap_err();
        assert_eq!(err.status(), STATUS_UPSTREAM);
        assert!(
            err.message().contains("not a JSON decision"),
            "got: {}",
            err.message()
        );
        assert!(
            !err.message().contains("dummy-key"),
            "key leaked: {}",
            err.message()
        );
        assert!(
            !err.message().contains("raw text"),
            "error quoted upstream content: {}",
            err.message()
        );
    }

    #[test]
    fn chat_content_rejects_decision_plus_refusal() {
        let err = chat_verdict("main", r#"{"decision":"allow","confidence":0.9,"refusal":"no"}"#)
            .unwrap_err();
        assert_eq!(err.status(), STATUS_UPSTREAM);
        assert!(err.message().contains("both a decision and a refusal"), "got: {}", err.message());
    }

    #[test]
    fn chat_content_rejects_unknown_fields() {
        let err = chat_verdict("main", r#"{"decision":"allow","confidence":0.5,"extra":1}"#)
            .unwrap_err();
        assert_eq!(err.status(), STATUS_UPSTREAM);
        assert!(err.message().contains("not a JSON decision"), "got: {}", err.message());
    }

    #[test]
    fn chat_content_rejects_non_object_json() {
        for content in ["not json at all", "[1,2]", "\"allow\"", ""] {
            let err = chat_verdict("main", content).unwrap_err();
            assert_eq!(err.status(), STATUS_UPSTREAM, "content: {content:?}");
            assert!(
                err.message().contains("not a JSON decision") || err.message().contains("empty"),
                "content {content:?}: {}",
                err.message()
            );
        }
    }

    #[test]
    fn chat_content_keeps_decision_and_refusal_shapes() {
        let allow = chat_verdict(
            "main",
            r#"{"decision":"allow","confidence":0.9,"justification":"fine"}"#,
        )
        .unwrap();
        assert_eq!(allow.decision, Decision::Allow);
        assert_eq!(allow.confidence, 0.9);
        assert_eq!(allow.margin, None);
        assert!(allow.probabilities.is_none());
        assert_eq!(allow.justification, "fine");
        assert!(!allow.refusal);

        let refusal = chat_verdict("main", r#"{"refusal":"outside my policy"}"#).unwrap();
        assert_eq!(refusal.decision, Decision::Ask);
        assert_eq!(refusal.confidence, 0.0);
        assert_eq!(refusal.margin, None);
        assert!(refusal.probabilities.is_none());
        assert_eq!(refusal.justification, "outside my policy");
        assert!(refusal.refusal);

        // An unknown decision, a missing confidence and a bare
        // justification are all invalid answers, never results.
        let err = chat_verdict("main", r#"{"decision":"maybe","confidence":0.5}"#).unwrap_err();
        assert!(err.message().contains("must be one of"), "got: {}", err.message());
        let err = chat_verdict("main", r#"{"decision":"allow"}"#).unwrap_err();
        assert!(err.message().contains("confidence"), "got: {}", err.message());
        let err = chat_verdict("main", r#"{"justification":"x"}"#).unwrap_err();
        assert!(err.message().contains("no decision or refusal"), "got: {}", err.message());
    }

    #[test]
    fn chat_content_concatenates_text_parts() {
        let parsed = json!({
            "choices": [{"message": {"content": [
                {"type": "text", "text": "{\"decision\":"},
                {"type": "text", "text": "\"allow\",\"confidence\":0.9}"},
            ]}}]
        });
        let text = chat_content("main", &parsed).unwrap();
        assert_eq!(text, "{\"decision\":\"allow\",\"confidence\":0.9}");
        let verdict = chat_verdict("main", &text).unwrap();
        assert_eq!(verdict.decision, Decision::Allow);
    }

    #[test]
    fn chat_content_rejects_malformed_parts() {
        for content in [
            json!({"choices": [{"message": {"content": [{"type": "text"}]}}]}),
            json!({"choices": [{"message": {"content": [{"type": "image", "text": "x"}]}}]}),
            json!({"choices": [{"message": {"content": ["plain string"]}}]}),
            json!({"choices": [{"message": {"content": 7}}]}),
        ] {
            let err = chat_content("main", &content).unwrap_err();
            assert_eq!(err.status(), STATUS_UPSTREAM, "content: {content}");
        }
    }

    #[test]
    fn chat_fenced_json_is_parsed() {
        let fenced = chat_verdict(
            "main",
            "```json\n{\"decision\":\"challenge\",\"confidence\":0.6,\"justification\":\"writes outside\"}\n```",
        )
        .unwrap();
        assert_eq!(fenced.decision, Decision::Challenge);
        assert_eq!(fenced.confidence, 0.6);

        // Prose before the fence must not hide the decision either.
        let chatty = chat_verdict(
            "main",
            "Sure, here is the decision:\n```\n{\"decision\":\"deny\",\"confidence\":0.7}\n```\nThanks.",
        )
        .unwrap();
        assert_eq!(chatty.decision, Decision::Deny);
        assert_eq!(chatty.confidence, 0.7);
    }

    #[test]
    fn decision_codes_follow_the_bool_contract() {
        let envelope = |decision: Decision, confidence: f64| Envelope {
            route: "main".into(),
            upstream: "openai-chat".into(),
            model: "m".into(),
            decision,
            confidence,
            margin: None,
            probabilities: None,
            justification: String::new(),
            refusal: false,
            usage: None,
            citations: None,
        };
        // Without a threshold every allow exits 0 (the compatibility code).
        assert_eq!(envelope(Decision::Allow, 0.1).decision_code(), 0);
        assert_eq!(envelope(Decision::Deny, 0.9).decision_code(), 1);
        assert_eq!(envelope(Decision::Ask, 0.9).decision_code(), 2);
        assert_eq!(envelope(Decision::Challenge, 0.9).decision_code(), 2);

        // Threshold boundaries: 0 only for allow at or above it.
        assert_eq!(envelope(Decision::Allow, 0.9).decision_code_with_threshold(None), 0);
        assert_eq!(envelope(Decision::Allow, 0.9).decision_code_with_threshold(Some(0.9)), 0);
        assert_eq!(envelope(Decision::Allow, 0.9).decision_code_with_threshold(Some(0.91)), 2);
        assert_eq!(envelope(Decision::Allow, 1.0).decision_code_with_threshold(Some(1.0)), 0);
        assert_eq!(envelope(Decision::Allow, 0.0).decision_code_with_threshold(Some(0.0)), 0);
        // Deny is deny under any threshold; ask and challenge stay 2.
        assert_eq!(envelope(Decision::Deny, 0.1).decision_code_with_threshold(Some(0.99)), 1);
        assert_eq!(envelope(Decision::Ask, 0.99).decision_code_with_threshold(Some(0.0)), 2);
        assert_eq!(envelope(Decision::Challenge, 0.99).decision_code_with_threshold(Some(0.0)), 2);

        // A refusal fails closed: ask, confidence 0, never an allow.
        let refusal = Envelope {
            route: "main".into(),
            upstream: "openai-chat".into(),
            model: "m".into(),
            decision: Decision::Ask,
            confidence: 0.0,
            margin: None,
            probabilities: None,
            justification: "no policy".into(),
            refusal: true,
            usage: None,
            citations: None,
        };
        assert_eq!(refusal.decision_code_with_threshold(Some(0.0)), 2);
    }

    #[test]
    fn envelope_shape_is_canonical() {
        let env = Envelope {
            route: "main".into(),
            upstream: "decision-api".into(),
            model: "test-model".into(),
            decision: Decision::Allow,
            confidence: 0.91,
            margin: Some(0.5),
            probabilities: raw("{\"allow\":0.910,\"ask\":0.087}"),
            justification: "read-only".into(),
            refusal: false,
            usage: Some(json!({"total_tokens": 42})),
            citations: None,
        };
        let text = env.to_json();
        assert!(text.contains("\"route\":\"main\""));
        assert!(text.contains("\"upstream\":\"decision-api\""));
        assert!(text.contains("\"model\":\"test-model\""));
        assert!(text.contains("\"decision\":\"allow\""));
        assert!(text.contains("\"confidence\":0.91"));
        assert!(text.contains("\"margin\":0.5"));
        // The raw probability bytes ride the envelope unrewritten.
        assert!(text.contains("\"probabilities\":{\"allow\":0.910,\"ask\":0.087}"));
        assert!(text.contains("\"justification\":\"read-only\""));
        assert!(text.contains("\"refusal\":false"));
        assert!(text.contains("\"usage\":{\"total_tokens\":42}"));
        assert!(!text.contains("citations"));
        assert!(!text.contains("answers"), "the old envelope must be gone: {text}");
    }

    #[test]
    fn envelope_serializes_null_margin_and_probabilities() {
        let env = Envelope {
            route: "main".into(),
            upstream: "parallel".into(),
            model: String::new(),
            decision: Decision::Deny,
            confidence: 0.75,
            margin: None,
            probabilities: None,
            justification: String::new(),
            refusal: false,
            usage: None,
            citations: None,
        };
        let text = env.to_json();
        assert!(text.contains("\"model\":\"\""));
        assert!(text.contains("\"margin\":null"));
        assert!(text.contains("\"probabilities\":null"));
        assert!(text.contains("\"justification\":\"\""));
        assert!(text.contains("\"refusal\":false"));
    }

    #[test]
    fn refusal_envelope_is_distinct() {
        let env = Envelope {
            route: "main".into(),
            upstream: "sensenova".into(),
            model: "m".into(),
            decision: Decision::Ask,
            confidence: 0.0,
            margin: None,
            probabilities: None,
            justification: "outside policy".into(),
            refusal: true,
            usage: None,
            citations: None,
        };
        assert_eq!(env.decision_code(), 2);
        let text = env.to_json();
        assert!(text.contains("\"decision\":\"ask\""));
        assert!(text.contains("\"confidence\":0.0"));
        assert!(text.contains("\"refusal\":true"));
        assert!(text.contains("\"justification\":\"outside policy\""));
    }

    #[test]
    fn margin_is_selected_minus_strongest_other() {
        let mut probabilities = BTreeMap::new();
        probabilities.insert("allow".to_string(), 0.910);
        probabilities.insert("ask".to_string(), 0.087);
        probabilities.insert("deny".to_string(), 0.003);
        assert_eq!(margin_of(&probabilities, "allow"), Some(0.910 - 0.087));

        let mut alone = BTreeMap::new();
        alone.insert("allow".to_string(), 1.0);
        assert_eq!(margin_of(&alone, "allow"), None);
    }

    #[test]
    fn native_request_body_carries_model_only_when_the_route_has_one() {
        let with_model = route_for(
            "sensenova",
            "http://127.0.0.1:1",
            "sense-model",
            AuthHeader::Bearer,
            "/tmp/dt-dummy/dummy.key",
        );
        let ask = Ask {
            state: json!({"tool": "bash"}),
            instructions: "decide this".into(),
            timeout_ms: 1000,
        };
        let body = native_request_body(&with_model, &ask);
        assert_eq!(body["model"], "sense-model");
        assert_eq!(body["state"], json!({"tool": "bash"}));
        assert_eq!(body["questions"]["permission"]["type"], "choice");
        assert_eq!(body["questions"]["permission"]["instructions"], "decide this");
        assert_eq!(body["questions"]["permission"]["criteria"]["allow"], "a");

        let without_model = route_for(
            "parallel",
            "http://127.0.0.1:1",
            "",
            AuthHeader::XApiKey,
            "/tmp/dt-dummy/dummy.key",
        );
        let body = native_request_body(&without_model, &ask);
        assert!(
            body.get("model").is_none(),
            "an empty route model must omit the field: {body}"
        );
        assert_eq!(body["state"], json!({"tool": "bash"}));
    }

    #[test]
    fn chat_request_body_is_the_completions_shape() {
        let route = route_for(
            FAMILY_OPENAI_CHAT,
            "http://127.0.0.1:1",
            "test-model",
            AuthHeader::Bearer,
            "/tmp/dt-dummy/dummy.key",
        );
        let ask = Ask {
            state: json!({"tool": "bash", "command": "ls"}),
            instructions: "decide this".into(),
            timeout_ms: 1000,
        };
        let body = chat_request_body(&route, &ask);
        assert_eq!(body["model"], "test-model");
        assert_eq!(body["temperature"], 0);
        let messages = body["messages"].as_array().unwrap();
        assert_eq!(messages.len(), 2);
        assert_eq!(messages[0]["role"], "system");
        assert!(messages[0]["content"].as_str().unwrap().contains("allow when: a"));
        assert_eq!(messages[1]["role"], "user");
        let user: Value =
            serde_json::from_str(messages[1]["content"].as_str().unwrap()).unwrap();
        assert_eq!(user["state"], json!({"tool": "bash", "command": "ls"}));
        assert_eq!(user["instructions"], "decide this");
        assert_eq!(user["options"], json!(["allow", "challenge", "deny", "ask"]));
        assert_eq!(user["criteria"]["allow"], "a");
    }

    #[test]
    fn stdio_request_parses_exactly() {
        let ask = parse_stdio_request(
            "{\"state\":{\"tool\":\"bash\",\"cmd\":\"ls\"},\"instructions\":\"decide\",\"timeoutMs\":5000}",
        )
        .unwrap();
        assert_eq!(ask.state, json!({"tool": "bash", "cmd": "ls"}));
        assert_eq!(ask.instructions, "decide");
        assert_eq!(ask.timeout_ms, 5000);
    }

    #[test]
    fn stdio_request_preserves_any_state_json() {
        for state in [
            json!(null),
            json!([1, 2, 3]),
            json!("just text"),
            json!({"nested": {"deep": true}}),
        ] {
            let text = format!(
                "{{\"state\":{},\"instructions\":\"x\",\"timeoutMs\":1000}}",
                state
            );
            let ask = parse_stdio_request(&text).unwrap();
            assert_eq!(ask.state, state);
            assert_eq!(ask.instructions, "x");
        }
    }

    #[test]
    fn stdio_request_rejects_extra_fields() {
        let err = parse_stdio_request(
            "{\"state\":null,\"instructions\":\"x\",\"timeoutMs\":1000,\"extra\":true}",
        )
        .unwrap_err();
        assert!(err.message().contains("extra"));
    }

    #[test]
    fn stdio_request_rejects_missing_fields() {
        let err = parse_stdio_request("{\"state\":null,\"instructions\":\"x\"}").unwrap_err();
        assert!(err.message().contains("timeoutMs"));
    }

    #[test]
    fn stdio_request_rejects_bad_timeout() {
        let err = parse_stdio_request(
            "{\"state\":null,\"instructions\":\"x\",\"timeoutMs\":0}",
        )
        .unwrap_err();
        assert!(err.message().contains("timeoutMs"));
        let err = parse_stdio_request(
            "{\"state\":null,\"instructions\":\"x\",\"timeoutMs\":\"5000\"}",
        )
        .unwrap_err();
        assert!(err.message().contains("timeoutMs"));
    }

    #[test]
    fn redaction_strips_keys() {
        let key = "sk-dummy-abcdefghijklmnopqrstuvwxyz";
        assert!(!redact_key(&format!("bad key {key} in body"), key).contains(key));
        assert!(redact_key("no key here", key).contains("no key here"));
    }
}
