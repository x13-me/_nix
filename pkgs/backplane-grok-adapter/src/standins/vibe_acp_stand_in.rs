
use std::fs::OpenOptions;
use std::io::{BufRead, Write};
use std::process;

const SIGTERM_V: i32 = 15;
const SIG_IGN: usize = 1;

extern "C" {
    fn signal(sig: i32, handler: usize) -> usize;
    fn fork() -> i32;
    fn setsid() -> i32;
    fn pause() -> i32;
}

fn spawn_setsid_grandchild() -> i32 {
    unsafe {
        let pid = fork();
        if pid == 0 {
            let rc = setsid();
            eprintln!("[standin] gchild {} setsid={}", process::id(), rc);
            loop {
                pause();
            }
        }
        pid
    }
}

struct Log {
    file: Option<std::fs::File>,
}

impl Log {
    fn new(path: &str) -> Log {
        let file = if path.is_empty() {
            None
        } else {
            OpenOptions::new().create(true).append(true).open(path).ok()
        };
        Log { file }
    }
    fn write(&mut self, prefix: &str, text: &str) {
        if let Some(f) = self.file.as_mut() {
            let _ = writeln!(f, "{} {}", prefix, text);
            let _ = f.flush();
        }
    }
}

fn fail(msg: &str) -> ! {
    eprintln!("STANDIN_ASSERT_FAIL: {}", msg);
    process::exit(3);
}

fn field(line: &str, key: &str) -> String {
    let pat = format!("\"{}\":\"", key);
    let Some(at) = line.find(&pat) else {
        return String::new();
    };
    let rest = &line[at + pat.len()..];
    let end = rest.find('"').unwrap_or(rest.len());
    rest[..end].to_string()
}

fn req_id(line: &str) -> String {
    let Some(at) = line.find("\"id\":") else {
        return String::new();
    };
    let rest = &line[at + 5..];
    let end = rest
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(rest.len());
    rest[..end].to_string()
}

