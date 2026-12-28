// The C-effect glue of the decision translator. bend splices this file
// into the emitted C after the runtime, so every runtime symbol (io_eff,
// CID, io_cstr, io_str, io_out, io_sync, io_work, io_res, term_pak,
// io_node, io_mem, u32/u64) is in scope. All config, credential, HTTPS
// and stdin work lives in libtranslator.a (src/rust, Rust); this file
// only marshals.
//
// One file hosts every Translator.* effect: each effect def in main.bend
// imports this same path and the compiler splices it once.
//
// FFI contract (strings, bools and integers only, per main.bend):
//   translator_run/default_route return a status u32 (0 ok, 3 local,
//   4 upstream) and stage their text; the glue turns the status into the
//   Bool the Bend side branches on, and message/status/decision fetch the
//   staged values. Nothing is inferred from message text.
//
//   translator_run's final argument is the --bool confidence: "" for
//   --json and stdio, the required confidence string for --bool. Rust
//   validates it before any config load or network turn.

// libtranslator.a (see src/rust)
int translator_help(u32 kind);
int translator_default_route(const char* config, u64 len);
int translator_has_default(void);
int translator_run(const char* config, u64 config_len,
  const char* route, u64 route_len, u32 mode,
  const char* query, u64 query_len,
  const char* threshold, u64 threshold_len);
int translator_message(char* buf, u64 cap);
u32 translator_status(void);
u32 translator_decision(void);

static Term translator_unit(Env e) {
  return term_pak(CID(Unit), 0);
}

static Term translator_bool(Env e, int b) {
  return term_pak(b ? CID(True) : CID(False), 0);
}

// Translator.help(kind) -- kind 0 global, 1 decide, 2 stdio.
Term translator_help_run(Env e, Term* f, IoWork* w) {
  translator_help((u32)f[0]);
  return translator_unit(e);
}
static void __attribute__((constructor)) translator_help_use(void) {
  io_eff(CID(Translator.help), translator_help_run);
}

// Translator.default_route(config) -- loads the config on a helper thread
// and stages defaultRoute's name or the config error. Bool: config loaded.
static void translator_default_route_call(IoWork* w) {
  w->word = (u32)translator_default_route(w->data, w->size);
}
static Term translator_default_route_pack(Env e, IoWork* w) {
  free(w->data);
  return translator_bool(e, w->word == 0);
}
Term translator_default_route_run(Env e, Term* f, IoWork* w) {
  w->data = io_cstr(e, f[0], &w->size);
  io_sync();
  return io_work(w, translator_default_route_call, translator_default_route_pack);
}
static void __attribute__((constructor)) translator_default_route_use(void) {
  io_eff(CID(Translator.default_route), translator_default_route_run);
}

// Translator.has_default()
Term translator_has_default_run(Env e, Term* f, IoWork* w) {
  return translator_bool(e, translator_has_default());
}
static void __attribute__((constructor)) translator_has_default_use(void) {
  io_eff(CID(Translator.has_default), translator_has_default_run);
}

// Translator.run(config, route, mode, query, threshold) -- the one
// decision turn: blocking HTTPS (and, in stdio mode, a blocking stdin
// read), so it rides io_work. Bool: status 0, a valid answer is staged.
typedef struct TranslatorRunArgs {
  char* config;
  u64 config_len;
  char* route;
  u64 route_len;
  u32 mode;
  char* query;
  u64 query_len;
  char* threshold;
  u64 threshold_len;
} TranslatorRunArgs;

static void translator_run_call(IoWork* w) {
  TranslatorRunArgs* a = (TranslatorRunArgs*)w->data;
  w->word = (u32)translator_run(a->config, a->config_len, a->route,
    a->route_len, a->mode, a->query, a->query_len, a->threshold,
    a->threshold_len);
}
static Term translator_run_pack(Env e, IoWork* w) {
  TranslatorRunArgs* a = (TranslatorRunArgs*)w->data;
  free(a->config);
  free(a->route);
  free(a->query);
  free(a->threshold);
  free(a);
  return translator_bool(e, w->word == 0);
}
Term translator_run_run(Env e, Term* f, IoWork* w) {
  TranslatorRunArgs* a = io_mem(malloc(sizeof(TranslatorRunArgs)));
  a->config = io_cstr(e, f[0], &a->config_len);
  a->route = io_cstr(e, f[1], &a->route_len);
  a->mode = (u32)f[2];
  a->query = io_cstr(e, f[3], &a->query_len);
  a->threshold = io_cstr(e, f[4], &a->threshold_len);
  w->data = (char*)a;
  io_sync();
  return io_work(w, translator_run_call, translator_run_pack);
}
static void __attribute__((constructor)) translator_run_use(void) {
  io_eff(CID(Translator.run), translator_run_run);
}

// Translator.message() -- the staged text (envelope or error), sized
// first with a NULL probe, then fetched exactly.
Term translator_message_run(Env e, Term* f, IoWork* w) {
  u64 need = (u64)translator_message(NULL, 0);
  char* buf = io_mem(malloc((size_t)need + 1));
  translator_message(buf, need + 1);
  Term r = io_str(e, buf, need);
  free(buf);
  return r;
}
static void __attribute__((constructor)) translator_message_use(void) {
  io_eff(CID(Translator.message), translator_message_run);
}

// Translator.status() -- the staged status as a raw U32.
Term translator_status_run(Env e, Term* f, IoWork* w) {
  return (Term)translator_status();
}
static void __attribute__((constructor)) translator_status_use(void) {
  io_eff(CID(Translator.status), translator_status_run);
}

// Translator.decision() -- the staged decision code as a raw U32.
Term translator_decision_run(Env e, Term* f, IoWork* w) {
  return (Term)translator_decision();
}
static void __attribute__((constructor)) translator_decision_use(void) {
  io_eff(CID(Translator.decision), translator_decision_run);
}

// Translator.emit(text) -- one envelope line to stdout, flushed.
Term translator_emit_run(Env e, Term* f, IoWork* w) {
  u64 n = 0;
  char* text = io_cstr(e, f[0], &n);
  text[n] = '\n';
  io_out(stdout, text, n + 1);
  io_sync();
  free(text);
  return translator_unit(e);
}
static void __attribute__((constructor)) translator_emit_use(void) {
  io_eff(CID(Translator.emit), translator_emit_run);
}
