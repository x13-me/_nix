# Auto Mode Paseo plugin handover

## Purpose and current state

Build a local Paseo plugin at `/home/user/slop/auto-mode` that provides Claude-auto-mode-like permission classification, deterministic safeguards, configurable decision providers, context and justification controls, and a native/MCP preapproval bridge.

This is an incomplete local scaffold. It is not installed, not running, and not verified working. Do not claim otherwise.

- Paseo CLI and SDK version: `0.22.3`.
- The daemon's root `pluginsEnabled` was verified as `true` earlier in the session.
- `paseo plugin ls` returned no installed plugins at that time.
- The user authorized design and local construction, not global installation or reload. Do not run `paseo plugin install`, `paseo plugin reload`, or change daemon configuration without a new explicit authorization.
- The current Paseo workspace was renamed to `Paseo Plugin` and verified. The agent title was also renamed to `Paseo Plugin`; the user noticed the agent/workspace distinction.

## User constraints that remain active

- Use she/her pronouns for the user. No emoji anywhere. No filler or pleasantries. Lead with evidence and report failures plainly.
- One shell command per call. Pipes are acceptable; do not batch independent commands with `;`.
- Use `rmz`, never `rm`, for deletion. Read before deleting or overwriting.
- Never paste secrets into chat. Do not read `~/.vibe/.env`, `~/.paseo/provider-secrets.json`, `~/.paseo/daemon-keypair.json`, or `~/.paseo/cli-client-id`.
- Never add AI attribution, `Co-Authored-By`, or generation notices.
- Do not bypass a tool denial or self-grant permissions. A repeated identical call is only acceptable when the tool explicitly says repetition will surface a user confirmation.
- Stop and ask on policy judgment calls. The user is terse and rejects speculation presented as fact.
- No arbitrary sleeps or timing-based assumptions. Use real events, expiry checks, and actual process states.
- Verify load-bearing facts against the filesystem or live tools. Prose and prior summaries drift.

## Settled product decisions

1. Modes: `off`, `observe`, `rules`, `auto`.
   - Default is `off`.
   - `observe` records audits and never answers.
   - `rules` uses only deterministic allow/ask/hard-deny rules.
   - `auto` adds model classification after deterministic rules.
   - Background agents default to off unless their own metadata explicitly overrides the mode.
2. Per-agent metadata overrides:
   - `auto-mode/mode`: `off`, `observe`, `rules`, `auto`, or null to remove the override.
   - `auto-mode/context`: additional string context or null.
3. Providers:
   - The plugin is provider-agnostic and invokes the `decide` binary over stdio.
   - `decide` handles all provider families: SenseNova Decision, Parallel Decisions, SubQ Snap, a generic native decision API using the same question schema, NVIDIA NIM decision and chat models, and OpenAI-compatible chat completions returning structured JSON.
   - Route definitions live in the decide binary; the plugin selects one route from a dropdown populated by `decide-routes --json`. Credentials live in absolute dotfiles outside the Paseo plugin settings.
4. Context controls:
   - Static host context and per-agent context.
   - Optional agent metadata.
   - Optional recent transcript, off by default.
   - Configurable transcript entry count and total context character budget.
   - Recursive secret redaction before any provider call.
5. Challenge loop: the user explicitly selected **bounded auto-approval**.
   - The classifier can return `challenge` with a reason.
   - The agent answers through the preapproval tool using the same exact request, the `challengeId`, and new justification.
   - Default maximum is two challenge rounds.
   - A successful revision can create a single-use expiring approval for the exact request.
   - Hard-deny, always-ask, and human-denial decisions can never be overridden.
6. Preapproval bridge:
   - Native agent tool named `auto_mode_preapprove`.
   - MCP server named `auto-mode`, tool named `preapprove`.
   - Bridge setting: `off`, `auto`, `native`, `mcp`; default `auto`.
   - The tool registers intent only. It must never execute the command itself.
