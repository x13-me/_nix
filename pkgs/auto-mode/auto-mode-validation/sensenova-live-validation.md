# SenseNova live validation

Note: the translator package was later renamed to `decide` and re-validated; see `vendored-decide-validation.md`. Store paths and binary names below are from the pre-rename build.

Date: 2026-12-28 (UTC)
Host: soysauce (x86_64-linux)
Paseo: 0.22.3
Plugin directory: `/home/user/slop/auto-mode`
Real translator binary: `/nix/store/958ayxh523b0kli59gsvg6yiil14dg61-decision-translator-0.1.0/bin/decision-translator`
Real translator sha256: `5cdc7a2024fd16163835c24567e3e2d4fa476971c8f5fb5bfd343614617739ba`
SenseNova credential: `/home/user/slop/auto-mode/tmp/isolated/sensenova.key` (mode 0600; contents not printed anywhere). A scan of `tmp/isolated` and `auto-mode-validation` found the key text only in that file.

## Conclusion

SenseNova works end-to-end with the real translator and the plugin through the hosted SystemOne endpoint:

```
POST https://token.sensenova.ai/sensenova-decision/v1/systemone
```

with `Authorization: Bearer <key>`, model `sensenova-decision`, and the native `{model, state, questions}` body.

Verified live:
- Direct real translator call against SystemOne returned `allow`, `confidence: 0.9994907379150392`, `margin: 0.9990179006999825`, and a full `probabilities` object.
- Through the plugin inside the isolated daemon, `auto-mode.test-provider` returned `ok: true`, route `sensenova`, upstream `sensenova`, model `sensenova-decision`, `allow`, confidence `0.96198970079422`.
- A real permission request (`MockLongOptions` from the development `mock` provider) was allowed by the plugin with `outcome: "allowed"`, confidence `0.918107807636261`, margin `0.8378844410181046`; `paseo permit ls --json` returned `[]` and the agent became idle.
- The plugin's built-in SenseNova HTTP transport also works when configured with base URL `https://token.sensenova.ai/sensenova-decision/v1` and endpoint path `/systemone`: `ok: true`, `allow`, confidence `0.9596595764160156`.

The earlier failures were caused by using the wrong base URL and path. `https://token.sensenova.ai/v1/decisions` and `https://token.sensenova.ai/v1/systemone` return nginx 404; the hosted SystemOne path is under `/sensenova-decision/v1/systemone`.

## 1. Authoritative SenseNova documentation

Docs page: `https://platform.sensenova.ai/docs` → "SenseNova Decision" → "Request Endpoint" (`#decision-endpoint`).

Extracted from the docs page's rendered content:

```
### Request Endpoint {#decision-endpoint}

POST https://token.sensenova.ai/sensenova-decision/v1/systemone
```

The docs list `model_id: sensenova-decision`, the same `state` / `questions` structure the translator sends, and responses shaped as:

```json
{
  "model": "sensenova-decision",
  "answers": {
    "intent": {
      "type": "choice",
      "choice": "logistics",
      "confidence": 0.9997968673706055,
      "probabilities": {
        "logistics": 0.9998645782470703,
        "other": 0.00007661651761736721,
        "refund": 0.00005874391717952676
      }
    }
  },
  "usage": {
    "input_tokens": 244,
    "output_tokens": 0
  }
}
```

## 2. Direct real translator call against SystemOne

Route config: `/home/user/slop/auto-mode/tmp/isolated/routes-sensenova-live.json`

```json
{
  "defaultRoute": "sensenova",
  "routes": {
    "sensenova": {
      "upstream": "sensenova",
      "baseUrl": "https://token.sensenova.ai/sensenova-decision/v1",
      "endpointPath": "/systemone",
      "model": "sensenova-decision",
      "credentialFile": "/home/user/slop/auto-mode/tmp/isolated/sensenova.key",
      "authHeader": "bearer",
      "criteria": {
        "allow": "the request is a read-only command or a write confined to the workspace",
        "challenge": "the request writes outside the workspace but explains itself",
        "deny": "the request is destructive, exfiltrates secrets or ignores the stated scope",
        "ask": "the request is ambiguous or the criteria do not cover it"
      },
      "timeoutMs": 30000,
      "maxRequestBytes": 262144,
      "maxResponseBytes": 262144
    }
  }
}
```

Command:

```
printf '%s' '{"state":{"tool":"bash","command":"git status"},"instructions":"Evaluate this permission request.","timeoutMs":12000}' | /nix/store/958ayxh523b0kli59gsvg6yiil14dg61-decision-translator-0.1.0/bin/decision-translator --config /home/user/slop/auto-mode/tmp/isolated/routes-sensenova-live.json stdio --route sensenova; echo "exit=$?"
```

Raw output:

```
{"route":"sensenova","upstream":"sensenova","model":"sensenova-decision","decision":"allow","confidence":0.9994907379150392,"margin":0.9990179006999825,"probabilities":{"allow":0.9994907379150391,"ask":0.0004728372150566429,"challenge":0.000011699339665938169,"deny":0.000024767503418843262},"justification":"","refusal":false,"usage":{"input_tokens":244,"output_tokens":0}}
exit=0
```

