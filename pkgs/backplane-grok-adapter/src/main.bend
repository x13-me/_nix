import Base

def Adapter.start() -> IO(Unit):
  import "./adapter.c"
  import "./adapter.js"

def Adapter.push_arg(text: String) -> IO(Unit):
  import "./adapter.c"
  import "./adapter.js"

def Adapter.first_arg() -> IO(String):
  import "./adapter.c"
  import "./adapter.js"

def Adapter.is_billing() -> IO(Bool):
  import "./adapter.c"
  import "./adapter.js"

def Adapter.is_turn() -> IO(Bool):
  import "./adapter.c"
  import "./adapter.js"

def Adapter.mode_value() -> IO(String):
  import "./adapter.c"
  import "./adapter.js"

def Adapter.effort_value() -> IO(String):
  import "./adapter.c"
  import "./adapter.js"

def Adapter.model_value() -> IO(String):
  import "./adapter.c"
  import "./adapter.js"

def Adapter.effort_support(model: String, effort: String) -> IO(String):
  import "./adapter.c"
  import "./adapter.js"

def Adapter.recovery_on() -> IO(Bool):
  import "./adapter.c"
  import "./adapter.js"

def Adapter.version_line() -> IO(String):
  import "./adapter.c"
  import "./adapter.js"

def Adapter.models_text() -> IO(String):
  import "./adapter.c"
  import "./adapter.js"

def Adapter.billing_reply(line: String) -> IO(String):
  import "./adapter.c"
  import "./adapter.js"

def Adapter.read_stdin_line() -> IO(String):
  import "./adapter.c"
  import "./adapter.js"

def Adapter.guard() -> IO(String):
  import "./adapter.c"
  import "./adapter.js"

def Adapter.spawn_child() -> IO(String):
  import "./adapter.c"
  import "./adapter.js"

def Adapter.pump() -> IO(Ev):
  import "./adapter.c"
  import "./adapter.js"

def Adapter.bp_send(text: String) -> IO(Unit):
  import "./adapter.c"
  import "./adapter.js"

def Adapter.vibe_send(text: String) -> IO(Unit):
  import "./adapter.c"
  import "./adapter.js"

def Adapter.reply_result_like(req: String, payload: String) -> IO(String):
  import "./adapter.c"
  import "./adapter.js"

def Adapter.cfg_line(id: U32, config: String, session: String, value: String) -> IO(String):
  import "./adapter.c"
  import "./adapter.js"

def Adapter.recover_new_line(load_req: String) -> IO(String):
  import "./adapter.c"
  import "./adapter.js"

def Adapter.session_payload(session: String) -> IO(String):
  import "./adapter.c"
  import "./adapter.js"

def Adapter.notice_line(session: String, text: String) -> IO(String):
  import "./adapter.c"
  import "./adapter.js"

def Adapter.cancel_line(session: String) -> IO(String):
  import "./adapter.c"
  import "./adapter.js"

def Adapter.session_id_of(raw: String) -> IO(String):
  import "./adapter.c"
  import "./adapter.js"

def Adapter.model_of(raw: String) -> IO(String):
  import "./adapter.c"
  import "./adapter.js"

def Adapter.teardown(sig: U32) -> IO(String):
  import "./adapter.c"
  import "./adapter.js"

type EKind is Data:
  kBQInit{} kBQNew{} kBQLoad{} kBQModel{} kBQPrompt{} kBQOther{}
  kBRes{} kBErr{}
  kVNote{} kVQPerm{} kVQOther{}
  kVRInit{} kVRSession{} kVRModel{} kVRPrompt{} kVROther{}
  kVErrInit{} kVErrSession{} kVErrModel{} kVErrPrompt{}
  kViThink{} kViMode{} kViRecover{}
  kVxThink{} kVxMode{} kVxRecover{} kVxOther{}
  kChildExit{} kChildSign{} kSigTerm{} kSigInt{} kSigHup{} kStdinEof{}

type Ev is Data:
  Ev{kind: EKind, raw: String}

