
int adapter_start(void);
int adapter_push_arg(const char* text, u64 len);
int adapter_first_arg(char* out, u64 cap);
int adapter_is_billing(void);
int adapter_is_turn(void);
int adapter_mode_value(char* out, u64 cap);
int adapter_effort_value(char* out, u64 cap);
int adapter_model_value(char* out, u64 cap);
int adapter_effort_support(const char* model, u64 model_len,
  const char* effort, u64 effort_len, char* out, u64 cap);
int adapter_recovery_on(void);
int adapter_version_line(char* out, u64 cap);
int adapter_models_text(char* out, u64 cap);
int adapter_billing_reply(const char* line, u64 len, char* out, u64 cap);
int adapter_read_stdin_line(char* out, u64 cap);
int adapter_guard(char* out, u64 cap);
int adapter_spawn_child(char* reason, u64 cap);
u32 adapter_pump(void);
int adapter_event_raw(char* buf, u64 cap);
int adapter_vibe_send(const char* line, u64 len);
int adapter_reply_result_like(const char* req, u64 req_len,
  const char* payload, u64 payload_len, char* out, u64 cap);
int adapter_cfg_line(u32 id, const char* cfg, u64 cfg_len,
  const char* session, u64 session_len, const char* value, u64 value_len,
  char* out, u64 cap);
int adapter_recover_new_line(const char* req, u64 req_len, char* out, u64 cap);
int adapter_session_payload(const char* session, u64 len, char* out, u64 cap);
int adapter_notice_line(const char* session, u64 session_len,
  const char* text, u64 text_len, char* out, u64 cap);
int adapter_cancel_line(const char* session, u64 len, char* out, u64 cap);
int adapter_session_id_of(const char* raw, u64 len, char* out, u64 cap);
int adapter_model_of(const char* raw, u64 len, char* out, u64 cap);
int adapter_teardown(u32 sig, char* report, u64 cap);

static Term adapter_unit(Env e) {
  return term_pak(CID(Unit), 0);
}

static Term adapter_bool(Env e, int b) {
  return term_pak(b ? CID(True) : CID(False), 0);
}

Term adapter_start_run(Env e, Term* f, IoWork* w) {
  adapter_start();
  return adapter_unit(e);
}
static void __attribute__((constructor)) adapter_start_use(void) {
  io_eff(CID(Adapter.start), adapter_start_run);
}

Term adapter_push_arg_run(Env e, Term* f, IoWork* w) {
  u64 n = 0;
  char* text = io_cstr(e, f[0], &n);
  adapter_push_arg(text, n);
  free(text);
  return adapter_unit(e);
}
static void __attribute__((constructor)) adapter_push_arg_use(void) {
  io_eff(CID(Adapter.push_arg), adapter_push_arg_run);
}

Term adapter_first_arg_run(Env e, Term* f, IoWork* w) {
  char out[4096];
  int n = adapter_first_arg(out, sizeof out);
  return io_str(e, out, (u64)(n < 0 ? 0 : n));
}
static void __attribute__((constructor)) adapter_first_arg_use(void) {
  io_eff(CID(Adapter.first_arg), adapter_first_arg_run);
}

Term adapter_is_billing_run(Env e, Term* f, IoWork* w) {
  return adapter_bool(e, adapter_is_billing());
}
static void __attribute__((constructor)) adapter_is_billing_use(void) {
  io_eff(CID(Adapter.is_billing), adapter_is_billing_run);
}

Term adapter_is_turn_run(Env e, Term* f, IoWork* w) {
  return adapter_bool(e, adapter_is_turn());
}
static void __attribute__((constructor)) adapter_is_turn_use(void) {
  io_eff(CID(Adapter.is_turn), adapter_is_turn_run);
}

Term adapter_mode_value_run(Env e, Term* f, IoWork* w) {
  char out[4096];
  int n = adapter_mode_value(out, sizeof out);
  return io_str(e, out, (u64)(n < 0 ? 0 : n));
}
static void __attribute__((constructor)) adapter_mode_value_use(void) {
  io_eff(CID(Adapter.mode_value), adapter_mode_value_run);
}

