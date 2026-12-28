// The C ABI the Bend-emitted runtime (src/translator.c glue) calls. Every
// entry point returns a status integer and stages its text in a single
// slot; nothing is inferred from string contents. No entry point lets a
// panic unwind across C (catch_unwind at the boundary) and no lock ever
// unwraps (poisoning recovers the inner value).

use std::io::{IsTerminal, Read};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::Mutex;

use serde_json::Value;

use crate::config::Config;
use crate::failure::Failure;
use crate::upstream::{self, Ask, Envelope};

/// The stdio request hard cap: one JSON request per process, bounded.
const STDIN_CAP: u64 = 8 * 1024 * 1024;

#[derive(Debug)]
struct Staged {
    text: String,
    status: u32,
    decision: u32,
    has_default: bool,
}

impl Staged {
    const fn empty() -> Staged {
        Staged {
            text: String::new(),
            status: crate::STATUS_OK,
            decision: 0,
            has_default: false,
        }
    }
}

static STAGED: Mutex<Staged> = Mutex::new(Staged::empty());

/// A locked view of the staging slot that never panics on poisoning.
fn stage() -> std::sync::MutexGuard<'static, Staged> {
    STAGED.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn stage_outcome(text: String, status: u32) -> i32 {
    let mut slot = stage();
    slot.text = text;
    slot.status = status;
    slot.decision = 0;
    slot.has_default = false;
    status as i32
}

fn stage_failure(failure: &Failure) -> i32 {
    stage_outcome(failure.message().to_string(), failure.status())
}

fn stage_success(envelope: &Envelope, threshold: Option<f64>) -> i32 {
    let mut slot = stage();
    slot.text = envelope.to_json();
    slot.status = crate::STATUS_OK;
    // The threshold only steers decide --bool; without one (the --json and
    // stdio shapes) every allow is a 0 and Bend never consumes the code.
    slot.decision = envelope.decision_code_with_threshold(threshold);
    slot.has_default = false;
    crate::STATUS_OK as i32
}

fn take_cstr(ptr: *const u8, len: u64) -> String {
    if ptr.is_null() || len == 0 {
        return String::new();
    }
    let bytes = unsafe { std::slice::from_raw_parts(ptr, len as usize) };
    String::from_utf8_lossy(bytes).into_owned()
}

/// Parses the decide --bool confidence threshold. Empty means the --json
/// or stdio shape (no threshold); anything else must be a finite number
/// 0..=1 or the turn dies as a local usage error before any config load
/// or network work.
fn parse_threshold(text: &str) -> Result<Option<f64>, Failure> {
    if text.is_empty() {
        return Ok(None);
    }
    let value: f64 = text
        .parse()
        .map_err(|_| Failure::local(format!("confidence threshold '{text}' is not a number")))?;
    if !value.is_finite() || !(0.0..=1.0).contains(&value) {
        return Err(Failure::local(format!(
            "confidence threshold must be a finite number 0..=1, got '{text}'"
        )));
    }
    Ok(Some(value))
}

/// Runs one whole decision turn. mode 0 = decide (query on the command
/// line), mode 1 = stdio (request read from stdin to EOF, hard-capped).
/// The threshold is already parsed; the envelope judges it.
fn run_turn(config_path: &str, route: &str, mode: u32, query: &str) -> Result<Envelope, Failure> {
    let config = Config::load(config_path)?;
    let resolved_route = if route.is_empty() {
        config
            .default_route
            .clone()
            .ok_or_else(|| Failure::local("no route given and the config has no defaultRoute"))?
    } else {
        route.to_string()
    };
    let route_cfg = config.route(&resolved_route)?;
    let ask = match mode {
        1 => read_stdio_ask()?,
        _ => Ask {
            state: Value::Null,
            instructions: query.to_string(),
            timeout_ms: route_cfg.timeout_ms,
        },
    };
    let ask = Ask {
        state: ask.state,
        instructions: ask.instructions,
        timeout_ms: ask.timeout_ms.min(route_cfg.timeout_ms),
    };
    upstream::decide(&config, &resolved_route, &ask)
}

fn read_stdio_ask() -> Result<Ask, Failure> {
    let stdin = std::io::stdin();
    if stdin.is_terminal() {
        return Err(Failure::local(
            "stdio mode reads one JSON request from stdin; stdin is a terminal",
        ));
    }
    let mut buf = Vec::new();
    let mut limited = stdin.take(STDIN_CAP + 1);
    limited
        .read_to_end(&mut buf)
        .map_err(|e| Failure::local(format!("cannot read the stdin request: {e}")))?;
    if buf.len() as u64 > STDIN_CAP {
        return Err(Failure::local(format!(
            "stdin request exceeds the {STDIN_CAP} byte cap"
        )));
    }
    if buf.is_empty() {
        return Err(Failure::local(
            "stdin was empty; stdio mode needs one JSON request",
        ));
    }
    let text = String::from_utf8(buf)
        .map_err(|_| Failure::local("stdin request is not valid UTF-8"))?;
    upstream::parse_stdio_request(&text)
}

