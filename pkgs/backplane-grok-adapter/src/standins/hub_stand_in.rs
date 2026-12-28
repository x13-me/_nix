
use std::fs::OpenOptions;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::process::CommandExt;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::time::Duration;

const DEADLINE: Duration = Duration::from_secs(30);
const SYS_PIDFD_OPEN: i64 = 434;
#[cfg(target_arch = "aarch64")]
const SYS_PRCTL: i64 = 167;
#[cfg(target_arch = "x86_64")]
const SYS_PRCTL: i64 = 157;
const PR_SET_PDEATHSIG: i64 = 1;
const SIGKILL_V: i32 = 9;
const SIGTERM_V: i32 = 15;
const POLLIN: i16 = 0x001;

#[repr(C)]
struct PollFd {
    fd: i32,
    events: i16,
    revents: i16,
}

extern "C" {
    fn kill(pid: i32, sig: i32) -> i32;
    fn waitpid(pid: i32, status: *mut i32, options: i32) -> i32;
    fn poll(fds: *mut PollFd, nfds: u64, timeout: i32) -> i32;
    fn syscall(num: i64, a: i64, b: i64, c: i64, d: i64) -> i64;
    fn setpgid(pid: i32, pgid: i32) -> i32;
    fn getppid() -> i32;
    fn close(fd: i32) -> i32;
}

fn fail(msg: &str) -> ! {
    panic!("HUB_STANDIN_FAIL: {}", msg);
}

fn check(cond: bool, what: &str) {
    if !cond {
        fail(what);
    }
}

fn check_json(line: &str) {
    let jq = std::env::var("JQ").unwrap_or_else(|_| "jq".to_string());
    let mut child = Command::new(&jq)
        .arg("-e")
        .arg(".")
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap_or_else(|e| fail(&format!("spawn {}: {}", jq, e)));
    let mut stdin = child.stdin.take().unwrap();
    if writeln!(stdin, "{}", line).is_err() {
        fail("could not write JSON to the validator");
    }
    drop(stdin);
    let output = child
        .wait_with_output()
        .unwrap_or_else(|e| fail(&format!("wait for {}: {}", jq, e)));
    check(
        output.status.success(),
        &format!(
            "invalid JSON from adapter: {} ({})",
            line,
            String::from_utf8_lossy(&output.stderr)
        ),
    );
}

struct Drive {
    child: Child,
    stdin: std::process::ChildStdin,
    lines: Receiver<String>,
    errs: Receiver<String>,
    exited: bool,
}

impl Drive {
    fn spawn(
        adapter: &str,
        argv: &[&str],
        scen: &str,
        recovery: bool,
        vibe_home: Option<&str>,
    ) -> Drive {
        let mut cmd = Command::new(adapter);
        cmd.args(argv)
            .env("VIBE_STANDIN_SCENARIO", scen)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        if let Some(home) = vibe_home {
            cmd.env("VIBE_HOME", home);
        }
        if recovery {
            cmd.env("GROK_ADAPTER_SESSION_RECOVERY", "1");
        }
        let parent_pid = std::process::id() as i32;
        unsafe {
            cmd.pre_exec(move || {
                if syscall(SYS_PRCTL, PR_SET_PDEATHSIG, SIGKILL_V as i64, 0, 0) != 0 {
                    return Err(std::io::Error::last_os_error());
                }
                if getppid() != parent_pid {
                    return Err(std::io::Error::other(
                        "hub stand-in parent died before exec",
                    ));
                }
                if setpgid(0, 0) != 0 {
                    return Err(std::io::Error::last_os_error());
                }
                Ok(())
            });
        }
        if let Ok(cwd) = std::env::var("HUB_CWD") {
            if !cwd.is_empty() {
                cmd.current_dir(cwd);
            }
        }
        let mut child = match cmd.spawn() {
            Ok(c) => c,
            Err(e) => fail(&format!("spawn adapter: {}", e)),
        };
        let stdin = child.stdin.take().unwrap();
        let stdout = child.stdout.take().unwrap();
        let stderr = child.stderr.take().unwrap();
        let trace_out = std::env::var("HUB_TRACE_DIR").ok().and_then(|dir| {
            OpenOptions::new()
                .create(true)
                .append(true)
                .open(format!("{}/stdout.log", dir))
                .ok()
        });
        let trace_err = std::env::var("HUB_TRACE_DIR").ok().and_then(|dir| {
            OpenOptions::new()
                .create(true)
                .append(true)
                .open(format!("{}/stderr.log", dir))
                .ok()
        });
        let trace_out = std::sync::Mutex::new(trace_out);
        let trace_err = std::sync::Mutex::new(trace_err);
        let (lines_tx, lines_rx) = mpsc::channel();
        let (errs_tx, errs_rx) = mpsc::channel();
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines() {
                match line {
                    Ok(l) => {
                        if let Ok(mut f) = trace_out.lock() {
                            if let Some(file) = f.as_mut() {
                                let _ = writeln!(file, "{}", l);
                            }
                        }
                        if lines_tx.send(l).is_err() {
                            break;
                        }
                    }
                    Err(_) => break,
                }
            }
        });
        let errs_tx2 = errs_tx.clone();
        std::thread::spawn(move || {
            for line in BufReader::new(stderr).lines() {
                match line {
                    Ok(l) => {
                        if let Ok(mut f) = trace_err.lock() {
                            if let Some(file) = f.as_mut() {
                                let _ = writeln!(file, "{}", l);
                            }
                        }
                        if errs_tx2.send(l).is_err() {
                            break;
                        }
                    }
                    Err(_) => break,
                }
            }
            let _ = errs_tx;
        });
        Drive {
            child,
            stdin,
            lines: lines_rx,
            errs: errs_rx,
            exited: false,
        }
    }

    fn pid(&self) -> i32 {
        self.child.id() as i32
    }

    fn send(&mut self, line: &str) {
        if writeln!(self.stdin, "{}", line).is_err() {
            fail("adapter stdin closed early");
        }
        let _ = self.stdin.flush();
    }

    fn next_line(&mut self, what: &str) -> String {
        match self.lines.recv_timeout(DEADLINE) {
            Ok(l) => {
                check_json(&l);
                l
            }
            Err(_) => fail(&format!("timed out waiting for {}", what)),
        }
    }

    fn next_result(&mut self, what: &str) -> String {
        loop {
            let l = self.next_line(what);
            if l.contains("\"method\":") {
                continue;
            }
            return l;
        }
    }

    fn next_err(&mut self, what: &str) -> String {
        match self.errs.recv_timeout(DEADLINE) {
            Ok(l) => l,
            Err(_) => fail(&format!("timed out waiting for stderr: {}", what)),
        }
    }

    fn wait_stderr(&mut self, needle: &str) {
        loop {
            let line = match self.errs.recv_timeout(DEADLINE) {
                Ok(l) => l,
                Err(_) => fail(&format!("timed out waiting for stderr: {}", needle)),
            };
            if line.contains(needle) {
                return;
            }
        }
    }

    fn kill_group(&self, sig: i32) {
        unsafe {
            kill(-self.pid(), sig);
        }
    }

    fn expect_exit(&mut self) -> i32 {
        let pid = self.pid();
        let pidfd = unsafe { syscall(SYS_PIDFD_OPEN, pid as i64, 0, 0, 0) } as i32;
        check(pidfd >= 0, "pidfd_open must work for the adapter wait");
        let mut fds = [PollFd {
            fd: pidfd,
            events: POLLIN,
            revents: 0,
        }];
        loop {
            let n = unsafe { poll(fds.as_mut_ptr(), 1, DEADLINE.as_millis() as i32) };
            if n < 0 && std::io::Error::last_os_error().kind() == std::io::ErrorKind::Interrupted {
                continue;
            }
            if n < 0 {
                fail(&format!(
                    "poll adapter {}: {}",
                    pid,
                    std::io::Error::last_os_error()
                ));
            }
            if n == 0 {
                fail(&format!("timed out waiting for adapter {}", pid));
            }
            break;
        }
        let mut status = 0i32;
        loop {
            let w = unsafe { waitpid(pid, &mut status, 0) };
            if w == pid {
                self.exited = true;
                break;
            }
            let err = std::io::Error::last_os_error();
            if err.kind() == std::io::ErrorKind::Interrupted {
                continue;
            }
            fail(&format!("waitpid {}: {}", pid, err));
        }
        if status & 0x7f == 0 {
            ((status >> 8) & 0xff) as i32
        } else {
            128 + (status & 0x7f) as i32
        }
    }
}

