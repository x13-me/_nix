
use std::ffi::{c_char, c_void, CStr, CString};
use std::sync::atomic::{AtomicI32, Ordering};
use std::sync::{Mutex, Once, OnceLock};

const EINVAL: i32 = 22;
const EIO: i32 = 5;
const ECHILD: i32 = 10;
const EINTR: i32 = 4;

const SIGHUP_V: i32 = 1;
const SIGINT_V: i32 = 2;
const SIGKILL_V: i32 = 9;
const SIGTERM_V: i32 = 15;
const SIGPIPE_V: i32 = 13;
const SIG_IGN: usize = 1;
const O_CLOEXEC: i32 = 0x80000;
const POLLIN: i16 = 0x001;
const POLLHUP: i16 = 0x010;
const POLLERR: i16 = 0x008;
const F_OK: i32 = 0;
const X_OK: i32 = 1;
const PR_SET_PDEATHSIG: i64 = 1;
const PR_SET_CHILD_SUBREAPER: i64 = 36;
#[cfg(target_arch = "aarch64")]
const SYS_PRCTL: i64 = 167;
#[cfg(target_arch = "x86_64")]
const SYS_PRCTL: i64 = 157;
#[cfg(target_arch = "aarch64")]
const SYS_FCNTL: i64 = 25;
#[cfg(target_arch = "x86_64")]
const SYS_FCNTL: i64 = 72;
const F_DUPFD_CLOEXEC: i64 = 1030;
const SYS_PIDFD_OPEN: i64 = 434;

const LINE_CAP_MAX: usize = 32 * 1024 * 1024;
const GRACEFUL_MS: i32 = 2000;
const SWEEP_GRACE_MS: i32 = 300;
const WNOHANG: i32 = 1;

pub const ADAPTER_VERSION: &str = "0.1.5";

fn engine_version() -> &'static str {
    option_env!("GROK_ADAPTER_ENGINE_VERSION").unwrap_or("")
}

pub const K_BQ_INIT: u32 = 0;
pub const K_BQ_NEW: u32 = 1;
pub const K_BQ_LOAD: u32 = 2;
pub const K_BQ_MODEL: u32 = 3;
pub const K_BQ_PROMPT: u32 = 4;
pub const K_BQ_OTHER: u32 = 5;
pub const K_B_RES: u32 = 6;
pub const K_B_ERR: u32 = 7;
pub const K_V_NOTE: u32 = 8;
pub const K_V_QPERM: u32 = 9;
pub const K_V_QOTHER: u32 = 10;
pub const K_VR_INIT: u32 = 11;
pub const K_VR_SESSION: u32 = 12;
pub const K_VR_MODEL: u32 = 13;
pub const K_VR_PROMPT: u32 = 14;
pub const K_VR_OTHER: u32 = 15;
pub const K_VE_INIT: u32 = 16;
pub const K_VE_SESSION: u32 = 17;
pub const K_VE_MODEL: u32 = 18;
pub const K_VE_PROMPT: u32 = 19;
pub const K_VI_THINK: u32 = 20;
pub const K_VI_MODE: u32 = 21;
pub const K_VI_RECOVER: u32 = 22;
pub const K_VX_THINK: u32 = 23;
pub const K_VX_MODE: u32 = 24;
pub const K_VX_RECOVER: u32 = 25;
pub const K_VX_OTHER: u32 = 26;
pub const K_CHILD_EXIT: u32 = 27;
pub const K_CHILD_SIGN: u32 = 28;
pub const K_SIG_TERM: u32 = 29;
pub const K_SIG_INT: u32 = 30;
pub const K_SIG_HUP: u32 = 31;
pub const K_STDIN_EOF: u32 = 32;

#[repr(C)]
struct PollFd {
    fd: i32,
    events: i16,
    revents: i16,
}

extern "C" {
    fn fork() -> i32;
    fn getpid() -> i32;
    fn getppid() -> i32;
    fn atexit(handler: extern "C" fn()) -> i32;
    fn execv(path: *const c_char, argv: *const *const c_char) -> i32;
    fn _exit(code: i32) -> !;
    fn dup2(old: i32, new: i32) -> i32;
    fn close(fd: i32) -> i32;
    fn pipe2(fds: *mut i32, flags: i32) -> i32;
    fn poll(fds: *mut PollFd, nfds: u64, timeout: i32) -> i32;
    fn read(fd: i32, buf: *mut c_void, count: usize) -> isize;
    fn write(fd: i32, buf: *const c_void, count: usize) -> isize;
    fn kill(pid: i32, sig: i32) -> i32;
    fn waitpid(pid: i32, status: *mut i32, options: i32) -> i32;
    fn signal(sig: i32, handler: usize) -> usize;
    fn syscall(num: i64, a: i64, b: i64, c: i64, d: i64) -> i64;
    fn access(path: *const c_char, mode: i32) -> i32;
    fn getcwd(buf: *mut c_char, size: usize) -> *mut c_char;
    fn getenv(name: *const c_char) -> *mut c_char;
    fn realpath(path: *const c_char, resolved: *mut c_char) -> *mut c_char;
    fn __errno_location() -> *mut i32;
}

fn errno() -> i32 {
    unsafe { *__errno_location() }
}

fn sys_read(fd: i32, buf: *mut u8, count: usize) -> isize {
    unsafe { read(fd, buf as *mut c_void, count) }
}

fn sys_write(fd: i32, buf: *const u8, count: usize) -> isize {
    unsafe { write(fd, buf as *const c_void, count) }
}

fn env_str(name: &str) -> Option<String> {
    let cname = CString::new(name).ok()?;
    let v = unsafe { getenv(cname.as_ptr()) };
    if v.is_null() {
        return None;
    }
    Some(unsafe { CStr::from_ptr(v) }.to_string_lossy().into_owned())
}

fn note(text: &str) {
    let mut line = text.to_string();
    line.push('\n');
    let _ = sys_write(2, line.as_ptr(), line.len());
}

#[derive(Clone, Debug)]
enum J {
    Null,
    Bool(bool),
    Num(String),
    Str(String),
    Arr(Vec<J>),
    Obj(Vec<(String, J)>),
}

impl J {
    fn get(&self, key: &str) -> Option<&J> {
        if let J::Obj(pairs) = self {
            pairs.iter().find(|(k, _)| k == key).map(|(_, v)| v)
        } else {
            None
        }
    }
    fn has(&self, key: &str) -> bool {
        self.get(key).is_some()
    }
    fn as_str(&self) -> Option<&str> {
        if let J::Str(s) = self {
            Some(s)
        } else {
            None
        }
    }
}

struct JP<'a> {
    b: &'a [u8],
    i: usize,
    depth: u32,
}

