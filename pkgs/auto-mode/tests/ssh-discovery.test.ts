import assert from "node:assert/strict";
import test from "node:test";
import { AutoModeEngine } from "../server/engine";
import {
  makeAgent,
  makeContext,
  makeRequest,
  makeSettings,
} from "./helpers";

const MANUAL_KEY = "auto-mode/ssh-hosts";
const DISCOVERED_KEY = "auto-mode/ssh-discovered/cregg";

function settings(overrides: Parameters<typeof makeSettings>[0] = {}) {
  return makeSettings({
    mode: "rules",
    hardDenyPatterns: "",
    askPatterns: "",
    allowPatterns: "^git status$",
    ...overrides,
  });
}

function request(command: string, id: string) {
  return makeRequest({ id, input: { command, cwd: "/work" } });
}

test("legacy host metadata does not block stripping or cause writes", async () => {
  const metadata = {
    [MANUAL_KEY]: { cregg: false },
    [DISCOVERED_KEY]: false,
  };
  const agent = makeAgent({ metadata });
  const { context, responses, metadataWrites, getCurrentMetadata } = makeContext({
    initialMetadata: metadata,
  });
  const settingsValue = settings();
  const engine = new AutoModeEngine({ getSettings: () => settingsValue });

  await engine.handlePermission(agent, request("ssh cregg git status", "remote"), context);

  assert.equal(responses.length, 1);
  assert.equal(responses[0].response.behavior, "allow");
  assert.equal(metadataWrites.length, 0);
  assert.deepEqual(getCurrentMetadata(), metadata);
  assert.deepEqual(agent.metadata, metadata);
});

test("invalid legacy metadata is ignored without writes", async () => {
  const metadata = {
    [MANUAL_KEY]: "invalid",
    [DISCOVERED_KEY]: true,
  };
  const agent = makeAgent({ metadata });
  const { context, responses, metadataWrites, getCurrentMetadata } = makeContext({
    initialMetadata: metadata,
  });
  const settingsValue = settings();
  const engine = new AutoModeEngine({ getSettings: () => settingsValue });

  await engine.handlePermission(agent, request("ssh cregg git status", "remote"), context);

  assert.equal(responses.length, 1);
  assert.equal(responses[0].response.behavior, "allow");
  assert.equal(metadataWrites.length, 0);
  assert.deepEqual(getCurrentMetadata(), metadata);
});

test("interactive, option, and registration paths leave legacy metadata untouched", async () => {
  const metadata = {
    [MANUAL_KEY]: { cregg: true },
    [DISCOVERED_KEY]: false,
  };
  const agent = makeAgent({ metadata });
  const { context, responses, metadataWrites, getCurrentMetadata } = makeContext({
    initialMetadata: metadata,
  });
  const settingsValue = settings({ allowPatterns: "" });
  const engine = new AutoModeEngine({ getSettings: () => settingsValue });

  await engine.handlePermission(agent, request("ssh cregg", "interactive"), context);
  await engine.handlePermission(agent, request("ssh -p 22 cregg git status", "options"), context);
  const registered = await engine.registerPreapproval(agent, {
    command: "ssh cregg git status",
    cwd: "/work",
    justification: "Registration must not write legacy host metadata.",
  }, context);

  assert.equal(responses.length, 0);
  assert.equal(registered.outcome, "pending");
  assert.equal(metadataWrites.length, 0);
  assert.deepEqual(getCurrentMetadata(), metadata);
  assert.deepEqual(agent.metadata, metadata);
});