impl Drop for Drive {
    fn drop(&mut self) {
        if self.exited {
            return;
        }
        self.kill_group(SIGKILL_V);
        let _ = self.child.wait();
    }
}

fn line_initialize() -> String {
    "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"initialize\",\"params\":{\"protocolVersion\":1,\"clientCapabilities\":{\"fs\":{\"readTextFile\":false,\"writeTextFile\":false},\"terminal\":false}}}".to_string()
}

fn mcp() -> String {
    "{\"type\":\"http\",\"name\":\"backplane\",\"url\":\"http://127.0.0.1:1/mcp/t?token=x\",\"headers\":[]}".to_string()
}

fn line_session_new() -> String {
    let cwd = std::env::current_dir()
        .map(|p| p.display().to_string())
        .unwrap_or_else(|_| "/tmp".to_string());
    format!(
        "{{\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"session/new\",\"params\":{{\"cwd\":\"{}\",\"mcpServers\":[{}]}}}}",
        cwd,
        mcp()
    )
}

fn line_session_load(sid: &str) -> String {
    let cwd = std::env::current_dir()
        .map(|p| p.display().to_string())
        .unwrap_or_else(|_| "/tmp".to_string());
    format!(
        "{{\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"session/load\",\"params\":{{\"sessionId\":\"{}\",\"cwd\":\"{}\",\"mcpServers\":[{}]}}}}",
        sid,
        cwd,
        mcp()
    )
}

fn line_set_model(sid: &str, model: &str) -> String {
    format!(
        "{{\"jsonrpc\":\"2.0\",\"id\":5,\"method\":\"session/set_model\",\"params\":{{\"sessionId\":\"{}\",\"modelId\":\"{}\"}}}}",
        sid, model
    )
}

fn line_prompt(sid: &str, wrapped: bool, text: &str) -> String {
    let full = if wrapped {
        format!(
            "<backplane_instructions>\\nRULES\\n</backplane_instructions>\\n\\n{}",
            text
        )
    } else {
        text.to_string()
    };
    format!(
        "{{\"jsonrpc\":\"2.0\",\"id\":3,\"method\":\"session/prompt\",\"params\":{{\"sessionId\":\"{}\",\"prompt\":[{{\"type\":\"text\",\"text\":\"{}\"}}]}}}}",
        sid, full
    )
}

fn session_id_of(line: &str) -> String {
    let pat = "\"sessionId\":\"";
    let Some(at) = line.find(pat) else {
        return String::new();
    };
    let rest = &line[at + pat.len()..];
    let end = rest.find('"').unwrap_or(rest.len());
    rest[..end].to_string()
}

fn open_session(d: &mut Drive) -> String {
    d.send(&line_initialize());
    let r1 = d.next_line("the initialize result");
    check(
        r1.contains("\"id\":1") && r1.contains("\"result\""),
        &format!(
            "initialize must be answered with a result at id 1, got: {}",
            r1
        ),
    );
    d.send(&line_session_new());
    let r2 = d.next_line("the session/new result");
    check(
        r2.contains("\"id\":2") && r2.contains("\"result\""),
        &format!(
            "session/new must be answered with a result at id 2, got: {}",
            r2
        ),
    );
    let sid = session_id_of(&r2);
    check(!sid.is_empty(), "the session result must carry a sessionId");
    sid
}