Term adapter_effort_value_run(Env e, Term* f, IoWork* w) {
  char out[4096];
  int n = adapter_effort_value(out, sizeof out);
  return io_str(e, out, (u64)(n < 0 ? 0 : n));
}
static void __attribute__((constructor)) adapter_effort_value_use(void) {
  io_eff(CID(Adapter.effort_value), adapter_effort_value_run);
}

Term adapter_model_value_run(Env e, Term* f, IoWork* w) {
  char out[4096];
  int n = adapter_model_value(out, sizeof out);
  return io_str(e, out, (u64)(n < 0 ? 0 : n));
}
static void __attribute__((constructor)) adapter_model_value_use(void) {
  io_eff(CID(Adapter.model_value), adapter_model_value_run);
}

Term adapter_effort_support_run(Env e, Term* f, IoWork* w) {
  u64 mn = 0;
  u64 en = 0;
  char* model = io_cstr(e, f[0], &mn);
  char* effort = io_cstr(e, f[1], &en);
  char out[16];
  int n = adapter_effort_support(model, mn, effort, en, out, sizeof out);
  free(model);
  free(effort);
  return io_str(e, out, (u64)(n < 0 ? 0 : n));
}
static void __attribute__((constructor)) adapter_effort_support_use(void) {
  io_eff(CID(Adapter.effort_support), adapter_effort_support_run);
}

Term adapter_recovery_on_run(Env e, Term* f, IoWork* w) {
  return adapter_bool(e, adapter_recovery_on());
}
static void __attribute__((constructor)) adapter_recovery_on_use(void) {
  io_eff(CID(Adapter.recovery_on), adapter_recovery_on_run);
}

Term adapter_version_line_run(Env e, Term* f, IoWork* w) {
  char out[160];
  int n = adapter_version_line(out, sizeof out);
  return io_str(e, out, (u64)(n < 0 ? 0 : n));
}
static void __attribute__((constructor)) adapter_version_line_use(void) {
  io_eff(CID(Adapter.version_line), adapter_version_line_run);
}

Term adapter_models_text_run(Env e, Term* f, IoWork* w) {
  char* out = io_mem(malloc(65536));
  int n = adapter_models_text(out, 65536);
  Term r = io_str(e, out, (u64)(n < 0 ? 0 : n));
  free(out);
  return r;
}
static void __attribute__((constructor)) adapter_models_text_use(void) {
  io_eff(CID(Adapter.models_text), adapter_models_text_run);
}

Term adapter_billing_reply_run(Env e, Term* f, IoWork* w) {
  u64 n = 0;
  char* line = io_cstr(e, f[0], &n);
  char out[512];
  int got = adapter_billing_reply(line, n, out, sizeof out);
  free(line);
  return io_str(e, out, (u64)(got < 0 ? 0 : got));
}
static void __attribute__((constructor)) adapter_billing_reply_use(void) {
  io_eff(CID(Adapter.billing_reply), adapter_billing_reply_run);
}

static void adapter_read_stdin_line_call(IoWork* w) {
  int n = adapter_read_stdin_line(w->data, (u64)w->made);
  w->code = 0;
  w->size = (u64)(n < 0 ? 0 : n);
}
static Term adapter_read_stdin_line_pack(Env e, IoWork* w) {
  Term r = io_str(e, w->data, w->size);
  free(w->data);
  return r;
}
Term adapter_read_stdin_line_run(Env e, Term* f, IoWork* w) {
  w->data = io_mem(malloc(65536));
  w->made = 65536;
  return io_work(w, adapter_read_stdin_line_call, adapter_read_stdin_line_pack);
}
static void __attribute__((constructor)) adapter_read_stdin_line_use(void) {
  io_eff(CID(Adapter.read_stdin_line), adapter_read_stdin_line_run);
}

Term adapter_guard_run(Env e, Term* f, IoWork* w) {
  char out[4096];
  int n = adapter_guard(out, sizeof out);
  return io_str(e, out, (u64)(n < 0 ? 0 : n));
}
static void __attribute__((constructor)) adapter_guard_use(void) {
  io_eff(CID(Adapter.guard), adapter_guard_run);
}

