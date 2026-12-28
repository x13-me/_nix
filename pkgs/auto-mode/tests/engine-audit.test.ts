import assert from "node:assert/strict";
import test, { after, before } from "node:test";
import { auditEntrySchema, testProviderRpc } from "../shared/contracts";
import { AutoModeEngine } from "../server/engine";
import type { ClassifierResult } from "../server/providers";
import type { AutoModeSettings } from "../shared/settings";
import {
  classifierResult,
  createTranslator,
  makeAgent,
  makeContext,
  makeRequest,
  makeSettings,
  stdioSettings,
  TRANSLATOR_MODEL,
  TRANSLATOR_UPSTREAM,
} from "./helpers";

let translator = "";
let removeTranslator: (() => Promise<void>) | null = null;

before(async () => {
  const fixture = await createTranslator();
  translator = fixture.path;
  removeTranslator = fixture.remove;
});

after(async () => {
  await removeTranslator?.();
});

function baseAuditEntry(): Record<string, unknown> {
  return {
    id: "audit-1",
    timestamp: "2026-01-01T00:00:00.000Z",
    agentId: "agent-1",
    agentTitle: "Test agent",
    requestId: "request-1",
    mode: "auto",
    outcome: "allowed",
    source: "provider",
    summary: "git status",
    justification: "Allowed by the provider.",
    provider: "decision-api",
    model: "decision-model",
    confidence: 0.92,
    margin: 0.89,
    probabilities: { allow: 0.92, deny: 0.03, ask: 0.03, challenge: 0.02 },
    challengeId: null,
    preapprovalId: null,
  };
}

test("stdio provider results carry route and upstream into the audit", async () => {
  const agent = makeAgent();
  const { context, responses } = makeContext();
  const settings = makeSettings();
  const engine = new AutoModeEngine({
    getSettings: () => settings,
    classify: async (): Promise<ClassifierResult> => classifierResult({
      route: "translator-route",
      upstream: "translator-upstream",
      model: "envelope-model",
    }),
  });
  await engine.handlePermission(agent, makeRequest(), context);
  assert.equal(responses.length, 1);
  assert.equal(responses[0].response.behavior, "allow");
  const audit = engine.listDecisions()[0];
  assert.equal(audit.outcome, "allowed");
  assert.equal(audit.source, "provider");
  assert.equal(audit.model, "envelope-model");
  assert.equal(audit.route, "translator-route");
  assert.equal(audit.upstream, "translator-upstream");
});

test("provider failures leave the request pending with null route and upstream", async () => {
  const agent = makeAgent();
  const { context, responses } = makeContext();
  const settings = makeSettings();
  const engine = new AutoModeEngine({
    getSettings: () => settings,
    classify: async (): Promise<ClassifierResult> => {
      throw new Error("translator exited with code 3.");
    },
  });
  await engine.handlePermission(agent, makeRequest(), context);
  assert.equal(responses.length, 0);
  const audit = engine.listDecisions()[0];
  assert.equal(audit.outcome, "error");
  assert.equal(audit.source, "provider-error");
  assert.match(audit.justification, /exited with code 3/);
  assert.equal(audit.route, null);
  assert.equal(audit.upstream, null);
});

test("rule-based audits never carry route or upstream", async () => {
  const agent = makeAgent();
  const { context } = makeContext();
  const settings = makeSettings({
    mode: "rules",
    hardDenyPatterns: "git status",
  });
  const engine = new AutoModeEngine({ getSettings: () => settings });
  await engine.handlePermission(agent, makeRequest(), context);
  const audit = engine.listDecisions()[0];
  assert.match(audit.source, /^hard-deny:/);
  assert.equal(audit.route, null);
  assert.equal(audit.upstream, null);
});

test("the engine leaves a failing stdio translator pending and audits a working one", { timeout: 30000 }, async () => {
  const agent = makeAgent();
  const { context, responses } = makeContext();
  let settings: AutoModeSettings = stdioSettings(translator, "exit-code");
  const engine = new AutoModeEngine({ getSettings: () => settings });

  await engine.handlePermission(agent, makeRequest({ id: "failing" }), context);
  assert.equal(responses.length, 0);
  const failed = engine.listDecisions()[0];
  assert.equal(failed.outcome, "error");
  assert.equal(failed.source, "provider-error");
  assert.equal(failed.provider, "decision-api");
  assert.equal(failed.route, null);
  assert.equal(failed.upstream, null);

  settings = stdioSettings(translator, "allow");
  await engine.handlePermission(agent, makeRequest({ id: "working" }), context);
  assert.equal(responses.length, 1);
  assert.equal(responses[0].response.behavior, "allow");
  const allowed = engine.listDecisions()[0];
  assert.equal(allowed.outcome, "allowed");
  assert.equal(allowed.source, "provider");
  assert.equal(allowed.model, TRANSLATOR_MODEL);
  assert.equal(allowed.route, "allow");
  assert.equal(allowed.upstream, TRANSLATOR_UPSTREAM);
});

test("legacy audit entries without route or upstream still parse", () => {
  const parsed = auditEntrySchema.safeParse(baseAuditEntry());
  assert.equal(parsed.success, true);
  if (!parsed.success) return;
  assert.equal(parsed.data.route, null);
  assert.equal(parsed.data.upstream, null);
  assert.equal(parsed.data.provider, "decision-api");
  assert.equal(parsed.data.confidence, 0.92);
});

test("audits with route and upstream parse and round-trip", () => {
  const entry = { ...baseAuditEntry(), route: "default", upstream: "chat-model" };
  const parsed = auditEntrySchema.safeParse(entry);
  assert.equal(parsed.success, true);
  if (!parsed.success) return;
  assert.equal(parsed.data.route, "default");
  assert.equal(parsed.data.upstream, "chat-model");
});

test("provider-test output reports route and upstream and tolerates old results", () => {
  const legacy = {
    ok: true,
    message: "Provider returned a valid decision.",
    provider: "sensenova",
    model: "sensenova-decision",
    latencyMs: 12,
    decision: "allow",
    confidence: 0.9,
    justification: "Test decision.",
  };
  const legacyParsed = testProviderRpc.output.safeParse(legacy);
  assert.equal(legacyParsed.success, true);
  if (legacyParsed.success) {
    assert.equal(legacyParsed.data.route, null);
    assert.equal(legacyParsed.data.upstream, null);
  }
  const current = testProviderRpc.output.safeParse({
    ...legacy,
    route: "default",
    upstream: "translator-upstream",
  });
  assert.equal(current.success, true);
  if (current.success) {
    assert.equal(current.data.route, "default");
    assert.equal(current.data.upstream, "translator-upstream");
  }
});
