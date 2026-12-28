import Base

# The stateless permission decision translator.
#
# Bend owns the CLI shape, route selection and exit policy; translator.c
# (spliced by bend after the runtime) is the glue and libtranslator.a
# (src/rust, Rust) owns the bytes: strict JSON config, credential files,
# blocking HTTPS with timeouts and byte caps, the confidence threshold
# check, and process I/O.
#
# One decision per process; nothing persists. No daemon, no listener, no
# stdio loop.
#
# Language shape (bend 2.0.41 checker rules this file follows):
#   - defs are checked in file order and must precede their uses, so the
#     file is one dependency-ordered list ending in main
#   - walk_args uses Nat fuel that shrinks as its first pattern-bound
#     argument; data_args rebuilds argv once as a Data-kinded list by
#     structural recursion at the IO.args() boundary
#   - the state after walk_args' first argument is free to change, and every
#     helper is a pure state transformer that never names walk_args
#   - matches sit on def heads and case bodies only, and only on
#     parameters or pattern-bound fields, in binder order: a record is
#     matched before any later-bound Bool that steers its use
#   - decisions on computed values go through a helper def that takes the
#     decision as a parameter (the Base IO.bind idiom)
#   - do-blocks hold the sequencing: binds, lets, steps
#   - U32 values only ever flow out of the Rust effects straight into
#     IO.exit, or in as literals; nothing compares them here
#
# FFI contract with libtranslator.a (strings, bools and integers only):
#   - Translator.run stages the outcome: status 0 (valid answer, envelope
#     staged), 3 (local error, message staged) or 4 (upstream error,
#     message staged); on success the thresholded decision code 0/1/2 is
#     staged too. Its final argument is the --bool confidence: "" for
#     --json and stdio (no thresholding), the required confidence string
#     for --bool
#   - Rust parses and validates the --bool confidence (finite 0..1)
#     before any config load or network turn, stages the thresholded
#     decision code, and never sends a real request with a bad threshold
#   - Translator.default_route stages defaultRoute's name, or the config
#     error; Translator.has_default tells whether a default exists
#   - Translator.message fetches the staged text; Translator.status and
#     Translator.decision fetch the staged codes
#   - statuses are structured integers; error categories are never
#     inferred from message text

# ---- the effects (each def imports the same glue pair) ----

def Translator.help(kind: U32) -> IO(Unit):
  import "./translator.c"
  import "./translator.js"

def Translator.default_route(config: String) -> IO(Bool):
  import "./translator.c"
  import "./translator.js"

def Translator.has_default() -> IO(Bool):
  import "./translator.c"
  import "./translator.js"

def Translator.run(config: String, route: String, mode: U32, query: String, threshold: String) -> IO(Bool):
  import "./translator.c"
  import "./translator.js"

def Translator.message() -> IO(String):
  import "./translator.c"
  import "./translator.js"

def Translator.status() -> IO(U32):
  import "./translator.c"
  import "./translator.js"

def Translator.decision() -> IO(U32):
  import "./translator.c"
  import "./translator.js"

def Translator.emit(text: String) -> IO(Unit):
  import "./translator.c"
  import "./translator.js"

# ---- the parsed command line ----
#   config     the --config value ("" when absent)
#   sub        "" | "decide" | "stdio"
#   route      the --route value ("" when absent; stdio requires it, decide
#              falls back to defaultRoute)
#   json       --json was given
#   bool_mode  --bool was given
#   threshold  the --bool confidence value; "" whenever bool_mode is unset,
#              and never "" when it is set (the parser consumes a value
#              token and validation rejects an empty one, so Rust can read
#              a nonempty decide-mode threshold as "apply the threshold")
#   query      the decide <query> positional
#   err        "" while the parse is clean, else a usage message
#   wants_help  --help was given; help_kind 0 global, 1 decide, 2 stdio
#   args       the remaining argv tokens (the walk's own cursor; a helper
#              that stops the walk sets it to Nil)

type CState is Data:
  CState{config: String, sub: String, route: String, json: Bool, bool_mode: Bool, threshold: String, query: String, err: String, wants_help: Bool, help_kind: U32, args: List<&2, String>}

def empty_state() -> CState:
  CState{"", "", "", False{}, False{}, "", "", "", False{}, 0, Nil{}}