impl<'a> JP<'a> {
    fn ws(&mut self) {
        while self.i < self.b.len() && (self.b[self.i] as char).is_ascii_whitespace() {
            self.i += 1;
        }
    }
    fn value(&mut self) -> Result<J, String> {
        self.depth += 1;
        if self.depth > 256 {
            return Err("too deep".to_string());
        }
        self.ws();
        let r = if self.i >= self.b.len() {
            Err("cut".to_string())
        } else {
            match self.b[self.i] {
                b'{' => self.object(),
                b'[' => self.array(),
                b'"' => self.string().map(J::Str),
                b't' => self.lit("true", J::Bool(true)),
                b'f' => self.lit("false", J::Bool(false)),
                b'n' => self.lit("null", J::Null),
                _ => self.number(),
            }
        };
        self.depth -= 1;
        r
    }
    fn lit(&mut self, word: &str, v: J) -> Result<J, String> {
        if self.b[self.i..].starts_with(word.as_bytes()) {
            self.i += word.len();
            Ok(v)
        } else {
            Err("bad literal".to_string())
        }
    }
    fn number(&mut self) -> Result<J, String> {
        let s = self.i;
        while self.i < self.b.len() {
            let c = self.b[self.i];
            if c.is_ascii_digit() || matches!(c, b'-' | b'+' | b'.' | b'e' | b'E') {
                self.i += 1;
            } else {
                break;
            }
        }
        if self.i == s {
            return Err("bad number".to_string());
        }
        Ok(J::Num(
            String::from_utf8_lossy(&self.b[s..self.i]).into_owned(),
        ))
    }
    fn string(&mut self) -> Result<String, String> {
        if self.b.get(self.i) != Some(&b'"') {
            return Err("bad string".to_string());
        }
        self.i += 1;
        let mut out = String::new();
        loop {
            if self.i >= self.b.len() {
                return Err("unterminated".to_string());
            }
            let c = self.b[self.i];
            self.i += 1;
            match c {
                b'"' => return Ok(out),
                b'\\' => {
                    if self.i >= self.b.len() {
                        return Err("unterminated".to_string());
                    }
                    let e = self.b[self.i];
                    self.i += 1;
                    match e {
                        b'"' => out.push('"'),
                        b'\\' => out.push('\\'),
                        b'/' => out.push('/'),
                        b'b' => out.push('\u{8}'),
                        b'f' => out.push('\u{c}'),
                        b'n' => out.push('\n'),
                        b'r' => out.push('\r'),
                        b't' => out.push('\t'),
                        b'u' => {
                            if self.i + 4 > self.b.len() {
                                return Err("bad \\u".to_string());
                            }
                            let hex = std::str::from_utf8(&self.b[self.i..self.i + 4])
                                .map_err(|_| "bad \\u".to_string())?;
                            let mut cp =
                                u32::from_str_radix(hex, 16).map_err(|_| "bad \\u".to_string())?;
                            self.i += 4;
                            if (0xD800..0xDC00).contains(&cp)
                                && self.b.get(self.i) == Some(&b'\\')
                                && self.b.get(self.i + 1) == Some(&b'u')
                                && self.i + 6 <= self.b.len()
                            {
                                if let Ok(lo) = u32::from_str_radix(
                                    std::str::from_utf8(&self.b[self.i + 2..self.i + 6])
                                        .unwrap_or(""),
                                    16,
                                ) {
                                    if (0xDC00..0xE000).contains(&lo) {
                                        cp = 0x10000 + ((cp - 0xD800) << 10) + (lo - 0xDC00);
                                        self.i += 6;
                                    }
                                }
                            }
                            out.push(char::from_u32(cp).unwrap_or('\u{FFFD}'));
                        }
                        _ => return Err("bad escape".to_string()),
                    }
                }
                _ => {
                    let start = self.i - 1;
                    let mut end = self.i;
                    while end < self.b.len() && self.b[end] != b'"' && self.b[end] != b'\\' {
                        end += 1;
                    }
                    out.push_str(&String::from_utf8_lossy(&self.b[start..end]));
                    self.i = end;
                }
            }
        }
    }
    fn array(&mut self) -> Result<J, String> {
        self.i += 1;
        let mut out = Vec::new();
        self.ws();
        if self.b.get(self.i) == Some(&b']') {
            self.i += 1;
            return Ok(J::Arr(out));
        }
        loop {
            out.push(self.value()?);
            self.ws();
            match self.b.get(self.i) {
                Some(b',') => self.i += 1,
                Some(b']') => {
                    self.i += 1;
                    return Ok(J::Arr(out));
                }
                _ => return Err("bad array".to_string()),
            }
        }
    }
    fn object(&mut self) -> Result<J, String> {
        self.i += 1;
        let mut out: Vec<(String, J)> = Vec::new();
        self.ws();
        if self.b.get(self.i) == Some(&b'}') {
            self.i += 1;
            return Ok(J::Obj(out));
        }
        loop {
            self.ws();
            let key = self.string()?;
            self.ws();
            if self.b.get(self.i) != Some(&b':') {
                return Err("bad object".to_string());
            }
            self.i += 1;
            let val = self.value()?;
            out.push((key, val));
            self.ws();
            match self.b.get(self.i) {
                Some(b',') => self.i += 1,
                Some(b'}') => {
                    self.i += 1;
                    return Ok(J::Obj(out));
                }
                _ => return Err("bad object".to_string()),
            }
        }
    }
}

fn j_parse(text: &str) -> Result<J, String> {
    let mut p = JP {
        b: text.as_bytes(),
        i: 0,
        depth: 0,
    };
    let v = p.value()?;
    p.ws();
    if p.i != p.b.len() {
        return Err("trailing".to_string());
    }
    Ok(v)
}

fn j_escape(s: &str, out: &mut String) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            c if (c as u32) < 0x20 => {
                out.push_str(&format!("\\u{:04x}", c as u32));
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

fn j_write(j: &J, out: &mut String) {
    match j {
        J::Null => out.push_str("null"),
        J::Bool(true) => out.push_str("true"),
        J::Bool(false) => out.push_str("false"),
        J::Num(n) => out.push_str(n),
        J::Str(s) => j_escape(s, out),
        J::Arr(items) => {
            out.push('[');
            for (i, it) in items.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                j_write(it, out);
            }
            out.push(']');
        }
        J::Obj(pairs) => {
            out.push('{');
            for (i, (k, v)) in pairs.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                j_escape(k, out);
                out.push(':');
                j_write(v, out);
            }
            out.push('}');
        }
    }
}

fn j_to_string(j: &J) -> String {
    let mut s = String::new();
    j_write(j, &mut s);
    s
}

fn j_id_lexeme(j: &J) -> Option<String> {
    let id = j.get("id")?;
    match id {
        J::Num(n) => Some(n.clone()),
        J::Str(_) => {
            let mut s = String::new();
            j_write(id, &mut s);
            Some(s)
        }
        _ => None,
    }
}

fn j_id_digits(j: &J) -> Option<String> {
    match j.get("id")? {
        J::Num(n) => Some(n.clone()),
        J::Str(s) if !s.is_empty() && s.chars().all(|c| c.is_ascii_digit()) => Some(s.clone()),
        _ => None,
    }
}

fn j_find_str<'a>(j: &'a J, key: &str) -> Option<&'a str> {
    match j {
        J::Obj(pairs) => {
            for (k, v) in pairs {
                if k == key {
                    if let Some(s) = v.as_str() {
                        return Some(s);
                    }
                }
            }
            for (_, v) in pairs {
                if let Some(s) = j_find_str(v, key) {
                    return Some(s);
                }
            }
            None
        }
        J::Arr(items) => {
            for it in items {
                if let Some(s) = j_find_str(it, key) {
                    return Some(s);
                }
            }
            None
        }
        _ => None,
    }
}

fn take_cstr(ptr: *const u8, len: u64) -> String {
    if ptr.is_null() {
        return String::new();
    }
    String::from_utf8_lossy(unsafe { std::slice::from_raw_parts(ptr, len as usize) }).into_owned()
}

fn put_str(text: &str, buf: *mut u8, cap: u64) -> i32 {
    if buf.is_null() || cap == 0 {
        return -EINVAL;
    }
    let n = text.len().min(cap as usize);
    unsafe { std::ptr::copy_nonoverlapping(text.as_ptr(), buf, n) };
    n as i32
}

static ARGS: Mutex<Vec<String>> = Mutex::new(Vec::new());

#[no_mangle]
pub extern "C" fn adapter_push_arg(ptr: *const u8, len: u64) -> i32 {
    ARGS.lock().unwrap().push(take_cstr(ptr, len));
    0
}

fn args_tail() -> Vec<String> {
    ARGS.lock().unwrap().iter().skip(1).cloned().collect()
}

#[no_mangle]
pub extern "C" fn adapter_first_arg(buf: *mut u8, cap: u64) -> i32 {
    put_str(&args_tail().first().cloned().unwrap_or_default(), buf, cap)
}

#[no_mangle]
pub extern "C" fn adapter_is_billing() -> i32 {
    let a = args_tail();
    (a.len() == 2 && a[0] == "agent" && a[1] == "stdio") as i32
}

