import assert from "node:assert/strict";
import type { PaseoApi } from "@getpaseo/client";
import type { PluginServerContext } from "@getpaseo/plugin/server";
import test from "node:test";
import contribute from "../index.server";
import { decideRoutesRpc, testDecideRpc } from "../shared/contracts";
import { inFlightStdioChildrenSnapshot, resetStdioTeardownForTests } from "../server/decide";
import type { AutoModeSettings } from "../shared/settings";
import {
  createDecide,
  decideSettings,
  DECIDE_MODEL,
  DECIDE_UPSTREAM,
} from "./helpers";

type RpcHandler = (input: unknown, context: unknown) => Promise<unknown>;

/**
 * The smallest plugin server that index.server's contribution needs: settings reads, hook
 * registration, and RPC handler capture. Nothing else in PluginServerContext is touched.
 */
function pluginHarness(values: AutoModeSettings): {
  server: PluginServerContext;
  handlers: Map<string, RpcHandler>;
} {
  const handlers = new Map<string, RpcHandler>();
  const server = {
    registerSettings: () => ({
      read: async () => ({ status: "ready" as const, revision: "test-revision", values }),
      subscribe: () => async () => {},
    }),
    addHook: () => () => {},
    handle: (contract: { name: string }, handler: RpcHandler) => {
      handlers.set(contract.name, handler);
    },
  } as unknown as PluginServerContext;
  return { server, handlers };
}

test("the decide-routes RPC lists the binary's hard-coded routes", { timeout: 30000 }, async t => {
  const fixture = await createDecide();
  const { server, handlers } = pluginHarness(decideSettings(fixture.path, "allow"));
  const cleanup = contribute(server);
  t.after(async () => {
    await cleanup();
    resetStdioTeardownForTests();
    await fixture.remove();
  });

  const decideRoutes = handlers.get(decideRoutesRpc.name);
  assert.ok(decideRoutes !== undefined);
  const paseo = {} as unknown as PaseoApi;

  const result = decideRoutesRpc.output.safeParse(await decideRoutes({}, { paseo }));
  assert.equal(result.success, true);
  if (!result.success) return;
  assert.equal(result.data.ok, true);
  assert.equal(result.data.defaultRoute, "allow");
  assert.deepEqual(result.data.routes.map(route => route.name), ["allow", "refusal"]);
  assert.equal(result.data.routes[0]?.model, DECIDE_MODEL);
  assert.equal(result.data.routes[0]?.upstream, DECIDE_UPSTREAM);
});

test("the decide-test RPC drives a stdio decide end to end and refuses after cleanup", { timeout: 30000 }, async t => {
  const fixture = await createDecide();
  const { server, handlers } = pluginHarness(decideSettings(fixture.path, "allow"));
  const cleanup = contribute(server);
  t.after(async () => {
    await cleanup();
    resetStdioTeardownForTests();
    await fixture.remove();
  });

  const testDecide = handlers.get(testDecideRpc.name);
  assert.ok(testDecide !== undefined);
  const paseo = {} as unknown as PaseoApi;

  const first = testDecideRpc.output.safeParse(await testDecide({}, { paseo }));
  assert.equal(first.success, true);
  if (!first.success) return;
  assert.equal(first.data.ok, true);
  assert.equal(first.data.model, DECIDE_MODEL);
  assert.equal(first.data.route, "allow");
  assert.equal(first.data.upstream, DECIDE_UPSTREAM);
  assert.equal(first.data.decision, "allow");
  assert.equal(first.data.confidence, 0.92);
  assert.ok(first.data.latencyMs >= 0);
  assert.deepEqual(inFlightStdioChildrenSnapshot(), []);

  await cleanup();

  const second = testDecideRpc.output.safeParse(await testDecide({}, { paseo }));
  assert.equal(second.success, true);
  if (!second.success) return;
  assert.equal(second.data.ok, false);
  assert.equal(second.data.message, "Decide test failed.");
  assert.match(second.data.justification, /shutting down/);
  assert.equal(second.data.route, null);
  assert.equal(second.data.upstream, null);
  assert.deepEqual(inFlightStdioChildrenSnapshot(), []);
});