type TState is Data:
  TState{phase: String, session: String, effort: String, mode: String, prompt: String, load_raw: String, req5_raw: String, err_raw: String, was_load: Bool, recovery_on: Bool}

def set_phase(+st: TState, phase: String) -> TState:
  match st:
    case TState{+a, +b, +c, +d, +e, +f, +g, +h, +i, +j}:
      TState{phase, b, c, d, e, f, g, h, i, j}

def set_phase_prompt(+st: TState, phase: String, prompt: String) -> TState:
  match st:
    case TState{+a, +b, +c, +d, +e, +f, +g, +h, +i, +j}:
      TState{phase, b, c, d, prompt, f, g, h, i, j}

def set_load(+st: TState, load_raw: String, was_load: Bool) -> TState:
  match st:
    case TState{+a, +b, +c, +d, +e, +f, +g, +h, +i, +j}:
      TState{a, b, c, d, e, load_raw, g, h, was_load, j}

def set_req5(+st: TState, req5_raw: String) -> TState:
  match st:
    case TState{+a, +b, +c, +d, +e, +f, +g, +h, +i, +j}:
      TState{a, b, c, d, e, f, req5_raw, h, i, j}

def set_err_phase(+st: TState, err_raw: String, phase: String) -> TState:
  match st:
    case TState{+a, +b, +c, +d, +e, +f, +g, +h, +i, +j}:
      TState{phase, b, c, d, e, f, g, err_raw, i, j}

def set_session_phase(+st: TState, session: String, phase: String) -> TState:
  match st:
    case TState{+a, +b, +c, +d, +e, +f, +g, +h, +i, +j}:
      TState{phase, session, c, d, e, f, g, h, i, j}

def choose_session_phase(+st: TState, sid: String, requested: String, phase: String, no_sid: Bool, was_load: Bool) -> TState:
  match no_sid:
    case True{}:
      match was_load:
        case True{}:
          set_session_phase(st, requested, phase)
        case False{}:
          set_phase(st, phase)
    case False{}:
      set_session_phase(st, sid, phase)

def notice_text() -> String:
  "The earlier conversation could not be resumed; a new session was started."

def exit_of_code(code: Maybe<&2, U32>, base: U32) -> IO(Unit):
  match code:
    case Some{v}:
      IO.exit(U32.add(base, v))
    case None{}:
      IO.exit(1)

def exit_code(raw: String, base: U32) -> IO(Unit):
  exit_of_code(U32.read(raw), base)

def teardown_exit(sig: U32) -> IO(Unit):
  do IO<Unit>:
    rep : String <- Adapter.teardown(sig)
    IO.print_err(rep)
    IO.exit(0)

def pick_billing(l: String, ended: Bool, next: IO(Unit)) -> IO(Unit):
  match ended:
    case True{}:
      IO.exit(0)
    case False{}:
      do IO<Unit>:
        r : String <- Adapter.billing_reply(l)
        IO.write(r)
        next

def run_billing(fuel: Nat) -> IO(Unit):
  match fuel:
    case 0n:
      IO.exit(0)
    case 1n+p:
      do IO<Unit>:
        +l : String <- Adapter.read_stdin_line()
        pick_billing(l, String.is_empty(l), run_billing(p))

def pick_signal(sig: U32, session: String, no_session: Bool) -> IO(Unit):
  match no_session:
    case True{}:
      teardown_exit(sig)
    case False{}:
      do IO<Unit>:
        line : String <- Adapter.cancel_line(session)
        Adapter.vibe_send(line)
        teardown_exit(sig)

def on_signal_exit(sig: U32, +st: TState) -> IO(Unit):
  match st:
    case TState{+a, +session, +c, +d, +e, +f, +g, +h, +i, +j}:
      pick_signal(sig, session, String.is_empty(session))