Term adapter_spawn_child_run(Env e, Term* f, IoWork* w) {
  char reason[512];
  int rc = adapter_spawn_child(reason, sizeof reason);
  if (rc < -1) {
    return io_str(e, reason, (u64)(-rc));
  }
  if (rc != 0) {
    return io_str(e, "adapter: vibe-acp spawn failed",
      sizeof("adapter: vibe-acp spawn failed") - 1);
  }
  return io_str(e, "", 0);
}
static void __attribute__((constructor)) adapter_spawn_child_use(void) {
  io_eff(CID(Adapter.spawn_child), adapter_spawn_child_run);
}

static void adapter_pump_call(IoWork* w) {
  w->word = adapter_pump();
}
static Term adapter_pump_pack(Env e, IoWork* w) {
  u64 n = (u64)adapter_event_raw(NULL, 0);
  char* buf = io_mem(malloc((size_t)n + 1));
  adapter_event_raw(buf, n + 1);
  Term ev = io_node(e, CID(Ev), (Term)w->word, io_str(e, buf, n));
  free(buf);
  return ev;
}
Term adapter_pump_run(Env e, Term* f, IoWork* w) {
  io_sync();
  return io_work(w, adapter_pump_call, adapter_pump_pack);
}
static void __attribute__((constructor)) adapter_pump_use(void) {
  io_eff(CID(Adapter.pump), adapter_pump_run);
}

Term adapter_bp_send_run(Env e, Term* f, IoWork* w) {
  u64 n = 0;
  char* text = io_cstr(e, f[0], &n);
  text[n] = '\n';
  io_out(stdout, text, n + 1);
  io_sync();
  free(text);
  return adapter_unit(e);
}
static void __attribute__((constructor)) adapter_bp_send_use(void) {
  io_eff(CID(Adapter.bp_send), adapter_bp_send_run);
}

static void adapter_vibe_send_call(IoWork* w) {
  int n = adapter_vibe_send(w->data, w->size);
  w->code = n < 0 ? (u32)(-n) : 0;
}
static Term adapter_vibe_send_pack(Env e, IoWork* w) {
  free(w->data);
  return adapter_unit(e);
}
Term adapter_vibe_send_run(Env e, Term* f, IoWork* w) {
  w->data = io_cstr(e, f[0], &w->size);
  io_sync();
  return io_work(w, adapter_vibe_send_call, adapter_vibe_send_pack);
}
static void __attribute__((constructor)) adapter_vibe_send_use(void) {
  io_eff(CID(Adapter.vibe_send), adapter_vibe_send_run);
}

Term adapter_reply_result_like_run(Env e, Term* f, IoWork* w) {
  u64 rn = 0;
  u64 pn = 0;
  char* req = io_cstr(e, f[0], &rn);
  char* payload = io_cstr(e, f[1], &pn);
  char* out = io_mem(malloc((size_t)rn + (size_t)pn + 80));
  int n = adapter_reply_result_like(req, rn, payload, pn, out, rn + pn + 80);
  free(req);
  free(payload);
  Term r = io_str(e, out, (u64)(n < 0 ? 0 : n));
  free(out);
  return r;
}
static void __attribute__((constructor)) adapter_reply_result_like_use(void) {
  io_eff(CID(Adapter.reply_result_like), adapter_reply_result_like_run);
}

Term adapter_cfg_line_run(Env e, Term* f, IoWork* w) {
  u32 id = (u32)f[0];
  u64 cn = 0;
  u64 sn = 0;
  u64 vn = 0;
  char* cfg = io_cstr(e, f[1], &cn);
  char* session = io_cstr(e, f[2], &sn);
  char* value = io_cstr(e, f[3], &vn);
  char* out = io_mem(malloc((size_t)cn + (size_t)sn + (size_t)vn + 256));
  int n = adapter_cfg_line(id, cfg, cn, session, sn, value, vn, out,
    cn + sn + vn + 256);
  free(cfg);
  free(session);
  free(value);
  Term r = io_str(e, out, (u64)(n < 0 ? 0 : n));
  free(out);
  return r;
}
static void __attribute__((constructor)) adapter_cfg_line_use(void) {
  io_eff(CID(Adapter.cfg_line), adapter_cfg_line_run);
}

