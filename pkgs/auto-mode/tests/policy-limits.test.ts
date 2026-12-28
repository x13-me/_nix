import assert from "node:assert/strict";
import test from "node:test";
import { AutoModeEngine } from "../server/engine";
import {
  classifierResult,
  makeAgent,
  makeContext,
  makeRequest,
  makeSettings,
} from "./helpers";

const challenge = () => classifierResult({
  decision: "challenge",
  confidence: 0.95,
  justification: "Justification required.",
});

test("requested TTL is capped by the host while explicit reuse still works", async () => {
  const agent = makeAgent();
  const { context, responses } = makeContext();
  let now = 1_700_000_000_000;
  let settings = makeSettings({
    mode: "rules",
    hardDenyPatterns: "",
    allowPatterns: "^git status$",
    preapprovalTtlSeconds: 300,
  });
  const engine = new AutoModeEngine({ getSettings: () => settings, now: () => now });
  const registered = await engine.registerPreapproval(agent, {
    command: "git status",
    cwd: "/work",
    justification: "TTL cap test.",
    ttlSeconds: 3600,
    singleUse: false,
  }, context);
  assert.equal(registered.outcome, "allowed");
  assert.equal(registered.expiresAt, new Date(now + 300_000).toISOString());
  settings = { ...settings, allowPatterns: "" };

  await engine.handlePermission(agent, makeRequest({ id: "first" }), context);
  await engine.handlePermission(agent, makeRequest({ id: "second" }), context);
  assert.equal(responses.length, 2);
  assert.equal(engine.status().preapprovals, 1);

  now += 300_001;
  await engine.handlePermission(agent, makeRequest({ id: "expired" }), context);
  assert.equal(responses.length, 2);
  assert.equal(engine.status().preapprovals, 0);
});

test("a fresh chain cannot restart challenge rounds until the fingerprint window expires", async () => {
  const agent = makeAgent();
  const { context } = makeContext();
  let now = 1_700_000_000_000;
  const settings = makeSettings({
    maxChallenges: 2,
    challengeTtlSeconds: 900,
  });
  let result = challenge();
  const engine = new AutoModeEngine({
    getSettings: () => settings,
    now: () => now,
    classify: async () => result,
  });

  await engine.handlePermission(agent, makeRequest({ id: "initial" }), context);
  const initial = engine.listDecisions().find(entry => entry.outcome === "challenged");
  assert.ok(initial?.challengeId);

  result = classifierResult();
  const revised = await engine.registerPreapproval(agent, {
    tool: "bash",
    command: "git status",
    cwd: "/work",
    justification: "Final revision.",
    challengeId: initial.challengeId,
  }, context);
  assert.equal(revised.outcome, "allowed");
  assert.equal(engine.status().challenges, 0);
  engine.clearPreapprovals();

  result = challenge();
  const capped = await engine.registerPreapproval(agent, {
    tool: "bash",
    command: "git status",
    cwd: "/work",
    justification: "Fresh chain attempt.",
  }, context);
  assert.equal(capped.outcome, "pending");
  assert.equal(capped.challengeId, null);
  assert.equal(engine.listDecisions()[0].source, "challenge-cap");
  assert.equal(engine.status().challenges, 0);

  now += 901_000;
  const restarted = await engine.registerPreapproval(agent, {
    tool: "bash",
    command: "git status",
    cwd: "/work",
    justification: "Attempt after window expiry.",
  }, context);
  assert.equal(restarted.outcome, "challenged");
  assert.ok(restarted.challengeId);
  assert.equal(engine.status().challenges, 1);
});

test("observe direct preapproval never calls the provider or creates state", async () => {
  const agent = makeAgent();
  const { context } = makeContext();
  const settings = makeSettings({ mode: "observe" });
  let providerCalls = 0;
  const engine = new AutoModeEngine({
    getSettings: () => settings,
    classify: async () => {
      providerCalls += 1;
      return classifierResult();
    },
  });
  const result = await engine.registerPreapproval(agent, {
    command: "git status",
    cwd: "/work",
    justification: "Observe only.",
  }, context);
  assert.equal(result.outcome, "observed");
  assert.equal(providerCalls, 0);
  assert.equal(engine.status().preapprovals, 0);
  assert.equal(engine.status().challenges, 0);
});