/// The layered help. kind 0 = global, 1 = decide, 2 = stdio.
fn help_text(kind: u32) -> &'static str {
    match kind {
        1 => DECIDE_HELP,
        2 => STDIO_HELP,
        _ => TOP_HELP,
    }
}

#[no_mangle]
pub extern "C" fn translator_help(kind: u32) -> i32 {
    let rc = catch_unwind(AssertUnwindSafe(|| {
        let text = help_text(kind);
        use std::io::Write;
        let mut out = std::io::stdout().lock();
        let _ = out.write_all(text.as_bytes());
        let _ = out.write_all(b"\n");
        let _ = out.flush();
    }));
    match rc {
        Ok(()) => 0,
        Err(_) => 1,
    }
}

#[no_mangle]
pub extern "C" fn translator_default_route(config: *const u8, len: u64) -> i32 {
    let rc = catch_unwind(AssertUnwindSafe(|| {
        let path = take_cstr(config, len);
        let loaded = Config::load(&path);
        match loaded {
            Ok(cfg) => {
                let default = cfg.default_route.clone();
                let mut slot = stage();
                slot.has_default = default.is_some();
                slot.text = default.unwrap_or_default();
                slot.status = crate::STATUS_OK;
                slot.decision = 0;
                crate::STATUS_OK as i32
            }
            Err(failure) => stage_failure(&failure),
        }
    }));
    rc.unwrap_or_else(|_| stage_outcome(
        "internal error while reading the config".to_string(),
        crate::STATUS_LOCAL,
    ))
}

#[no_mangle]
pub extern "C" fn translator_has_default() -> i32 {
    let rc = catch_unwind(AssertUnwindSafe(|| stage().has_default as i32));
    rc.unwrap_or(0)
}

#[no_mangle]
pub extern "C" fn translator_run(
    config: *const u8,
    config_len: u64,
    route: *const u8,
    route_len: u64,
    mode: u32,
    query: *const u8,
    query_len: u64,
    threshold: *const u8,
    threshold_len: u64,
) -> i32 {
    let rc = catch_unwind(AssertUnwindSafe(|| {
        let config_path = take_cstr(config, config_len);
        let route_name = take_cstr(route, route_len);
        let query = take_cstr(query, query_len);
        let threshold = take_cstr(threshold, threshold_len);
        // The threshold is judged before any config load or network work:
        // a bad one is a usage error, never an upstream event.
        let floor = match parse_threshold(&threshold) {
            Ok(floor) => floor,
            Err(failure) => return stage_failure(&failure),
        };
        match run_turn(&config_path, &route_name, mode, &query) {
            Ok(envelope) => stage_success(&envelope, floor),
            Err(failure) => stage_failure(&failure),
        }
    }));
    rc.unwrap_or_else(|_| stage_outcome(
        "internal error while running the decision turn".to_string(),
        crate::STATUS_LOCAL,
    ))
}

#[no_mangle]
pub extern "C" fn translator_message(buf: *mut u8, cap: u64) -> i32 {
    let rc = catch_unwind(AssertUnwindSafe(|| {
        let text = stage().text.clone();
        let len = text.len();
        if buf.is_null() || cap == 0 {
            return len as i32;
        }
        let n = len.min(cap as usize);
        unsafe { std::ptr::copy_nonoverlapping(text.as_ptr(), buf, n) };
        len as i32
    }));
    rc.unwrap_or(0)
}

#[no_mangle]
pub extern "C" fn translator_status() -> u32 {
    let rc = catch_unwind(AssertUnwindSafe(|| stage().status));
    rc.unwrap_or(crate::STATUS_LOCAL)
}

#[no_mangle]
pub extern "C" fn translator_decision() -> u32 {
    let rc = catch_unwind(AssertUnwindSafe(|| stage().decision));
    rc.unwrap_or(crate::DECISION_INDETERMINATE)
}

const TOP_HELP: &str = r#"decide 0.1.0 -- a stateless permission decision translator

Usage:
  decide --config <absolute-path> decide [--route <name>] (--json <query> | --bool <confidence> <query>)
  decide --config <absolute-path> stdio --route <name>
  decide --help
  decide --config <absolute-path> decide --help
  decide --config <absolute-path> stdio --help

Subcommands:
  decide   Ask one question from the command line; print the canonical
           envelope (--json) or exit with just the decision (--bool).
  stdio    Read one JSON request from stdin, print one envelope, exit.

Routes:
  The route is explicit (--route <name>) or the config's defaultRoute.
  There is no first-route or dynamic selection and no failover: one
  process talks to exactly one configured route or fails. Every route
  names one upstream family: sensenova, parallel, decision-api or
  openai-chat.