7. Additional features already agreed:
   - Exact command/cwd/tool fingerprints.
   - Single-use and expiring preapprovals, bounded record counts.
   - Human denial invalidates matching loaded approvals and blocks automatic reuse.
   - Timeline audit entries and recent-decision UI.
   - Provider test action and clear-preapprovals action.
   - Settings screen and per-agent composer pill.
   - Credential environment variable or local file, never an API-key text field in chat.

## Required decision precedence

Apply this order exactly:

1. Hard-deny regex rule: deny; no challenge or preapproval can override it.
2. Existing human denial for the same agent and fingerprint: leave pending and invalidate matching preapprovals/challenges.
3. Always-ask regex rule: leave pending.
4. Matching unexpired preapproval: consume according to its single-use setting and apply its allow/deny/ask result.
5. Allowlist regex rule: allow.
6. In `rules` mode: leave pending.
7. In `auto` mode: call the classifier and apply thresholds.

Provider errors, timeouts, invalid responses, refusals, low confidence, or insufficient margin must leave the real request pending. Observe mode must not answer even when a rule would allow or deny.

Default thresholds in `shared/settings.ts`:

- Allow: `0.90`.
- Deny: `0.95`.
- Challenge: `0.70`.
- Minimum margin over the next native-choice option: `0.20`.
- Provider timeout: `12000` ms, maximum `25000` ms.
- Preapproval TTL: `300` seconds.
- Challenge TTL: `900` seconds.
- Maximum challenges: `2`.
- Recent transcript: disabled; 20 entries if enabled.
- Maximum provider context: 20,000 characters.

For native decision APIs, threshold the selected option's raw entry in `probabilities`, not the normalized `confidence` field. The normalized confidence can be high even when the raw option probability is not sufficiently high.

## Provider contracts (owned by the decide binary)

### SenseNova Decision

- Default base URL: `https://token.sensenova.ai/sensenova-decision/v1`.
- Endpoint: `POST https://token.sensenova.ai/sensenova-decision/v1/systemone` (SystemOne, not OpenAI-compatible chat).
- Auth: `Authorization: Bearer <key>`.
- Default model: `sensenova-decision`.
- Body:
  `{"model":"sensenova-decision","state":...,"questions":{"permission":{"type":"choice","instructions":"...","criteria":{"allow":"...","challenge":"...","deny":"...","ask":"..."}}}}`.
- Response: `answers.permission.choice`, `answers.permission.probabilities`, `answers.permission.confidence`, and `usage` (`input_tokens`, `output_tokens`).
- Verified live 2026-12-28 against `https://token.sensenova.ai/sensenova-decision/v1/systemone`. The docs are at `https://platform.sensenova.ai/docs` under "SenseNova Decision" (`#decision-endpoint`). The local open-source SenseNova Decision server also exposes `POST /v1/decisions` and `POST /v1/systemone` on port 18777.

### Parallel Decisions

- Default base URL: `https://api.parallel.ai/v1`.
- Endpoint: `POST {baseUrl}/decisions`.
- Auth: `x-api-key: <key>`.
- Uses the same state/questions/choice schema. No model field is required.
- A `refusal` answer must become `ask`, not an automatic allow or deny.

### SubQ Snap

- Docs: `https://docs.subq.ai/` (`Decisions API` at `https://docs.subq.ai/endpoints/decisions-api/`).
- Default base URL: `https://api.subq.ai/v1`.
- Endpoint: `POST https://api.subq.ai/v1/systemone`.
- Auth: `Authorization: Bearer <key>`; env `SUBQ_API_KEY`.
- Default model: `subq-snap-latest` (alias for `subq-snap-1.3`); model is required.
- Body: the same native state/questions choice schema as SenseNova/Parallel, plus `"store": false` so permission requests are not retained by SubQ (SubQ defaults `store` to true).
- Response: `model`, `answers.<question>.choice`, `probabilities`, `confidence`, and `usage` (`input_tokens`, `output_tokens: 0`). Choice `confidence` is normalized, not the selected raw probability; Auto Mode thresholds the raw probability from `probabilities`.
- Limits: 384K-token context, up to 16 images, 2–2,500 choice options; errors use `detail`, including 401 invalid credentials, 402 insufficient credits, 403 model not allowed, 422 validation, 429 rate limit, and 5xx/529 temporary unavailability.

