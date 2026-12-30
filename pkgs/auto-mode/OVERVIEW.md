# Auto Mode

Auto Mode evaluates agent permission requests with deterministic rules and, optionally, a decision provider. It can answer routine requests, leave sensitive requests for the user, and issue bounded challenges that require a new justification for the exact same request.

The default mode is `off`, which does not answer requests or call a provider.

## Modes and decision order

- `observe` dry-runs the deterministic `rules` path and writes audit entries. It never calls a provider, answers a request, or creates or consumes preapprovals or challenges.
- `rules` uses only hard-deny, always-ask, preapproval, and allowlist rules. It never calls a provider.
- `auto` applies deterministic rules first, then calls the configured provider.

Only permission requests whose kind is `tool` are evaluated. Question, plan, mode, and other prompt types are ignored without audits, responses, or provider calls.

Shell payloads can carry the command in `input.command` or `input.cmd`, or in a non-MCP tool name such as `bash: <command>` with empty input. Both forms normalize to the same exact command and tool fingerprint. Auto Mode can evaluate only requests Paseo emits; a harness auto-approval that happens before a permission request exists is invisible to this plugin and cannot be discovered or gated here.

The decision order is: hard-deny rule, existing human denial, always-ask rule, matching unexpired preapproval, allowlist rule, rules-mode pending result, then provider classification in `auto` mode. Hard-deny, always-ask, and human-denial decisions cannot be overridden by a challenge or preapproval. Simple `ssh hostname command` requests use the stripped remote command for hard-deny, always-ask, allowlist, and provider evaluation; hard-deny and always-ask also match the original full command. Interactive and unsupported SSH gates sit after preapproval. Direct registration skips those gates so an exact allowing rule or provider decision can create a preapproval for those forms.

Provider errors, refusals, malformed responses, low confidence, and insufficient margin leave the real request pending. When a provider supplies option probabilities, Auto Mode thresholds the selected option's raw probability and its margin over the next option, not the normalized confidence field. A canonical result containing only decision and confidence is evaluated using confidence alone, so no margin check applies.

Background agents default to `off` unless their own metadata explicitly selects a mode.

## Settings and per-agent controls

The host settings screen edits the route dropdown and the score thresholds: allow, deny, challenge, and minimum margin, and offers the Test decide action. Route definitions, models, endpoints, and credentials are built into the `decide` binary, not Paseo settings; the route dropdown is populated from `decide-routes --json`. The rest of the plugin settings document — mode, bridge, the `decide` command/route, context, timeout, challenge limits, expiry times, and rule patterns — is seeded externally (for example by Nix) or edited in the stored settings document. Default thresholds are 0.90 for allow, 0.95 for deny, and 0.70 for challenge, with a 0.20 minimum margin when option probabilities are present. The default provider timeout is 12 seconds. Preapprovals default to 300 seconds and challenges to 900 seconds. The shared budget for direct provider attempts and issued challenge rounds defaults to two per fingerprint per challenge-TTL window.

Per-agent metadata supports these keys:

- `auto-mode/mode`: `off`, `observe`, `rules`, `auto`, or `null` to remove the override.
- `auto-mode/context`: additional string context for that agent.

Legacy `auto-mode/ssh-hosts` and `auto-mode/ssh-discovered/*` keys are ignored and never written. Existing values are left untouched.

The composer pill shows the effective mode and edits these per-agent controls. It appears only on visible agent tabs; hidden background agents require these metadata keys to be set through Paseo's agent API or another configuration surface.

## SSH remote-command stripping

Every simple `ssh hostname command` has the hostname prefix removed and the remote command evaluated with the local hard-deny, always-ask, allowlist, and provider rules. There is no host allowlist or discovery, and the plugin does not read or write SSH host metadata or `~/.ssh/config`. Simple aliases and `user@hostname` forms are accepted; options, whitespace, and shell characters in the hostname make the form unsupported.

Hard-deny and always-ask patterns also match the original full command. The classifier receives the remote command as the request summary, plus the hostname and remote command as SSH context. The full original command, cwd, and tool fingerprint remains the identity for human denials, preapprovals, and challenges.

Unquoted and double-quoted remote commands reject shell expansion and control syntax so the plugin does not evaluate text that the local shell changed. A single-quoted whole remote command preserves that syntax for evaluation; embedded single quotes and more complex quoting are unsupported. Simple matching quotes around the whole remote command are removed before evaluation.

Plain interactive SSH and unsupported option forms stay pending unless an exact preapproval explicitly allows them. For those forms, direct registration evaluates the full original command, so an exact allowlist rule or provider decision can create that preapproval; without one, they remain pending. Observe mode records these evaluations without answering.

Allowlist patterns written for a full `ssh hostname command` line do not match a recognized remote command; rewrite them against the remote command. Full-command hard-deny and always-ask patterns still match the original line. Exact preapprovals continue to use the full original fingerprint.

## Providers and credentials

