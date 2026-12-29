# Paseo Nix wiring, settings seeding, and reduced settings UI

Date: 2026-12-28 (UTC)
Host: soysauce (x86_64-linux)
Paseo: 0.22.3
Flake: `/home/user/GitHub/x13-me/_nix`
Plugin source: `/home/user/slop/auto-mode`
Vendored plugin source: `/home/user/GitHub/x13-me/_nix/pkgs/auto-mode`

## Conclusion

The Auto Mode plugin is now wired into the Paseo NixOS service module, its settings are seeded by Nix, and the settings screen exposes only score thresholds plus read-only provider information.

Changes:
- `_nix/0/paseo/service.nix` enables plugins and registers the packaged plugin:
  - `pluginsEnabled = true;`
  - `plugins.auto-mode = { source = "directory"; path = "${pkgs.auto-mode}"; enabled = true; };`
- `_nix/0/paseo/service.nix` installs the translator route config as `/etc/decide/routes.json` via `environment.etc`, from `_nix/0/paseo/decide-routes.json`.
- `_nix/0/paseo/service.nix` adds `system.activationScripts.autoModeSettings`, which:
  - creates `/home/user/.config/decide` and `~/.paseo/plugin-settings/auto-mode` with mode `0700` owned by `cfg.user`/`cfg.group`;
  - installs `_nix/0/paseo/auto-mode-settings.json` as `/home/user/.paseo/plugin-settings/auto-mode/auto-mode.json` with mode `0600` when the file is missing or does not contain a v2 envelope;
  - preserves an existing v2 document, so score changes saved from the UI survive later activations.
- `_nix/0/paseo/default.nix` adds `pkgs.decide` to `environment.systemPackages`, making `/run/current-system/sw/bin/decide` available on the host.
- `client/settings-screen.tsx` now exposes:
  - read-only provider summary (active provider, transport, model) and the Test provider action;
  - editable score thresholds: Allow threshold, Deny threshold, Challenge threshold, Minimum margin;
  - Status, Recent decisions, Save, and Reload.
  - Removed: mode, bridge, deny interrupt, audit timeline, transport selector, model, base URL, endpoint path, credential environment variable, credential file, authorization header, JSON mode, translator command, translator config path, translator route, context fields, transcript fields, timeout, challenge-loop fields, and pattern fields.
  - Save still writes the complete v2 settings document, so seeded provider and non-score values are preserved.
- The credential file used for validation was installed at `/home/user/.config/decide/sensenova.key` with mode `0600`, matching the validated key file.

The seeded settings use:
- `mode: "observe"`
- `activeProvider: "sensenova"`
- `providers.sensenova`: `transport: "stdio"`, `command: "/run/current-system/sw/bin/decide"`, `configPath: "/etc/decide/routes.json"`, `route: "sensenova"`, `model: "sensenova-decision"`
- default thresholds: allow `0.9`, deny `0.95`, challenge `0.7`, minimum margin `0.2`

The translator route config uses:
- `upstream: "sensenova"`
- `baseUrl: "https://token.sensenova.ai/sensenova-decision/v1"`
- `endpointPath: "/systemone"`
- `model: "sensenova-decision"`
- `credentialFile: "/home/user/.config/decide/sensenova.key"`
- `authHeader: "bearer"`

## 1. Nix formatting and module evaluation

Command:

```
nixfmt --check /home/user/GitHub/x13-me/_nix/0/paseo/service.nix /home/user/GitHub/x13-me/_nix/0/paseo/default.nix; echo "check=$?"
```

Raw output:

```
check=0
```

The Paseo module was evaluated with stubs to inspect the generated settings:

```
cd /home/user/slop/auto-mode && nix-instantiate --eval --json --strict tmp/isolated/eval-service.nix
```

Raw output:

```
{"plugins":{"auto-mode":{"enabled":true,"path":"/nix/store/test-auto-mode","source":"directory"}},"pluginsEnabled":true}
```

## 2. Seed settings document validation

The seed at `_nix/0/paseo/auto-mode-settings.json` was parsed with the plugin's `autoModeSettingsSchema`:

```
cd /home/user/slop/auto-mode && npx tsx -e 'import fs from "node:fs"; import { autoModeSettingsSchema } from "./shared/settings"; const doc = JSON.parse(fs.readFileSync("/home/user/GitHub/x13-me/_nix/0/paseo/auto-mode-settings.json","utf8")); const parsed = autoModeSettingsSchema.safeParse(doc.values); console.log(JSON.stringify({version:doc.version, success:parsed.success, mode:doc.values.mode, activeProvider:doc.values.activeProvider, provider:doc.values.providers.sensenova, allowThreshold:doc.values.allowThreshold}, null, 2));'
```