#[no_mangle]
pub extern "C" fn adapter_is_turn() -> i32 {
    let a = args_tail();
    (a.last().map(|s| s == "stdio").unwrap_or(false)) as i32
}

fn mode_of_args() -> String {
    let a = args_tail();
    for (i, s) in a.iter().enumerate() {
        if s == "--always-approve" {
            return "auto-approve".to_string();
        }
        if s == "--permission-mode" {
            if let Some(v) = a.get(i + 1) {
                return match v.as_str() {
                    "default" => "ask".to_string(),
                    "acceptEdits" => "accept-edits".to_string(),
                    "auto" => "smart-approve".to_string(),
                    _ => "auto-approve".to_string(),
                };
            }
        }
    }
    note("adapter: no approval mode in argv; running as ask");
    "ask".to_string()
}

#[no_mangle]
pub extern "C" fn adapter_mode_value(buf: *mut u8, cap: u64) -> i32 {
    put_str(&mode_of_args(), buf, cap)
}

fn effort_of_args() -> String {
    let a = args_tail();
    for (i, s) in a.iter().enumerate() {
        if s == "--reasoning-effort" {
            if let Some(v) = a.get(i + 1) {
                if matches!(v.as_str(), "low" | "medium" | "high") {
                    return v.clone();
                }
            }
        }
    }
    String::new()
}

#[no_mangle]
pub extern "C" fn adapter_effort_value(buf: *mut u8, cap: u64) -> i32 {
    put_str(&effort_of_args(), buf, cap)
}

fn model_of_args() -> Option<String> {
    let a = args_tail();
    for (i, s) in a.iter().enumerate() {
        if s == "-m" || s == "--model" {
            return Some(a.get(i + 1).cloned().unwrap_or_default());
        }
    }
    None
}

#[no_mangle]
pub extern "C" fn adapter_recovery_on() -> i32 {
    matches!(
        env_str("GROK_ADAPTER_SESSION_RECOVERY").as_deref(),
        Some("1") | Some("true") | Some("yes")
    ) as i32
}

static SIGPIPE_R: AtomicI32 = AtomicI32::new(-1);
static SIGPIPE_W: AtomicI32 = AtomicI32::new(-1);
static SIGW_R: AtomicI32 = AtomicI32::new(-1);
static SIGW_W: AtomicI32 = AtomicI32::new(-1);
static SETUP: Once = Once::new();

extern "C" fn on_signal(sig: i32) {
    let byte: u8 = sig as u8;
    let w = SIGPIPE_W.load(Ordering::Relaxed);
    if w >= 0 {
        sys_write(w, &byte as *const u8, 1);
    }
    let ww = SIGW_W.load(Ordering::Relaxed);
    if ww >= 0 {
        sys_write(ww, &byte as *const u8, 1);
    }
}

#[no_mangle]
pub static ADAPTER_MAGIC_BYTES: [u8; 22] = *b"backplane-grok-adapter";
const LEGACY_MAGIC: &[u8] = b"(grok adapter ";
const CONFLICT_SCAN_CAP: u64 = 512 * 1024 * 1024;

fn contains_bytes(haystack: &[u8], needle: &[u8]) -> bool {
    needle.len() > 0
        && haystack.len() >= needle.len()
        && haystack.windows(needle.len()).any(|w| w == needle)
}

fn conflict_candidates() -> Vec<String> {
    let path = env_str("PATH").unwrap_or_default();
    let own = std::fs::read_link("/proc/self/exe")
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_default();
    let mut bad = Vec::new();
    for dir in path.split(':') {
        if dir.is_empty() {
            continue;
        }
        let candidate = format!("{}/grok", dir.trim_end_matches('/'));
        let meta = match std::fs::metadata(&candidate) {
            Ok(m) if m.is_file() => m,
            _ => continue,
        };
        let c = match CString::new(candidate.clone()) {
            Ok(c) => c,
            Err(_) => continue,
        };
        if unsafe { access(c.as_ptr(), X_OK) } != 0 {
            continue;
        }
        if meta.len() > CONFLICT_SCAN_CAP {
            bad.push(candidate);
            continue;
        }
        let bytes = match std::fs::read(&candidate) {
            Ok(b) => b,
            Err(_) => {
                bad.push(candidate);
                continue;
            }
        };
        if contains_bytes(&bytes, &ADAPTER_MAGIC_BYTES) || contains_bytes(&bytes, LEGACY_MAGIC) {
            continue;
        }
        if !own.is_empty() && contains_bytes(&bytes, own.as_bytes()) {
            continue;
        }
        bad.push(candidate);
    }
    bad
}

fn refuse_real_grok_conflict() {
    let bad = conflict_candidates();
    if bad.is_empty() {
        return;
    }
    note(&format!(
        "grok: refusing to run: a different 'grok' was found on PATH at {}. This program is the Backplane Mistral Vibe adapter, not the real Grok CLI, and the two conflict; remove the other grok from PATH or uninstall one of them.",
        bad.join(", ")
    ));
    unsafe { _exit(3) };
}

#[no_mangle]
pub extern "C" fn adapter_start() -> i32 {
    refuse_real_grok_conflict();
    SETUP.call_once(|| {
        virtualize_stdio();
        unsafe {
            syscall(SYS_PRCTL, PR_SET_CHILD_SUBREAPER, 1, 0, 0);
        }
        unsafe {
            atexit(sweep_at_exit);
        }
        let mut fds = [0i32; 2];
        if unsafe { pipe2(fds.as_mut_ptr(), O_CLOEXEC) } == 0 {
            SIGPIPE_R.store(fds[0], Ordering::Relaxed);
            SIGPIPE_W.store(fds[1], Ordering::Relaxed);
            unsafe {
                signal(SIGTERM_V, on_signal as extern "C" fn(i32) as usize);
                signal(SIGINT_V, on_signal as extern "C" fn(i32) as usize);
                signal(SIGHUP_V, on_signal as extern "C" fn(i32) as usize);
                signal(SIGPIPE_V, SIG_IGN);
            }
        }
        let mut wfds = [0i32; 2];
        if unsafe { pipe2(wfds.as_mut_ptr(), O_CLOEXEC) } == 0 {
            SIGW_R.store(wfds[0], Ordering::Relaxed);
            SIGW_W.store(wfds[1], Ordering::Relaxed);
            watcher_thread(wfds[0]);
        }
    });
    0
}

fn sigpipe_r() -> i32 {
    SIGPIPE_R.load(Ordering::Relaxed)
}

fn forward_thread(pipe_r: i32, real_w: i32) {
    std::thread::spawn(move || {
        let mut buf = [0u8; 8192];
        let mut live = true;
        loop {
            let n = sys_read(pipe_r, buf.as_mut_ptr(), buf.len());
            if n <= 0 {
                break;
            }
            if !live {
                continue;
            }
            let mut off = 0usize;
            while off < n as usize {
                let w = sys_write(real_w, buf[off..n as usize].as_ptr(), n as usize - off);
                if w < 0 && errno() == EINTR {
                    continue;
                }
                if w <= 0 {
                    live = false;
                    break;
                }
                off += w as usize;
            }
        }
        unsafe { close(pipe_r) };
    });
}

fn virtualize_stdio() {
    for fd in [1, 2] {
        let real = unsafe { syscall(SYS_FCNTL, fd as i64, F_DUPFD_CLOEXEC, 0, 0) } as i32;
        if real < 0 {
            continue;
        }
        let mut p = [0i32; 2];
        if unsafe { pipe2(p.as_mut_ptr(), O_CLOEXEC) } != 0 {
            unsafe { close(real) };
            continue;
        }
        if unsafe { dup2(p[1], fd) } < 0 {
            unsafe {
                close(p[0]);
                close(p[1]);
                close(real);
            }
            continue;
        }
        unsafe { close(p[1]) };
        forward_thread(p[0], real);
    }
}