# ---- CState setters (match the record, rebuild one field) ----

def set_config(+st: CState, config: String) -> CState:
  match st:
    case CState{+a, +b, +c, +d, +e, +f, +g, +h, +i, +j, +k}:
      CState{config, b, c, d, e, f, g, h, i, j, k}

def set_sub(+st: CState, sub: String) -> CState:
  match st:
    case CState{+a, +b, +c, +d, +e, +f, +g, +h, +i, +j, +k}:
      CState{a, sub, c, d, e, f, g, h, i, j, k}

def set_route(+st: CState, route: String) -> CState:
  match st:
    case CState{+a, +b, +c, +d, +e, +f, +g, +h, +i, +j, +k}:
      CState{a, b, route, d, e, f, g, h, i, j, k}

def set_json(+st: CState) -> CState:
  match st:
    case CState{+a, +b, +c, +d, +e, +f, +g, +h, +i, +j, +k}:
      CState{a, b, c, True{}, e, f, g, h, i, j, k}

def set_bool_mode(+st: CState) -> CState:
  match st:
    case CState{+a, +b, +c, +d, +e, +f, +g, +h, +i, +j, +k}:
      CState{a, b, c, d, True{}, f, g, h, i, j, k}

def set_threshold(+st: CState, threshold: String) -> CState:
  match st:
    case CState{+a, +b, +c, +d, +e, +f, +g, +h, +i, +j, +k}:
      CState{a, b, c, d, e, threshold, g, h, i, j, k}

def set_query(+st: CState, query: String) -> CState:
  match st:
    case CState{+a, +b, +c, +d, +e, +f, +g, +h, +i, +j, +k}:
      CState{a, b, c, d, e, f, query, h, i, j, k}

def set_err(+st: CState, err: String) -> CState:
  match st:
    case CState{+a, +b, +c, +d, +e, +f, +g, +h, +i, +j, +k}:
      CState{a, b, c, d, e, f, g, err, i, j, k}

def set_help(+st: CState, kind: U32) -> CState:
  match st:
    case CState{+a, +b, +c, +d, +e, +f, +g, +h, +i, +j, +k}:
      CState{a, b, c, d, e, f, g, h, True{}, kind, Nil{}}

def set_args(+st: CState, args: List<&2, String>) -> CState:
  match st:
    case CState{+a, +b, +c, +d, +e, +f, +g, +h, +i, +j, +k}:
      CState{a, b, c, d, e, f, g, h, i, j, args}

# ---- the argument walk ----
# Pure state transformers, dependency ordered. Each returns the next
# CState: a consumed token moves args forward, a stopper sets args to Nil.

# --help: stop the walk; the kind follows the subcommand context.
def pick_help_kind(+st: CState, is_decide: Bool, is_stdio: Bool) -> CState:
  match is_decide is_stdio:
    case True{} False{}:
      set_help(st, 1)
    case False{} True{}:
      set_help(st, 2)
    case False{} False{}:
      set_help(st, 0)
    case True{} True{}:
      set_help(st, 0)

# --config <value>: consume the value token, or fail without one.
def use_config_value(+st: CState, v: String, rest: List<&2, String>, has_value: Bool) -> CState:
  match has_value:
    case True{}:
      set_args(set_config(st, v), rest)
    case False{}:
      set_args(set_err(st, "--config needs a value: --config <absolute-path>"), Nil{})

# --route <value>: consume the value token, or fail without one.
def use_route_value(+st: CState, v: String, rest: List<&2, String>, has_value: Bool) -> CState:
  match has_value:
    case True{}:
      set_args(set_route(st, v), rest)
    case False{}:
      set_args(set_err(st, "--route needs a value: --route <name>"), Nil{})

# --bool <value>: consume the required confidence token, or fail without
# one. A following option is not a confidence value and is never swallowed.
# bool_mode and its threshold are set together, so a bool_mode state always
# carries the value the user supplied.
def use_bool_value(+st: CState, v: String, rest: List<&2, String>, has_value: Bool, is_flag: Bool) -> CState:
  match has_value:
    case True{}:
      match is_flag:
        case True{}:
          set_args(set_err(st, "--bool needs a value: --bool <confidence> <query>"), Nil{})
        case False{}:
          set_args(set_bool_mode(set_threshold(st, v)), rest)
    case False{}:
      set_args(set_err(st, "--bool needs a value: --bool <confidence>"), Nil{})

