int translator_help(const char* kind, u64 len);
int translator_default_route(void);
int translator_has_default(void);
int translator_routes(void);
int translator_run(const char* route, u64 route_len, u32 mode,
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

Term translator_help_run(Env e, Term* f, IoWork* w) {
  u64 n = 0;
  char* kind = io_cstr(e, f[0], &n);
  translator_help(kind, n);
  free(kind);
  return translator_unit(e);
}
static void __attribute__((constructor)) translator_help_use(void) {
  io_eff(CID(Translator.help), translator_help_run);
}

Term translator_default_route_run(Env e, Term* f, IoWork* w) {
  return translator_bool(e, translator_default_route() == 0);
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

Term translator_routes_run(Env e, Term* f, IoWork* w) {
  return translator_bool(e, translator_routes() == 0);
}
static void __attribute__((constructor)) translator_routes_use(void) {
  io_eff(CID(Translator.routes), translator_routes_run);
}

typedef struct TranslatorRunArgs {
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
  w->word = (u32)translator_run(a->route, a->route_len, a->mode,
    a->query, a->query_len, a->threshold, a->threshold_len);
}
static Term translator_run_pack(Env e, IoWork* w) {
  TranslatorRunArgs* a = (TranslatorRunArgs*)w->data;
  free(a->route);
  free(a->query);
  free(a->threshold);
  free(a);
  return translator_bool(e, w->word == 0);
}
Term translator_run_run(Env e, Term* f, IoWork* w) {
  TranslatorRunArgs* a = io_mem(malloc(sizeof(TranslatorRunArgs)));
  a->route = io_cstr(e, f[0], &a->route_len);
  a->mode = (u32)f[1];
  a->query = io_cstr(e, f[2], &a->query_len);
  a->threshold = io_cstr(e, f[3], &a->threshold_len);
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