Term adapter_recover_new_line_run(Env e, Term* f, IoWork* w) {
  u64 n = 0;
  char* req = io_cstr(e, f[0], &n);
  char* out = io_mem(malloc((size_t)n + 128));
  int got = adapter_recover_new_line(req, n, out, n + 128);
  free(req);
  Term r = io_str(e, out, (u64)(got < 0 ? 0 : got));
  free(out);
  return r;
}
static void __attribute__((constructor)) adapter_recover_new_line_use(void) {
  io_eff(CID(Adapter.recover_new_line), adapter_recover_new_line_run);
}

Term adapter_session_payload_run(Env e, Term* f, IoWork* w) {
  u64 n = 0;
  char* session = io_cstr(e, f[0], &n);
  char out[4096];
  int got = adapter_session_payload(session, n, out, sizeof out);
  free(session);
  return io_str(e, out, (u64)(got < 0 ? 0 : got));
}
static void __attribute__((constructor)) adapter_session_payload_use(void) {
  io_eff(CID(Adapter.session_payload), adapter_session_payload_run);
}

Term adapter_notice_line_run(Env e, Term* f, IoWork* w) {
  u64 sn = 0;
  u64 tn = 0;
  char* session = io_cstr(e, f[0], &sn);
  char* text = io_cstr(e, f[1], &tn);
  char* out = io_mem(malloc((size_t)sn + (size_t)tn + 512));
  int got = adapter_notice_line(session, sn, text, tn, out, sn + tn + 512);
  free(session);
  free(text);
  Term r = io_str(e, out, (u64)(got < 0 ? 0 : got));
  free(out);
  return r;
}
static void __attribute__((constructor)) adapter_notice_line_use(void) {
  io_eff(CID(Adapter.notice_line), adapter_notice_line_run);
}

Term adapter_cancel_line_run(Env e, Term* f, IoWork* w) {
  u64 n = 0;
  char* session = io_cstr(e, f[0], &n);
  char out[4096];
  int got = adapter_cancel_line(session, n, out, sizeof out);
  free(session);
  return io_str(e, out, (u64)(got < 0 ? 0 : got));
}
static void __attribute__((constructor)) adapter_cancel_line_use(void) {
  io_eff(CID(Adapter.cancel_line), adapter_cancel_line_run);
}

Term adapter_session_id_of_run(Env e, Term* f, IoWork* w) {
  u64 n = 0;
  char* raw = io_cstr(e, f[0], &n);
  char out[4096];
  int got = adapter_session_id_of(raw, n, out, sizeof out);
  free(raw);
  return io_str(e, out, (u64)(got < 0 ? 0 : got));
}
static void __attribute__((constructor)) adapter_session_id_of_use(void) {
  io_eff(CID(Adapter.session_id_of), adapter_session_id_of_run);
}

Term adapter_model_of_run(Env e, Term* f, IoWork* w) {
  u64 n = 0;
  char* raw = io_cstr(e, f[0], &n);
  char out[4096];
  int got = adapter_model_of(raw, n, out, sizeof out);
  free(raw);
  return io_str(e, out, (u64)(got < 0 ? 0 : got));
}
static void __attribute__((constructor)) adapter_model_of_use(void) {
  io_eff(CID(Adapter.model_of), adapter_model_of_run);
}

static void adapter_teardown_call(IoWork* w) {
  int n = adapter_teardown((u32)(intptr_t)w->hand, w->data, (u64)w->made);
  w->code = 0;
  w->size = (u64)(n < 0 ? 0 : n);
}
static Term adapter_teardown_pack(Env e, IoWork* w) {
  Term r = io_str(e, w->data, w->size);
  free(w->data);
  return r;
}
Term adapter_teardown_run(Env e, Term* f, IoWork* w) {
  w->hand = (intptr_t)(u32)f[0];
  w->data = io_mem(malloc(512));
  w->made = 512;
  io_sync();
  return io_work(w, adapter_teardown_call, adapter_teardown_pack);
}
static void __attribute__((constructor)) adapter_teardown_use(void) {
  io_eff(CID(Adapter.teardown), adapter_teardown_run);
}