fn end_turn(d: &mut Drive) {
    d.kill_group(SIGTERM_V);
    let code = d.expect_exit();
    check(
        code == 0 || code == 128 + SIGTERM_V,
        &format!(
            "the adapter must exit 0 (teardown) or {} (mirrored child signal) after the hub ends the turn, got {}",
            128 + SIGTERM_V,
            code
        ),
    );
    if code == 0 {
        d.wait_stderr("teardown:");
    }
}

fn b1(d: &mut Drive) {
    let sid = open_session(d);
    d.send(&line_set_model(&sid, "mistral-large-4-0"));
    let r5 = d.next_line("the set_model result");
    check(
        r5.contains("\"id\":5") && r5.contains("\"result\""),
        "set_model must be answered with a result at id 5",
    );
    d.send(&line_prompt(&sid, true, "hello world"));
    let chunk = d.next_line("the streamed chunk");
    check(
        chunk.contains("\"method\":\"session/update\"") && chunk.contains("agent_message_chunk"),
        "the chunk must be forwarded verbatim",
    );
    let r3 = d.next_result("the prompt result");
    check(r3.contains("\"id\":3"), "the prompt result rides id 3");
    check(
        r3.contains("\"usage\":{\"inputTokens\":23334,\"cachedReadTokens\":1664,\"cachedWriteTokens\":0,\"outputTokens\":31,\"thoughtTokens\":0}"),
        "the notification's usage must be synthesized onto the result in ACP field names",
    );
    end_turn(d);
    println!("PASS b1");
}

fn b2(d: &mut Drive) {
    let sid = open_session(d);
    d.send(&line_prompt(&sid, true, "hello world"));
    let chunk = d.next_line("the streamed chunk");
    check(
        chunk.contains("agent_message_chunk"),
        "the chunk must be forwarded",
    );
    let r3 = d.next_result("the prompt result");
    check(
        r3.contains("\"id\":3") && r3.contains("stopReason"),
        "the prompt result must arrive",
    );
    end_turn(d);
    let log = standin_log();
    check(
        !log.contains("\"configId\":\"model\"") && !log.contains("\"configId\":\"thinking\""),
        "no model option and no thinking option may be sent",
    );
    check(
        log.contains("\"configId\":\"mode\"") && log.contains("\"value\":\"auto-approve\""),
        "the mode must be auto-approve",
    );
    println!("PASS b2");
}

fn b3(d: &mut Drive) {
    d.send(&line_initialize());
    let r1 = d.next_line("the initialize result");
    check(r1.contains("\"id\":1"), "initialize answered");
    d.send(&line_session_load("vs-prev"));
    let replay1 = d.next_line("the first replayed update");
    check(
        replay1.contains("session/update"),
        "replayed updates must be forwarded",
    );
    let replay2 = d.next_line("the second replayed update");
    check(
        replay2.contains("session/update"),
        "replayed updates must be forwarded",
    );
    let r2 = d.next_line("the session/load result");
    check(
        r2.contains("\"id\":2") && r2.contains("\"sessionId\":\"vs-prev-reminted\""),
        "a response sessionId must win over the requested id",
    );
    let sid = session_id_of(&r2);
    check(
        sid == "vs-prev-reminted",
        "the hub must use the response id",
    );
    d.send(&line_prompt(&sid, false, "hello again"));
    let chunk = d.next_line("the streamed chunk");
    check(chunk.contains("agent_message_chunk"), "chunk forwarded");
    let r3 = d.next_result("the prompt result");
    check(r3.contains("\"id\":3"), "prompt result arrives");
    end_turn(d);
    let log = standin_log();
    check(
        !log.contains("<backplane_instructions>"),
        "a resumed session must not be re-told the rules",
    );
    println!("PASS b3");
}

fn b4(d: &mut Drive) {
    let sid = open_session(d);
    d.send(&line_set_model(&sid, "mistral-nope"));
    let r5 = d.next_line("the set_model error");
    check(
        r5.contains("\"id\":5")
            && r5.contains("\"error\"")
            && r5.contains("vibe refuses this option"),
        "the model error must be forwarded on id 5",
    );
    end_turn(d);
    let log = standin_log();
    check(
        !log.contains("session/prompt"),
        "a failed model must not be followed by a prompt",
    );
    println!("PASS b4");
}

fn b5(d: &mut Drive) {
    let sid = open_session(d);
    d.send(&line_set_model(&sid, "mistral-large-4-0"));
    let r5 = d.next_line("the set_model result");
    check(r5.contains("\"id\":5"), "model answered");
    d.send(&line_prompt(&sid, true, "hello world"));
    let chunk = d.next_line("the streamed chunk");
    check(chunk.contains("agent_message_chunk"), "chunk forwarded");
    let r3 = d.next_result("the prompt result");
    check(
        r3.contains("\"id\":3"),
        "the turn must continue after a refused thinking level",
    );
    d.wait_stderr_collected("refused the thinking level");
    end_turn(d);
    println!("PASS b5");
}

