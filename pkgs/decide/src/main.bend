import Base

# The stateless permission decision translator.
#
# Bend owns the CLI shape, route selection and exit policy; translator.c
# (spliced by bend after the runtime) is the glue and libtranslator.a
# (src/rust, Rust) owns the bytes: hard-coded routes, credential files,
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
#     before any network turn, stages the thresholded decision code, and
#     never sends a real request with a bad threshold
#   - Translator.default_route stages the built-in default route name;
#     Translator.has_default tells whether a default exists
#   - Translator.routes stages the built-in route listing JSON
#   - Translator.message fetches the staged text; Translator.status and
#     Translator.decision fetch the staged codes
#   - statuses are structured integers; error categories are never
#     inferred from message text

# ---- the effects (each def imports the same glue pair) ----

def Translator.help(kind: String) -> IO(Unit):
  import "./translator.c"
  import "./translator.js"

def Translator.default_route() -> IO(Bool):
  import "./translator.c"
  import "./translator.js"

def Translator.has_default() -> IO(Bool):
  import "./translator.c"
  import "./translator.js"

def Translator.routes() -> IO(Bool):
  import "./translator.c"
  import "./translator.js"

def Translator.run(route: String, mode: U32, query: String, threshold: String) -> IO(Bool):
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

type CState is Data:
  CState{sub: String, route: String, json: Bool, bool_mode: Bool, threshold: String, query: String, err: String, wants_help: Bool, help_kind: String, args: List<&2, String>}

def empty_state() -> CState:
  CState{"decide", "", False{}, False{}, "", "", "", False{}, "", Nil{}}

# ---- CState setters (match the record, rebuild one field) ----

def set_sub(+st: CState, sub: String) -> CState:
  match st:
    case CState{+a, +b, +c, +d, +e, +f, +g, +h, +i, +j}:
      CState{sub, b, c, d, e, f, g, h, i, j}

def set_route(+st: CState, route: String) -> CState:
  match st:
    case CState{+a, +b, +c, +d, +e, +f, +g, +h, +i, +j}:
      CState{a, route, c, d, e, f, g, h, i, j}

def set_json(+st: CState) -> CState:
  match st:
    case CState{+a, +b, +c, +d, +e, +f, +g, +h, +i, +j}:
      CState{a, b, True{}, d, e, f, g, h, i, j}

def set_bool_mode(+st: CState) -> CState:
  match st:
    case CState{+a, +b, +c, +d, +e, +f, +g, +h, +i, +j}:
      CState{a, b, c, True{}, e, f, g, h, i, j}

def set_threshold(+st: CState, threshold: String) -> CState:
  match st:
    case CState{+a, +b, +c, +d, +e, +f, +g, +h, +i, +j}:
      CState{a, b, c, d, threshold, f, g, h, i, j}

def set_query(+st: CState, query: String) -> CState:
  match st:
    case CState{+a, +b, +c, +d, +e, +f, +g, +h, +i, +j}:
      CState{a, b, c, d, e, query, g, h, i, j}

def set_err(+st: CState, err: String) -> CState:
  match st:
    case CState{+a, +b, +c, +d, +e, +f, +g, +h, +i, +j}:
      CState{a, b, c, d, e, f, err, h, i, j}

def set_help(+st: CState, kind: String) -> CState:
  match st:
    case CState{+a, +b, +c, +d, +e, +f, +g, +h, +i, +j}:
      CState{a, b, c, d, e, f, g, True{}, kind, Nil{}}

def set_args(+st: CState, args: List<&2, String>) -> CState:
  match st:
    case CState{+a, +b, +c, +d, +e, +f, +g, +h, +i, +j}:
      CState{a, b, c, d, e, f, g, h, i, args}

# ---- the argument walk ----
# Pure state transformers, dependency ordered. Each returns the next
# CState: a consumed token moves args forward, a stopper sets args to Nil.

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
def positional_other(+st: CState, +h: String, is_stdio: Bool, is_routes: Bool) -> CState:
  match is_stdio:
    case True{}:
      set_args(set_err(st, "decide-stdio takes no <query> argument; it reads its request from stdin"), Nil{})
    case False{}:
      match is_routes:
        case True{}:
          set_args(set_err(st, "decide-routes takes no positional argument"), Nil{})
        case False{}:
          set_args(set_err(st, "unexpected argument '" ++ h ++ "'"), Nil{})

# a token that is neither a flag nor an option value.
def plan_positional(+st: CState, +h: String, query: String, t: List<&2, String>, is_flag: Bool, is_decide_sub: Bool, is_stdio_sub: Bool, is_routes_sub: Bool) -> CState:
  match is_flag:
    case True{}:
      set_args(set_err(st, "unknown option '" ++ h ++ "' (see --help)"), Nil{})
    case False{}:
      match is_decide_sub:
        case True{}:
          put_query_token(st, h, String.is_empty(query), t)
        case False{}:
          positional_other(st, h, is_stdio_sub, is_routes_sub)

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
# the first, like --route does.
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
def plan_positional_token(+h: String, +v: String, +t: List<&2, String>, +rest: List<&2, String>, +st: CState, has_value: Bool, is_flag: Bool) -> CState:
  match st:
    case CState{+sub, +a, +b, +c, +d, +query, +e, +f, +g, +h2}:
      plan_positional(st, h, query, t, is_flag, String.eq(sub, "decide"), String.eq(sub, "stdio"), String.eq(sub, "routes"))

