import assert from "node:assert/strict";
import test from "node:test";
import {
  clearPreapprovalsRpc,
  listDecisionsRpc,
  statusRpc,
  testProviderRpc,
} from "../shared/contracts";
import {
  DEFAULT_SETTINGS,
  defaultHttpProviderConfig,
  sshHostnameSchema,
  type AutoModeSettings,
} from "../shared/settings";
import { effectiveMode } from "../client/effective-mode";
import {
  DECISION_HEADER_META_STYLE,
  DECISION_HEADER_STYLE,
  decisionExpansionHint,
  decisionIsExpanded,
  isCollapsibleDecision,
} from "../client/decision-card";
import { POPOVER_ROOT_STYLE, shouldShowPopoverTitle } from "../client/popover-layout";
import { draftFromSettings, parseSettingsDraft } from "../client/settings-draft";
import { formatTimestamp, transportLabel } from "../client/text";

const agent = {
  background: false,
  metadata: {} as Record<string, unknown>,
};

test("effective mode honors overrides and background-off defaults", () => {
  assert.deepEqual(effectiveMode("rules", agent), { mode: "rules", reason: "host-default" });
  assert.deepEqual(
    effectiveMode("rules", { background: true, metadata: {} }),
    { mode: "off", reason: "background-default" },
  );
  assert.deepEqual(
    effectiveMode("rules", {
      background: true,
      metadata: { "auto-mode/mode": "auto" },
    }),
    { mode: "auto", reason: "agent-override" },
  );
  assert.deepEqual(
    effectiveMode("auto", {
      background: false,
      metadata: { "auto-mode/mode": "invalid" },
    }),
    { mode: "auto", reason: "host-default" },
  );
});

test("settings drafts preserve all provider configs and reject invalid numbers", () => {
  const draft = draftFromSettings(DEFAULT_SETTINGS);
  draft.providers.parallel.model = "parallel-test-model";
  const parsed = parseSettingsDraft(draft);
  assert.equal(parsed.ok, true);
  if (parsed.ok) {
    assert.equal(parsed.values.providers.parallel.model, "parallel-test-model");
    assert.equal(parsed.values.providers.sensenova.model, DEFAULT_SETTINGS.providers.sensenova.model);
  }

  const invalid = draftFromSettings(DEFAULT_SETTINGS);
  invalid.allowThreshold = "not-a-number";
  const invalidResult = parseSettingsDraft(invalid);
  assert.equal(invalidResult.ok, false);
  if (!invalidResult.ok) assert.ok(invalidResult.errors.allowThreshold);
});

test("settings schema rejects an invalid inactive provider config", () => {
  const draft = draftFromSettings(DEFAULT_SETTINGS);
  draft.providers.parallel.baseUrl = "";
  const result = parseSettingsDraft(draft);
  assert.equal(result.ok, false);
  if (!result.ok) assert.match(result.errors.document ?? "", /schema check/);
});

function stdioSettingsDocument(): AutoModeSettings {
  return {
    ...DEFAULT_SETTINGS,
    providers: {
      ...DEFAULT_SETTINGS.providers,
      decisionApi: {
        transport: "stdio",
        command: "/opt/auto-mode-tests/decision-translator",
        configPath: "/opt/auto-mode-tests/translator-config.json",
        route: "default",
        model: "translator-model",
      },
    },
  };
}

test("drafts round-trip stdio provider configs with default HTTP fields", () => {
  const draft = draftFromSettings(stdioSettingsDocument());
  const config = draft.providers.decisionApi;
  assert.equal(config.transport, "stdio");
  assert.equal(config.command, "/opt/auto-mode-tests/decision-translator");
  assert.equal(config.configPath, "/opt/auto-mode-tests/translator-config.json");
  assert.equal(config.route, "default");
  assert.equal(config.model, "translator-model");
  assert.equal(config.baseUrl, defaultHttpProviderConfig("decision-api").baseUrl);
  assert.equal(config.authHeader, defaultHttpProviderConfig("decision-api").authHeader);

  const parsed = parseSettingsDraft(draft);
  assert.equal(parsed.ok, true);
  if (!parsed.ok) return;
  const saved = parsed.values.providers.decisionApi;
  assert.equal(saved.transport, "stdio");
  if (saved.transport !== "stdio") return;
  assert.equal(saved.command, "/opt/auto-mode-tests/decision-translator");
  assert.equal(saved.configPath, "/opt/auto-mode-tests/translator-config.json");
  assert.equal(saved.route, "default");
  assert.equal(saved.model, "translator-model");
  assert.equal(parsed.values.providers.sensenova.transport, "http");
  if (parsed.values.providers.sensenova.transport === "http") {
    assert.equal(
      parsed.values.providers.sensenova.baseUrl,
      defaultHttpProviderConfig("sensenova").baseUrl,
    );
  }
});

