import assert from "node:assert/strict";
import test from "node:test";
import { AutoModeEngine } from "../server/engine";
import {
  MCP_PREAPPROVAL_TOOL,
  MCP_SERVER_NAME,
  NATIVE_PREAPPROVAL_TOOL,
} from "../server/preapproval";
import type { ClassifierRequest } from "../server/providers";
import {
  classifierResult,
  makeAgent,
  makeContext,
  makeRequest,
  makeSettings,
} from "./helpers";

test("only the injected bridge kind is auto-allowed for an agent", async () => {
  const agent = makeAgent();
  const { context, responses } = makeContext();
  const settings = makeSettings({ mode: "off" });
  const engine = new AutoModeEngine({ getSettings: () => settings });
  const nativeRequest = makeRequest({
    id: "spoofed-native",
    name: NATIVE_PREAPPROVAL_TOOL,
    input: { command: "echo hello", cwd: "/work", justification: "test" },
  });

  await engine.handlePermission(agent, nativeRequest, context);
  assert.equal(responses.length, 0);

  engine.registerBridge(agent.id, "native");
  await engine.handlePermission(agent, makeRequest({
    id: "registered-native",
    name: NATIVE_PREAPPROVAL_TOOL,
    input: { command: "echo hello", cwd: "/work", justification: "test" },
  }), context);
  assert.equal(responses.length, 1);
  assert.equal(responses[0].response.behavior, "allow");

  await engine.handlePermission(agent, makeRequest({
    id: "wrong-kind",
    name: MCP_PREAPPROVAL_TOOL,
    mcp: { server: MCP_SERVER_NAME, tool: MCP_PREAPPROVAL_TOOL },
    input: { command: "echo hello", cwd: "/work", justification: "test" },
  }), context);
  assert.equal(responses.length, 1);

  engine.registerBridge(agent.id, "mcp");
  await engine.handlePermission(agent, makeRequest({
    id: "registered-mcp",
    name: MCP_PREAPPROVAL_TOOL,
    mcp: { server: MCP_SERVER_NAME, tool: MCP_PREAPPROVAL_TOOL },
    input: { command: "echo hello", cwd: "/work", justification: "test" },
  }), context);
  assert.equal(responses.length, 2);
  assert.equal(responses[1].response.behavior, "allow");

  engine.clearBridge(agent.id);
  await engine.handlePermission(agent, makeRequest({
    id: "cleared-native",
    name: NATIVE_PREAPPROVAL_TOOL,
    input: { command: "echo hello", cwd: "/work", justification: "test" },
  }), context);
  assert.equal(responses.length, 2);
});

test("fresh preapproval justification reaches the classifier", async () => {
  const agent = makeAgent();
  const { context } = makeContext();
  const settings = makeSettings();
  let captured: ClassifierRequest | null = null;
  const engine = new AutoModeEngine({
    getSettings: () => settings,
    classify: async (_settings, input) => {
      captured = input;
      return classifierResult();
    },
  });
  const result = await engine.registerPreapproval(agent, {
    command: "git status",
    cwd: "/work",
    justification: "Fresh purpose, scope, and reversibility justification.",
  }, context);
  assert.equal(result.outcome, "allowed");
  assert.ok(captured);
  const input = captured as ClassifierRequest;
  assert.equal(typeof input.state, "string");
  assert.match(input.state as string, /Fresh purpose, scope, and reversibility justification/);
});

test("challenge mismatch and invalid input return audited errors", async () => {
  const agent = makeAgent();
  const { context } = makeContext();
  const settings = makeSettings();
  let providerCalls = 0;
  const engine = new AutoModeEngine({
    getSettings: () => settings,
    classify: async () => {
      providerCalls += 1;
      return classifierResult();
    },
  });

  const mismatch = await engine.registerPreapproval(agent, {
    command: "git status",
    cwd: "/work",
    justification: "Missing challenge.",
    challengeId: "missing-challenge",
  }, context);
  assert.equal(mismatch.outcome, "error");
  assert.equal(engine.listDecisions()[0].source, "challenge-mismatch");
  assert.equal(engine.listDecisions()[0].outcome, "error");

  const invalid = await engine.registerPreapproval(agent, {
    justification: "",
  }, context);
  assert.equal(invalid.outcome, "error");
  assert.equal(engine.listDecisions()[0].source, "preapproval-input");
  assert.equal(providerCalls, 0);
});

test("mode-off preapproval results are audited", async () => {
  const agent = makeAgent();
  const { context } = makeContext();
  const settings = makeSettings({ mode: "off" });
  const engine = new AutoModeEngine({ getSettings: () => settings });
  const result = await engine.registerPreapproval(agent, {
    command: "git status",
    cwd: "/work",
    justification: "Off-mode request.",
  }, context);
  assert.equal(result.outcome, "pending");
  assert.equal(engine.listDecisions()[0].source, "mode-off");
  assert.equal(engine.listDecisions()[0].outcome, "pending");
});