fn permission_flow(d: &mut Drive, sid: &str, answer: &str, expect_second: bool) {
    d.send(&line_prompt(sid, true, "hello world"));
    let chunk = d.next_line("the streamed chunk");
    check(chunk.contains("agent_message_chunk"), "chunk forwarded");
    let ask = d.next_line("the permission request");
    check(
        ask.contains("\"method\":\"session/request_permission\"")
            && ask.contains("\"id\":50")
            && ask.contains("run ls"),
        "the permission request must be forwarded verbatim",
    );
    d.send(&format!(
        "{{\"jsonrpc\":\"2.0\",\"id\":50,\"result\":{{\"outcome\":{{\"outcome\":\"selected\",\"optionId\":\"{}\"}}}}}}",
        answer
    ));
    if expect_second {
        let ask2 = d.next_line("the second permission request");
        check(
            ask2.contains("\"id\":51"),
            "the second request must be forwarded",
        );
        d.send("{\"jsonrpc\":\"2.0\",\"id\":51,\"result\":{\"outcome\":{\"outcome\":\"selected\",\"optionId\":\"opt-1\"}}}");
    }
    let r3 = d.next_result("the prompt result");
    check(
        r3.contains("\"id\":3"),
        "the turn must finish after the answer",
    );
    end_turn(d);
}

fn b6(d: &mut Drive) {
    let sid = open_session(d);
    permission_flow(d, &sid, "opt-1", false);
    let log = standin_log();
    check(
        log.contains("ANSWER {\"jsonrpc\":\"2.0\",\"id\":50,\"result\":{\"outcome\":{\"outcome\":\"selected\",\"optionId\":\"opt-1\"}}}"),
        "the person's answer must reach Vibe verbatim",
    );
    println!("PASS b6");
}

fn b7(d: &mut Drive) {
    let sid = open_session(d);
    permission_flow(d, &sid, "opt-1", false);
    let log = standin_log();
    check(
        log.contains("ANSWER"),
        "the auto-allow answer must reach Vibe",
    );
    println!("PASS b7");
}

fn b8(d: &mut Drive) {
    let sid = open_session(d);
    permission_flow(d, &sid, "opt-1", true);
    let log = standin_log();
    check(
        log.matches("RX {\"jsonrpc").count() >= 2,
        "both requests reached Vibe",
    );
    check(
        log.matches("ANSWER").count() >= 2,
        "both answers reached Vibe",
    );
    println!("PASS b8");
}

fn b9(d: &mut Drive) {
    let sid = open_session(d);
    d.send(&line_prompt(&sid, true, "hello world"));
    let chunk = d.next_line("the streamed chunk");
    check(chunk.contains("agent_message_chunk"), "chunk forwarded");
    let r3 = d.next_result("the prompt result");
    check(
        r3.contains("\"usage\":{\"inputTokens\":23334,\"cachedReadTokens\":1664,\"cachedWriteTokens\":0,\"outputTokens\":31,\"thoughtTokens\":0}"),
        "the usage notification must be synthesized onto the bare result",
    );
    end_turn(d);
    println!("PASS b9");
}

fn b10(d: &mut Drive) {
    let sid = open_session(d);
    d.send(&line_prompt(&sid, true, "hello world"));
    let chunk = d.next_line("the streamed chunk");
    check(chunk.contains("agent_message_chunk"), "chunk forwarded");
    let r3 = d.next_result("the prompt result");
    check(
        r3.contains("\"usage\":{\"inputTokens\":50,\"outputTokens\":7,\"cachedReadTokens\":10,\"thoughtTokens\":2,\"totalTokens\":57}"),
        "the result's own usage must be forwarded untouched",
    );
    check(
        !r3.contains("23334"),
        "no synthesis may override the result's own usage",
    );
    end_turn(d);
    println!("PASS b10");
}

fn b11(d: &mut Drive) {
    d.send(&line_initialize());
    let r1 = d.next_line("the initialize result");
    check(r1.contains("\"id\":1"), "initialize answered");
    d.send(&line_session_new());
    d.wait_stderr("not signed in");
    let code = d.expect_exit();
    check(code == 1, "the adapter must mirror the child's exit 1");
    println!("PASS b11");
}

fn stall_and_signal(d: &mut Drive, kill_adapter_only: bool) {
    let sid = open_session(d);
    d.send(&line_prompt(&sid, true, "hello world"));
    let standin_pid = standin_pid(d);
    let standin_pidfd = if kill_adapter_only {
        let fd = unsafe { syscall(SYS_PIDFD_OPEN, standin_pid as i64, 0, 0, 0) } as i32;
        check(fd >= 0, "pidfd_open must work before the adapter is killed");
        fd
    } else {
        -1
    };
    d.wait_stderr("prompt-received");
    if kill_adapter_only {
        unsafe {
            kill(d.pid(), SIGKILL_V);
        }
        let code = d.expect_exit();
        check(code == 137, "the SIGKILLed adapter must report 128+9");
        wait_pidfd(standin_pidfd);
    } else {
        d.kill_group(SIGTERM_V);
        let code = d.expect_exit();
        check(code == 0, "the adapter must exit 0 on the group SIGTERM");
        d.wait_stderr("teardown:");
        let log = standin_log();
        check(
            log.contains("cancel-received"),
            "session/cancel must reach Vibe before the signal",
        );
    }
    println!("PASS {}", if kill_adapter_only { "b23" } else { "b12" });
}

fn gchild_pid(d: &mut Drive) -> i32 {
    loop {
        let line = d.next_err("the stand-in's grandchild marker");
        if let Some(at) = line.find("[standin] gchild ") {
            let rest = line[at + 16..].trim_start();
            let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
            return digits.parse().unwrap_or(0);
        }
    }
}