def pick_kick(+st: TState, session: String, effort: String, mode: String, no_effort: Bool, next: TState -> IO(Unit)) -> IO(Unit):
  match no_effort:
    case True{}:
      do IO<Unit>:
        line : String <- Adapter.cfg_line(7, "mode", session, mode)
        Adapter.vibe_send(line)
        next(set_phase(st, "mode"))
    case False{}:
      do IO<Unit>:
        line : String <- Adapter.cfg_line(6, "thinking", session, effort)
        Adapter.vibe_send(line)
        next(set_phase(st, "think"))

def kick_chain(+st: TState, next: TState -> IO(Unit)) -> IO(Unit):
  match st:
    case TState{+a, +session, +effort, +mode, +e, +f, +g, +h, +i, +j}:
      pick_kick(st, session, effort, mode, String.is_empty(effort), next)

def pick_release(+st: TState, prompt: String, no_prompt: Bool, next: TState -> IO(Unit)) -> IO(Unit):
  match no_prompt:
    case True{}:
      next(set_phase(st, "idle-chain"))
    case False{}:
      do IO<Unit>:
        Adapter.vibe_send(prompt)
        next(set_phase_prompt(st, "prompted", ""))

def release_prompt(+st: TState, next: TState -> IO(Unit)) -> IO(Unit):
  match st:
    case TState{+a, +b, +c, +d, +prompt, +f, +g, +h, +i, +j}:
      pick_release(st, prompt, String.is_empty(prompt), next)

def pick_prompt_later(+st: TState, raw: String, phase: String, at_idle: Bool, next: TState -> IO(Unit)) -> IO(Unit):
  match at_idle:
    case True{}:
      do IO<Unit>:
        Adapter.vibe_send(raw)
        next(set_phase(st, "prompted"))
    case False{}:
      next(set_phase_prompt(st, phase, raw))

def pick_prompt(+st: TState, raw: String, +phase: String, at_chain_wait: Bool, next: TState -> IO(Unit)) -> IO(Unit):
  match at_chain_wait:
    case True{}:
      kick_chain(set_phase_prompt(st, "chain-wait", raw), next)
    case False{}:
      pick_prompt_later(st, raw, phase, String.eq(phase, "idle-chain"), next)

def on_bq_prompt(raw: String, +st: TState, next: TState -> IO(Unit)) -> IO(Unit):
  match st:
    case TState{+phase, +b, +c, +d, +e, +f, +g, +h, +i, +j}:
      pick_prompt(st, raw, phase, String.eq(phase, "chain-wait"), next)

def pick_spawn(+st: TState, raw: String, why: String, ok: Bool, next: TState -> IO(Unit)) -> IO(Unit):
  match ok:
    case True{}:
      do IO<Unit>:
        Adapter.vibe_send(raw)
        next(set_phase(st, "boot"))
    case False{}:
      do IO<Unit>:
        IO.print_err("vibe-acp: " ++ why)
        IO.exit(1)

def pick_guard(+st: TState, raw: String, +g: String, clean: Bool, next: TState -> IO(Unit)) -> IO(Unit):
  match clean:
    case True{}:
      do IO<Unit>:
        +why : String <- Adapter.spawn_child()
        pick_spawn(st, raw, why, String.is_empty(why), next)
    case False{}:
      do IO<Unit>:
        IO.print_err("Mistral Vibe can start project MCP servers or hooks outside Backplane's approval; refusing: " ++ g)
        IO.exit(1)

def on_bq_model(+raw: String, +st: TState, next: TState -> IO(Unit)) -> IO(Unit):
  match st:
    case TState{+a, +session, +c, +d, +e, +f, +g, +h, +i, +j}:
      do IO<Unit>:
        m : String <- Adapter.model_of(raw)
        line : String <- Adapter.cfg_line(5, "model", session, m)
        Adapter.vibe_send(line)
        next(set_phase(set_req5(st, raw), "model"))

def on_vr_session(+raw: String, +st: TState, next: TState -> IO(Unit)) -> IO(Unit):
  match st:
    case TState{+a, +b, +c, +d, +e, +load_raw, +g, +h, +was_load, +j}:
      do IO<Unit>:
        +sid : String <- Adapter.session_id_of(raw)
        requested : String <- Adapter.session_id_of(load_raw)
        Adapter.bp_send(raw)
        next(choose_session_phase(st, sid, requested, "chain-wait", String.is_empty(sid), was_load))

