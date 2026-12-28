import assert from "node:assert/strict";
import test from "node:test";
import { AutoModeEngine } from "../server/engine";
import type { ClassifierRequest, ClassifierResult } from "../server/providers";
import {
  classifierResult,
  makeAgent,
  makeContext,
  makeRequest,
  makeSettings,
} from "./helpers";

function sshRequest(command: string, id = "ssh-request") {
  return makeRequest({ id, input: { command, cwd: "/work" } });
}

function ruleSettings(overrides: Parameters<typeof makeSettings>[0] = {}) {
  return makeSettings({
    mode: "rules",
    hardDenyPatterns: "",
    askPatterns: "",
    allowPatterns: "",
    ...overrides,
  });
}

function exactCommandPattern(command: string): string {
  return `^${command.replace(/[.*+?^${}()|[\]\\]/g, "\\$&")}$`;
}

test("any simple SSH host has its prefix stripped for hard-deny evaluation", async () => {
  const agent = makeAgent();
  const { context, responses } = makeContext();
  const settings = ruleSettings({ hardDenyPatterns: "^git reset --hard$" });
  const engine = new AutoModeEngine({ getSettings: () => settings });

  await engine.handlePermission(agent, sshRequest("ssh anywhere git reset --hard"), context);

  assert.equal(responses.length, 1);
  assert.equal(responses[0].response.behavior, "deny");
  assert.match(engine.listDecisions()[0].source, /^hard-deny:/);
});

test("plain and quoted remote commands use the allowlist for every host", async () => {
  const agent = makeAgent();
  const { context, responses } = makeContext();
  const settings = ruleSettings({ allowPatterns: "^git status$" });
  const engine = new AutoModeEngine({ getSettings: () => settings });

  await engine.handlePermission(agent, sshRequest("ssh cregg git status", "plain"), context);
  await engine.handlePermission(agent, sshRequest("ssh polka 'git status'", "single"), context);
  await engine.handlePermission(agent, sshRequest("ssh user@example \"git status\"", "double"), context);

  assert.equal(responses.length, 3);
  assert.deepEqual(responses.map(entry => entry.response.behavior), ["allow", "allow", "allow"]);
  assert.equal(engine.listDecisions(10).every(entry => entry.source.startsWith("allowlist:")), true);
});

test("harness shell-name payloads strip the SSH prefix", async () => {
  const agent = makeAgent();
  const { context, responses, metadataWrites } = makeContext();
  const settings = ruleSettings({ allowPatterns: "^git status$" });
  const engine = new AutoModeEngine({ getSettings: () => settings });

  await engine.handlePermission(agent, makeRequest({
    name: "bash: ssh newhost git status",
    input: {},
  }), context);

  assert.equal(responses.length, 1);
  assert.equal(responses[0].response.behavior, "allow");
  assert.equal(metadataWrites.length, 0);
  assert.equal(engine.listDecisions()[0].summary, "ssh newhost git status");
  assert.match(engine.listDecisions()[0].source, /^allowlist:/);
});

test("plain interactive SSH stays pending", async () => {
  const agent = makeAgent();
  const { context, responses } = makeContext();
  const settings = ruleSettings({ allowPatterns: "^ssh cregg$" });
  const engine = new AutoModeEngine({ getSettings: () => settings });

  await engine.handlePermission(agent, sshRequest("ssh cregg"), context);

  assert.equal(responses.length, 0);
  assert.equal(engine.listDecisions()[0].source, "ssh-interactive");
  assert.equal(engine.listDecisions()[0].outcome, "pending");
});

test("the classifier receives the remote command and SSH context", async () => {
  const agent = makeAgent();
  const { context } = makeContext();
  const settings = makeSettings({ hardDenyPatterns: "", askPatterns: "", allowPatterns: "" });
  let captured: ClassifierRequest | null = null;
  const engine = new AutoModeEngine({
    getSettings: () => settings,
    classify: async (_settings, input) => {
      captured = input;
      return classifierResult({ decision: "ask" });
    },
  });

  await engine.handlePermission(agent, sshRequest("ssh cregg 'git status'"), context);

  assert.ok(captured);
  const state = JSON.parse((captured as ClassifierRequest).state as string) as {
    request: { summary: string };
    ssh: { hostname: string; command: string };
  };
  assert.equal(state.request.summary, "git status");
  assert.deepEqual(state.ssh, { hostname: "cregg", command: "git status" });
});

test("observe records the remote rule result without answering or calling a provider", async () => {
  const agent = makeAgent();
  const { context, responses } = makeContext();
  const settings = ruleSettings({
    mode: "observe",
    hardDenyPatterns: "^git reset --hard$",
  });
  let providerCalls = 0;
  const engine = new AutoModeEngine({
    getSettings: () => settings,
    classify: async () => {
      providerCalls += 1;
      return classifierResult();
    },
  });

  await engine.handlePermission(agent, sshRequest("ssh cregg git reset --hard"), context);

  assert.equal(responses.length, 0);
  assert.equal(providerCalls, 0);
  assert.equal(engine.listDecisions()[0].outcome, "observed");
  assert.match(engine.listDecisions()[0].source, /^hard-deny:/);
});

test("hard-deny rules for the original SSH command still win", async () => {
  const agent = makeAgent();
  const { context, responses } = makeContext();
  const settings = ruleSettings({
    hardDenyPatterns: "^ssh\\s",
    allowPatterns: "^git status$",
  });
  const engine = new AutoModeEngine({ getSettings: () => settings });

  await engine.handlePermission(agent, sshRequest("ssh cregg git status"), context);

  assert.equal(responses.length, 1);
  assert.equal(responses[0].response.behavior, "deny");
  assert.match(engine.listDecisions()[0].source, /^hard-deny:/);
});