fn watcher_thread(sig_r: i32) {
    std::thread::spawn(move || {
        let mut buf = [0u8; 64];
        loop {
            let n = sys_read(sig_r, buf.as_mut_ptr(), buf.len());
            if n <= 0 {
                break;
            }
            let skip = CHILD.lock().unwrap().as_ref().map(|c| c.pid).unwrap_or(-1);
            sweep_descendants(skip, SWEEP_GRACE_MS);
        }
        unsafe { close(sig_r) };
    });
}

struct Child {
    pid: i32,
    stdin_w: i32,
    stdout_r: i32,
    pidfd: i32,
}

static CHILD: Mutex<Option<Child>> = Mutex::new(None);

fn resolve_vibe_acp() -> Result<CString, String> {
    let path = env_str("PATH").unwrap_or_else(|| "/usr/bin:/bin".to_string());
    for dir in path.split(':') {
        let dir = if dir.is_empty() { "." } else { dir };
        let full = format!("{}/vibe-acp", dir);
        if let Ok(c) = CString::new(full) {
            if unsafe { access(c.as_ptr(), X_OK) } == 0 {
                return Ok(c);
            }
        }
    }
    Err("vibe-acp not found on PATH".to_string())
}

fn tee_thread(stderr_r: i32) {
    std::thread::spawn(move || {
        let mut buf = [0u8; 4096];
        loop {
            let n = sys_read(stderr_r, buf.as_mut_ptr(), buf.len());
            if n <= 0 {
                break;
            }
            let mut off = 0usize;
            while off < n as usize {
                let w = sys_write(2, buf[off..n as usize].as_ptr(), n as usize - off);
                if w <= 0 {
                    break;
                }
                off += w as usize;
            }
        }
        unsafe { close(stderr_r) };
    });
}

#[no_mangle]
pub extern "C" fn adapter_spawn_child(reason: *mut u8, cap: u64) -> i32 {
    let fail = |msg: String| -> i32 {
        let n = put_str(&msg, reason, cap);
        if n > 0 {
            -n
        } else {
            -1
        }
    };
    let path = match resolve_vibe_acp() {
        Ok(p) => p,
        Err(m) => return fail(m),
    };
    let mut stdin_pipe = [-1i32; 2];
    let mut stdout_pipe = [-1i32; 2];
    let mut stderr_pipe = [-1i32; 2];
    if unsafe { pipe2(stdin_pipe.as_mut_ptr(), O_CLOEXEC) } != 0 {
        return fail(format!("pipe: {}", errno()));
    }
    if unsafe { pipe2(stdout_pipe.as_mut_ptr(), O_CLOEXEC) } != 0 {
        return fail(format!("pipe: {}", errno()));
    }
    if unsafe { pipe2(stderr_pipe.as_mut_ptr(), O_CLOEXEC) } != 0 {
        return fail(format!("pipe: {}", errno()));
    }
    let parent_pid = std::process::id() as i32;
    let argv0 = path.clone();
    let argv = [argv0.as_ptr(), std::ptr::null()];
    let pid = unsafe { fork() };
    if pid < 0 {
        return fail(format!("fork: {}", errno()));
    }
    if pid == 0 {
        unsafe {
            if syscall(SYS_PRCTL, PR_SET_PDEATHSIG, SIGKILL_V as i64, 0, 0) != 0 {
                let msg = b"adapter: prctl(PR_SET_PDEATHSIG) failed\n";
                sys_write(2, msg.as_ptr(), msg.len());
                _exit(127)
            }
            if getppid() != parent_pid {
                _exit(127)
            }
            dup2(stdin_pipe[0], 0);
            dup2(stdout_pipe[1], 1);
            dup2(stderr_pipe[1], 2);
            close(stdin_pipe[0]);
            close(stdin_pipe[1]);
            close(stdout_pipe[0]);
            close(stdout_pipe[1]);
            close(stderr_pipe[0]);
            close(stderr_pipe[1]);
            execv(path.as_ptr(), argv.as_ptr());
            _exit(127)
        }
    }
    unsafe {
        close(stdin_pipe[0]);
        close(stdout_pipe[1]);
        close(stderr_pipe[1]);
    }
    let pidfd = unsafe { syscall(SYS_PIDFD_OPEN, pid as i64, 0, 0, 0) } as i32;
    tee_thread(stderr_pipe[0]);
    *CHILD.lock().unwrap() = Some(Child {
        pid,
        stdin_w: stdin_pipe[1],
        stdout_r: stdout_pipe[0],
        pidfd,
    });
    note(&format!("adapter: vibe-acp spawned, pid {}", pid));
    0
}

fn proc_table() -> std::collections::HashMap<i32, i32> {
    let mut table = std::collections::HashMap::new();
    if let Ok(entries) = std::fs::read_dir("/proc") {
        for entry in entries.flatten() {
            let name = entry.file_name();
            let Some(name) = name.to_str() else { continue };
            let Ok(pid) = name.parse::<i32>() else {
                continue;
            };
            let Ok(stat) = std::fs::read_to_string(entry.path().join("stat")) else {
                continue;
            };
            let Some(at) = stat.rfind(')') else { continue };
            let rest: Vec<&str> = stat[at + 1..].split_whitespace().collect();
            if rest.len() < 2 {
                continue;
            }
            let Ok(ppid) = rest[1].parse::<i32>() else {
                continue;
            };
            table.insert(pid, ppid);
        }
    }
    table
}

fn descendants_of(root: i32, table: &std::collections::HashMap<i32, i32>) -> Vec<i32> {
    let mut out = Vec::new();
    let mut frontier = vec![root];
    while let Some(parent) = frontier.pop() {
        for (pid, ppid) in table.iter() {
            if *ppid == parent && *pid != root {
                out.push(*pid);
                frontier.push(*pid);
            }
        }
    }
    out
}

static SWEEP_LOCK: Mutex<()> = Mutex::new(());

