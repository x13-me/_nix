import assert from "node:assert/strict";
import type { PaseoApi } from "@getpaseo/client";
import type { PluginServerContext } from "@getpaseo/plugin/server";
import test from "node:test";
import contribute from "../index.server";
import { testProviderRpc } from "../shared/contracts";
import { inFlightStdioChildrenSnapshot, resetStdioTeardownForTests } from "../server/providers";
import type { AutoModeSettings } from "../shared/settings";
import {
  createTranslator,
  stdioSettings,
  TRANSLATOR_MODEL,
  TRANSLATOR_UPSTREAM,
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

test("the provider-test RPC drives a stdio translator end to end and refuses after cleanup", { timeout: 30000 }, async t => {
  const fixture = await createTranslator();
  const { server, handlers } = pluginHarness(stdioSettings(fixture.path, "allow"));
  const cleanup = contribute(server);
  t.after(async () => {
    await cleanup();
    resetStdioTeardownForTests();
    await fixture.remove();
  });

  const testProvider = handlers.get(testProviderRpc.name);
  assert.ok(testProvider !== undefined);
  const paseo = {} as unknown as PaseoApi;

  const first = testProviderRpc.output.safeParse(await testProvider({}, { paseo }));
  assert.equal(first.success, true);
  if (!first.success) return;
  assert.equal(first.data.ok, true);
  assert.equal(first.data.provider, "decision-api");
  assert.equal(first.data.model, TRANSLATOR_MODEL);
  assert.equal(first.data.route, "allow");
  assert.equal(first.data.upstream, TRANSLATOR_UPSTREAM);
  assert.equal(first.data.decision, "allow");
  assert.equal(first.data.confidence, 0.92);
  assert.ok(first.data.latencyMs >= 0);
  assert.deepEqual(inFlightStdioChildrenSnapshot(), []);

  await cleanup();

  const second = testProviderRpc.output.safeParse(await testProvider({}, { paseo }));
  assert.equal(second.success, true);
  if (!second.success) return;
  assert.equal(second.data.ok, false);
  assert.equal(second.data.message, "Provider test failed.");
  assert.match(second.data.justification, /shutting down/);
  assert.equal(second.data.route, null);
  assert.equal(second.data.upstream, null);
  assert.deepEqual(inFlightStdioChildrenSnapshot(), []);
});
