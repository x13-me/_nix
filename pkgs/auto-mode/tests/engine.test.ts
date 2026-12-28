import assert from "node:assert/strict";
import test from "node:test";
import { AutoModeEngine } from "../server/engine";
import type { ClassifierRequest, ClassifierResult } from "../server/providers";
import { DEFAULT_SETTINGS, type AutoModeSettings } from "../shared/settings";
import {
  classifierResult,
  deferred,
  makeAgent,
  makeContext,
  makeRequest,
  makeSettings,
} from "./helpers";

const challengeResult = () => classifierResult({
  decision: "challenge",
  confidence: 0.95,
  justification: "A concrete justification is required.",
});

test("hard deny beats allowlist, provider, challenge, and a loaded preapproval", async () => {
  const agent = makeAgent();
  const { context, responses } = makeContext();
  let settings = makeSettings({
    mode: "rules",
    hardDenyPatterns: "",
    allowPatterns: "^git push$",
  });
  let providerCalls = 0;
  const engine = new AutoModeEngine({
    getSettings: () => settings,
    classify: async () => {
      providerCalls += 1;
      return classifierResult();
    },
  });
  const registered = await engine.registerPreapproval(agent, {
    command: "git push",
    cwd: "/work",
    justification: "Loaded before the hard-deny change.",
  }, context);
  assert.equal(registered.outcome, "allowed");
  assert.equal(engine.status().preapprovals, 1);

  settings = { ...settings, mode: "auto", hardDenyPatterns: "git push" };
  await engine.handlePermission(agent, makeRequest({
    input: { command: "git push", cwd: "/work" },
  }), context);
  assert.equal(responses.length, 1);
  assert.equal(responses[0].response.behavior, "deny");
  assert.equal(providerCalls, 0);
  assert.equal(engine.status().challenges, 0);
  assert.equal(engine.status().preapprovals, 1);
  assert.match(engine.listDecisions()[0].source, /^hard-deny:/);
});

test("always-ask leaves the request pending without calling the provider", async () => {
  const agent = makeAgent();
  const { context, responses } = makeContext();
  let providerCalls = 0;
  const settings = makeSettings({
    allowPatterns: "git status",
    askPatterns: "git status",
  });
  const engine = new AutoModeEngine({
    getSettings: () => settings,
    classify: async () => {
      providerCalls += 1;
      return classifierResult();
    },
  });
  await engine.handlePermission(agent, makeRequest(), context);
  assert.equal(responses.length, 0);
  assert.equal(providerCalls, 0);
  assert.match(engine.listDecisions()[0].source, /^always-ask:/);
  assert.equal(engine.listDecisions()[0].outcome, "pending");
});