fn sweep_descendants(skip: i32, grace_ms: i32) -> usize {
    let _guard = SWEEP_LOCK.lock().unwrap();
    let me = unsafe { getpid() };
    let targets: Vec<i32> = descendants_of(me, &proc_table())
        .into_iter()
        .filter(|pid| *pid != skip)
        .collect();
    for pid in &targets {
        unsafe { kill(*pid, SIGTERM_V) };
    }
    if targets.is_empty() {
        return 0;
    }
    let deadline =
        std::time::Instant::now() + std::time::Duration::from_millis(grace_ms.max(0) as u64);
    loop {
        let left = descendants_of(me, &proc_table())
            .into_iter()
            .any(|pid| pid != skip);
        if !left || std::time::Instant::now() >= deadline {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    let mut doomed = targets.clone();
    for pid in descendants_of(me, &proc_table()) {
        if pid == skip {
            continue;
        }
        unsafe { kill(pid, SIGKILL_V) };
        doomed.push(pid);
    }
    for pid in &doomed {
        let mut status = 0i32;
        unsafe { waitpid(*pid, &mut status, WNOHANG) };
    }
    doomed.len()
}

extern "C" fn sweep_at_exit() {
    sweep_descendants(-1, SWEEP_GRACE_MS);
}

#[no_mangle]
pub extern "C" fn adapter_teardown(sig: u32, report: *mut u8, cap: u64) -> i32 {
    let taken = CHILD.lock().unwrap().take();
    let Some(c) = taken else {
        return put_str("teardown: no child", report, cap);
    };
    sweep_descendants(c.pid, SWEEP_GRACE_MS);
    let first = if sig == 0 { SIGTERM_V } else { sig as i32 };
    let kill_rc = unsafe { kill(c.pid, first) };
    if c.pidfd >= 0 {
        let mut fds = [PollFd {
            fd: c.pidfd,
            events: POLLIN,
            revents: 0,
        }];
        loop {
            let n = unsafe { poll(fds.as_mut_ptr(), 1, GRACEFUL_MS) };
            if n < 0 && errno() == EINTR {
                continue;
            }
            break;
        }
    }
    unsafe { kill(c.pid, SIGKILL_V) };
    let mut reaped = false;
    let mut status = 0i32;
    loop {
        let w = unsafe { waitpid(c.pid, &mut status, 0) };
        if w < 0 && errno() == EINTR {
            continue;
        }
        if w == c.pid {
            reaped = true;
        }
        break;
    }
    unsafe {
        close(c.stdin_w);
        close(c.stdout_r);
        if c.pidfd >= 0 {
            close(c.pidfd);
        }
    }
    sweep_descendants(c.pid, 0);
    let wait = if reaped {
        if status & 0x7f == 0 {
            format!("exit({})", (status >> 8) & 0xff)
        } else {
            format!("signal({})", status & 0x7f)
        }
    } else {
        "unreaped".to_string()
    };
    put_str(
        &format!(
            "teardown: sig={} kill_rc={} child_pid={} wait={}",
            first, kill_rc, c.pid, wait
        ),
        report,
        cap,
    )
}

#[no_mangle]
pub extern "C" fn adapter_vibe_send(ptr: *const u8, len: u64) -> i32 {
    let fd = {
        let child = CHILD.lock().unwrap();
        match child.as_ref() {
            Some(c) => c.stdin_w,
            None => return -ECHILD,
        }
    };
    let mut msg = Vec::with_capacity(len as usize + 1);
    msg.extend_from_slice(unsafe { std::slice::from_raw_parts(ptr, len as usize) });
    msg.push(b'\n');
    let mut off = 0usize;
    while off < msg.len() {
        let n = sys_write(fd, msg[off..].as_ptr(), msg.len() - off);
        if n < 0 {
            if errno() == EINTR {
                continue;
            }
            note(&format!("adapter: vibe write failed: {}", errno()));
            return -errno();
        }
        if n == 0 {
            return -EIO;
        }
        off += n as usize;
    }
    msg.len() as i32
}

struct Pump {
    b_buf: Vec<u8>,
    v_buf: Vec<u8>,
    sig_pending: Vec<u8>,
    stdin_eof: bool,
    child_out_eof: bool,
    usage: Option<[String; 3]>,
    ev_kind: u32,
    ev_raw: String,
}

static PUMP: Mutex<Pump> = Mutex::new(Pump {
    b_buf: Vec::new(),
    v_buf: Vec::new(),
    sig_pending: Vec::new(),
    stdin_eof: false,
    child_out_eof: false,
    usage: None,
    ev_kind: 0,
    ev_raw: String::new(),
});

fn take_line(buf: &mut Vec<u8>) -> Option<String> {
    let pos = buf.iter().position(|&b| b == b'\n')?;
    let mut line: Vec<u8> = buf.drain(..=pos).collect();
    line.pop();
    if line.last() == Some(&b'\r') {
        line.pop();
    }
    Some(String::from_utf8_lossy(&line).into_owned())
}

fn cap_check(buf: &mut Vec<u8>) {
    if buf.len() > LINE_CAP_MAX {
        note("adapter: dropped an over-long line");
        if let Some(pos) = buf.iter().position(|&b| b == b'\n') {
            buf.drain(..=pos);
        } else {
            buf.clear();
        }
    }
}

fn usage_of(line: &str) -> Option<[String; 3]> {
    let j = j_parse(line).ok()?;
    let update = j.get("params").and_then(|p| p.get("update"))?;
    if update.get("sessionUpdate").and_then(J::as_str) != Some("usage_update") {
        return None;
    }
    let meta = update.get("_meta");
    let num = |k: &str| -> String {
        meta.and_then(|m| m.get(k))
            .and_then(|v| match v {
                J::Num(n) => Some(n.clone()),
                _ => None,
            })
            .unwrap_or_else(|| "0".to_string())
    };
    Some([
        num("promptTokens"),
        num("cachedTokens"),
        num("completionTokens"),
    ])
}

fn classify(
    side_is_backplane: bool,
    line: &str,
    captured_usage: Option<[String; 3]>,
) -> Option<(u32, String)> {
    let j = match j_parse(line) {
        Ok(j) => j,
        Err(_) => {
            note(&format!(
                "adapter: dropped a non-JSON line: {}",
                &line.chars().take(80).collect::<String>()
            ));
            return None;
        }
    };
    if !matches!(j, J::Obj(_)) {
        return None;
    }
    let is_request = j.has("method");
    let is_notification = is_request && !j.has("id");
    if is_request {
        let method = j.get("method").and_then(J::as_str).unwrap_or("");
        if side_is_backplane {
            if is_notification {
                return Some((K_BQ_OTHER, line.to_string()));
            }
            return Some((
                match method {
                    "initialize" => K_BQ_INIT,
                    "session/new" => K_BQ_NEW,
                    "session/load" => K_BQ_LOAD,
                    "session/set_model" => K_BQ_MODEL,
                    "session/prompt" => K_BQ_PROMPT,
                    _ => K_BQ_OTHER,
                },
                line.to_string(),
            ));
        }
        if is_notification {
            return Some((K_V_NOTE, line.to_string()));
        }
        return Some((
            if method == "session/request_permission" {
                K_V_QPERM
            } else {
                K_V_QOTHER
            },
            line.to_string(),
        ));
    }
    let id = j_id_digits(&j);
    let has_result = j.has("result");
    let has_error = j.has("error");
    if !has_result && !has_error {
        return None;
    }
    if side_is_backplane {
        return Some((if has_result { K_B_RES } else { K_B_ERR }, line.to_string()));
    }
    let Some(id) = id else {
        note("adapter: dropped a reply with no usable id");
        return None;
    };
    if id == "0" {
        note("adapter: dropped a reply with id 0");
        return None;
    }
    if has_result {
        let mut out = line.to_string();
        if id == "3" {
            out = merge_usage(&j, captured_usage, out);
        }
        return Some((
            match id.as_str() {
                "1" => K_VR_INIT,
                "2" => K_VR_SESSION,
                "3" => K_VR_PROMPT,
                "5" => K_VR_MODEL,
                "6" => K_VI_THINK,
                "7" => K_VI_MODE,
                "9" => K_VI_RECOVER,
                _ => K_VR_OTHER,
            },
            out,
        ));
    }
    Some((
        match id.as_str() {
            "1" => K_VE_INIT,
            "2" => K_VE_SESSION,
            "3" => K_VE_PROMPT,
            "5" => K_VE_MODEL,
            "6" => K_VX_THINK,
            "7" => K_VX_MODE,
            "9" => K_VX_RECOVER,
            _ => K_VX_OTHER,
        },
        line.to_string(),
    ))
}

fn merge_usage(j: &J, captured: Option<[String; 3]>, original: String) -> String {
    let result = match j.get("result") {
        Some(r) => r,
        None => return original,
    };
    if result.has("usage") {
        return original;
    }
    if let Some(meta) = result.get("_meta") {
        if meta.has("usage") {
            return original;
        }
    }
    let Some([prompt, cached, completion]) = captured else {
        return original;
    };
    let pairs = match result {
        J::Obj(pairs) => pairs.clone(),
        _ => return original,
    };
    let mut merged = pairs;
    merged.push((
        "usage".to_string(),
        J::Obj(vec![
            ("inputTokens".to_string(), J::Num(prompt)),
            ("cachedReadTokens".to_string(), J::Num(cached)),
            ("cachedWriteTokens".to_string(), J::Num("0".to_string())),
            ("outputTokens".to_string(), J::Num(completion)),
            ("thoughtTokens".to_string(), J::Num("0".to_string())),
        ]),
    ));
    let env = match j {
        J::Obj(pairs) => pairs.clone(),
        _ => return original,
    };
    let new_result = J::Obj(merged);
    let env: Vec<(String, J)> = env
        .into_iter()
        .map(|(k, v)| {
            if k == "result" {
                (k, new_result.clone())
            } else {
                (k, v)
            }
        })
        .collect();
    j_to_string(&J::Obj(env))
}

fn sig_kind(b: u8) -> u32 {
    match b as i32 {
        SIGTERM_V => K_SIG_TERM,
        SIGINT_V => K_SIG_INT,
        SIGHUP_V => K_SIG_HUP,
        _ => K_SIG_TERM,
    }
}

#[no_mangle]
pub extern "C" fn adapter_pump() -> u32 {
    let sp_r = sigpipe_r();
    loop {
        {
            let mut p = PUMP.lock().unwrap();
            if let Some(b) = p.sig_pending.first().cloned() {
                p.sig_pending.remove(0);
                p.ev_kind = sig_kind(b);
                p.ev_raw.clear();
                return p.ev_kind;
            }
            if let Some(line) = take_line(&mut p.b_buf) {
                if let Some((k, raw)) = classify(true, &line, None) {
                    p.ev_kind = k;
                    p.ev_raw = raw;
                    return p.ev_kind;
                }
                continue;
            }
            if let Some(line) = take_line(&mut p.v_buf) {
                let cap = p.usage.clone();
                if let Some((k, raw)) = classify(false, &line, cap) {
                    if k == K_V_NOTE {
                        if let Some(u) = usage_of(&line) {
                            p.usage = Some(u);
                        }
                    }
                    p.ev_kind = k;
                    p.ev_raw = raw;
                    return p.ev_kind;
                }
                continue;
            }
            if p.stdin_eof {
                p.ev_kind = K_STDIN_EOF;
                p.ev_raw.clear();
                return p.ev_kind;
            }
        }
        let (stdout_r, pidfd) = {
            let child = CHILD.lock().unwrap();
            match child.as_ref() {
                Some(c) => (c.stdout_r, c.pidfd),
                None => (-1, -1),
            }
        };
        let stdout_r = {
            let p = PUMP.lock().unwrap();
            if p.child_out_eof {
                -1
            } else {
                stdout_r
            }
        };
        let mut fds = [
            PollFd {
                fd: 0,
                events: POLLIN,
                revents: 0,
            },
            PollFd {
                fd: stdout_r,
                events: POLLIN,
                revents: 0,
            },
            PollFd {
                fd: sp_r,
                events: POLLIN,
                revents: 0,
            },
            PollFd {
                fd: pidfd,
                events: POLLIN,
                revents: 0,
            },
        ];
        let n = loop {
            let n = unsafe { poll(fds.as_mut_ptr(), 4, -1) };
            if n < 0 && errno() == EINTR {
                continue;
            }
            break n;
        };
        if n < 0 {
            note(&format!("adapter: poll failed: {}", errno()));
            continue;
        }
        if fds[2].revents != 0 {
            let mut b = [0u8; 16];
            let got = sys_read(sp_r, b.as_mut_ptr(), b.len());
            let mut p = PUMP.lock().unwrap();
            if got > 0 {
                for i in 0..got as usize {
                    p.sig_pending.push(b[i]);
                }
            } else {
                p.sig_pending.push(SIGTERM_V as u8);
            }
        }
        if !PUMP.lock().unwrap().sig_pending.is_empty() {
            continue;
        }
        if fds[0].revents & (POLLIN | POLLHUP | POLLERR) != 0 {
            let mut b = [0u8; 4096];
            let got = sys_read(0, b.as_mut_ptr(), b.len());
            if got == 0 {
                PUMP.lock().unwrap().stdin_eof = true;
            } else if got > 0 {
                let mut p = PUMP.lock().unwrap();
                p.b_buf.extend_from_slice(&b[..got as usize]);
                cap_check(&mut p.b_buf);
            } else if errno() != EINTR {
                PUMP.lock().unwrap().stdin_eof = true;
            }
        }
        if fds[1].revents & (POLLIN | POLLHUP | POLLERR) != 0 {
            let mut b = [0u8; 4096];
            let got = sys_read(stdout_r, b.as_mut_ptr(), b.len());
            if got > 0 {
                let mut p = PUMP.lock().unwrap();
                p.v_buf.extend_from_slice(&b[..got as usize]);
                cap_check(&mut p.v_buf);
            } else if got == 0 {
                PUMP.lock().unwrap().child_out_eof = true;
            } else if errno() != EINTR {
                note("adapter: child stdout read error");
            }
        }
        if fds[3].revents != 0 {
            let mut status = 0i32;
            let w = unsafe { waitpid(-1, &mut status, 1) };
            let pid = {
                let child = CHILD.lock().unwrap();
                child.as_ref().map(|c| c.pid).unwrap_or(0)
            };
            if w == pid && pid != 0 {
                CHILD.lock().unwrap().take();
                let mut p = PUMP.lock().unwrap();
                let code = status & 0x7f;
                p.ev_raw = if code == 0 {
                    format!("{}", (status >> 8) & 0xff)
                } else {
                    format!("{}", code)
                };
                p.ev_kind = if code == 0 {
                    K_CHILD_EXIT
                } else {
                    K_CHILD_SIGN
                };
                return p.ev_kind;
            }
        }
    }
}

#[no_mangle]
pub extern "C" fn adapter_event_raw(buf: *mut u8, cap: u64) -> i32 {
    let p = PUMP.lock().unwrap();
    if buf.is_null() || cap == 0 {
        return p.ev_raw.len() as i32;
    }
    put_str(&p.ev_raw, buf, cap)
}

#[no_mangle]
pub extern "C" fn adapter_version_line(buf: *mut u8, cap: u64) -> i32 {
    let e = engine_version();
    let line = if e.is_empty() {
        format!("backplane-grok-adapter {}\n", ADAPTER_VERSION)
    } else {
        format!("vibe-acp {} (grok adapter {})\n", e, ADAPTER_VERSION)
    };
    put_str(&line, buf, cap)
}

fn vibe_home() -> String {
    match env_str("VIBE_HOME") {
        Some(v) if !v.is_empty() => v,
        _ => {
            let home = env_str("HOME").unwrap_or_default();
            format!("{}/.vibe", home)
        }
    }
}

fn read_file(path: &str) -> Option<String> {
    std::fs::read_to_string(path).ok()
}

fn toml_kv(line: &str, key: &str) -> Option<String> {
    let t = line.trim();
    let rest = t.strip_prefix(key)?;
    if !rest.starts_with(['=', ' ', '\t']) {
        return None;
    }
    let v = rest.trim_start().strip_prefix('=')?.trim_start();
    let q = v.strip_prefix('"')?;
    Some(q.split('"').next().unwrap_or("").to_string())
}

fn toml_block_entries(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut block = false;
    let mut alias = String::new();
    let mut name = String::new();
    for l in text.lines() {
        if l.trim_start().starts_with('[') {
            if !alias.is_empty() || !name.is_empty() {
                out.push(if alias.is_empty() {
                    name.clone()
                } else {
                    alias.clone()
                });
            }
            alias.clear();
            name.clear();
            block = l.trim().starts_with("[[models]]");
            continue;
        }
        if block {
            if let Some(a) = toml_kv(l, "alias") {
                alias = a;
            }
            if let Some(n) = toml_kv(l, "name") {
                name = n;
            }
        }
    }
    if !alias.is_empty() || !name.is_empty() {
        out.push(if alias.is_empty() { name } else { alias });
    }
    out
}

fn toml_active_model(text: &str) -> String {
    for l in text.lines() {
        if l.trim_start().starts_with('[') {
            break;
        }
        if let Some(a) = toml_kv(l, "active_model") {
            if !a.is_empty() {
                return a;
            }
        }
    }
    String::new()
}

fn cache_model_available(m: &J) -> bool {
    match m.get("requires") {
        None => true,
        Some(J::Null) => true,
        _ => false,
    }
}

fn newest_cache_entry(text: &str) -> Option<J> {
    let j = j_parse(text).ok()?;
    let J::Obj(rows) = j else {
        return None;
    };
    let mut best: Option<(u64, &J)> = None;
    for (_, e) in rows.iter() {
        let ts = e
            .get("stored_at_timestamp")
            .and_then(|v| match v {
                J::Num(n) => n.parse::<u64>().ok(),
                _ => None,
            })
            .unwrap_or(0);
        let keep = match best {
            Some((bts, _)) => ts >= bts,
            None => true,
        };
        if keep {
            best = Some((ts, e));
        }
    }
    best.map(|(_, e)| e.clone())
}

fn cache_ids(text: &str) -> Vec<String> {
    let Some(e) = newest_cache_entry(text) else {
        return Vec::new();
    };
    let mut ids = Vec::new();
    if let Some(J::Arr(models)) = e.get("payload").and_then(|p| p.get("models")) {
        for m in models {
            if !cache_model_available(m) {
                continue;
            }
            if let Some(id) = m.get("id").and_then(J::as_str) {
                if !id.is_empty() {
                    ids.push(id.to_string());
                }
            }
        }
    }
    ids
}

struct CatalogModel {
    id: String,
    aliases: Vec<String>,
    reasoning: Option<Vec<String>>,
    recommended: bool,
}

fn reasoning_of(m: &J) -> Option<Vec<String>> {
    let items = match m.get("parameters").and_then(|p| p.get("reasoning")) {
        Some(J::Arr(items)) => items,
        _ => return None,
    };
    let mut out = Vec::new();
    for item in items {
        let level = item.as_str()?;
        if !matches!(level, "none" | "low" | "medium" | "high" | "max") {
            return None;
        }
        out.push(level.to_string());
    }
    Some(out)
}

fn aliases_of(m: &J) -> Vec<String> {
    let mut out = Vec::new();
    if let Some(alias) = m.get("alias").and_then(J::as_str) {
        if !alias.is_empty() {
            out.push(alias.to_string());
        }
    }
    if let Some(J::Arr(items)) = m.get("aliases") {
        for item in items {
            if let Some(alias) = item.as_str() {
                if !alias.is_empty() {
                    out.push(alias.to_string());
                }
            }
        }
    }
    out
}

fn load_catalog_models() -> Option<Vec<CatalogModel>> {
    let home = vibe_home();
    let cache = read_file(&format!("{}/model_catalog_cache.json", home))?;
    let entry = newest_cache_entry(&cache)?;
    let models = match entry.get("payload").and_then(|p| p.get("models")) {
        Some(J::Arr(models)) => models,
        _ => return None,
    };
    let mut out = Vec::new();
    for m in models {
        if !cache_model_available(m) {
            continue;
        }
        let Some(id) = m.get("id").and_then(J::as_str) else {
            continue;
        };
        if id.is_empty() {
            continue;
        }
        out.push(CatalogModel {
            id: id.to_string(),
            aliases: aliases_of(m),
            reasoning: reasoning_of(m),
            recommended: matches!(m.get("recommended"), Some(J::Bool(true))),
        });
    }
    Some(out)
}

static CATALOG_MODELS: OnceLock<Option<Vec<CatalogModel>>> = OnceLock::new();

fn catalog_models() -> Option<&'static [CatalogModel]> {
    CATALOG_MODELS.get_or_init(load_catalog_models).as_deref()
}

fn default_model() -> String {
    let home = vibe_home();
    let config = read_file(&format!("{}/config.toml", home)).unwrap_or_default();
    let active = toml_active_model(&config);
    if !active.is_empty() {
        return active;
    }
    catalog_models()
        .and_then(|models| models.iter().find(|m| m.recommended))
        .map(|m| m.id.clone())
        .unwrap_or_default()
}

fn resolved_model() -> String {
    match model_of_args() {
        Some(model) if model == "default" => default_model(),
        Some(model) if !model.is_empty() => model,
        Some(_) => String::new(),
        None => default_model(),
    }
}

#[no_mangle]
pub extern "C" fn adapter_model_value(buf: *mut u8, cap: u64) -> i32 {
    put_str(&resolved_model(), buf, cap)
}

fn effort_support_status(model: &str, effort: &str) -> &'static str {
    if model.is_empty() || effort.is_empty() {
        return "unknown";
    }
    let Some(models) = catalog_models() else {
        return "unknown";
    };
    let Some(found) = models
        .iter()
        .find(|m| m.id.as_str() == model || m.aliases.iter().any(|a| a.as_str() == model))
    else {
        return "unknown";
    };
    let Some(levels) = found.reasoning.as_ref() else {
        return "unknown";
    };
    if levels.iter().any(|level| level.as_str() == effort) {
        "yes"
    } else {
        "no"
    }
}

