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

test("pending-request overflow keeps identical requests pending after capacity frees", async () => {
  const agent = makeAgent();
  const { context, responses } = makeContext();
  let settings = makeSettings({ mode: "off" });
  const engine = new AutoModeEngine({
    getSettings: () => settings,
    classify: async () => classifierResult(),
  });

  for (let index = 0; index < 1000; index += 1) {
    await engine.handlePermission(agent, makeRequest({ id: `pending-${index}` }), context);
  }

  settings = {
    ...settings,
    mode: "auto",
    hardDenyPatterns: "",
    allowPatterns: "^git status$",
  };
  await engine.handlePermission(agent, makeRequest({ id: "overflow" }), context);
  assert.equal(engine.listDecisions()[0].source, "state-limit");

  await engine.handlePermissionAfter(agent, "overflow", { behavior: "deny" }, context);
  await engine.handlePermissionAfter(agent, "pending-0", { behavior: "allow" }, context);
  await engine.handlePermission(agent, makeRequest({ id: "after-capacity" }), context);

  assert.equal(responses.length, 0);
  assert.equal(engine.listDecisions()[0].source, "state-limit");
  assert.equal(engine.listDecisions()[0].outcome, "pending");
  assert.match(engine.listDecisions()[0].justification, /safety limit/);
  assert.doesNotMatch(engine.listDecisions()[0].justification, /human denial/i);
});
