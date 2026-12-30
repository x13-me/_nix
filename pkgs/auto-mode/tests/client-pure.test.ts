import assert from "node:assert/strict";
import test from "node:test";
import {
  clearPreapprovalsRpc,
  decideRoutesRpc,
  listDecisionsRpc,
  statusRpc,
  testDecideRpc,
} from "../shared/contracts";
import {
  DEFAULT_SETTINGS,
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
import { formatTimestamp } from "../client/text";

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

test("settings drafts preserve the decide config and reject invalid numbers", () => {
  const draft = draftFromSettings(DEFAULT_SETTINGS);
  draft.allowThreshold = "0.95";
  const parsed = parseSettingsDraft(draft);
  assert.equal(parsed.ok, true);
  if (parsed.ok) {
    assert.equal(parsed.values.allowThreshold, 0.95);
    assert.deepEqual(parsed.values.decide, DEFAULT_SETTINGS.decide);
  }

  const invalid = draftFromSettings(DEFAULT_SETTINGS);
  invalid.allowThreshold = "not-a-number";
  const invalidResult = parseSettingsDraft(invalid);
  assert.equal(invalidResult.ok, false);
  if (!invalidResult.ok) assert.ok(invalidResult.errors.allowThreshold);
});

function decideSettingsDocument(): AutoModeSettings {
  return {
    ...DEFAULT_SETTINGS,
    decide: {
      command: "/opt/auto-mode-tests/decide",
      route: "sensenova",
    },
  };
}

test("drafts round-trip the decide config unchanged", () => {
  const draft = draftFromSettings(decideSettingsDocument());
  assert.deepEqual(draft.decide, {
    command: "/opt/auto-mode-tests/decide",
    route: "sensenova",
  });

  const parsed = parseSettingsDraft(draft);
  assert.equal(parsed.ok, true);
  if (!parsed.ok) return;
  assert.deepEqual(parsed.values.decide, draft.decide);
});

test("an invalid decide config fails the schema gate", () => {
  const draft = draftFromSettings(DEFAULT_SETTINGS);
  draft.decide = { command: "decide", route: "sensenova" };
  const result = parseSettingsDraft(draft);
  assert.equal(result.ok, false);
  if (!result.ok) assert.match(result.errors.document ?? "", /schema check/);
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
    testDecideRpc,
    decideRoutesRpc,
    statusRpc,
    clearPreapprovalsRpc,
  ];
  for (const contract of contracts) {
    assert.match(contract.name, /^[a-z][a-z0-9._-]*$/);
  }
  assert.deepEqual(contracts.map(contract => contract.name), [
    "auto-mode.list-decisions",
    "auto-mode.test-decide",
    "auto-mode.decide-routes",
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