#[no_mangle]
pub extern "C" fn adapter_effort_support(
    model_ptr: *const u8,
    model_len: u64,
    effort_ptr: *const u8,
    effort_len: u64,
    buf: *mut u8,
    cap: u64,
) -> i32 {
    let model = take_cstr(model_ptr, model_len);
    let effort = take_cstr(effort_ptr, effort_len);
    put_str(effort_support_status(&model, &effort), buf, cap)
}

#[no_mangle]
pub extern "C" fn adapter_models_text(buf: *mut u8, cap: u64) -> i32 {
    let home = vibe_home();
    let config = read_file(&format!("{}/config.toml", home)).unwrap_or_default();
    let cache = read_file(&format!("{}/model_catalog_cache.json", home)).unwrap_or_default();
    let active = toml_active_model(&config);
    let configured = toml_block_entries(&config);
    let cached = cache_ids(&cache);
    let active_known = !active.is_empty()
        && (configured.iter().any(|id| id == &active) || cached.iter().any(|id| id == &active));
    let mut ids: Vec<String> = Vec::new();
    let push = |id: String, ids: &mut Vec<String>| {
        if !id.is_empty() && !ids.iter().any(|x| *x == id) {
            ids.push(id);
        }
    };
    push(active.clone(), &mut ids);
    for id in configured {
        push(id, &mut ids);
    }
    for id in cached {
        push(id, &mut ids);
    }
    let mut out = String::new();
    if !ids.is_empty() {
        if active_known && ids.iter().any(|x| *x == active) {
            out.push_str(&format!("* {} (default)\n", active));
            for id in &ids {
                if *id != active {
                    out.push_str(&format!("- {}\n", id));
                }
            }
        } else {
            for id in &ids {
                out.push_str(&format!("- {}\n", id));
            }
        }
    }
    put_str(&out, buf, cap)
}