The plugin is deliberately provider-agnostic: it invokes the `decide` binary and treats its canonical envelope as the classification result. Provider support lives in `decide`, whose routes are hard-coded: SenseNova Decision (`sensenova`), Parallel Decisions (`parallel`), SubQ Snap (`subq`), a generic native decision API (`decision-api`), OpenAI-compatible chat completions (`openai-chat`), and NVIDIA NIM routes (`nvidia-pplx-decider`, `nvidia-nemotron-decision`, `nvidia-nemotron-super`). The plugin selects one route; credentials are read from absolute dotfiles outside Paseo settings. The settings envelope is version 4: stored v1/v2/v3 documents are migrated by removing the old provider map and active provider selection, dropping the removed configPath field, and carrying over an active stdio decide config as the single `decide` block (or using the default `decide` block for HTTP configs).

## Decide binary

The plugin always runs the `decide` binary as a child process; no daemon or listener is required. The command must be an absolute path. Route definitions are hard-coded in the binary; the plugin lists them with `decide-routes --json` for the dropdown and passes the selected route explicitly to `decide-stdio --route <route>`. One child is spawned per classification, with no shell and an empty environment. Because the environment is empty, a script command must start with an absolute shebang; `#!/usr/bin/env <interpreter>` cannot resolve without a PATH. The request is written to the child's stdin as JSON with `state`, `instructions`, and `timeoutMs`. A successful child writes one JSON envelope with `route`, `upstream`, `model`, `decision`, `confidence`, `margin`, `probabilities`, `justification`, and `refusal` to stdout, bounded at 2 MiB; stderr is accepted up to a 64 KiB bound, and a short redacted excerpt is included in error messages. A result is invalid unless it contains a recognized decision and a finite confidence from 0 through 1. When probabilities are present, the selected raw probability must match confidence and the margin must be consistent. Results without probabilities are evaluated using confidence alone and have no margin check. The envelope route must equal the configured route; mismatches are errors. When the timeout expires, the plugin kills the child immediately with SIGKILL. Any error, including a spawn failure, a nonzero exit or a signal termination, invalid JSON, an invalid envelope, inconsistent result fields, or a stdout overflow, leaves the request pending.

The decide binary reads its own credentials from absolute dotfiles outside Paseo settings, and no dedicated-user isolation is claimed for it.

## Data sent and stored

Before a provider call, Auto Mode recursively redacts credentials and sensitive keys. The provider receives the exact request summary and fingerprint, configured host and per-agent context, and optional agent metadata. For a recognized SSH remote command, the summary is the stripped remote command and separate SSH context identifies the hostname; the fingerprint still represents the full original request. Recent transcript entries are disabled by default. When enabled, the entry count and total context character budget are configurable; the default budget is 20,000 characters.

Audit entries are stored in the plugin's bounded recent-decision list and can be appended to the agent's Paseo timeline. Entries carry `route` and `upstream` as additive metadata with null defaults, populated from the decide response envelope, so timeline entries written before these fields existed remain valid. Observed timeline cards start collapsed with a one-line summary and expand on tap; other outcomes remain expanded. Do not enable transcript inclusion or `auto` mode on agents whose contents must not leave the local host, because provider calls send the selected context to the configured external service. Timeline audits stay in Paseo but can be visible to connected clients.

Preapprovals, challenges, human-denial records, pending-request tracking, and the recent-decision list are in memory. They are bounded and reset when the plugin process stops or reloads. Settings, per-agent metadata, and timeline entries follow Paseo's own persistence behavior.

## Preapproval bridge

The native tool is `auto_mode_preapprove`. The MCP server is `auto-mode`, with tool `preapprove`. The bridge setting is `off`, `auto`, `native`, or `mcp`; `auto` prefers MCP when the agent supports it and otherwise uses the native tool.

The bridge registers intent only. It never executes the requested command. Shell fingerprints require an exact command and cwd, with an optional tool wildcard. Non-shell fingerprints require the exact tool name and stably serialized input. Preapprovals are single-use by default and expire using real state checks. Reuse requires explicit `singleUse: false`, and requested TTL is capped by the host's preapproval TTL setting.

A challenge is scoped to one agent and fingerprint. A revision with a different command, cwd, tool, input, or agent is rejected. Concurrent revisions cannot reuse one challenge, and a final result consumes the challenge so it cannot be replayed to farm approvals. Direct registrations that reach a provider consume one slot in a fixed per-agent and fingerprint budget, regardless of outcome. Issued challenge rounds consume the same budget without double-counting; deterministic rules and observe consume none. Normal permission evaluations are separate unless they issue a challenge. After the cap, direct registrations and new challenges for that fingerprint stay pending until the window expires.

The MCP bridge uses a loopback-only HTTP listener inside the plugin server and a stdio proxy for the agent. Each agent receives a token derived from a random plugin-local master secret. The master secret is not sent to agent processes, and the listener and connections are closed during plugin cleanup.

## Requirements and limits

Paseo 0.22.3 or newer is required. Plugin server code is trusted and unsandboxed, with access to the daemon machine. Rule patterns are regular expressions, not a shell parser. Automatic decisions depend on the configured rules and provider, and provider-backed allowances should be tested before enabling `auto` for sensitive agents.