### Generic decision API

- Same native schema with configurable base URL, endpoint path, model, and auth header.
- Default local preset: `http://127.0.0.1:18777/v1/decisions`, no auth.

### Regular OpenAI-compatible chat

- Endpoint: `POST {baseUrl}/chat/completions`.
- Ask for only this JSON shape:
  `{"decision":"allow|challenge|deny|ask","confidence":0..1,"justification":"..."}`.
- Optional `response_format: {"type":"json_object"}` is configurable.
- Parse `choices[0].message.content`, including text-part arrays and fenced JSON.
- Native decision providers return scores rather than written rationales; generate the audit explanation from the selected option, raw probability, margin, and matched rules. Chat providers can supply written justification.

Provider credential and URL rules are implemented in the decide binary's Rust core:

- Credential file takes precedence over environment variable when configured.
- File must be absolute after `~` expansion, be a regular file, and on POSIX must not have group/other permission bits.
- Provider URLs must be HTTPS, except HTTP on `127.0.0.1`, `localhost`, or `::1`.
- Never log credentials or authorization headers.

## Preapproval and challenge semantics to implement

1. Fingerprint shell requests by exact command, cwd, and tool name. A preapproval may use tool `*` to match any shell tool, but command and cwd must still match exactly.
2. Fingerprint non-shell requests by exact tool name and stably serialized input with sorted object keys.
3. Default preapprovals to single-use. Expiry and record limits are real state checks, not timers that fake work.
4. A challenge record is scoped to agent and fingerprint. A revision with a different command, cwd, tool, input, or agent must fail.
5. A challenge chain produces at most one final preapproval. Delete or consume the challenge after a final allow/deny/ask result so it cannot be replayed to farm approvals.
6. Return the new challenge's actual expiry in the preapproval result.
7. A human denial observed in `agent.permission.after` must be distinguished from plugin-generated responses. Track plugin-answered request IDs so the plugin does not mistake its own challenge denial for a human denial.
8. Audit every allow, deny, challenge, pending result, observation, provider error, and response failure. Do not audit secrets.

## Native and MCP bridge plan

Use `agent.open.before` to inject the bridge and append instructions when capabilities allow:

- Native: append a `defineAgentTool` definition to `request.tools` when `request.capabilities.tools` is true.
- MCP: add a stdio server to `request.mcpServers` when `request.capabilities.mcpServers` is true.
- `auto` chooses MCP when supported, otherwise native.
- Append instructions explaining exact-request preapproval and challenge revision only when `request.capabilities.appendSystemPrompt` is true.
- Reopen hooks rerun when the plugin starts or reloads; do not restart the daemon.

A workable MCP design without depending on the plugin's installed path:

- Start a loopback-only Node HTTP server inside the plugin server subprocess.
- Inject `command: process.execPath`, `args: ["-e", <inline CommonJS MCP proxy source>]`, and environment containing port, agent ID, and a per-agent token.
- Derive each agent token as HMAC of the agent ID using a random plugin-local master secret. Validate the token against the agent ID in the request body so one agent cannot use another agent's token.
- The inline proxy speaks newline-delimited JSON-RPC over stdio and supports `initialize`, `notifications/initialized`, `ping`, `tools/list`, and `tools/call`.
- `tools/call` forwards the preapproval input to the loopback HTTP server, which calls the same engine method as the native tool.
- Bind only to loopback, use random tokens, close the server and connections in plugin cleanup, and never expose the master secret to agent processes.

The permission hook may allow the preapproval tool's own permission request because that tool only registers intent. It must not allow the eventual command unless the normal policy/preapproval path allows it.