#[no_mangle]
pub extern "C" fn adapter_billing_reply(
    line_ptr: *const u8,
    line_len: u64,
    buf: *mut u8,
    cap: u64,
) -> i32 {
    let line = take_cstr(line_ptr, line_len);
    let Ok(j) = j_parse(&line) else {
        return put_str("", buf, cap);
    };
    let method = j.get("method").and_then(J::as_str).unwrap_or("");
    if method != "initialize" && method != "_x.ai/billing" {
        return put_str("", buf, cap);
    }
    let Some(id) = j_id_lexeme(&j) else {
        return put_str("", buf, cap);
    };
    put_str(
        &format!("{{\"jsonrpc\":\"2.0\",\"id\":{},\"result\":{{}}}}\n", id),
        buf,
        cap,
    )
}

static STDIN_LEFT: Mutex<Vec<u8>> = Mutex::new(Vec::new());

#[no_mangle]
pub extern "C" fn adapter_read_stdin_line(buf: *mut u8, cap: u64) -> i32 {
    loop {
        {
            let mut left = STDIN_LEFT.lock().unwrap();
            if let Some(line) = take_line(&mut left) {
                return put_str(&line, buf, cap);
            }
        }
        let mut b = [0u8; 4096];
        let n = loop {
            let n = sys_read(0, b.as_mut_ptr(), b.len());
            if n < 0 && errno() == EINTR {
                continue;
            }
            break n;
        };
        if n <= 0 {
            return put_str("", buf, cap);
        }
        STDIN_LEFT
            .lock()
            .unwrap()
            .extend_from_slice(&b[..n as usize]);
    }
}

fn path_exists(path: &str) -> bool {
    match CString::new(path) {
        Ok(c) => unsafe { access(c.as_ptr(), F_OK) == 0 },
        Err(_) => false,
    }
}