def on_vr_model(+st: TState, next: TState -> IO(Unit)) -> IO(Unit):
  match st:
    case TState{+a, +b, +c, +d, +e, +f, +req5_raw, +h, +i, +j}:
      do IO<Unit>:
        ok : String <- Adapter.reply_result_like(req5_raw, "{}")
        Adapter.bp_send(ok)
        kick_chain(st, next)

def on_vi_think(+st: TState, next: TState -> IO(Unit)) -> IO(Unit):
  match st:
    case TState{+a, +session, +c, +mode, +e, +f, +g, +h, +i, +j}:
      do IO<Unit>:
        line : String <- Adapter.cfg_line(7, "mode", session, mode)
        Adapter.vibe_send(line)
        next(set_phase(st, "mode"))

def on_vx_think(raw: String, +st: TState, next: TState -> IO(Unit)) -> IO(Unit):
  match st:
    case TState{+a, +session, +c, +mode, +e, +f, +g, +h, +i, +j}:
      do IO<Unit>:
        IO.print_err("adapter: vibe refused the thinking level: " ++ raw)
        line : String <- Adapter.cfg_line(7, "mode", session, mode)
        Adapter.vibe_send(line)
        next(set_phase(st, "mode"))

def on_vi_recover(raw: String, +st: TState, next: TState -> IO(Unit)) -> IO(Unit):
  match st:
    case TState{+a, +b, +c, +d, +e, +load_raw, +g, +h, +i, +j}:
      do IO<Unit>:
        +sid : String <- Adapter.session_id_of(raw)
        payload : String <- Adapter.session_payload(sid)
        ok2 : String <- Adapter.reply_result_like(load_raw, payload)
        Adapter.bp_send(ok2)
        chunk : String <- Adapter.notice_line(sid, notice_text())
        Adapter.bp_send(chunk)
        next(set_session_phase(st, sid, "chain-wait"))

def on_vx_recover(+st: TState, next: TState -> IO(Unit)) -> IO(Unit):
  match st:
    case TState{+a, +b, +c, +d, +e, +f, +g, +err_raw, +i, +j}:
      do IO<Unit>:
        Adapter.bp_send(err_raw)
        next(set_phase(st, "done"))

def on_v_err_session(raw: String, +st: TState, next: TState -> IO(Unit)) -> IO(Unit):
  match st:
    case TState{+a, +b, +c, +d, +e, +load_raw, +g, +h, +was_load, +recovery_on}:
      match was_load:
        case True{}:
          match recovery_on:
            case True{}:
              do IO<Unit>:
                nl : String <- Adapter.recover_new_line(load_raw)
                Adapter.vibe_send(nl)
                next(set_err_phase(st, raw, "recover"))
            case False{}:
              do IO<Unit>:
                Adapter.bp_send(raw)
                next(set_phase(st, "done"))
        case False{}:
          do IO<Unit>:
            Adapter.bp_send(raw)
            next(set_phase(st, "done"))