def plan_bool_token(+h: String, +v: String, +t: List<&2, String>, +rest: List<&2, String>, +st: CState, has_value: Bool, is_bool: Bool) -> CState:
  match st:
    case CState{+a, +b, +json, +c, +d, +e, +f, +g, +h2, +i}:
      match is_bool:
        case True{}:
          put_bool_mode(st, json, v, rest, has_value, String.eq(v, "--json"), String.starts_with(v, "--"))
        case False{}:
          plan_positional_token(h, v, t, rest, st, has_value, String.starts_with(h, "--"))

def plan_json(+h: String, +v: String, +t: List<&2, String>, +rest: List<&2, String>, +st: CState, has_value: Bool, is_json: Bool) -> CState:
  match st:
    case CState{+a, +b, +json, +bool_mode, +c, +d, +e, +f, +g, +h2}:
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

def plan_help(+h: String, +v: String, +t: List<&2, String>, +rest: List<&2, String>, +st: CState, has_value: Bool, is_help: Bool) -> CState:
  match st:
    case CState{+sub, +a, +b, +c, +d, +e, +f, +g, +h2, +i}:
      match is_help:
        case True{}:
          set_help(st, sub)
        case False{}:
          plan_route(h, v, t, rest, st, has_value, String.eq(h, "--route"))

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
        case CState{+a, +b, +c, +d, +e, +f, +g, +h, +i, +args}:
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
    case CState{+a, +b, +json, +bool_mode, +threshold, +query, +c, +d, +e, +f}:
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
      set_err(st, "decide-stdio needs --route <name>")
    case False{}:
      st

def validate_stdio(+st: CState) -> CState:
  match st:
    case CState{+a, +route, +json, +bool_mode, +b, +c, +d, +e, +f, +g}:
      match json bool_mode:
        case True{} True{}:
          set_err(st, "stdio takes no --json or --bool")
        case True{} False{}:
          set_err(st, "stdio takes no --json or --bool")
        case False{} True{}:
          set_err(st, "stdio takes no --json or --bool")
        case False{} False{}:
          check_stdio_route(st, String.is_empty(route))

def check_routes_extras(+st: CState, no_route: Bool, no_query: Bool) -> CState:
  match no_route:
    case True{}:
      match no_query:
        case True{}:
          st
        case False{}:
          set_err(st, "decide-routes takes no positional argument")
    case False{}:
      set_err(st, "decide-routes takes no --route")

def validate_routes(+st: CState) -> CState:
  match st:
    case CState{+a, +route, +json, +bool_mode, +b, +query, +c, +d, +e, +f}:
      match json bool_mode:
        case True{} False{}:
          check_routes_extras(st, String.is_empty(route), String.is_empty(query))
        case False{} False{}:
          set_err(st, "decide-routes needs --json")
        case True{} True{}:
          set_err(st, "decide-routes takes no --bool")
        case False{} True{}:
          set_err(st, "decide-routes takes no --bool")

def dispatch_validate(+st: CState, is_decide: Bool, is_stdio: Bool, is_routes: Bool) -> CState:
  match is_decide:
    case True{}:
      validate_decide(st)
    case False{}:
      match is_stdio:
        case True{}:
          validate_stdio(st)
        case False{}:
          match is_routes:
            case True{}:
              validate_routes(st)
            case False{}:
              set_err(st, "unknown invocation name (expected decide, decide-stdio or decide-routes)")

def check_sub(+st: CState) -> CState:
  match st:
    case CState{+sub, +a, +b, +c, +d, +e, +f, +g, +h, +i}:
      dispatch_validate(st, String.eq(sub, "decide"), String.eq(sub, "stdio"), String.eq(sub, "routes"))

def check_err(+st: CState, clean: Bool) -> CState:
  match clean:
    case False{}:
      st
    case True{}:
      check_sub(st)

def check_help(+st: CState, wants_help: Bool) -> CState:
  match st:
    case CState{+a, +b, +c, +d, +e, +f, +err, +g, +h, +i}:
      match wants_help:
        case True{}:
          st
        case False{}:
          check_err(st, String.is_empty(err))

def validate(+st: CState) -> CState:
  match st:
    case CState{+a, +b, +c, +d, +e, +f, +g, +wants_help, +h, +i}:
      check_help(st, wants_help)

# ---- dispatch and exits ----
# Exit policy (the only places IO.exit happens):
#   help            0
#   usage error     3
#   routes --json   0 (listing on stdout), 3 on local failure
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
    case CState{+a, +route, +b, +c, +d, +e, +f, +g, +h, +i}:
      do IO<Unit>:
        ok : Bool <- Translator.run(route, 1, "", "")
        stdio_outcome(ok)

def run_routes(+st: CState) -> IO(Unit):
  do IO<Unit>:
    ok : Bool <- Translator.routes()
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