test("switching transport preserves values on both sides", () => {
  const draft = draftFromSettings(DEFAULT_SETTINGS);
  const config = draft.providers.decisionApi;
  config.baseUrl = "https://example.test/v1";
  config.endpointPath = "/decisions";
  config.model = "http-model";
  config.transport = "stdio";
  config.command = "/opt/auto-mode-tests/decision-translator";
  config.configPath = "/opt/auto-mode-tests/translator-config.json";
  config.route = "default";

  config.transport = "http";
  assert.equal(config.baseUrl, "https://example.test/v1");
  assert.equal(config.endpointPath, "/decisions");
  assert.equal(config.model, "http-model");

  config.transport = "stdio";
  assert.equal(config.command, "/opt/auto-mode-tests/decision-translator");
  assert.equal(config.configPath, "/opt/auto-mode-tests/translator-config.json");
  assert.equal(config.route, "default");
  assert.equal(config.model, "http-model");

  const parsed = parseSettingsDraft(draft);
  assert.equal(parsed.ok, true);
  if (!parsed.ok) return;
  const saved = parsed.values.providers.decisionApi;
  assert.equal(saved.transport, "stdio");
  if (saved.transport !== "stdio") return;
  assert.equal(saved.command, "/opt/auto-mode-tests/decision-translator");
  assert.equal(saved.route, "default");
  assert.equal(saved.model, "http-model");
});

test("active stdio provider fields are validated with absolute paths", () => {
  const draft = draftFromSettings({ ...DEFAULT_SETTINGS, activeProvider: "decision-api" });
  const config = draft.providers.decisionApi;
  config.transport = "stdio";
  config.command = "decision-translator";
  config.configPath = "relative/config.json";
  config.route = "  ";
  const result = parseSettingsDraft(draft);
  assert.equal(result.ok, false);
  if (!result.ok) {
    assert.match(result.errors.providerCommand ?? "", /absolute path/);
    assert.match(result.errors.providerConfigPath ?? "", /absolute path/);
    assert.match(result.errors.providerRoute ?? "", /Route: enter/);
  }
});

test("an empty stdio command reports a required-field error", () => {
  const draft = draftFromSettings({ ...DEFAULT_SETTINGS, activeProvider: "decision-api" });
  const config = draft.providers.decisionApi;
  config.transport = "stdio";
  config.command = "  ";
  config.route = "default";
  const result = parseSettingsDraft(draft);
  assert.equal(result.ok, false);
  if (!result.ok) assert.match(result.errors.providerCommand ?? "", /enter the absolute path/);
});

test("an invalid inactive stdio provider fails the schema gate", () => {
  const draft = draftFromSettings(DEFAULT_SETTINGS);
  draft.providers.parallel.transport = "stdio";
  const result = parseSettingsDraft(draft);
  assert.equal(result.ok, false);
  if (!result.ok) assert.match(result.errors.document ?? "", /schema check/);
});

test("transport labels name both variants", () => {
  assert.equal(transportLabel("http"), "HTTP API");
  assert.equal(transportLabel("stdio"), "Stdio command");
});

test("client timestamps are explicit UTC", () => {
  assert.equal(
    formatTimestamp("2026-12-27T15:45:37.049Z"),
    "2026-12-27 15:45:37 UTC",
  );
});

test("RPC names satisfy the installed Paseo runtime rule", () => {
  const contracts = [
    listDecisionsRpc,
    testProviderRpc,
    statusRpc,
    clearPreapprovalsRpc,
  ];
  for (const contract of contracts) {
    assert.match(contract.name, /^[a-z][a-z0-9._-]*$/);
  }
  assert.deepEqual(contracts.map(contract => contract.name), [
    "auto-mode.list-decisions",
    "auto-mode.test-provider",
    "auto-mode.status",
    "auto-mode.clear-preapprovals",
  ]);
});

test("SSH hostnames accept simple aliases and reject options and shell characters", () => {
  assert.equal(sshHostnameSchema.safeParse("cregg").success, true);
  assert.equal(sshHostnameSchema.safeParse("user@cregg").success, true);
  for (const value of ["", "-p", "bad host", "host;rm", "host$(id)"]) {
    assert.equal(sshHostnameSchema.safeParse(value).success, false);
  }
});

test("popover scrolling is parent-bounded and compact layouts avoid a duplicate title", () => {
  assert.equal("maxHeight" in POPOVER_ROOT_STYLE, false);
  assert.equal(POPOVER_ROOT_STYLE.flexGrow, 0);
  assert.equal(POPOVER_ROOT_STYLE.flexShrink, 1);
  assert.equal(POPOVER_ROOT_STYLE.minHeight, 0);
  assert.equal(shouldShowPopoverTitle(true), false);
  assert.equal(shouldShowPopoverTitle(false), true);
});

test("observed cards start collapsed and decision headers wrap on narrow screens", () => {
  assert.equal(isCollapsibleDecision("observed"), true);
  assert.equal(decisionIsExpanded("observed", false), false);
  assert.equal(decisionIsExpanded("observed", true), true);
  for (const outcome of ["allowed", "denied", "challenged", "pending", "error"]) {
    assert.equal(isCollapsibleDecision(outcome), false);
    assert.equal(decisionIsExpanded(outcome, false), true);
  }
  assert.equal(decisionExpansionHint(false), "Tap to expand");
  assert.equal(decisionExpansionHint(true), "Tap to collapse");
  assert.equal(DECISION_HEADER_STYLE.flexWrap, "wrap");
  assert.equal(DECISION_HEADER_META_STYLE.flexBasis, 180);
  assert.equal(DECISION_HEADER_META_STYLE.flexShrink, 1);
  assert.equal(DECISION_HEADER_META_STYLE.minWidth, 0);
});