def handle_ev(ev: Ev, +st: TState, next: TState -> IO(Unit)) -> IO(Unit):
  match ev:
    case Ev{kind, +raw}:
      match kind:
        case kBQInit{}:
          do IO<Unit>:
            +g : String <- Adapter.guard()
            pick_guard(st, raw, g, String.is_empty(g), next)
        case kBQNew{}:
          do IO<Unit>:
            Adapter.vibe_send(raw)
            next(set_load(set_phase(st, "session"), raw, False{}))
        case kBQLoad{}:
          do IO<Unit>:
            Adapter.vibe_send(raw)
            next(set_load(set_phase(st, "session"), raw, True{}))
        case kBQModel{}:
          on_bq_model(raw, st, next)
        case kBQPrompt{}:
          on_bq_prompt(raw, st, next)
        case kBQOther{}:
          do IO<Unit>:
            IO.print_err("adapter: ignored a Backplane line: " ++ raw)
            next(st)
        case kBRes{}:
          do IO<Unit>:
            Adapter.vibe_send(raw)
            next(st)
        case kBErr{}:
          do IO<Unit>:
            Adapter.vibe_send(raw)
            next(st)
        case kVNote{}:
          do IO<Unit>:
            Adapter.bp_send(raw)
            next(st)
        case kVQPerm{}:
          do IO<Unit>:
            Adapter.bp_send(raw)
            next(st)
        case kVQOther{}:
          do IO<Unit>:
            Adapter.bp_send(raw)
            next(st)
        case kVRInit{}:
          do IO<Unit>:
            Adapter.bp_send(raw)
            next(set_phase(st, "ready"))
        case kVRSession{}:
          on_vr_session(raw, st, next)
        case kVRModel{}:
          on_vr_model(st, next)
        case kVRPrompt{}:
          do IO<Unit>:
            Adapter.bp_send(raw)
            next(set_phase(st, "done"))
        case kVROther{}:
          do IO<Unit>:
            Adapter.bp_send(raw)
            next(st)
        case kVErrInit{}:
          do IO<Unit>:
            Adapter.bp_send(raw)
            next(set_phase(st, "done"))
        case kVErrSession{}:
          on_v_err_session(raw, st, next)
        case kVErrModel{}:
          do IO<Unit>:
            Adapter.bp_send(raw)
            next(set_phase(st, "done"))
        case kVErrPrompt{}:
          do IO<Unit>:
            Adapter.bp_send(raw)
            next(set_phase(st, "done"))
        case kViThink{}:
          on_vi_think(st, next)
        case kVxThink{}:
          on_vx_think(raw, st, next)
        case kViMode{}:
          release_prompt(st, next)
        case kVxMode{}:
          do IO<Unit>:
            IO.print_err("adapter: vibe refused the approval mode: " ++ raw)
            release_prompt(st, next)
        case kViRecover{}:
          on_vi_recover(raw, st, next)
        case kVxRecover{}:
          on_vx_recover(st, next)
        case kVxOther{}:
          do IO<Unit>:
            IO.print_err("adapter: vibe error: " ++ raw)
            next(st)
        case kChildExit{}:
          exit_code(raw, 0)
        case kChildSign{}:
          exit_code(raw, 128)
        case kSigTerm{}:
          on_signal_exit(15, st)
        case kSigInt{}:
          on_signal_exit(2, st)
        case kSigHup{}:
          on_signal_exit(1, st)
        case kStdinEof{}:
          teardown_exit(15)

def turn_loop(fuel: Nat, +st: TState) -> IO(Unit):
  match fuel:
    case 0n:
      do IO<Unit>:
        IO.print_err("adapter: turn event fuel exhausted")
        rep : String <- Adapter.teardown(15)
        IO.print_err(rep)
        IO.exit(1)
    case 1n+p:
      do IO<Unit>:
        ev : Ev <- Adapter.pump()
        handle_ev(ev, st, st2 => turn_loop(p, st2))

def finish_turn(model: String, requested: String, +effective: String, mode: String, rec: Bool, reason: String) -> IO(Unit):
  do IO<Unit>:
    IO.print_err("adapter: effort model=" ++ model ++ " requested=" ++ requested ++ " effective=" ++ effective ++ " reason=" ++ reason)
    turn_loop(4294967295n, TState{"boot", "", effective, mode, "", "", "", "", False{}, rec})

def choose_low(+model: String, +requested: String, +mode: String, rec: Bool, low_yes: Bool, medium_yes: Bool, none_yes: Bool, high_yes: Bool, max_yes: Bool) -> IO(Unit):
  match low_yes:
    case True{}:
      finish_turn(model, requested, "low", mode, rec, "catalog-remap")
    case False{}:
      match medium_yes:
        case True{}:
          finish_turn(model, requested, "medium", mode, rec, "catalog-remap")
        case False{}:
          match none_yes:
            case True{}:
              finish_turn(model, requested, "none", mode, rec, "catalog-remap")
            case False{}:
              match high_yes:
                case True{}:
                  finish_turn(model, requested, "high", mode, rec, "catalog-remap")
                case False{}:
                  match max_yes:
                    case True{}:
                      finish_turn(model, requested, "max", mode, rec, "catalog-remap")
                    case False{}:
                      finish_turn(model, requested, requested, mode, rec, "no-catalog-candidate")