def call_decide(+st: CState, route: String, json: Bool, bool_mode: Bool, query: String, threshold: String) -> IO(Unit):
  do IO<Unit>:
    ok : Bool <- Translator.run(route, 0, query, threshold)
    decide_outcome(json, bool_mode, ok)

def use_default(+st: CState, json: Bool, bool_mode: Bool, query: String, threshold: String, has: Bool) -> IO(Unit):
  match has:
    case True{}:
      do IO<Unit>:
        name : String <- Translator.message()
        call_decide(st, name, json, bool_mode, query, threshold)
    case False{}:
      do IO<Unit>:
        IO.print_err("decide: no --route given and no built-in default route (see --help)")
        IO.exit(3)

def pick_default(+st: CState, json: Bool, bool_mode: Bool, query: String, threshold: String, loaded: Bool) -> IO(Unit):
  match loaded:
    case False{}:
      do IO<Unit>:
        msg : String <- Translator.message()
        IO.print_err("decide: " ++ msg)
        IO.exit(3)
    case True{}:
      do IO<Unit>:
        has : Bool <- Translator.has_default()
        use_default(st, json, bool_mode, query, threshold, has)

def pick_route(+st: CState, route: String, json: Bool, bool_mode: Bool, query: String, threshold: String, no_route: Bool) -> IO(Unit):
  match no_route:
    case True{}:
      do IO<Unit>:
        loaded : Bool <- Translator.default_route()
        pick_default(st, json, bool_mode, query, threshold, loaded)
    case False{}:
      call_decide(st, route, json, bool_mode, query, threshold)

def run_decide(+st: CState) -> IO(Unit):
  match st:
    case CState{+a, +route, +json, +bool_mode, +threshold, +query, +b, +c, +d, +e}:
      pick_route(st, route, json, bool_mode, query, threshold, String.is_empty(route))

def dispatch_non_decide(+st: CState, is_stdio: Bool, is_routes: Bool) -> IO(Unit):
  match is_stdio:
    case True{}:
      run_stdio(st)
    case False{}:
      match is_routes:
        case True{}:
          run_routes(st)
        case False{}:
          run_decide(st)

def dispatch_sub(+st: CState, is_decide: Bool, is_stdio: Bool, is_routes: Bool) -> IO(Unit):
  match is_decide:
    case True{}:
      run_decide(st)
    case False{}:
      dispatch_non_decide(st, is_stdio, is_routes)

def dispatch_err(+st: CState, clean: Bool) -> IO(Unit):
  match st:
    case CState{+sub, +a, +b, +c, +d, +e, +err, +f, +g, +h}:
      match clean:
        case False{}:
          do IO<Unit>:
            IO.print_err("decide: " ++ err ++ " (see --help)")
            IO.exit(3)
        case True{}:
          dispatch_sub(st, String.eq(sub, "decide"), String.eq(sub, "stdio"), String.eq(sub, "routes"))

def dispatch_help(+st: CState, wants_help: Bool) -> IO(Unit):
  match st:
    case CState{+a, +b, +c, +d, +e, +f, +err, +g, +help_kind, +h}:
      match wants_help:
        case True{}:
          do IO<Unit>:
            Translator.help(help_kind)
            IO.exit(0)
        case False{}:
          dispatch_err(st, String.is_empty(err))

def dispatch(st: CState) -> IO(Unit):
  match st:
    case CState{+a, +b, +c, +d, +e, +f, +g, +wants_help, +h, +i}:
      dispatch_help(st, wants_help)

def pick_std(name_eq: Bool, suffix: Bool) -> Bool:
  match name_eq:
    case True{}:
      True{}
    case False{}:
      suffix

def is_stdio_name(+argv0: String) -> Bool:
  pick_std(String.eq(argv0, "decide-stdio"), String.ends_with(argv0, "/decide-stdio"))

def is_routes_name(+argv0: String) -> Bool:
  pick_std(String.eq(argv0, "decide-routes"), String.ends_with(argv0, "/decide-routes"))

def pick_applet(is_stdio: Bool, is_routes: Bool) -> String:
  match is_stdio:
    case True{}:
      "stdio"
    case False{}:
      match is_routes:
        case True{}:
          "routes"
        case False{}:
          "decide"

def applet_of(+argv0: String) -> String:
  pick_applet(is_stdio_name(argv0), is_routes_name(argv0))

def data_args(xs: List<String>) -> List<&2, String>:
  match xs:
    case Nil{}:
      Nil{}
    case Con{h, t}:
      Con{h, data_args(t)}

def drop_applet(+xs: List<&2, String>, applet: String) -> IO(Unit):
  dispatch(validate(walk_args(Nat.add(1n, List.length(&2, String, xs)), set_args(set_sub(empty_state(), applet), xs))))

def drop_program(args: List<String>) -> IO(Unit):
  match args:
    case Nil{}:
      dispatch(validate(walk_args(0n, empty_state())))
    case Con{h, t}:
      drop_applet(data_args(t), applet_of(h))

def main() -> IO(Unit):
  do IO<Unit>:
    args : List<String> <- IO.args()
    drop_program(args)