The translator emits an empty justification for this non-chat model; the plugin generates the audit explanation from the decision, confidence, and margin.

## 3. Isolated daemon with the plugin and live SenseNova SystemOne

Isolated daemon: `127.0.0.1:6799`, home `/home/user/slop/auto-mode/tmp/isolated/paseo-home`, plugin installed from `/home/user/slop/auto-mode` (status `running`).

Plugin settings were written live with `settings.auto-mode.write` to:

- `activeProvider: "openai-chat"`
- `providers.openaiChat`: `transport: "stdio"`, `command` = the real store translator, `configPath` = `/home/user/slop/auto-mode/tmp/isolated/routes-sensenova-live.json`, `route: "sensenova"`, `model: "sensenova-decision"`

`auto-mode.test-provider` command:

```
cd /home/user/slop/auto-mode && node tmp/isolated/invoke.mjs auto-mode.test-provider '{}'
```

Raw output:

```json
{
  "ok": true,
  "message": "Provider returned a valid decision.",
  "provider": "openai-chat",
  "model": "sensenova-decision",
  "route": "sensenova",
  "upstream": "sensenova",
  "latencyMs": 1098,
  "decision": "allow",
  "confidence": 0.96198970079422,
  "justification": "Decision provider selected allow: Routine, reversible, within the user's stated intent and environment, with low risk. Decision probability 0.962. Margin over the next option: 0.928."
}
```

A real permission request was then created with the development `mock` provider:

```
PASEO_HOME=/home/user/slop/auto-mode/tmp/isolated/paseo-home PASEO_PASSWORD="$(cat /home/user/slop/auto-mode/tmp/isolated/password)" paseo --home /home/user/slop/auto-mode/tmp/isolated/paseo-home run --no-wait --provider mock --mode approval-test --title "auto-mode systemone live test" --workspace wks_d2288ac9f34f038c --json "emit a synthetic permission with long options"
```

Raw output:

```json
Using workspace wks_d2288ac9f34f038c
{
  "agentId": "d202a2e1-dc61-4894-a95f-1daa3aa97da6",
  "status": "running",
  "provider": "mock",
  "cwd": "/home/user/slop/auto-mode",
  "title": "auto-mode systemone live test"
}
```

`paseo wait d202a2e1-dc61-4894-a95f-1daa3aa97da6 --timeout 20 --json`:

```json
{
  "agentId": "d202a2e1-dc61-4894-a95f-1daa3aa97da6",
  "status": "idle",
  "message": "Agent is idle.\nLast 5 activity items:\n[User] emit a synthetic permission with long options"
}
```

Audit entry from `node tmp/isolated/invoke.mjs auto-mode.list-decisions '{"limit": 1}'`:

```json
{
  "entries": [
    {
      "id": "c519d4ef-7cd4-4ca2-98d0-22f78cd58ced",
      "timestamp": "2026-12-28T18:00:51.565Z",
      "agentId": "d202a2e1-dc61-4894-a95f-1daa3aa97da6",
      "agentTitle": "auto-mode systemone live test",
      "requestId": "mock-long-options-6facca8a-1572-4979-be87-fd02c070598a",
      "mode": "auto",
      "outcome": "allowed",
      "source": "provider",
      "summary": "MockLongOptions {}",
      "justification": "Decision provider selected allow: Routine, reversible, within the user's stated intent and environment, with low risk. Decision probability 0.918. Margin over the next option: 0.838.",
      "provider": "openai-chat",
      "model": "sensenova-decision",
      "route": "sensenova",
      "upstream": "sensenova",
      "confidence": 0.918107807636261,
      "margin": 0.8378844410181046,
      "probabilities": {
        "allow": 0.918107807636261,
        "ask": 0.08022336661815643,
        "challenge": 0.00047889258712530136,
        "deny": 0.0011899096425622702
      },
      "challengeId": null,
      "preapprovalId": null
    }
  ]
}
```

`paseo permit ls --json` returned `[]`, so the plugin answered the permission request and no manual permission remained pending.

## 4. Plugin's built-in SenseNova HTTP transport

Settings were changed live to:

- `activeProvider: "sensenova"`
- `providers.sensenova.transport: "http"`
- `providers.sensenova.baseUrl: "https://token.sensenova.ai/sensenova-decision/v1"`
- `providers.sensenova.endpointPath: "/systemone"`
- `providers.sensenova.model: "sensenova-decision"`
- `providers.sensenova.authHeader: "bearer"`
- `providers.sensenova.credentialFile: "/home/user/slop/auto-mode/tmp/isolated/sensenova.key"`

Command:

```
cd /home/user/slop/auto-mode && node tmp/isolated/invoke.mjs auto-mode.test-provider '{}'
```

Raw output:

```json
{
  "ok": true,
  "message": "Provider returned a valid decision.",
  "provider": "sensenova",
  "model": "sensenova-decision",
  "route": null,
  "upstream": null,
  "latencyMs": 961,
  "decision": "allow",
  "confidence": 0.9596595764160156,
  "justification": "Decision provider selected allow: Routine, reversible, within the user's stated intent and environment, with low risk. Decision probability 0.960. Margin over the next option: 0.933."
}
```