# a positional token under decide: the first one is the query.
def put_query_token(+st: CState, +h: String, no_query: Bool, t: List<&2, String>) -> CState:
  match no_query:
    case True{}:
      set_args(set_query(st, h), t)
    case False{}:
      set_args(set_err(st, "unexpected extra argument '" ++ h ++ "'"), Nil{})

# a positional token that is not a decide query.
def positional_stdio(+st: CState, +h: String, is_stdio: Bool) -> CState:
  match is_stdio:
    case True{}:
      set_args(set_err(st, "stdio takes no <query> argument; it reads its request from stdin"), Nil{})
    case False{}:
      set_args(set_err(st, "unknown subcommand '" ++ h ++ "' (expected decide or stdio)"), Nil{})

# a token that is neither a flag nor a subcommand.
def plan_positional(+st: CState, +h: String, query: String, t: List<&2, String>, is_flag: Bool, is_decide_sub: Bool, is_stdio_sub: Bool) -> CState:
  match is_flag:
    case True{}:
      set_args(set_err(st, "unknown option '" ++ h ++ "' (see --help)"), Nil{})
    case False{}:
      match is_decide_sub:
        case True{}:
          put_query_token(st, h, String.is_empty(query), t)
        case False{}:
          positional_stdio(st, h, is_stdio_sub)

# at most one subcommand, ever.
def put_sub(+st: CState, sub: String, no_sub: Bool, t: List<&2, String>) -> CState:
  match no_sub:
    case True{}:
      set_args(set_sub(st, sub), t)
    case False{}:
      set_args(set_err(st, "only one subcommand (decide or stdio)"), Nil{})

# --json: exactly one of --json/--bool.
def put_json(+st: CState, json: Bool, bool_mode: Bool, t: List<&2, String>) -> CState:
  match json bool_mode:
    case True{} True{}:
      set_args(set_err(st, "both --json and --bool given; pick one"), Nil{})
    case True{} False{}:
      set_args(st, t)
    case False{} True{}:
      set_args(set_err(st, "both --json and --bool given; pick one"), Nil{})
    case False{} False{}:
      set_args(set_json(st), t)

# --bool: exactly one of --json/--bool, and it consumes its confidence
# value token. --json in the value position is still the conflicting flag,
# not a confidence string. A repeated --bool with a numeric value overwrites
# the first, like --route and --config do.
def put_bool_mode(+st: CState, json: Bool, v: String, rest: List<&2, String>, has_value: Bool, is_json_value: Bool, is_flag: Bool) -> CState:
  match json:
    case True{}:
      set_args(set_err(st, "both --json and --bool given; pick one"), Nil{})
    case False{}:
      match is_json_value:
        case True{}:
          set_args(set_err(st, "both --json and --bool given; pick one"), Nil{})
        case False{}:
          use_bool_value(st, v, rest, has_value, is_flag)

# anything unrecognized: a --flag is unknown, else it is positional.
def plan_fallback(+h: String, +v: String, +t: List<&2, String>, +rest: List<&2, String>, +st: CState, has_value: Bool, is_flag: Bool) -> CState:
  match st:
    case CState{+a, +sub, +c, +d, +e, +f, +query, +g, +h2, +i, +j}:
      plan_positional(st, h, query, t, is_flag, String.eq(sub, "decide"), String.eq(sub, "stdio"))

# stdio: at most one subcommand.
def plan_stdio_token(+h: String, +v: String, +t: List<&2, String>, +rest: List<&2, String>, +st: CState, has_value: Bool, is_stdio: Bool) -> CState:
  match st:
    case CState{+a, +sub, +c, +d, +e, +f, +g, +h2, +i, +j, +k}:
      match is_stdio:
        case True{}:
          put_sub(st, "stdio", String.is_empty(sub), t)
        case False{}:
          plan_fallback(h, v, t, rest, st, has_value, String.starts_with(h, "--"))