test("always-ask rules for the original SSH command still win", async () => {
  const agent = makeAgent();
  const { context, responses } = makeContext();
  const settings = ruleSettings({
    askPatterns: "^ssh\\s",
    allowPatterns: "^git status$",
  });
  const engine = new AutoModeEngine({ getSettings: () => settings });

  await engine.handlePermission(agent, sshRequest("ssh cregg git status"), context);

  assert.equal(responses.length, 0);
  assert.match(engine.listDecisions()[0].source, /^always-ask:/);
});

test("SSH options stay pending", async () => {
  const agent = makeAgent();
  const { context, responses } = makeContext();
  const settings = ruleSettings({ allowPatterns: "^git status$" });
  const engine = new AutoModeEngine({ getSettings: () => settings });

  await engine.handlePermission(agent, sshRequest("ssh -p 22 cregg git status"), context);

  assert.equal(responses.length, 0);
  assert.equal(engine.listDecisions()[0].source, "ssh-unsupported");
});

test("local shell expansion and operators are unsupported", async () => {
  for (const command of [
    "ssh cregg echo $HOME",
    "ssh cregg \"echo $HOME\"",
    "ssh cregg \"echo `id`\"",
    "ssh cregg echo hi; git status",
  ]) {
    const agent = makeAgent();
    const { context, responses } = makeContext();
    const settings = ruleSettings({ allowPatterns: "^echo " });
    const engine = new AutoModeEngine({ getSettings: () => settings });

    await engine.handlePermission(agent, sshRequest(command), context);

    assert.equal(responses.length, 0, command);
    assert.equal(engine.listDecisions()[0].source, "ssh-unsupported", command);
  }
});

test("single-quoted remote commands preserve shell syntax for local evaluation", async () => {
  const agent = makeAgent();
  const { context, responses } = makeContext();
  const settings = ruleSettings({ allowPatterns: "^echo " });
  const engine = new AutoModeEngine({ getSettings: () => settings });

  await engine.handlePermission(agent, sshRequest("ssh cregg 'echo $HOME; git status'"), context);

  assert.equal(responses.length, 1);
  assert.equal(responses[0].response.behavior, "allow");
});

test("a full-command allowlist pattern does not match the stripped remote command", async () => {
  const agent = makeAgent();
  const { context, responses } = makeContext();
  const command = "ssh cregg git status";
  const settings = ruleSettings({ allowPatterns: exactCommandPattern(command) });
  const engine = new AutoModeEngine({ getSettings: () => settings });

  await engine.handlePermission(agent, sshRequest(command), context);

  assert.equal(responses.length, 0);
  assert.equal(engine.listDecisions()[0].source, "rules");
});

test("an exact allowlist rule can create preapprovals for interactive and option forms", async () => {
  const commands = ["ssh cregg", "ssh -p 22 cregg git status"];
  for (const [index, command] of commands.entries()) {
    const agent = makeAgent();
    const { context, responses } = makeContext();
    const settings = ruleSettings({ allowPatterns: exactCommandPattern(command) });
    const engine = new AutoModeEngine({ getSettings: () => settings });
    const registered = await engine.registerPreapproval(agent, {
      command,
      cwd: "/work",
      justification: "Explicit exact-rule allowance for this SSH form.",
    }, context);
    assert.equal(registered.outcome, "allowed", command);

    await engine.handlePermission(agent, sshRequest(command, `exact-${index}`), context);

    assert.equal(responses.length, 1, command);
    assert.equal(responses[0].response.behavior, "allow", command);
    assert.match(engine.listDecisions()[0].source, /^preapproval:/);
  }
});

test("interactive and option registrations stay pending without an exact allowing rule", async () => {
  for (const command of ["ssh cregg", "ssh -p 22 cregg git status"]) {
    const agent = makeAgent();
    const { context } = makeContext();
    const settings = ruleSettings();
    const engine = new AutoModeEngine({ getSettings: () => settings });
    const registered = await engine.registerPreapproval(agent, {
      command,
      cwd: "/work",
      justification: "No exact allowing rule exists for this form.",
    }, context);
    assert.equal(registered.outcome, "pending", command);
  }
});

test("direct registration evaluates the stripped remote command", async () => {
  const agent = makeAgent();
  const { context } = makeContext();
  const settings = ruleSettings({ allowPatterns: "^git status$" });
  const engine = new AutoModeEngine({ getSettings: () => settings });

  const registered = await engine.registerPreapproval(agent, {
    command: "ssh anywhere git status",
    cwd: "/work",
    justification: "Register the exact remote status request.",
  }, context);

  assert.equal(registered.outcome, "allowed");
  assert.equal(engine.status().preapprovals, 1);
});

test("classifier refusals for remote commands remain pending", async () => {
  const agent = makeAgent();
  const { context, responses } = makeContext();
  const settings = makeSettings({ hardDenyPatterns: "", askPatterns: "", allowPatterns: "" });
  const engine = new AutoModeEngine({
    getSettings: () => settings,
    classify: async (): Promise<ClassifierResult> => classifierResult({
      decision: "ask",
      refusal: true,
      justification: "Refused for this test.",
    }),
  });

  await engine.handlePermission(agent, sshRequest("ssh cregg git status"), context);

  assert.equal(responses.length, 0);
  assert.equal(engine.listDecisions()[0].source, "provider-refusal");
  assert.equal(engine.listDecisions()[0].outcome, "pending");
});