enum Expect {
    Init,
    New,
    NewErr,
    Load,
    LoadErr,
    Cfg(&'static str, &'static str),
    Prompt(bool, &'static str),
}

fn remap_expect(effort: &'static str) -> Vec<Expect> {
    vec![
        Expect::Init,
        Expect::New,
        Expect::Cfg("thinking", effort),
        Expect::Cfg("mode", "ask"),
        Expect::Prompt(true, "hello world"),
    ]
}

fn expects(scenario: &str) -> Vec<Expect> {
    let mode = if scenario == "perm-auto" || scenario == "tree" {
        "auto-approve"
    } else {
        "ask"
    };
    match scenario {
        "remap-none" => remap_expect("none"),
        "remap-low" => remap_expect("low"),
        "remap-medium" => remap_expect("medium"),
        "remap-high" => remap_expect("high"),
        "remap-max" => remap_expect("max"),
        "base" => vec![
            Expect::Init,
            Expect::New,
            Expect::Cfg("model", "mistral-large-4-0"),
            Expect::Cfg("thinking", "high"),
            Expect::Cfg("mode", "ask"),
            Expect::Prompt(true, "hello world"),
        ],
        "full" => vec![
            Expect::Init,
            Expect::New,
            Expect::Cfg("mode", "auto-approve"),
            Expect::Prompt(true, "hello world"),
        ],
        "resume" | "resume-no-id" | "resume-reminted" => vec![
            Expect::Init,
            Expect::Load,
            Expect::Cfg("mode", "ask"),
            Expect::Prompt(false, "hello again"),
        ],
        "turn" => vec![
            Expect::Init,
            Expect::New,
            Expect::Cfg("mode", "ask"),
            Expect::Prompt(true, "hello world"),
        ],
        "new-refused" => vec![Expect::Init, Expect::NewErr],
        "model-refused" => vec![
            Expect::Init,
            Expect::New,
            Expect::Cfg("model", "mistral-nope"),
        ],
        "think-refused" => vec![
            Expect::Init,
            Expect::New,
            Expect::Cfg("model", "mistral-large-4-0"),
            Expect::Cfg("thinking", "high"),
            Expect::Cfg("mode", "ask"),
            Expect::Prompt(true, "hello world"),
        ],
        "die" => vec![Expect::Init, Expect::New],
        "load-refused" => vec![Expect::Init, Expect::LoadErr],
        "recover" => vec![
            Expect::Init,
            Expect::LoadErr,
            Expect::New,
            Expect::Cfg("mode", "ask"),
            Expect::Prompt(true, "hello world"),
        ],
        "perm-auto" => vec![
            Expect::Init,
            Expect::New,
            Expect::Cfg("mode", "auto-approve"),
            Expect::Prompt(true, "hello world"),
        ],
        _ => vec![
            Expect::Init,
            Expect::New,
            Expect::Cfg("mode", mode),
            Expect::Prompt(true, "hello world"),
        ],
    }
}

fn stdin_line(reader: &mut std::io::StdinLock) -> Option<String> {
    let mut line = String::new();
    match reader.read_line(&mut line) {
        Ok(0) => None,
        Ok(_) => Some(line.trim_end().to_string()),
        Err(_) => None,
    }
}

fn tx(out: &mut std::io::Stdout, log: &mut Log, line: &str) {
    log.write("TX", line);
    let _ = writeln!(out, "{}", line);
    let _ = out.flush();
}

fn chunk(sid: &str, text: &str) -> String {
    format!("{{\"jsonrpc\":\"2.0\",\"method\":\"session/update\",\"params\":{{\"sessionId\":\"{}\",\"update\":{{\"sessionUpdate\":\"agent_message_chunk\",\"content\":{{\"type\":\"text\",\"text\":\"{}\"}}}}}}}}", sid, text)
}

fn usage(sid: &str, prompt: u64, completion: u64, cached: u64) -> String {
    let mut s = String::new();
    s.push_str("{\"jsonrpc\":\"2.0\",\"method\":\"session/update\",\"params\":{\"sessionId\":\"");
    s.push_str(sid);
    s.push_str("\",\"update\":{\"sessionUpdate\":\"usage_update\",\"used\":900,\"size\":131072,\"_meta\":{\"steps\":2,\"promptTokens\":");
    s.push_str(&prompt.to_string());
    s.push_str(",\"completionTokens\":");
    s.push_str(&completion.to_string());
    s.push_str(",\"cachedTokens\":");
    s.push_str(&cached.to_string());
    s.push_str("}}}}");
    s
}

fn perm_request(id: u64, sid: &str) -> String {
    format!("{{\"jsonrpc\":\"2.0\",\"id\":{},\"method\":\"session/request_permission\",\"params\":{{\"sessionId\":\"{}\",\"toolCall\":{{\"toolCallId\":\"c1\",\"title\":\"run ls\",\"kind\":\"execute\",\"rawInput\":{{\"command\":\"ls\"}}}},\"options\":[{{\"optionId\":\"opt-1\",\"kind\":\"allow_once\"}},{{\"optionId\":\"opt-2\",\"kind\":\"reject_once\"}}]}}}}", id, sid)
}

fn start_stream(
    out: &mut std::io::Stdout,
    log: &mut Log,
    scenario: &str,
    sid: &str,
    pending: &mut Option<u64>,
) {
    tx(out, log, &chunk(sid, "Working on it."));
    match scenario {
        "perm" | "perm-auto" | "perm2" => {
            tx(out, log, &perm_request(50, sid));
            *pending = Some(50);
        }
        "fs" => {
            tx(
                out,
                log,
                "{\"jsonrpc\":\"2.0\",\"id\":77,\"method\":\"fs/read_text_file\",\"params\":{\"path\":\"/tmp/none.txt\"}}",
            );
            *pending = Some(77);
        }
        _ => finish_stream(out, log, scenario, sid),
    }
}

fn finish_stream(out: &mut std::io::Stdout, log: &mut Log, scenario: &str, sid: &str) {
    match scenario {
        "usage2" => {
            tx(out, log, &usage(sid, 23334, 31, 1664));
            tx(out, log, &usage(sid, 999, 5, 100));
            tx(
                out,
                log,
                "{\"jsonrpc\":\"2.0\",\"id\":3,\"result\":{\"stopReason\":\"end_turn\"}}",
            );
        }
        "own-usage" => {
            tx(
                out,
                log,
                "{\"jsonrpc\":\"2.0\",\"id\":3,\"result\":{\"stopReason\":\"end_turn\",\"usage\":{\"inputTokens\":50,\"outputTokens\":7,\"cachedReadTokens\":10,\"thoughtTokens\":2,\"totalTokens\":57}}}",
            );
        }
        _ => {
            tx(out, log, &usage(sid, 23334, 31, 1664));
            tx(
                out,
                log,
                "{\"jsonrpc\":\"2.0\",\"id\":3,\"result\":{\"stopReason\":\"end_turn\"}}",
            );
        }
    }
}

fn main() {
    let scenario = std::env::var("VIBE_STANDIN_SCENARIO").unwrap_or_else(|_| "base".into());
    if scenario == "stall" {
        unsafe {
            signal(SIGTERM_V, SIG_IGN);
        }
    }
    let log_path = std::env::var("VIBE_STANDIN_LOG").unwrap_or_default();
    let pid = process::id();
    eprintln!("[standin] pid {}", pid);
    let mut log = Log::new(&log_path);
    log.write("SCENARIO", &scenario);
    let stdin = std::io::stdin();
    let mut reader = stdin.lock();
    let mut out = std::io::stdout();
    let mut sid = format!("vs-{}", pid);
    let expect = expects(&scenario);
    let mut step = 0usize;
    let mut pending: Option<u64> = None;
    let mut second_ask = scenario == "perm2";
    loop {
        let Some(line) = stdin_line(&mut reader) else {
            break;
        };
        if line.is_empty() {
            continue;
        }
        log.write("RX", &line);
        if line.contains("\"method\":\"session/cancel\"") {
            eprintln!("[standin] cancel-received");
            log.write("NOTE", "cancel-received");
            continue;
        }
        if let Some(want) = pending {
            if !line.contains(&format!("\"id\":{}", want)) {
                fail(&format!("awaiting answer id {}, got {}", want, line));
            }
            log.write("ANSWER", &line);
            pending = None;
            if want == 50 && second_ask {
                second_ask = false;
                tx(&mut out, &mut log, &perm_request(51, &sid));
                pending = Some(51);
                continue;
            }
            finish_stream(&mut out, &mut log, &scenario, &sid);
            continue;
        }
        if step >= expect.len() {
            fail(&format!(
                "unexpected line after the scripted flow: {}",
                line
            ));
        }
        match &expect[step] {
            Expect::Init => {
                if !line.contains("\"method\":\"initialize\"") {
                    fail(&format!("expected initialize, got {}", line));
                }
                if scenario == "dirty" {
                    let _ = writeln!(out, "standin: this line is not json");
                    let _ = out.flush();
                    log.write("TX", "standin: this line is not json");
                }
                let id = req_id(&line);
                tx(
                    &mut out,
                    &mut log,
                    &format!(
                        "{{\"jsonrpc\":\"2.0\",\"id\":{},\"result\":{{\"protocolVersion\":1,\"capabilities\":{{}}}}}}",
                        id
                    ),
                );
            }
            Expect::New => {
                if !line.contains("\"method\":\"session/new\"") {
                    fail(&format!("expected session/new, got {}", line));
                }
                let is_recovery = step == 2 && scenario == "recover";
                if is_recovery {
                    if req_id(&line) != "9" {
                        fail("recovery session/new must ride the adapter's id 9");
                    }
                    if line.contains("\"sessionId\"") {
                        fail("recovery session/new must not re-assert the lost sessionId");
                    }
                }
                if scenario == "die" {
                    eprintln!("not signed in");
                    log.write("NOTE", "die");
                    process::exit(1);
                }
                let id = req_id(&line);
                tx(
                    &mut out,
                    &mut log,
                    &format!(
                        "{{\"jsonrpc\":\"2.0\",\"id\":{},\"result\":{{\"sessionId\":\"{}\"}}}}",
                        id, sid
                    ),
                );
            }
            Expect::NewErr => {
                if !line.contains("\"method\":\"session/new\"") {
                    fail(&format!("expected session/new, got {}", line));
                }
                let id = req_id(&line);
                tx(
                    &mut out,
                    &mut log,
                    &format!(
                        "{{\"jsonrpc\":\"2.0\",\"id\":{},\"error\":{{\"code\":-32000,\"message\":\"session not found\"}}}}",
                        id
                    ),
                );
            }
            Expect::Load => {
                if !line.contains("\"method\":\"session/load\"") {
                    fail(&format!("expected session/load, got {}", line));
                }
                let loaded = field(&line, "sessionId");
                if loaded.is_empty() {
                    fail("session/load without a sessionId");
                }
                tx(&mut out, &mut log, &chunk(&loaded, "replayed context"));
                tx(&mut out, &mut log, &chunk(&loaded, "replayed plan"));
                let id = req_id(&line);
                let response_sid = if scenario == "resume-reminted" {
                    format!("{}-reminted", loaded)
                } else {
                    loaded.clone()
                };
                if scenario == "resume-no-id" {
                    tx(
                        &mut out,
                        &mut log,
                        &format!(
                            "{{\"jsonrpc\":\"2.0\",\"id\":{},\"result\":{{\"_meta\":{{}},\"configOptions\":[],\"modes\":[]}}}}",
                            id
                        ),
                    );
                } else {
                    tx(
                        &mut out,
                        &mut log,
                        &format!(
                            "{{\"jsonrpc\":\"2.0\",\"id\":{},\"result\":{{\"sessionId\":\"{}\"}}}}",
                            id, response_sid
                        ),
                    );
                }
                sid = response_sid;
            }
            Expect::LoadErr => {
                if !line.contains("\"method\":\"session/load\"") {
                    fail(&format!("expected session/load, got {}", line));
                }
                let id = req_id(&line);
                tx(
                    &mut out,
                    &mut log,
                    &format!(
                        "{{\"jsonrpc\":\"2.0\",\"id\":{},\"error\":{{\"code\":-32000,\"message\":\"session not found: the conversation is gone\"}}}}",
                        id
                    ),
                );
            }
            Expect::Cfg(cfg, value) => {
                if !line.contains("\"method\":\"session/set_config_option\"") {
                    fail(&format!("expected a config option, got {}", line));
                }
                if field(&line, "configId") != *cfg || field(&line, "value") != *value {
                    fail(&format!(
                        "expected configId {} = {}, got {}",
                        cfg, value, line
                    ));
                }
                if field(&line, "sessionId") != sid {
                    fail(&format!(
                        "configId {} used session {:?}, expected {:?}",
                        cfg,
                        field(&line, "sessionId"),
                        sid
                    ));
                }
                let id = req_id(&line);
                let refused = match (scenario.as_str(), *cfg) {
                    ("model-refused", "model") => true,
                    ("think-refused", "thinking") => true,
                    _ => false,
                };
                if refused {
                    tx(
                        &mut out,
                        &mut log,
                        &format!(
                            "{{\"jsonrpc\":\"2.0\",\"id\":{},\"error\":{{\"code\":-32602,\"message\":\"vibe refuses this option\"}}}}",
                            id
                        ),
                    );
                } else {
                    tx(
                        &mut out,
                        &mut log,
                        &format!(
                            "{{\"jsonrpc\":\"2.0\",\"id\":{},\"result\":{{\"configOptions\":[]}}}}",
                            id
                        ),
                    );
                }
            }
            Expect::Prompt(wrapped, text) => {
                if !line.contains("\"method\":\"session/prompt\"") {
                    fail(&format!("expected session/prompt, got {}", line));
                }
                if *wrapped && !line.contains("<backplane_instructions>") {
                    fail("a fresh session's prompt must carry the hub's instructions");
                }
                if !*wrapped && line.contains("<backplane_instructions>") {
                    fail("a resumed session must not be re-told the rules");
                }
                let token = if *wrapped {
                    format!("\\n\\n{}", text)
                } else {
                    format!("\"text\":\"{}\"", text)
                };
                if !line.contains(&token) {
                    fail(&format!("prompt text must pass through verbatim: {}", line));
                }
                eprintln!("[standin] prompt-received");
                log.write("NOTE", "prompt-received");
                if scenario == "stall" {
                    continue;
                }
                if scenario == "tree" {
                    let gchild = spawn_setsid_grandchild();
                    log.write("NOTE", &format!("gchild {}", gchild));
                    continue;
                }
                start_stream(&mut out, &mut log, &scenario, &sid, &mut pending);
            }
        }
        step += 1;
    }
    log.write("NOTE", "stdin eof");
}