Exit codes:
  0   success; decide --bool: allow at or above the confidence threshold
  1   decide --bool: deny
  2   decide --bool: ask, challenge, refusal, or allow below the threshold
  3   local error: usage, config, route, credential or transport
  4   upstream error: timeout, HTTP error or invalid response

Examples:
  decide --config /etc/decide/routes.json decide --bool 0.8 "run: rm -rf /tmp/dt-cache"
  decide --config /etc/decide/routes.json decide --route strict --json "run: nix build .#app"
  printf '%s' '{"state":{"tool":"bash","command":"ls -la"},"instructions":"decide","timeoutMs":20000}' \
    | decide --config /etc/decide/routes.json stdio --route main
"#;

const DECIDE_HELP: &str = r#"decide -- ask one decision question

Usage:
  decide --config <absolute-path> decide [--route <name>] --json <query>
  decide --config <absolute-path> decide [--route <name>] --bool <confidence> <query>

  <query>        the permission request text, as one argument (quote it)
  --route        explicit route name; without it the config's defaultRoute is used
  <confidence>   --bool's required confidence threshold: a finite number
                 0..1, for example 0.8. There is no default threshold and
                 no --min-confidence; --json and --bool are mutually
                 exclusive and each takes exactly one <query>.

--json prints the canonical envelope on stdout and exits 0 for every valid
answer (allow, deny, ask, challenge, refusal). Operational errors go to
stderr with exit 3 (local) or 4 (upstream).

--bool prints no decision JSON and exits with the decision:
  0 allow, 1 deny, 2 ask, challenge, refusal, or an allow whose confidence
  is below the threshold; 3 local error, 4 upstream error.

Examples:
  decide --config /etc/decide/routes.json decide --bool 0.8 "run: git push origin main"
  decide --config /etc/decide/routes.json decide --route strict --json "run: cargo test"
  decide --config /etc/decide/routes.json decide --json "read: ~/.ssh/id_ed25519"
"#;

const STDIO_HELP: &str = r#"stdio -- one JSON request per process

Usage:
  decide --config <absolute-path> stdio --route <name>

Reads exactly one JSON request from stdin, to EOF (hard cap 8 MiB):
  {"state": <any JSON>, "instructions": <string>, "timeoutMs": <integer>}

The state and the instructions ride the request unchanged; the effective
timeout is the minimum of the route's timeoutMs and the request's.

Writes one canonical envelope to stdout and exits 0 for every valid answer
(allow, deny, ask, challenge, refusal). Operational errors go to stderr
with exit 3 (local) or 4 (upstream).

The canonical envelope:
  {"route":"main","upstream":"sensenova","model":"sensenova-decision",
   "decision":"allow","confidence":0.98,"margin":0.96,
   "probabilities":{"allow":0.98,"ask":0.02},
   "justification":"a read-only listing","refusal":false}

  route          the route name that answered
  upstream       the route's upstream family
  model          the model that answered; empty when neither the route
                 nor the response supplies one
  decision       allow, challenge, deny or ask
  confidence     the upstream's confidence in the decision, 0..1
  margin         the selected probability minus the strongest other one,
                 or null when the upstream supplies no probabilities
  probabilities  the raw upstream probabilities object, or null
  justification  the upstream's reason, possibly empty
  refusal        true when the upstream refused: the decision is ask,
                 the confidence is 0, and the justification carries the
                 reason
  usage and citations are included when the upstream provides them.

Example:
  printf '%s' '{"state":{"tool":"bash","command":"ls -la"},"instructions":"decide this","timeoutMs":20000}' \
    | decide --config /etc/decide/routes.json stdio --route main
"#;

#[cfg(test)]
mod tests {
    use super::parse_threshold;
    use crate::STATUS_LOCAL;

    #[test]
    fn empty_threshold_is_the_json_stdio_shape() {
        assert_eq!(parse_threshold("").unwrap(), None);
    }

    #[test]
    fn threshold_accepts_every_bound_and_a_middle_value() {
        assert_eq!(parse_threshold("0").unwrap(), Some(0.0));
        assert_eq!(parse_threshold("0.8").unwrap(), Some(0.8));
        assert_eq!(parse_threshold("1").unwrap(), Some(1.0));
    }

    #[test]
    fn threshold_rejects_nonfinite_out_of_range_and_junk() {
        for bad in ["1.5", "-0.1", "NaN", "inf", "high", " ", "0.9x"] {
            let err = parse_threshold(bad).unwrap_err();
            assert_eq!(err.status(), STATUS_LOCAL, "{bad}: {}", err.message());
            assert!(
                err.message().contains("threshold"),
                "{bad}: {}",
                err.message()
            );
        }
    }

    #[test]
    fn threshold_failures_are_local_usage_errors() {
        let err = parse_threshold("2").unwrap_err();
        assert_eq!(err.status(), STATUS_LOCAL);
        assert!(err.message().contains("0..=1"), "got: {}", err.message());
    }
}