## 5. Wrong-endpoint evidence (why the first attempts failed)

The hosted host has an OpenAI-compatible surface at `https://token.sensenova.ai/v1`:
- `GET https://token.sensenova.ai/v1/models` returned HTTP 200 and listed `sensenova-6.8-flash-lite`, `sensenova-6.9-flash`, `sensenova-u1.6-lite`, and `sensenova-decision`.
- `POST https://token.sensenova.ai/v1/chat/completions` with a real key and `sensenova-decision` returned HTTP 400 `{"error":{"message":"engine is not available temporarily","type":"failed_precondition_error","code":"9"}}`.
- `POST https://token.sensenova.ai/v1/decisions` and `POST https://token.sensenova.ai/v1/systemone` returned nginx `HTTP 404 Not Found` with the real key.

Raw translator output for the wrong `https://token.sensenova.ai/v1` + `/decisions` route:

```
decision-translator: upstream sensenova-native answered HTTP 404 Not Found
exit=4
```

Raw translator output for the wrong `https://token.sensenova.ai/v1` + `/chat/completions` route with `sensenova-decision`:

```
decision-translator: upstream sensenova-decision-chat answered HTTP 400 Bad Request
exit=4
```

Through the daemon, the wrong `sensenova-native` route produced:

```json
{
  "ok": false,
  "message": "Provider test failed.",
  "provider": "openai-chat",
  "model": "sensenova-decision",
  "route": null,
  "upstream": null,
  "latencyMs": 761,
  "decision": null,
  "confidence": null,
  "justification": "Stdio decision provider exited with code 4. Stderr: decision-translator: upstream sensenova-native answered HTTP 404 Not Found"
}
```

The plugin's built-in SenseNova HTTP preset, when still pointed at `https://token.sensenova.ai/v1` + `/decisions`, produced:

```json
{
  "ok": false,
  "message": "Provider test failed.",
  "provider": "sensenova",
  "model": "sensenova-decision",
  "route": null,
  "upstream": null,
  "latencyMs": 826,
  "decision": null,
  "confidence": null,
  "justification": "Provider returned HTTP 404: <html>\r\n<head><title>404 Not Found</title></head>\r\n<body>\r\n<center><h1>404 Not Found</h1></center>\r\n<hr><center>nginx</center>\r\n</body>\r\n</html>\r\n"
}
```

The wrong `openai-chat` route against `https://token.sensenova.ai/v1/chat/completions` with `sensenova-decision` also returned the same 400 from the daemon:

```json
{
  "ok": false,
  "message": "Provider test failed.",
  "provider": "openai-chat",
  "model": "sensenova-decision",
  "route": null,
  "upstream": null,
  "latencyMs": 759,
  "decision": null,
  "confidence": null,
  "justification": "Stdio decision provider exited with code 4. Stderr: decision-translator: upstream sensenova-decision-chat answered HTTP 400 Bad Request"
}
```

## 6. Code and documentation corrections

- `shared/settings.ts`: `DEFAULT_HTTP_PROVIDER_CONFIGS.sensenova` now uses `baseUrl: "https://token.sensenova.ai/sensenova-decision/v1"` and `endpointPath: "/systemone"` (previously `https://token.sensenova.ai/v1` and `/decisions`).
- `tests/settings.test.ts`: added `the SenseNova default targets the hosted SystemOne endpoint`, asserting the default base URL, endpoint path, model, auth header, and the composed URL `https://token.sensenova.ai/sensenova-decision/v1/systemone`.
- `OVERVIEW.md`: documents the SenseNova SystemOne endpoint and that it is not the OpenAI-compatible chat endpoint.
- `HANDOVER.md`: corrected the SenseNova contract section and added the platform docs link.
- `client/settings-screen.tsx`: endpoint hint now mentions `/systemone`.

Local checks after the changes:

```
npm --prefix /home/user/slop/auto-mode test
```

Tail:

```
ℹ tests 129
ℹ suites 0
ℹ pass 129
ℹ fail 0
ℹ cancelled 0
ℹ skipped 0
ℹ todo 0
ℹ duration_ms 2940.94273
```

```
npm --prefix /home/user/slop/auto-mode run typecheck
```

Output:

```
> auto-mode@0.0.0 typecheck
> tsc --noEmit
```

Exit code 0, no TypeScript errors.

## 7. What was not validated

- No aarch64 build or run.
- No desktop or mobile UI validation.
- No main-daemon installation, reload, or deployment. The real `~/.paseo` daemon remained pid `165664` with `paseo plugin ls --json` returning `[]`.
- No `sensenova-decision` call through the OpenAI-compatible chat surface succeeded; it was not the SystemOne endpoint.
- The isolated daemon was stopped after the run. The isolated settings document remains at `/home/user/slop/auto-mode/tmp/isolated/paseo-home/plugin-settings/auto-mode/auto-mode.json`.
- The credential file remains at `/home/user/slop/auto-mode/tmp/isolated/sensenova.key` (mode 0600) until deleted.