fn wait_pid_gone(pid: i32, what: &str) {
    let deadline = std::time::Instant::now() + DEADLINE;
    loop {
        if !std::path::Path::new(&format!("/proc/{}", pid)).exists() {
            return;
        }
        if std::time::Instant::now() >= deadline {
            fail(&format!("{} (pid {}) is still present", what, pid));
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
}

fn tree_and_signal(d: &mut Drive) {
    let sid = open_session(d);
    d.send(&line_prompt(&sid, true, "hello world"));
    let standin = standin_pid(d);
    d.wait_stderr("prompt-received");
    let gchild = gchild_pid(d);
    check(gchild > 0, "the stand-in must report its grandchild pid");
    d.kill_group(SIGTERM_V);
    let code = d.expect_exit();
    check(
        code == 0 || code == 128 + SIGTERM_V,
        "the adapter must exit on the group SIGTERM (teardown or mirrored child signal)",
    );
    wait_pid_gone(standin, "the stand-in");
    wait_pid_gone(gchild, "the escaped grandchild");
    println!("PASS b27");
}

fn standin_pid(d: &mut Drive) -> i32 {
    loop {
        let line = d.next_err("the stand-in's pid marker");
        if let Some(at) = line.find("[standin] pid ") {
            return line[at + 14..].trim().parse().unwrap_or(0);
        }
    }
}

fn wait_pidfd(pidfd: i32) {
    let mut fds = [PollFd {
        fd: pidfd,
        events: POLLIN,
        revents: 0,
    }];
    let n = unsafe { poll(fds.as_mut_ptr(), 1, DEADLINE.as_millis() as i32) };
    check(n > 0, "the stand-in must die with the adapter (PDEATHSIG)");
    unsafe {
        close(pidfd);
    }
}

fn b13(d: &mut Drive, expect_file: &str) {
    d.send(&line_initialize());
    let code = d.expect_exit();
    check(code == 1, "a project-config conflict must exit 1");
    let mut found = String::new();
    while let Ok(line) = d.errs.try_recv() {
        found.push_str(&line);
        found.push('\n');
    }
    check(
        found.contains(expect_file),
        "the refusal must name the conflicting file",
    );
    check(
        d.lines.try_recv().is_err(),
        "no protocol line may be written after a refusal",
    );
    println!("PASS guard ({})", expect_file);
}

fn b15(d: &mut Drive) {
    let sid = open_session(d);
    d.send(&line_prompt(&sid, true, "hello world"));
    let chunk = d.next_line("the streamed chunk");
    check(chunk.contains("agent_message_chunk"), "chunk forwarded");
    let r3 = d.next_result("the prompt result");
    check(
        r3.contains("\"id\":3"),
        "the turn must complete past the dirty line",
    );
    check(chunk.starts_with('{'), "only JSON may reach Backplane");
    end_turn(d);
    println!("PASS b15");
}

fn b16(d: &mut Drive) {
    let sid = open_session(d);
    d.send(&line_prompt(&sid, true, "hello world"));
    let chunk = d.next_line("the streamed chunk");
    check(chunk.contains("agent_message_chunk"), "chunk forwarded");
    let fs = d.next_line("the forwarded fs request");
    check(
        fs.contains("\"method\":\"fs/read_text_file\"") && fs.contains("\"id\":77"),
        "Vibe's fs request must be forwarded to Backplane",
    );
    d.send(
        "{\"jsonrpc\":\"2.0\",\"id\":77,\"error\":{\"code\":-32601,\"message\":\"not supported\"}}",
    );
    let r3 = d.next_result("the prompt result");
    check(
        r3.contains("\"id\":3"),
        "the turn must continue after the refusal",
    );
    end_turn(d);
    let log = standin_log();
    check(
        log.contains("-32601") && log.contains("\"id\":77"),
        "the hub's refusal must be relayed to Vibe",
    );
    println!("PASS b16");
}

fn b17(d: &mut Drive) {
    let sid = open_session(d);
    d.send(&line_prompt(&sid, true, "hello world"));
    let chunk = d.next_line("the streamed chunk");
    check(chunk.contains("agent_message_chunk"), "chunk forwarded");
    let r3 = d.next_result("the prompt result");
    check(r3.contains("\"id\":3"), "the first turn must complete");
    end_turn(d);
    let mut second = Drive::spawn(
        adapter_path(),
        &["--permission-mode", "default", "agent", "stdio"],
        "resume-no-id",
        false,
        None,
    );
    second.send(&line_initialize());
    let r1 = second.next_line("the initialize result");
    check(r1.contains("\"id\":1"), "initialize answered");
    second.send(&line_session_load(&sid));
    let r2 = second.next_result("the session/load result");
    check(
        r2.contains("\"id\":2") && r2.contains("\"result\""),
        "the stored session must resume",
    );
    check(
        !r2.contains("\"sessionId\""),
        "the load fixture must omit sessionId",
    );
    second.send(&line_prompt(&sid, false, "hello again"));
    let chunk2 = second.next_line("the streamed chunk");
    check(chunk2.contains("agent_message_chunk"), "chunk forwarded");
    let r3b = second.next_result("the prompt result");
    check(r3b.contains("\"id\":3"), "the second turn must complete");
    second.kill_group(SIGTERM_V);
    let code = second.expect_exit();
    check(code == 0, "the second adapter must exit 0");
    println!("PASS b17");
}

fn b18(d: &mut Drive) {
    d.send(&line_initialize());
    let r1 = d.next_line("the initialize result");
    check(r1.contains("\"id\":1"), "initialize answered");
    d.send(&line_session_new());
    let r2 = d.next_line("the session/new error");
    check(
        r2.contains("\"id\":2") && r2.contains("\"error\"") && r2.contains("session not found"),
        "the session/new refusal must be forwarded on id 2",
    );
    end_turn(d);
    println!("PASS b18");
}

fn b19(d: &mut Drive) {
    d.send(&line_initialize());
    let r1 = d.next_line("the initialize result");
    check(r1.contains("\"id\":1"), "initialize answered");
    d.send(&line_session_load("vs-prev"));
    let r2 = d.next_line("the session/load error");
    check(
        r2.contains("\"id\":2") && r2.contains("\"error\""),
        "with recovery off, the load refusal must be forwarded",
    );
    end_turn(d);
    println!("PASS b19");
}

fn b20(d: &mut Drive) {
    d.send(&line_initialize());
    let r1 = d.next_line("the initialize result");
    check(r1.contains("\"id\":1"), "initialize answered");
    d.send(&line_session_load("vs-prev"));
    let r2 = d.next_line("the recovered session result");
    check(
        r2.contains("\"id\":2") && r2.contains("\"result\""),
        "recovery must answer id 2 with a result",
    );
    check(
        !r2.contains("vs-prev"),
        "the lost session id must never be re-asserted",
    );
    let fresh = session_id_of(&r2);
    check(
        !fresh.is_empty() && fresh != "vs-prev",
        "the fresh session id must be new",
    );
    let notice = d.next_line("the lost-session notice");
    check(
        notice.contains("\"method\":\"session/update\"") && notice.contains("could not be resumed"),
        "the notice chunk must follow the id-2 result line",
    );
    d.send(&line_prompt(&fresh, true, "hello world"));
    let chunk = d.next_line("the streamed chunk");
    check(chunk.contains("agent_message_chunk"), "chunk forwarded");
    let r3 = d.next_result("the prompt result");
    check(r3.contains("\"id\":3"), "the recovered turn must complete");
    end_turn(d);
    let log = standin_log();
    check(
        log.contains("\"method\":\"session/new\"") && log.contains("\"id\":9"),
        "recovery must ride the adapter's own session/new",
    );
    println!("PASS b20");
}

fn b21(d: &mut Drive) {
    let sid = open_session(d);
    d.send(&line_prompt(&sid, true, "hello world"));
    let chunk = d.next_line("the streamed chunk");
    check(chunk.contains("agent_message_chunk"), "chunk forwarded");
    let r3 = d.next_result("the prompt result");
    check(
        r3.contains("\"inputTokens\":999")
            && r3.contains("\"outputTokens\":5")
            && r3.contains("\"cachedReadTokens\":100"),
        "the newest usage notification must win",
    );
    check(
        !r3.contains("23334"),
        "the older notification must leave no trace",
    );
    end_turn(d);
    println!("PASS b21");
}

fn b22_stall_marker() {
    let mut d = Drive::spawn(
        adapter_path(),
        &["--permission-mode", "default", "agent", "stdio"],
        "stall",
        false,
        None,
    );
    let sid = open_session(&mut d);
    d.send(&line_prompt(&sid, true, "hello world"));
    d.wait_stderr("prompt-received");
    println!("HUB_STANDIN_STALLED");
    let _ = std::io::stdout().flush();
    let mut proceed = String::new();
    let read = std::io::stdin().read_line(&mut proceed).unwrap_or(0);
    check(
        read > 0,
        "the billing probe did not release the stalled turn",
    );
    d.kill_group(SIGTERM_V);
    let code = d.expect_exit();
    check(code == 0, "the stalled turn must end cleanly");
    d.wait_stderr("teardown:");
    println!("PASS b22-turn");
}

const REMAP_CONFIG_ACTIVE: &str = "active_model = \"mistral-large-4-0\"\n";

const REMAP_CACHE: &str = r##"{
  "older": {
    "stored_at_timestamp": 1,
    "payload": { "models": [] }
  },
  "newest": {
    "stored_at_timestamp": 2,
    "payload": {
      "models": [
        {
          "id": "mistral-5-0-flash",
          "aliases": ["mistral-5-flash", "mistral-flash-5-0"],
          "parameters": { "reasoning": ["low", "high", "max"] },
          "requires": null,
          "recommended": false
        },
        {
          "id": "mistral-large-4-0",
          "aliases": [],
          "parameters": { "reasoning": ["low", "medium", "high"] },
          "requires": null,
          "recommended": true
        },
        {
          "id": "mistral-medium-latest",
          "aliases": [],
          "parameters": { "reasoning": ["none", "high"] },
          "requires": null,
          "recommended": false
        },
        {
          "id": "tie-high",
          "aliases": [],
          "parameters": { "reasoning": ["medium", "max"] },
          "requires": null,
          "recommended": false
        },
        {
          "id": "empty-efforts",
          "aliases": [],
          "parameters": { "reasoning": [] },
          "requires": null,
          "recommended": false
        },
        {
          "id": "missing-reasoning",
          "aliases": [],
          "parameters": {},
          "requires": null,
          "recommended": false
        },
        {
          "id": "unknown-reasoning",
          "aliases": [],
          "parameters": { "reasoning": ["low", "ultra"] },
          "requires": null,
          "recommended": false
        }
      ]
    }
  }
}"##;

fn remap_fixture(name: &str, config: &str, cache: Option<&str>) -> String {
    let dir = std::env::temp_dir().join(format!("grok-adapter-{}-{}", name, std::process::id()));
    std::fs::create_dir(&dir)
        .unwrap_or_else(|e| fail(&format!("create fixture {}: {}", dir.display(), e)));
    std::fs::write(dir.join("config.toml"), config)
        .unwrap_or_else(|e| fail(&format!("write fixture config: {}", e)));
    if let Some(text) = cache {
        std::fs::write(dir.join("model_catalog_cache.json"), text)
            .unwrap_or_else(|e| fail(&format!("write fixture catalog: {}", e)));
    }
    dir.to_string_lossy().into_owned()
}

fn remap_turn(
    d: &mut Drive,
    name: &str,
    model: &str,
    requested: &str,
    effective: &str,
    reason: &str,
) {
    let diagnostic = format!(
        "adapter: effort model={} requested={} effective={} reason={}",
        model, requested, effective, reason
    );
    d.wait_stderr(&diagnostic);
    let sid = open_session(d);
    d.send(&line_prompt(&sid, true, "hello world"));
    let chunk = d.next_line("the remap streamed chunk");
    check(chunk.contains("agent_message_chunk"), "chunk forwarded");
    let r3 = d.next_result("the remap prompt result");
    check(r3.contains("\"id\":3"), "the remapped turn must complete");
    end_turn(d);
    let log = standin_log();
    let thinking = format!("\"configId\":\"thinking\",\"value\":\"{}\"", effective);
    check(
        log.contains(&thinking),
        "the effective effort must reach Vibe on the wire",
    );
    println!("PASS {}", name);
}

fn remap_empty(d: &mut Drive) {
    let sid = open_session(d);
    d.send(&line_prompt(&sid, true, "hello world"));
    let chunk = d.next_line("the empty-effort streamed chunk");
    check(chunk.contains("agent_message_chunk"), "chunk forwarded");
    let r3 = d.next_result("the empty-effort prompt result");
    check(
        r3.contains("\"id\":3"),
        "the empty-effort turn must complete",
    );
    end_turn(d);
    let log = standin_log();
    check(
        !log.contains("\"configId\":\"thinking\""),
        "empty effort must not send a thinking option",
    );
    println!("PASS remap-empty");
}

fn adapter_path() -> &'static str {
    Box::leak(
        std::env::var("HUB_ADAPTER")
            .unwrap_or_else(|_| fail("HUB_ADAPTER not set"))
            .into_boxed_str(),
    )
}