## Verified file state

| Path | State |
| --- | --- |
| `shared/settings.ts` | Written. Mode/provider/auth schemas, complete default settings, default hard-deny patterns, and `providerConfigFor`. |
| `shared/contracts.ts` | Written. Audit/result schemas and RPCs: `autoMode.listDecisions`, `autoMode.testProvider`, `autoMode.status`, `autoMode.clearPreapprovals`. |
| `server/policy.ts` | Written. Shell extraction, stable serialization, request/preapproval fingerprints, regex parsing, matching, redaction, truncation. |
| `server/decide.ts` | Written but has the type errors listed below. Native and chat adapters, credential loading, URL checks, timeout and JSON parsing. |
| `server/preapproval.ts` | Written. Zod preapproval input schema, native/MCP names, bridge-request matcher, tool description. |
| `server/engine.ts` | **Missing.** Two full-file write attempts were blocked by Smart Approve. No engine content was saved. |
| `index.server.ts` | Still the scaffold and imports deleted greeting modules. Must be replaced. |
| `index.client.tsx` | Still the scaffold and imports a deleted greeting component. Must be replaced. |
| `client/` | Empty at handover verification. |
| `tests/` | Missing, although `package.json` has `tsx --test tests/*.test.ts`. |
| `OVERVIEW.md` | Still the scaffold comment; replace with plain factual setup/capability/privacy documentation. |
| `paseo-plugin.json` | Updated: ID `auto-mode`, name `Auto Mode`, requirement `>=0.22.3`. |
| `package.json` | `typecheck` and `test` scripts present; `tsx` installed. |
| `node_modules/` | Present; `npm install` completed. npm reported five moderate vulnerabilities, not investigated. |

Deleted scaffold files: `client/greeting.tsx`, `client/web.ts`, `server/greeting.ts`, and `shared/greeting.ts`.

A coder child named `auto-mode-ui` was spawned in the old session to implement `client/` and `index.client.tsx`, but no UI files were present when verified. Treat UI as not done. Inspect the filesystem before duplicating any late child output.

## Verified typecheck result

Command run:

`npm --prefix /home/user/slop/auto-mode run typecheck`

It failed with return code 2:

```text
index.client.tsx(3,32): error TS2307: Cannot find module './client/greeting' or its corresponding type declarations.
index.server.ts(2,32): error TS2307: Cannot find module './server/greeting' or its corresponding type declarations.
index.server.ts(3,29): error TS2307: Cannot find module './shared/greeting' or its corresponding type declarations.
server/decide.ts(101,40): error TS2554: Expected 0 arguments, but got 1.
server/decide.ts(101,48): error TS2339: Property 'reason' does not exist on type 'AbortSignal'.
server/decide.ts(104,53): error TS2554: Expected 0 arguments, but got 1.
```

The provider errors are at:

```ts
const abort = () => controller.abort(signal?.reason);
const timeout = setTimeout(() => controller.abort(new Error("Provider request timed out.")), timeoutMs);
```

Use the runtime-supported no-argument `controller.abort()` form or update the configured library/types deliberately. Do not silence the errors with casts.

No tests have run. No plugin install or reload has been attempted.

## Engine-write blocker and interrupted decision

Two identical attempts to write `server/engine.ts` were automatically denied by Smart Approve. The old agent then asked whether to split the engine into modules, retry the full file, or pause. That question was interrupted by the client, and the user requested this handover instead.

The interruption is **not** approval of any option. Do not retry the same blocked write blindly and do not route around the denial. A new agent scoped to `/home/user/slop` should surface the blocker and get explicit direction before security-sensitive engine writes. Splitting into smaller reviewable modules was the old agent's recommendation, not a user-approved decision.

## Recommended continuation order

