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

const input = {
  tool: "bash",
  command: "git status",
  cwd: "/work",
  justification: "Direct registration attempt.",
};

test("direct auto attempts are capped while normal permission requests stay separate", async () => {
  const agent = makeAgent();
  const { context, responses } = makeContext();
  const settings = makeSettings({ maxChallenges: 1 });
  let providerCalls = 0;
  const engine = new AutoModeEngine({
    getSettings: () => settings,
    classify: async () => {
      providerCalls += 1;
      return classifierResult();
    },
  });

  const first = await engine.registerPreapproval(agent, input, context);
  assert.equal(first.outcome, "allowed");
  assert.equal(providerCalls, 1);

  const capped = await engine.registerPreapproval(agent, input, context);
  assert.equal(capped.outcome, "pending");
  assert.equal(providerCalls, 1);
  assert.equal(engine.listDecisions()[0].source, "challenge-cap");

  engine.clearPreapprovals();
  await engine.handlePermission(agent, makeRequest(), context);
  assert.equal(providerCalls, 2);
  assert.equal(responses.length, 1);
  assert.equal(responses[0].response.behavior, "allow");
});

test("provider errors consume a direct auto attempt", async () => {
  const agent = makeAgent();
  const { context } = makeContext();
  const settings = makeSettings({ maxChallenges: 1 });
  let providerCalls = 0;
  const engine = new AutoModeEngine({
    getSettings: () => settings,
    classify: async () => {
      providerCalls += 1;
      if (providerCalls === 1) throw new Error("provider failed");
      return classifierResult();
    },
  });

  const failed = await engine.registerPreapproval(agent, input, context);
  assert.equal(failed.outcome, "error");
  assert.equal(providerCalls, 1);

  const capped = await engine.registerPreapproval(agent, input, context);
  assert.equal(capped.outcome, "pending");
  assert.equal(capped.challengeId, null);
  assert.equal(providerCalls, 1);
  assert.equal(engine.listDecisions()[0].source, "challenge-cap");
});

test("deterministic direct registrations do not consume provider attempt slots", async () => {
  const agent = makeAgent();
  const { context } = makeContext();
  const settings = makeSettings({
    maxChallenges: 1,
    hardDenyPatterns: "",
    allowPatterns: "^git status$",
  });
  let providerCalls = 0;
  const engine = new AutoModeEngine({
    getSettings: () => settings,
    classify: async () => {
      providerCalls += 1;
      return classifierResult();
    },
  });

  const first = await engine.registerPreapproval(agent, input, context);
  const second = await engine.registerPreapproval(agent, input, context);
  assert.equal(first.outcome, "allowed");
  assert.equal(second.outcome, "allowed");
  assert.equal(providerCalls, 0);
  assert.equal(engine.status().preapprovals, 2);
});