Raw output:

```json
{
  "version": 2,
  "success": true,
  "mode": "observe",
  "activeProvider": "sensenova",
  "provider": {
    "transport": "stdio",
    "command": "/run/current-system/sw/bin/decide",
    "configPath": "/etc/decide/routes.json",
    "route": "sensenova",
    "model": "sensenova-decision"
  },
  "allowThreshold": 0.9
}
```

The activation script's version check accepts both pretty and compact v2 documents and rejects v1:

```
printf '{"version":2,"values":{}}' | grep -Eq '"version"[[:space:]]*:[[:space:]]*2'; echo "compact_v2=$?"; printf '{"version": 2, "values":{}}' | grep -Eq '"version"[[:space:]]*:[[:space:]]*2'; echo "pretty_v2=$?"; printf '{"version":1,"values":{}}' | grep -Eq '"version"[[:space:]]*:[[:space:]]*2'; echo "v1=$?"
```

Raw output:

```
compact_v2=0
pretty_v2=0
v1=1
```

## 3. Credential placement

Command:

```
install -d -m 700 /home/user/.config/decide && install -m 600 /home/user/slop/auto-mode/tmp/isolated/sensenova.key /home/user/.config/decide/sensenova.key && cmp -s /home/user/slop/auto-mode/tmp/isolated/sensenova.key /home/user/.config/decide/sensenova.key && ls -l /home/user/.config/decide/sensenova.key && echo match
```

Raw output:

```
-rw------- 1 user users 36 Dec 28 23:53 /home/user/.config/decide/sensenova.key
match
```

The key contents were not printed. The original validation copy remains at `/home/user/slop/auto-mode/tmp/isolated/sensenova.key`.

## 4. Plugin package rebuild and load

After reducing the settings UI, the plugin package was rebuilt:

```
nix build path:/home/user/GitHub/x13-me/_nix#auto-mode --no-link --print-out-paths
```

Raw tail of output:

```
copying 1 paths...
copying path '/nix/store/zwmv2w7a1rg83zfxambrky8k9w4grml1-auto-mode-0.0.0' from 'ssh://remotebuild@polka'...
/nix/store/zwmv2w7a1rg83zfxambrky8k9w4grml1-auto-mode-0.0.0
```

The packaged store copy was installed into the isolated daemon by setting `plugins.auto-mode.path` to the new store path. `paseo plugin ls --json` returned:

```json
[
  {
    "id": "auto-mode",
    "path": "/nix/store/zwmv2w7a1rg83zfxambrky8k9w4grml1-auto-mode-0.0.0",
    "enabled": true,
    "required": false,
    "status": "running",
    "name": "Auto Mode",
    "description": "Classified permission approvals with deterministic safeguards and single-use command preapproval",
    "media": [],
    "installation": {
      "identity": {
        "kind": "directory",
        "path": "/nix/store/zwmv2w7a1rg83zfxambrky8k9w4grml1-auto-mode-0.0.0"
      }
    }
  }
]
```

The plugin server still works against live SenseNova SystemOne after the UI change:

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
  "route": "sensenova",
  "upstream": "sensenova",
  "latencyMs": 1548,
  "decision": "allow",
  "confidence": 0.96198970079422,
  "justification": "Decision provider selected allow: Routine, reversible, within the user's stated intent and environment, with low risk. Decision probability 0.962. Margin over the next option: 0.928."
}
```

## 5. Plugin tests and typecheck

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
ℹ duration_ms 3176.44748
```

```
npm --prefix /home/user/slop/auto-mode run typecheck
```

Output:

```
> auto-mode@0.0.0 typecheck
> tsc --noEmit

exit=0
```

## 6. Not yet verified

- The main Paseo service was not rebuilt or restarted. `~/.paseo` is still pid `165664` and `paseo plugin ls --json` still returns `[]`.
- The activation script and `/etc/decide/routes.json` were not installed into the real system; the module was evaluated with stubs and the seeded document was schema-checked.
- The reduced settings screen was typechecked and the client bundle compiled during isolated plugin load, but it was not clicked through in the desktop or mobile Paseo UI.
- The seeded mode is `observe`; since the UI no longer edits mode, switching to `auto` requires changing `_nix/0/paseo/auto-mode-settings.json` (or the plugin settings document) and reactivating.
- The new Nix changes are uncommitted.