fn standin_log() -> String {
    let path = std::env::var("VIBE_STANDIN_LOG").unwrap_or_default();
    std::fs::read_to_string(path).unwrap_or_default()
}

impl Drive {
    fn wait_stderr_collected(&mut self, needle: &str) {
        // Drain what already arrived, then wait for it if it has not.
        let mut seen = String::new();
        loop {
            if let Ok(line) = self.errs.try_recv() {
                seen.push_str(&line);
                continue;
            }
            if seen.contains(needle) {
                return;
            }
            let line = self.next_err(needle);
            if line.contains(needle) {
                return;
            }
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 3 {
        fail("usage: hub-stand-in <adapter> <scenario>");
    }
    std::env::set_var("HUB_ADAPTER", &args[1]);
    let scenario = args[2].clone();
    if scenario == "b22" {
        b22_stall_marker();
        return;
    }
    let argv: Vec<&str> = match scenario.as_str() {
        "b1" | "b5" => vec![
            "--permission-mode",
            "default",
            "-m",
            "mistral-large-4-0",
            "--reasoning-effort",
            "high",
            "agent",
            "stdio",
        ],
        "b4" => vec![
            "--permission-mode",
            "default",
            "-m",
            "mistral-nope",
            "agent",
            "stdio",
        ],
        "remap-medium" => vec![
            "--permission-mode",
            "default",
            "-m",
            "mistral-5-0-flash",
            "--reasoning-effort",
            "medium",
            "agent",
            "stdio",
        ],
        "remap-alias" => vec![
            "--permission-mode",
            "default",
            "-m",
            "mistral-5-flash",
            "--reasoning-effort",
            "medium",
            "agent",
            "stdio",
        ],
        "remap-supported" => vec![
            "--permission-mode",
            "default",
            "-m",
            "mistral-large-4-0",
            "--reasoning-effort",
            "medium",
            "agent",
            "stdio",
        ],
        "remap-low" => vec![
            "--permission-mode",
            "default",
            "-m",
            "mistral-large-4-0",
            "--reasoning-effort",
            "low",
            "agent",
            "stdio",
        ],
        "remap-high" => vec![
            "--permission-mode",
            "default",
            "-m",
            "mistral-large-4-0",
            "--reasoning-effort",
            "high",
            "agent",
            "stdio",
        ],
        "remap-none" => vec![
            "--permission-mode",
            "default",
            "-m",
            "mistral-medium-latest",
            "--reasoning-effort",
            "low",
            "agent",
            "stdio",
        ],
        "remap-max" => vec![
            "--permission-mode",
            "default",
            "-m",
            "tie-high",
            "--reasoning-effort",
            "high",
            "agent",
            "stdio",
        ],
        "remap-no-candidate" => vec![
            "--permission-mode",
            "default",
            "-m",
            "empty-efforts",
            "--reasoning-effort",
            "medium",
            "agent",
            "stdio",
        ],
        "remap-missing" => vec![
            "--permission-mode",
            "default",
            "-m",
            "mistral-5-0-flash",
            "--reasoning-effort",
            "medium",
            "agent",
            "stdio",
        ],
        "remap-missing-field" => vec![
            "--permission-mode",
            "default",
            "-m",
            "missing-reasoning",
            "--reasoning-effort",
            "medium",
            "agent",
            "stdio",
        ],
        "remap-unknown-vocabulary" => vec![
            "--permission-mode",
            "default",
            "-m",
            "unknown-reasoning",
            "--reasoning-effort",
            "medium",
            "agent",
            "stdio",
        ],
        "remap-unknown" => vec![
            "--permission-mode",
            "default",
            "-m",
            "not-in-catalog",
            "--reasoning-effort",
            "medium",
            "agent",
            "stdio",
        ],
        "remap-default" => vec![
            "--permission-mode",
            "default",
            "-m",
            "default",
            "--reasoning-effort",
            "medium",
            "agent",
            "stdio",
        ],
        "remap-recommended" => vec![
            "--permission-mode",
            "default",
            "--reasoning-effort",
            "medium",
            "agent",
            "stdio",
        ],
        "remap-empty" => vec![
            "--permission-mode",
            "default",
            "-m",
            "mistral-5-0-flash",
            "agent",
            "stdio",
        ],
        "b2" | "b7" | "b27" => vec!["agent", "--always-approve", "stdio"],
        _ => vec!["--permission-mode", "default", "agent", "stdio"],
    };
    let scen: &str = match scenario.as_str() {
        "remap-medium" | "remap-alias" => "remap-high",
        "remap-supported"
        | "remap-default"
        | "remap-recommended"
        | "remap-missing"
        | "remap-missing-field"
        | "remap-unknown"
        | "remap-unknown-vocabulary"
        | "remap-no-candidate" => "remap-medium",
        "remap-low" => "remap-low",
        "remap-high" => "remap-high",
        "remap-none" => "remap-none",
        "remap-max" => "remap-max",
        "remap-empty" => "turn",
        "b1" => "base",
        "b2" => "full",
        "b7" => "perm-auto",
        "b3" => "resume-reminted",
        "b19" => "load-refused",
        "b4" => "model-refused",
        "b5" => "think-refused",
        "b6" => "perm",
        "b8" => "perm2",
        "b9" => "usage",
        "b10" => "own-usage",
        "b11" => "die",
        "b12" | "b23" => "stall",
        "b27" => "tree",
        "b15" => "dirty",
        "b16" => "fs",
        "b17" | "b24" | "b26-blind" => "turn",
        "b18" => "new-refused",
        "b20" => "recover",
        "b21" => "usage2",
        _ => "base",
    };
    let recovery = scenario == "b20";
    let vibe_home: Option<String> = match scenario.as_str() {
        "b1" | "b5" => Some(remap_fixture(
            &scenario,
            REMAP_CONFIG_ACTIVE,
            Some(REMAP_CACHE),
        )),
        "remap-missing" => Some(remap_fixture(&scenario, REMAP_CONFIG_ACTIVE, None)),
        "remap-recommended" => Some(remap_fixture(&scenario, "", Some(REMAP_CACHE))),
        _ if scenario.starts_with("remap-") => Some(remap_fixture(
            &scenario,
            REMAP_CONFIG_ACTIVE,
            Some(REMAP_CACHE),
        )),
        _ => None,
    };
    let mut d = Drive::spawn(adapter_path(), &argv, scen, recovery, vibe_home.as_deref());
    match scenario.as_str() {
        "remap-medium" => remap_turn(
            &mut d,
            "remap-medium",
            "mistral-5-0-flash",
            "medium",
            "high",
            "catalog-remap",
        ),
        "remap-alias" => remap_turn(
            &mut d,
            "remap-alias",
            "mistral-5-flash",
            "medium",
            "high",
            "catalog-remap",
        ),
        "remap-supported" => remap_turn(
            &mut d,
            "remap-supported",
            "mistral-large-4-0",
            "medium",
            "medium",
            "catalog-supported",
        ),
        "remap-low" => remap_turn(
            &mut d,
            "remap-low",
            "mistral-large-4-0",
            "low",
            "low",
            "catalog-supported",
        ),
        "remap-high" => remap_turn(
            &mut d,
            "remap-high",
            "mistral-large-4-0",
            "high",
            "high",
            "catalog-supported",
        ),
        "remap-none" => remap_turn(
            &mut d,
            "remap-none",
            "mistral-medium-latest",
            "low",
            "none",
            "catalog-remap",
        ),
        "remap-max" => remap_turn(
            &mut d,
            "remap-max",
            "tie-high",
            "high",
            "max",
            "catalog-remap",
        ),
        "remap-no-candidate" => remap_turn(
            &mut d,
            "remap-no-candidate",
            "empty-efforts",
            "medium",
            "medium",
            "no-catalog-candidate",
        ),
        "remap-missing" => remap_turn(
            &mut d,
            "remap-missing",
            "mistral-5-0-flash",
            "medium",
            "medium",
            "catalog-unavailable",
        ),
        "remap-missing-field" => remap_turn(
            &mut d,
            "remap-missing-field",
            "missing-reasoning",
            "medium",
            "medium",
            "catalog-unavailable",
        ),
        "remap-unknown-vocabulary" => remap_turn(
            &mut d,
            "remap-unknown-vocabulary",
            "unknown-reasoning",
            "medium",
            "medium",
            "catalog-unavailable",
        ),
        "remap-unknown" => remap_turn(
            &mut d,
            "remap-unknown",
            "not-in-catalog",
            "medium",
            "medium",
            "catalog-unavailable",
        ),
        "remap-default" => remap_turn(
            &mut d,
            "remap-default",
            "mistral-large-4-0",
            "medium",
            "medium",
            "catalog-supported",
        ),
        "remap-recommended" => remap_turn(
            &mut d,
            "remap-recommended",
            "mistral-large-4-0",
            "medium",
            "medium",
            "catalog-supported",
        ),
        "remap-empty" => remap_empty(&mut d),
        "b1" => b1(&mut d),
        "b2" => b2(&mut d),
        "b3" => b3(&mut d),
        "b4" => b4(&mut d),
        "b5" => b5(&mut d),
        "b6" => b6(&mut d),
        "b7" => b7(&mut d),
        "b8" => b8(&mut d),
        "b9" => b9(&mut d),
        "b10" => b10(&mut d),
        "b11" => b11(&mut d),
        "b12" => stall_and_signal(&mut d, false),
        "b23" => stall_and_signal(&mut d, true),
        "b27" => tree_and_signal(&mut d),
        "b13" | "b25" | "b26" | "b26-blind" | "b24" => {
            if scenario == "b24" || scenario == "b26-blind" {
                let sid = open_session(&mut d);
                d.send(&line_prompt(&sid, true, "hello world"));
                let chunk = d.next_line("the streamed chunk");
                check(
                    chunk.contains("agent_message_chunk"),
                    "the turn must not be refused",
                );
                let r3 = d.next_result("the prompt result");
                check(r3.contains("\"id\":3"), "the turn must complete");
                end_turn(&mut d);
                println!("PASS {}", scenario);
            } else {
                let expect = std::env::var("HUB_EXPECT").unwrap_or_else(|_| ".vibe/".to_string());
                b13(&mut d, &expect);
            }
        }
        "b15" => b15(&mut d),
        "b16" => b16(&mut d),
        "b17" => b17(&mut d),
        "b18" => b18(&mut d),
        "b19" => b19(&mut d),
        "b20" => b20(&mut d),
        "b21" => b21(&mut d),
        _ => fail(&format!("unknown scenario {}", scenario)),
    }
}
