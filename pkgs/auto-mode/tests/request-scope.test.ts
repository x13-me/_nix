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

test("non-tool prompts are ignored without audits, responses, or provider calls", async () => {
  const agent = makeAgent();
  const { context, responses, timeline, metadataWrites } = makeContext();
  const settings = makeSettings({ hardDenyPatterns: "", askPatterns: "", allowPatterns: "" });
  let providerCalls = 0;
  const engine = new AutoModeEngine({
    getSettings: () => settings,
    classify: async () => {
      providerCalls += 1;
      return classifierResult();
    },
  });

  for (const kind of ["question", "plan", "mode", "other"] as const) {
    await engine.handlePermission(agent, makeRequest({
      id: kind,
      kind,
      input: { command: "ssh newhost git status", cwd: "/work" },
    }), context);
    await engine.handlePermissionAfter(agent, kind, { behavior: "allow" }, context);
  }

  assert.equal(responses.length, 0);
  assert.equal(providerCalls, 0);
  assert.equal(timeline.length, 0);
  assert.equal(metadataWrites.length, 0);
  assert.equal(engine.listDecisions().length, 0);
});