1. Read every existing source file before editing it. Check whether the UI child produced any late files.
2. Fix the three verified provider abort/type errors.
3. Replace both stale entry points as part of the real implementation; do not recreate greeting files.
4. Get explicit direction on the engine-write blocker, then implement the decision engine according to the precedence and challenge semantics above. Smaller modules are easier to review: evaluation, preapproval/challenge state, transcript/context construction, and auditing.
5. Implement `index.server.ts`: register settings, all four RPCs, permission before/after hooks, session-open bridge injection, native tool, MCP server lifecycle, and cleanup.
6. Implement the client settings screen, timeline renderer, composer pill, and Command Center settings item using the existing shared contracts.
7. Add tests before installation. At minimum cover:
   - Hard deny beats allowlist, model, challenge, and preapproval.
   - Always-ask and human denial cannot be overridden.
   - Human denial invalidates a matching loaded preapproval.
   - Command, cwd, tool, and non-shell input mismatches do not match.
   - Single-use consumption, reuse only when explicitly enabled, and expiry.
   - Challenge agent/fingerprint scoping, maximum rounds, final-chain consumption, and correct expiry.
   - Observe never answers; rules never calls a provider.
   - Provider error, refusal, malformed JSON, low confidence, and low margin leave pending.
   - Native thresholds use raw option probability.
   - Secret redaction and transcript-off default.
   - MCP agent-token scoping and JSON-RPC method handling.
8. Replace `OVERVIEW.md` with setup, capabilities, data-sent, credential, and limitation facts. Do not put installation commands in `OVERVIEW.md`.
9. Run `npm --prefix /home/user/slop/auto-mode run typecheck` and `npm --prefix /home/user/slop/auto-mode test` as separate commands. Read the outputs and report them faithfully.
10. Only after local verification, ask the user whether she authorizes installation and reload. Do not enable, install, or reload globally on your own initiative.

## SDK facts verified against the installed 0.22.3 types

- `server.addHook("agent.permission.before", async (event, context) => ...)`; event is `{agent, request}`.
- Answer with `context.paseo.agents.ref(agent.id).respondToPermission({requestId, response})`.
- `agent.permission.after` receives `{agent, requestId, resolution}`.
- `agent.open.before` is waiting and can replace `tools`, `mcpServers`, `appendSystemPrompt`, and `env`. `request.capabilities` is read-only.
- `defineAgentTool` executes with `{agent, paseo, notifications, signal}`.
- MCP configs support stdio `command`/`args`/`env` and HTTP `url`/`headers`.
- Timeline append requires `{type:"plugin", id, kind, version, data}`; `pluginId` is omitted.
- Settings use `defineSettings`, `server.registerSettings`, client `useSettings`, and `client.addSettingsScreen`.
- Client UI must use React Native primitives and theme colors. No DOM or HTML outside a dedicated web module.
- Plugin hooks and code are trusted and unsandboxed. Keep credentials, file access, and vendor calls in server code.

Documentation used:

- `https://paseo.sh/docs/reference/plugins.md`
- `https://paseo.sh/llms.txt`
- `https://raw.githubusercontent.com/getpaseo/paseo/main/plugin-examples/agent-tools/index.server.ts`
- `https://raw.githubusercontent.com/getpaseo/paseo/main/plugin-examples/agent-configuration/index.server.ts`
- `https://raw.githubusercontent.com/getpaseo/paseo/main/plugin-examples/lifecycle-actions/server/inspect.ts`
- `https://platform.sensenova.ai/docs` (SenseNova Decision / SystemOne endpoint)
- `https://docs.subq.ai/endpoints/decisions-api/` (SubQ Snap / SystemOne endpoint)
- `https://github.com/OpenSenseNova/SenseNova-Decision/blob/main/docs/en/api.md`
- `https://github.com/OpenSenseNova/SenseNova-Decision/blob/main/docs/en/requests.md`
- `https://docs.parallel.ai/api-reference/decisions/decisions`
- `https://code.claude.com/docs/en/auto-mode-config`
- `https://code.claude.com/docs/en/permission-modes`