# decide: at most one subcommand.
def plan_decide(+h: String, +v: String, +t: List<&2, String>, +rest: List<&2, String>, +st: CState, has_value: Bool, is_decide: Bool) -> CState:
  match st:
    case CState{+a, +sub, +c, +d, +e, +f, +g, +h2, +i, +j, +k}:
      match is_decide:
        case True{}:
          put_sub(st, "decide", String.is_empty(sub), t)
        case False{}:
          plan_stdio_token(h, v, t, rest, st, has_value, String.eq(h, "stdio"))

def plan_bool_token(+h: String, +v: String, +t: List<&2, String>, +rest: List<&2, String>, +st: CState, has_value: Bool, is_bool: Bool) -> CState:
  match st:
    case CState{+a, +b, +c, +json, +e, +f, +g, +h2, +i, +j, +k}:
      match is_bool:
        case True{}:
          put_bool_mode(st, json, v, rest, has_value, String.eq(v, "--json"), String.starts_with(v, "--"))
        case False{}:
          plan_decide(h, v, t, rest, st, has_value, String.eq(h, "decide"))

def plan_json(+h: String, +v: String, +t: List<&2, String>, +rest: List<&2, String>, +st: CState, has_value: Bool, is_json: Bool) -> CState:
  match st:
    case CState{+a, +b, +c, +json, +bool_mode, +f, +g, +h2, +i, +j, +k}:
      match is_json:
        case True{}:
          put_json(st, json, bool_mode, t)
        case False{}:
          plan_bool_token(h, v, t, rest, st, has_value, String.eq(h, "--bool"))

def plan_route(+h: String, +v: String, +t: List<&2, String>, +rest: List<&2, String>, +st: CState, has_value: Bool, is_route: Bool) -> CState:
  match is_route:
    case True{}:
      use_route_value(st, v, rest, has_value)
    case False{}:
      plan_json(h, v, t, rest, st, has_value, String.eq(h, "--json"))

def plan_config(+h: String, +v: String, +t: List<&2, String>, +rest: List<&2, String>, +st: CState, has_value: Bool, is_config: Bool) -> CState:
  match is_config:
    case True{}:
      use_config_value(st, v, rest, has_value)
    case False{}:
      plan_route(h, v, t, rest, st, has_value, String.eq(h, "--route"))

def plan_help(+h: String, +v: String, +t: List<&2, String>, +rest: List<&2, String>, +st: CState, has_value: Bool, is_help: Bool) -> CState:
  match st:
    case CState{+a, +sub, +c, +d, +e, +f, +g, +h2, +i, +j, +k}:
      match is_help:
        case True{}:
          pick_help_kind(st, String.eq(sub, "decide"), String.eq(sub, "stdio"))
        case False{}:
          plan_config(h, v, t, rest, st, has_value, String.eq(h, "--config"))

def step_token(+h: String, +v: String, +t: List<&2, String>, +rest: List<&2, String>, +st: CState, has_value: Bool) -> CState:
  plan_help(h, v, t, rest, st, has_value, String.eq(h, "--help"))

# The walk itself: the fuel shrinks first (pattern-bound), the state after
# it is a fresh value each iteration. Each step consumes at least one
# token; a stopped walk leaves args empty, so the next iteration returns.
def walk_args(fuel: Nat, +st: CState) -> CState:
  match fuel:
    case 0n:
      st
    case 1n+p:
      match st:
        case CState{+a, +b, +c, +d, +e, +f, +g, +h, +i, +j, +args}:
          match args:
            case Nil{}:
              st
            case Con{h, t}:
              match t:
                case Con{v, rest}:
                  walk_args(p, step_token(h, v, t, rest, st, True{}))
                case Nil{}:
                  walk_args(p, step_token(h, "", t, Nil{}, st, False{}))

# ---- validation (pure; only sets err) ----

def check_query(+st: CState, missing: Bool) -> CState:
  match missing:
    case True{}:
      set_err(st, "decide needs a <query> argument")
    case False{}:
      st

# --bool with an empty confidence token (only reachable via an empty argv
# value): the FFI reserves "" for "no threshold", so an explicit --bool
# must carry a nonempty confidence or the turn is a usage error here.
def check_bool_threshold(+st: CState, missing: Bool) -> CState:
  match missing:
    case True{}:
      set_err(st, "--bool needs a value: --bool <confidence>")
    case False{}:
      st