def choose_medium(+model: String, +requested: String, +mode: String, rec: Bool, medium_yes: Bool, high_yes: Bool, low_yes: Bool, max_yes: Bool, none_yes: Bool) -> IO(Unit):
  match medium_yes:
    case True{}:
      finish_turn(model, requested, "medium", mode, rec, "catalog-remap")
    case False{}:
      match high_yes:
        case True{}:
          finish_turn(model, requested, "high", mode, rec, "catalog-remap")
        case False{}:
          match low_yes:
            case True{}:
              finish_turn(model, requested, "low", mode, rec, "catalog-remap")
            case False{}:
              match max_yes:
                case True{}:
                  finish_turn(model, requested, "max", mode, rec, "catalog-remap")
                case False{}:
                  match none_yes:
                    case True{}:
                      finish_turn(model, requested, "none", mode, rec, "catalog-remap")
                    case False{}:
                      finish_turn(model, requested, requested, mode, rec, "no-catalog-candidate")

def choose_high(+model: String, +requested: String, +mode: String, rec: Bool, high_yes: Bool, max_yes: Bool, medium_yes: Bool, low_yes: Bool, none_yes: Bool) -> IO(Unit):
  match high_yes:
    case True{}:
      finish_turn(model, requested, "high", mode, rec, "catalog-remap")
    case False{}:
      match max_yes:
        case True{}:
          finish_turn(model, requested, "max", mode, rec, "catalog-remap")
        case False{}:
          match medium_yes:
            case True{}:
              finish_turn(model, requested, "medium", mode, rec, "catalog-remap")
            case False{}:
              match low_yes:
                case True{}:
                  finish_turn(model, requested, "low", mode, rec, "catalog-remap")
                case False{}:
                  match none_yes:
                    case True{}:
                      finish_turn(model, requested, "none", mode, rec, "catalog-remap")
                    case False{}:
                      finish_turn(model, requested, requested, mode, rec, "no-catalog-candidate")

def choose_candidates(+model: String, +requested: String, +mode: String, rec: Bool, none_yes: Bool, low_yes: Bool, medium_yes: Bool, high_yes: Bool, max_yes: Bool, req_low: Bool, req_medium: Bool, req_high: Bool) -> IO(Unit):
  match req_low:
    case True{}:
      choose_low(model, requested, mode, rec, low_yes, medium_yes, none_yes, high_yes, max_yes)
    case False{}:
      match req_medium:
        case True{}:
          choose_medium(model, requested, mode, rec, medium_yes, high_yes, low_yes, max_yes, none_yes)
        case False{}:
          match req_high:
            case True{}:
              choose_high(model, requested, mode, rec, high_yes, max_yes, medium_yes, low_yes, none_yes)
            case False{}:
              finish_turn(model, requested, requested, mode, rec, "unsupported-request")

def query_candidates(+model: String, +requested: String, +mode: String, rec: Bool) -> IO(Unit):
  do IO<Unit>:
    none_support : String <- Adapter.effort_support(model, "none")
    low_support : String <- Adapter.effort_support(model, "low")
    medium_support : String <- Adapter.effort_support(model, "medium")
    high_support : String <- Adapter.effort_support(model, "high")
    max_support : String <- Adapter.effort_support(model, "max")
    choose_candidates(model, requested, mode, rec, String.eq(none_support, "yes"), String.eq(low_support, "yes"), String.eq(medium_support, "yes"), String.eq(high_support, "yes"), String.eq(max_support, "yes"), String.eq(requested, "low"), String.eq(requested, "medium"), String.eq(requested, "high"))