test("human denial invalidates a matching preapproval and blocks automatic reuse", async () => {
  const agent = makeAgent();
  const { context, responses } = makeContext();
  let settings = makeSettings({
    mode: "rules",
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
  await engine.registerPreapproval(agent, {
    command: "git status",
    cwd: "/work",
    justification: "Initial approval.",
  }, context);
  assert.equal(engine.status().preapprovals, 1);

  settings = { ...settings, mode: "off" };
  const humanRequest = makeRequest({ id: "human-request" });
  await engine.handlePermission(agent, humanRequest, context);
  await engine.handlePermissionAfter(agent, humanRequest.id, { behavior: "deny" }, context);
  assert.equal(engine.status().humanDenials, 1);
  assert.equal(engine.status().preapprovals, 0);

  settings = { ...settings, mode: "auto" };
  await engine.handlePermission(agent, makeRequest({ id: "after-denial" }), context);
  assert.equal(responses.length, 0);
  assert.equal(providerCalls, 0);
  assert.equal(engine.listDecisions()[0].source, "human-denial");
  assert.equal(engine.listDecisions()[0].outcome, "pending");
});

test("shell command, cwd, and tool mismatches do not consume a preapproval", async () => {
  const agent = makeAgent();
  const { context, responses } = makeContext();
  let settings = makeSettings({
    mode: "rules",
    hardDenyPatterns: "",
    allowPatterns: "^git status$",
  });
  const engine = new AutoModeEngine({ getSettings: () => settings });
  await engine.registerPreapproval(agent, {
    tool: "bash",
    command: "git status",
    cwd: "/work",
    justification: "Exact shell request.",
  }, context);
  settings = { ...settings, allowPatterns: "" };

  await engine.handlePermission(agent, makeRequest({
    id: "wrong-tool",
    name: "sh",
  }), context);
  await engine.handlePermission(agent, makeRequest({
    id: "wrong-cwd",
    input: { command: "git status", cwd: "/other" },
  }), context);
  await engine.handlePermission(agent, makeRequest({
    id: "wrong-command",
    input: { command: "git status --short", cwd: "/work" },
  }), context);
  assert.equal(responses.length, 0);
  assert.equal(engine.status().preapprovals, 1);

  await engine.handlePermission(agent, makeRequest({ id: "exact" }), context);
  assert.equal(responses.length, 1);
  assert.equal(responses[0].response.behavior, "allow");
  assert.equal(engine.status().preapprovals, 0);
});

test("non-shell input mismatches do not match and key order does not matter", async () => {
  const agent = makeAgent();
  const { context, responses } = makeContext();
  let settings = makeSettings({
    mode: "rules",
    hardDenyPatterns: "",
    allowPatterns: "read_file",
  });
  const engine = new AutoModeEngine({ getSettings: () => settings });
  await engine.registerPreapproval(agent, {
    tool: "read_file",
    input: { path: "/tmp/a", options: { b: 2, a: 1 } },
    justification: "Exact file read.",
  }, context);
  settings = { ...settings, allowPatterns: "" };

  await engine.handlePermission(agent, makeRequest({
    id: "wrong-input",
    name: "read_file",
    input: { path: "/tmp/b", options: { a: 1, b: 2 } },
  }), context);
  await engine.handlePermission(agent, makeRequest({
    id: "wrong-tool",
    name: "write_file",
    input: { path: "/tmp/a", options: { a: 1, b: 2 } },
  }), context);
  assert.equal(responses.length, 0);
  assert.equal(engine.status().preapprovals, 1);

  await engine.handlePermission(agent, makeRequest({
    id: "exact",
    name: "read_file",
    input: { options: { a: 1, b: 2 }, path: "/tmp/a" },
  }), context);
  assert.equal(responses.length, 1);
  assert.equal(responses[0].response.behavior, "allow");
});

test("preapprovals are single-use by default and reusable only when enabled", async () => {
  const agent = makeAgent();
  const { context, responses } = makeContext();
  const settings = makeSettings({
    mode: "rules",
    hardDenyPatterns: "",
    allowPatterns: "^git status$",
  });
  const engine = new AutoModeEngine({ getSettings: () => settings });
  await engine.registerPreapproval(agent, {
    command: "git status",
    cwd: "/work",
    justification: "Reusable approval.",
    singleUse: false,
  }, context);
  await engine.handlePermission(agent, makeRequest({ id: "first" }), context);
  await engine.handlePermission(agent, makeRequest({ id: "second" }), context);
  assert.equal(responses.length, 2);
  assert.equal(engine.status().preapprovals, 1);
  assert.equal(engine.clearPreapprovals(), 1);
  assert.equal(engine.status().preapprovals, 0);
});

test("expired preapprovals are not matched", async () => {
  const agent = makeAgent();
  const { context, responses } = makeContext();
  let now = 1_700_000_000_000;
  let settings = makeSettings({
    mode: "rules",
    hardDenyPatterns: "",
    allowPatterns: "^git status$",
  });
  const engine = new AutoModeEngine({ getSettings: () => settings, now: () => now });
  const registered = await engine.registerPreapproval(agent, {
    command: "git status",
    cwd: "/work",
    justification: "Short-lived approval.",
    ttlSeconds: 30,
  }, context);
  assert.equal(registered.expiresAt, new Date(now + 30_000).toISOString());
  settings = { ...settings, allowPatterns: "" };
  now += 31_000;
  await engine.handlePermission(agent, makeRequest(), context);
  assert.equal(responses.length, 0);
  assert.equal(engine.status().preapprovals, 0);
});

test("challenge revisions are scoped, single-chain, and return the real expiry", async () => {
  const agent = makeAgent();
  const { context, responses } = makeContext();
  let now = 1_700_000_000_000;
  const settings = makeSettings({ preapprovalTtlSeconds: 300, challengeTtlSeconds: 900 });
  let result = challengeResult();
  const engine = new AutoModeEngine({
    getSettings: () => settings,
    now: () => now,
    classify: async () => result,
  });
  const original = makeRequest({ id: "original" });
  await engine.handlePermission(agent, original, context);
  assert.equal(responses.length, 1);
  assert.equal(responses[0].response.behavior, "deny");
  const challenged = engine.listDecisions().find(entry => entry.outcome === "challenged");
  assert.ok(challenged?.challengeId);
  const challengeId = challenged.challengeId;
  assert.equal(engine.status().challenges, 1);

  await engine.handlePermissionAfter(agent, original.id, { behavior: "deny" }, context);
  assert.equal(engine.status().humanDenials, 0);

  const mismatch = await engine.registerPreapproval(agent, {
    command: "git status --short",
    cwd: "/work",
    justification: "Wrong request.",
    challengeId,
  }, context);
  assert.equal(mismatch.outcome, "error");
  const wrongAgent = await engine.registerPreapproval(makeAgent({ id: "agent-2" }), {
    command: "git status",
    cwd: "/work",
    justification: "Wrong agent.",
    challengeId,
  }, context);
  assert.equal(wrongAgent.outcome, "error");
  assert.equal(engine.status().challenges, 1);

  result = classifierResult();
  const allowed = await engine.registerPreapproval(agent, {
    tool: "bash",
    command: "git status",
    cwd: "/work",
    justification: "Purpose, scope, and reversibility are clear.",
    challengeId,
  }, context);
  assert.equal(allowed.outcome, "allowed");
  assert.ok(allowed.preapprovalId);
  assert.equal(allowed.expiresAt, new Date(now + 300_000).toISOString());
  assert.equal(engine.status().challenges, 0);
  assert.equal(engine.status().preapprovals, 1);

  const replay = await engine.registerPreapproval(agent, {
    tool: "bash",
    command: "git status",
    cwd: "/work",
    justification: "Replay attempt.",
    challengeId,
  }, context);
  assert.equal(replay.outcome, "error");
  assert.equal(engine.status().preapprovals, 1);

  await engine.handlePermission(agent, makeRequest({ id: "after-challenge" }), context);
  assert.equal(responses.at(-1)?.response.behavior, "allow");
  assert.equal(engine.status().preapprovals, 0);
});

test("maximum challenge rounds ends the chain without an approval", async () => {
  const agent = makeAgent();
  const { context } = makeContext();
  const settings = makeSettings({ maxChallenges: 2 });
  let calls = 0;
  const engine = new AutoModeEngine({
    getSettings: () => settings,
    classify: async () => {
      calls += 1;
      return challengeResult();
    },
  });
  await engine.handlePermission(agent, makeRequest(), context);
  const first = engine.listDecisions().find(entry => entry.outcome === "challenged");
  assert.ok(first?.challengeId);

  const second = await engine.registerPreapproval(agent, {
    tool: "bash",
    command: "git status",
    cwd: "/work",
    justification: "First revision.",
    challengeId: first.challengeId,
  }, context);
  assert.equal(second.outcome, "challenged");
  assert.ok(second.challengeId);
  assert.notEqual(second.challengeId, first.challengeId);
  assert.ok(second.expiresAt);

  const third = await engine.registerPreapproval(agent, {
    tool: "bash",
    command: "git status",
    cwd: "/work",
    justification: "Second revision.",
    challengeId: second.challengeId,
  }, context);
  assert.equal(third.outcome, "pending");
  assert.equal(third.challengeId, null);
  assert.equal(calls, 2);
  assert.equal(engine.status().challenges, 0);
  assert.equal(engine.status().preapprovals, 0);
});

test("concurrent use of one challenge cannot farm approvals", async () => {
  const agent = makeAgent();
  const { context } = makeContext();
  const settings = makeSettings();
  let classify: (settings: AutoModeSettings, input: ClassifierRequest) => Promise<ClassifierResult> =
    async () => challengeResult();
  const engine = new AutoModeEngine({
    getSettings: () => settings,
    classify: (settings, input) => classify(settings, input),
  });
  await engine.handlePermission(agent, makeRequest(), context);
  const challenged = engine.listDecisions().find(entry => entry.outcome === "challenged");
  assert.ok(challenged?.challengeId);

  const pending = deferred<ClassifierResult>();
  classify = () => pending.promise;
  const input = {
    tool: "bash",
    command: "git status",
    cwd: "/work",
    justification: "Concurrent revision.",
    challengeId: challenged.challengeId,
  };
  const first = engine.registerPreapproval(agent, input, context);
  const second = await engine.registerPreapproval(agent, input, context);
  assert.equal(second.outcome, "error");
  assert.match(second.message, /in progress/);
  pending.resolve(classifierResult());
  const firstResult = await first;
  assert.equal(firstResult.outcome, "allowed");
  assert.equal(engine.status().preapprovals, 1);
});

test("observe evaluates rules without calling the provider or creating state", async () => {
  const agent = makeAgent();
  const { context, responses } = makeContext();
  const settings = makeSettings({ mode: "observe" });
  let providerCalls = 0;
  const engine = new AutoModeEngine({
    getSettings: () => settings,
    classify: async () => {
      providerCalls += 1;
      return challengeResult();
    },
  });
  await engine.handlePermission(agent, makeRequest(), context);
  assert.equal(responses.length, 0);
  assert.equal(providerCalls, 0);
  assert.equal(engine.status().challenges, 0);
  assert.equal(engine.status().preapprovals, 0);
  assert.equal(engine.listDecisions()[0].outcome, "observed");
  assert.equal(engine.listDecisions()[0].source, "rules");
});

test("observe does not answer even when a hard-deny rule matches", async () => {
  const agent = makeAgent();
  const { context, responses } = makeContext();
  const engine = new AutoModeEngine({
    getSettings: () => makeSettings({
      mode: "observe",
      hardDenyPatterns: "git status",
    }),
  });
  await engine.handlePermission(agent, makeRequest(), context);
  assert.equal(responses.length, 0);
  assert.equal(engine.listDecisions()[0].outcome, "observed");
  assert.match(engine.listDecisions()[0].source, /^hard-deny:/);
});

test("rules and off modes never call the provider", async () => {
  const agent = makeAgent();
  const { context, responses } = makeContext();
  let settings = makeSettings({ mode: "rules" });
  let providerCalls = 0;
  const engine = new AutoModeEngine({
    getSettings: () => settings,
    classify: async () => {
      providerCalls += 1;
      return classifierResult();
    },
  });
  await engine.handlePermission(agent, makeRequest({ id: "rules" }), context);
  settings = { ...settings, mode: "off" };
  await engine.handlePermission(agent, makeRequest({ id: "off" }), context);
  assert.equal(providerCalls, 0);
  assert.equal(responses.length, 0);
  assert.equal(engine.listDecisions().length, 1);
  assert.equal(engine.listDecisions()[0].source, "rules");
});

test("provider errors, refusals, low confidence, and low margin leave pending", async t => {
  await t.test("provider error", async () => {
    const { context, responses } = makeContext();
    const settings = makeSettings();
    const engine = new AutoModeEngine({
      getSettings: () => settings,
      classify: async () => {
        throw new Error("provider unavailable");
      },
    });
    await engine.handlePermission(makeAgent(), makeRequest(), context);
    assert.equal(responses.length, 0);
    assert.equal(engine.listDecisions()[0].outcome, "error");
    assert.equal(engine.listDecisions()[0].source, "provider-error");
  });

  await t.test("refusal", async () => {
    const { context, responses } = makeContext();
    const settings = makeSettings();
    const engine = new AutoModeEngine({
      getSettings: () => settings,
      classify: async () => classifierResult({
        decision: "ask",
        confidence: 0,
        refusal: true,
        justification: "Refused.",
      }),
    });
    await engine.handlePermission(makeAgent(), makeRequest(), context);
    assert.equal(responses.length, 0);
    assert.equal(engine.listDecisions()[0].source, "provider-refusal");
  });

  await t.test("low confidence", async () => {
    const { context, responses } = makeContext();
    const settings = makeSettings();
    const engine = new AutoModeEngine({
      getSettings: () => settings,
      classify: async () => classifierResult({ confidence: 0.5 }),
    });
    await engine.handlePermission(makeAgent(), makeRequest(), context);
    assert.equal(responses.length, 0);
    assert.equal(engine.listDecisions()[0].source, "provider-threshold");
  });

  await t.test("low native margin", async () => {
    const { context, responses } = makeContext();
    const settings = makeSettings({ allowThreshold: 0.5 });
    const engine = new AutoModeEngine({
      getSettings: () => settings,
      classify: async () => classifierResult({
        confidence: 0.55,
        margin: 0.15,
        probabilities: { allow: 0.55, deny: 0.4, ask: 0.03, challenge: 0.02 },
      }),
    });
    await engine.handlePermission(makeAgent(), makeRequest(), context);
    assert.equal(responses.length, 0);
    assert.equal(engine.listDecisions()[0].source, "provider-margin");
  });
});

test("provider context is recursively redacted, budgeted, and transcript-off by default", async () => {
  assert.equal(DEFAULT_SETTINGS.includeTranscript, false);
  const agent = makeAgent({
    metadata: {
      "auto-mode/context": "agent secret=agent-secret",
      nested: { apiKey: "metadata-secret" },
    },
  });
  const { context, refetchCount } = makeContext();
  let captured: ClassifierRequest | null = null;
  const settings = makeSettings({
    context: "host token=host-secret",
    maxContextChars: 1000,
  });
  const engine = new AutoModeEngine({
    getSettings: () => settings,
    classify: async (_settings, input) => {
      captured = input;
      return classifierResult({ decision: "ask", confidence: 0.99 });
    },
  });
  await engine.handlePermission(agent, makeRequest({
    name: "read_file",
    input: {
      path: "/tmp/a",
      apiKey: "request-secret",
      nested: { password: "request-password" },
    },
  }), context);
  assert.ok(captured);
  const input = captured as ClassifierRequest;
  assert.equal(typeof input.state, "string");
  const state = input.state as string;
  for (const secret of [
    "host-secret",
    "agent-secret",
    "metadata-secret",
    "request-secret",
    "request-password",
  ]) {
    assert.equal(state.includes(secret), false);
  }
  assert.equal(state.includes("[redacted]"), true);
  assert.ok(state.length + input.instructions.length <= settings.maxContextChars);
  assert.equal(refetchCount(), 0);
});

test("response failures are audited and do not report success", async () => {
  const agent = makeAgent();
  const { context } = makeContext();
  const ref = context.paseo.agents.ref.bind(context.paseo.agents);
  context.paseo.agents.ref = agentId => {
    const handle = ref(agentId);
    handle.respondToPermission = async () => {
      throw new Error("response transport failed");
    };
    return handle;
  };
  const settings = makeSettings({
    mode: "rules",
    hardDenyPatterns: "",
    allowPatterns: "^git status$",
  });
  const engine = new AutoModeEngine({
    getSettings: () => settings,
  });
  await engine.handlePermission(agent, makeRequest(), context);
  assert.equal(engine.listDecisions()[0].outcome, "error");
  assert.equal(engine.listDecisions()[0].source, "response-error");
  assert.match(engine.listDecisions()[0].justification, /response transport failed/);
});