def validate_decide(+st: CState) -> CState:
  match st:
    case CState{+a, +b, +c, +json, +bool_mode, +threshold, +query, +g, +h, +i, +j}:
      match json bool_mode:
        case True{} True{}:
          set_err(st, "both --json and --bool given; pick one")
        case True{} False{}:
          check_query(st, String.is_empty(query))
        case False{} True{}:
          check_bool_threshold(check_query(st, String.is_empty(query)), String.is_empty(threshold))
        case False{} False{}:
          set_err(st, "decide needs --json or --bool")

def check_stdio_route(+st: CState, missing: Bool) -> CState:
  match missing:
    case True{}:
      set_err(st, "stdio needs --route <name>")
    case False{}:
      st

def validate_stdio(+st: CState) -> CState:
  match st:
    case CState{+a, +b, +route, +json, +bool_mode, +f, +g, +h2, +i, +j, +k}:
      match json bool_mode:
        case True{} True{}:
          set_err(st, "stdio takes no --json or --bool")
        case True{} False{}:
          set_err(st, "stdio takes no --json or --bool")
        case False{} True{}:
          set_err(st, "stdio takes no --json or --bool")
        case False{} False{}:
          check_stdio_route(st, String.is_empty(route))

def check_sub(+st: CState, is_decide: Bool, is_stdio: Bool) -> CState:
  match is_decide is_stdio:
    case True{} False{}:
      validate_decide(st)
    case False{} True{}:
      validate_stdio(st)
    case False{} False{}:
      set_err(st, "missing subcommand (decide or stdio)")
    case True{} True{}:
      set_err(st, "missing subcommand (decide or stdio)")

def check_config(+st: CState, missing: Bool) -> CState:
  match st:
    case CState{+a, +sub, +c, +d, +e, +f, +g, +h, +i, +j, +k}:
      match missing:
        case True{}:
          set_err(st, "missing --config <absolute-path>")
        case False{}:
          check_sub(st, String.eq(sub, "decide"), String.eq(sub, "stdio"))

def check_err(+st: CState, clean: Bool) -> CState:
  match st:
    case CState{+config, +b, +c, +d, +e, +f, +g, +h, +i, +j, +k}:
      match clean:
        case False{}:
          st
        case True{}:
          check_config(st, String.is_empty(config))

def check_help(+st: CState, wants_help: Bool) -> CState:
  match st:
    case CState{+a, +b, +c, +d, +e, +f, +g, +err, +i, +j, +k}:
      match wants_help:
        case True{}:
          st
        case False{}:
          check_err(st, String.is_empty(err))

def validate(+st: CState) -> CState:
  match st:
    case CState{+a, +b, +c, +d, +e, +f, +g, +h, +wants_help, +j, +k}:
      check_help(st, wants_help)

# ---- dispatch and exits ----
# Exit policy (the only places IO.exit happens):
#   help            0
#   usage error     3
#   decide --json   0 (envelope on stdout), 3/4 on operational failure
#   decide --bool   0 allow at or above the given confidence, 1 deny,
#                   2 ask/challenge/refusal or allow below the confidence,
#                   3/4 on operational failure
#   stdio           0 (envelope on stdout), 3/4 on operational failure

def stdio_outcome(ok: Bool) -> IO(Unit):
  match ok:
    case True{}:
      do IO<Unit>:
        env : String <- Translator.message()
        Translator.emit(env)
        IO.exit(0)
    case False{}:
      do IO<Unit>:
        msg : String <- Translator.message()
        IO.print_err("decide: " ++ msg)
        code : U32 <- Translator.status()
        IO.exit(code)

def run_stdio(+st: CState) -> IO(Unit):
  match st:
    case CState{+config, +b, +route, +d, +e, +f, +g, +h, +i, +j, +k}:
      do IO<Unit>:
        ok : Bool <- Translator.run(config, route, 1, "", "")
        stdio_outcome(ok)

def decide_outcome(json: Bool, bool_mode: Bool, ok: Bool) -> IO(Unit):
  match json bool_mode ok:
    case True{} _ True{}:
      do IO<Unit>:
        env : String <- Translator.message()
        Translator.emit(env)
        IO.exit(0)
    case True{} _ False{}:
      do IO<Unit>:
        msg : String <- Translator.message()
        IO.print_err("decide: " ++ msg)
        code : U32 <- Translator.status()
        IO.exit(code)
    case False{} _ True{}:
      do IO<Unit>:
        decision : U32 <- Translator.decision()
        IO.exit(decision)
    case False{} _ False{}:
      do IO<Unit>:
        msg : String <- Translator.message()
        IO.print_err("decide: " ++ msg)
        code : U32 <- Translator.status()
        IO.exit(code)