fn dir_of(path: &str) -> String {
    match path.rfind('/') {
        Some(0) => "/".to_string(),
        Some(i) => path[..i].to_string(),
        None => String::new(),
    }
}

fn join(a: &str, b: &str) -> String {
    if a.is_empty() {
        return b.to_string();
    }
    if a.ends_with('/') {
        format!("{}{}", a, b)
    } else {
        format!("{}/{}", a, b)
    }
}

fn canon(path: &str) -> String {
    if let Ok(c) = CString::new(path) {
        let mut buf = vec![0u8; 4096];
        let r = unsafe { realpath(c.as_ptr(), buf.as_mut_ptr() as *mut c_char) };
        if !r.is_null() {
            return unsafe { CStr::from_ptr(r) }.to_string_lossy().into_owned();
        }
    }
    path.to_string()
}

#[no_mangle]
pub extern "C" fn adapter_guard(buf: *mut u8, cap: u64) -> i32 {
    let mut cwd = String::new();
    {
        let mut b = vec![0u8; 4096];
        let r = unsafe { getcwd(b.as_mut_ptr() as *mut c_char, b.len() - 1) };
        if !r.is_null() {
            cwd = unsafe { CStr::from_ptr(r) }.to_string_lossy().into_owned();
        }
    }
    if cwd.is_empty() {
        return put_str("", buf, cap);
    }
    let mut root = String::new();
    let mut cur = cwd.clone();
    loop {
        if path_exists(&join(&cur, ".git")) {
            root = cur.clone();
            break;
        }
        let parent = dir_of(&cur);
        if parent == cur || parent.is_empty() {
            break;
        }
        cur = parent;
    }
    let dirs: Vec<String> = if root.is_empty() {
        vec![cwd.clone()]
    } else {
        let mut chain: Vec<String> = Vec::new();
        let mut c = cwd.clone();
        chain.push(c.clone());
        while c != root {
            let parent = dir_of(&c);
            if parent == c || parent.is_empty() {
                break;
            }
            c = parent;
            chain.push(c.clone());
        }
        chain.reverse();
        chain
    };
    let home = env_str("HOME").unwrap_or_default();
    let home_canon = if home.is_empty() {
        String::new()
    } else {
        canon(&home)
    };
    for d in &dirs {
        let dc = canon(d);
        if !home.is_empty() && (*d == home || dc == home || *d == home_canon || dc == home_canon) {
            continue;
        }
        for file in [".vibe/config.toml", ".vibe/hooks.toml"] {
            let p = join(d, file);
            if path_exists(&p) {
                return put_str(&p, buf, cap);
            }
        }
    }
    put_str("", buf, cap)
}

#[no_mangle]
pub extern "C" fn adapter_reply_result_like(
    req_ptr: *const u8,
    req_len: u64,
    payload_ptr: *const u8,
    payload_len: u64,
    buf: *mut u8,
    cap: u64,
) -> i32 {
    let req = take_cstr(req_ptr, req_len);
    let payload = take_cstr(payload_ptr, payload_len);
    let Ok(j) = j_parse(&req) else {
        return put_str("", buf, cap);
    };
    let Some(id) = j_id_lexeme(&j) else {
        return put_str("", buf, cap);
    };
    put_str(
        &format!(
            "{{\"jsonrpc\":\"2.0\",\"id\":{},\"result\":{}}}",
            id, payload
        ),
        buf,
        cap,
    )
}

#[no_mangle]
pub extern "C" fn adapter_cfg_line(
    id: u32,
    cfg_ptr: *const u8,
    cfg_len: u64,
    session_ptr: *const u8,
    session_len: u64,
    value_ptr: *const u8,
    value_len: u64,
    buf: *mut u8,
    cap: u64,
) -> i32 {
    let cfg = take_cstr(cfg_ptr, cfg_len);
    let session = take_cstr(session_ptr, session_len);
    let value = take_cstr(value_ptr, value_len);
    let mut out = String::new();
    out.push_str(&format!(
        "{{\"jsonrpc\":\"2.0\",\"id\":{},\"method\":\"session/set_config_option\",\"params\":{{",
        id
    ));
    out.push_str("\"sessionId\":");
    j_escape(&session, &mut out);
    out.push_str(",\"configId\":");
    j_escape(&cfg, &mut out);
    out.push_str(",\"value\":");
    j_escape(&value, &mut out);
    out.push_str("}}");
    put_str(&out, buf, cap)
}

#[no_mangle]
pub extern "C" fn adapter_recover_new_line(
    req_ptr: *const u8,
    req_len: u64,
    buf: *mut u8,
    cap: u64,
) -> i32 {
    let req = take_cstr(req_ptr, req_len);
    let Ok(j) = j_parse(&req) else {
        return put_str("", buf, cap);
    };
    let params = match j.get("params") {
        Some(p) => p.clone(),
        None => J::Obj(Vec::new()),
    };
    let cleaned = match params {
        J::Obj(pairs) => J::Obj(
            pairs
                .into_iter()
                .filter(|(k, _)| k != "sessionId")
                .collect(),
        ),
        other => other,
    };
    let mut out = String::new();
    out.push_str("{\"jsonrpc\":\"2.0\",\"id\":9,\"method\":\"session/new\",\"params\":");
    j_write(&cleaned, &mut out);
    out.push('}');
    put_str(&out, buf, cap)
}

#[no_mangle]
pub extern "C" fn adapter_session_payload(
    session_ptr: *const u8,
    session_len: u64,
    buf: *mut u8,
    cap: u64,
) -> i32 {
    let session = take_cstr(session_ptr, session_len);
    let mut out = String::new();
    out.push_str("{\"sessionId\":");
    j_escape(&session, &mut out);
    out.push('}');
    put_str(&out, buf, cap)
}

#[no_mangle]
pub extern "C" fn adapter_notice_line(
    session_ptr: *const u8,
    session_len: u64,
    text_ptr: *const u8,
    text_len: u64,
    buf: *mut u8,
    cap: u64,
) -> i32 {
    let session = take_cstr(session_ptr, session_len);
    let text = take_cstr(text_ptr, text_len);
    let mut out = String::new();
    out.push_str("{\"jsonrpc\":\"2.0\",\"method\":\"session/update\",\"params\":{\"sessionId\":");
    j_escape(&session, &mut out);
    out.push_str(",\"update\":{\"sessionUpdate\":\"agent_message_chunk\",\"content\":{\"type\":\"text\",\"text\":");
    j_escape(&text, &mut out);
    out.push_str("}}}}");
    put_str(&out, buf, cap)
}

#[no_mangle]
pub extern "C" fn adapter_cancel_line(
    session_ptr: *const u8,
    session_len: u64,
    buf: *mut u8,
    cap: u64,
) -> i32 {
    let session = take_cstr(session_ptr, session_len);
    let mut out = String::new();
    out.push_str("{\"jsonrpc\":\"2.0\",\"method\":\"session/cancel\",\"params\":{\"sessionId\":");
    j_escape(&session, &mut out);
    out.push_str("}}");
    put_str(&out, buf, cap)
}

#[no_mangle]
pub extern "C" fn adapter_session_id_of(
    raw_ptr: *const u8,
    raw_len: u64,
    buf: *mut u8,
    cap: u64,
) -> i32 {
    let raw = take_cstr(raw_ptr, raw_len);
    let out = match j_parse(&raw) {
        Ok(j) => j_find_str(&j, "sessionId").unwrap_or("").to_string(),
        Err(_) => String::new(),
    };
    put_str(&out, buf, cap)
}

#[no_mangle]
pub extern "C" fn adapter_model_of(
    raw_ptr: *const u8,
    raw_len: u64,
    buf: *mut u8,
    cap: u64,
) -> i32 {
    let raw = take_cstr(raw_ptr, raw_len);
    let out = match j_parse(&raw) {
        Ok(j) => j_find_str(&j, "modelId").unwrap_or("").to_string(),
        Err(_) => String::new(),
    };
    put_str(&out, buf, cap)
}