def choose_requested(+model: String, +requested: String, +mode: String, rec: Bool, unknown: Bool, supported: Bool) -> IO(Unit):
  match unknown:
    case True{}:
      finish_turn(model, requested, requested, mode, rec, "catalog-unavailable")
    case False{}:
      match supported:
        case True{}:
          finish_turn(model, requested, requested, mode, rec, "catalog-supported")
        case False{}:
          query_candidates(model, requested, mode, rec)

def start_turn(+requested: String, +mode: String, rec: Bool, no_effort: Bool) -> IO(Unit):
  match no_effort:
    case True{}:
      turn_loop(4294967295n, TState{"boot", "", requested, mode, "", "", "", "", False{}, rec})
    case False{}:
      do IO<Unit>:
        +model : String <- Adapter.model_value()
        +support : String <- Adapter.effort_support(model, requested)
        choose_requested(model, requested, mode, rec, String.eq(support, "unknown"), String.eq(support, "yes"))

def run_turn() -> IO(Unit):
  do IO<Unit>:
    +effort : String <- Adapter.effort_value()
    mode : String <- Adapter.mode_value()
    rec : Bool <- Adapter.recovery_on()
    start_turn(effort, mode, rec, String.is_empty(effort))

def push_args(xs: List<String>) -> IO(Unit):
  match xs:
    case Nil{}:
      IO.pure(Unit, Unit{})
    case Con{h, t}:
      do IO<Unit>:
        Adapter.push_arg(h)
        push_args(t)

def on_turn_flag(is_t: Bool) -> IO(Unit):
  match is_t:
    case True{}:
      run_turn()
    case False{}:
      do IO<Unit>:
        IO.print_err("unknown invocation; this executable impersonates grok for Backplane")
        IO.exit(2)

def on_billing_flag(p3: Bool) -> IO(Unit):
  match p3:
    case True{}:
      run_billing(4294967295n)
    case False{}:
      do IO<Unit>:
        is_t : Bool <- Adapter.is_turn()
        on_turn_flag(is_t)

def fetch_billing_flag() -> IO(Unit):
  do IO<Unit>:
    p3 : Bool <- Adapter.is_billing()
    on_billing_flag(p3)

def pick_update(+a1: String, is_update: Bool) -> IO(Unit):
  match is_update:
    case True{}:
      do IO<Unit>:
        IO.print_err("adapter updates are unsupported; update the package that installed it")
        IO.exit(2)
    case False{}:
      fetch_billing_flag()

def dispatch_update(+a1: String) -> IO(Unit):
  pick_update(a1, String.eq(a1, "update"))

def pick_login(+a1: String, is_login: Bool) -> IO(Unit):
  match is_login:
    case True{}:
      do IO<Unit>:
        IO.print_err("sign in once with `vibe --setup`")
        IO.exit(2)
    case False{}:
      dispatch_update(a1)

def dispatch_login(+a1: String) -> IO(Unit):
  pick_login(a1, String.eq(a1, "login"))

def pick_models(+a1: String, is_models: Bool) -> IO(Unit):
  match is_models:
    case True{}:
      do IO<Unit>:
        m : String <- Adapter.models_text()
        IO.write(m)
        IO.exit(0)
    case False{}:
      dispatch_login(a1)

def dispatch_models(+a1: String) -> IO(Unit):
  pick_models(a1, String.eq(a1, "models"))

def pick_first(+a1: String, is_ver: Bool) -> IO(Unit):
  match is_ver:
    case True{}:
      do IO<Unit>:
        v : String <- Adapter.version_line()
        IO.write(v)
        IO.exit(0)
    case False{}:
      dispatch_models(a1)

def dispatch_first(+a1: String) -> IO(Unit):
  pick_first(a1, String.eq(a1, "--version"))

def main() -> IO(Unit):
  do IO<Unit>:
    Adapter.start()
    args : List<String> <- IO.args()
    push_args(args)
    a1 : String <- Adapter.first_arg()
    dispatch_first(a1)