def call_decide(+st: CState, config: String, route: String, json: Bool, bool_mode: Bool, query: String, threshold: String) -> IO(Unit):
  do IO<Unit>:
    ok : Bool <- Translator.run(config, route, 0, query, threshold)
    decide_outcome(json, bool_mode, ok)

def use_default(+st: CState, config: String, json: Bool, bool_mode: Bool, query: String, threshold: String, has: Bool) -> IO(Unit):
  match has:
    case True{}:
      do IO<Unit>:
        name : String <- Translator.message()
        call_decide(st, config, name, json, bool_mode, query, threshold)
    case False{}:
      do IO<Unit>:
        IO.print_err("decide: no --route given and the config has no defaultRoute (see --help)")
        IO.exit(3)

def pick_default(+st: CState, config: String, json: Bool, bool_mode: Bool, query: String, threshold: String, loaded: Bool) -> IO(Unit):
  match loaded:
    case False{}:
      do IO<Unit>:
        msg : String <- Translator.message()
        IO.print_err("decide: " ++ msg)
        IO.exit(3)
    case True{}:
      do IO<Unit>:
        has : Bool <- Translator.has_default()
        use_default(st, config, json, bool_mode, query, threshold, has)

def pick_route(+st: CState, +config: String, route: String, json: Bool, bool_mode: Bool, query: String, threshold: String, no_route: Bool) -> IO(Unit):
  match no_route:
    case True{}:
      do IO<Unit>:
        loaded : Bool <- Translator.default_route(config)
        pick_default(st, config, json, bool_mode, query, threshold, loaded)
    case False{}:
      call_decide(st, config, route, json, bool_mode, query, threshold)

def run_decide(+st: CState) -> IO(Unit):
  match st:
    case CState{+config, +b, +route, +json, +bool_mode, +threshold, +query, +g, +h, +i, +j}:
      pick_route(st, config, route, json, bool_mode, query, threshold, String.is_empty(route))

def dispatch_sub(+st: CState, is_stdio: Bool) -> IO(Unit):
  match is_stdio:
    case True{}:
      run_stdio(st)
    case False{}:
      run_decide(st)

def dispatch_err(+st: CState, clean: Bool) -> IO(Unit):
  match st:
    case CState{+a, +sub, +c, +d, +e, +f, +g, +err, +i, +j, +k}:
      match clean:
        case False{}:
          do IO<Unit>:
            IO.print_err("decide: " ++ err ++ " (see --help)")
            IO.exit(3)
        case True{}:
          dispatch_sub(st, String.eq(sub, "stdio"))

def dispatch_help(+st: CState, wants_help: Bool) -> IO(Unit):
  match st:
    case CState{+a, +b, +c, +d, +e, +f, +g, +err, +i, +help_kind, +k}:
      match wants_help:
        case True{}:
          do IO<Unit>:
            Translator.help(help_kind)
            IO.exit(0)
        case False{}:
          dispatch_err(st, String.is_empty(err))

def dispatch(st: CState) -> IO(Unit):
  match st:
    case CState{+a, +b, +c, +d, +e, +f, +g, +h, +wants_help, +j, +k}:
      dispatch_help(st, wants_help)

def data_args(xs: List<String>) -> List<&2, String>:
  match xs:
    case Nil{}:
      Nil{}
    case Con{h, t}:
      Con{h, data_args(t)}

def drop_converted(+xs: List<&2, String>) -> IO(Unit):
  dispatch(validate(walk_args(Nat.add(1n, List.length(&2, String, xs)), set_args(empty_state(), xs))))

def drop_program(args: List<String>) -> IO(Unit):
  match args:
    case Nil{}:
      dispatch(validate(walk_args(0n, empty_state())))
    case Con{h, t}:
      drop_converted(data_args(t))

def main() -> IO(Unit):
  do IO<Unit>:
    args : List<String> <- IO.args()
    drop_program(args)
