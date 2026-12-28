import assert from "node:assert/strict";
import { spawn, type ChildProcessWithoutNullStreams } from "node:child_process";
import { once } from "node:events";
import { createInterface, type Interface as ReadlineInterface } from "node:readline";
import test from "node:test";
import type { McpStdioServerConfig } from "@getpaseo/protocol/agent-types";
import { PreapprovalBridge } from "../server/bridge";
import { AutoModeEngine } from "../server/engine";
import {
  makeAgent,
  makeContext,
  makeSettings,
} from "./helpers";

interface RpcResponse {
  id?: string | number | null;
  result?: unknown;
  error?: { code: number; message: string };
}

class McpClient {
  private readonly pending = new Map<string, {
    resolve: (message: RpcResponse) => void;
    reject: (error: Error) => void;
  }>();
  private readonly lines: ReadlineInterface;
  private nextId = 1;
  private stderr = "";

  constructor(
    private readonly child: ChildProcessWithoutNullStreams,
    private readonly config: McpStdioServerConfig,
  ) {
    this.lines = createInterface({ input: child.stdout });
    this.lines.on("line", line => {
      const message = JSON.parse(line) as RpcResponse;
      if (message.id === undefined || message.id === null) return;
      const pending = this.pending.get(String(message.id));
      if (!pending) return;
      this.pending.delete(String(message.id));
      pending.resolve(message);
    });
    child.stderr.setEncoding("utf8");
    child.stderr.on("data", chunk => {
      this.stderr += chunk;
    });
    child.on("error", error => {
      for (const pending of this.pending.values()) pending.reject(error);
      this.pending.clear();
    });
    child.on("exit", () => {
      for (const pending of this.pending.values()) {
        pending.reject(new Error(`MCP proxy exited. ${this.stderr}`));
      }
      this.pending.clear();
    });
  }

  static start(config: McpStdioServerConfig): McpClient {
    const child = spawn(config.command, config.args ?? [], {
      env: { ...process.env, ...config.env },
      stdio: ["pipe", "pipe", "pipe"],
    });
    return new McpClient(child, config);
  }

  request(method: string, params: unknown): Promise<RpcResponse> {
    const id = this.nextId;
    this.nextId += 1;
    const response = new Promise<RpcResponse>((resolve, reject) => {
      this.pending.set(String(id), { resolve, reject });
    });
    this.child.stdin.write(`${JSON.stringify({ jsonrpc: "2.0", id, method, params })}\n`);
    return response;
  }

  notify(method: string, params: unknown): void {
    this.child.stdin.write(`${JSON.stringify({ jsonrpc: "2.0", method, params })}\n`);
  }

  async close(): Promise<void> {
    this.lines.close();
    for (const pending of this.pending.values()) {
      pending.reject(new Error("MCP client closed."));
    }
    this.pending.clear();
    this.child.stdin.end();
    if (this.child.exitCode === null && this.child.signalCode === null) {
      const exited = once(this.child, "exit");
      this.child.kill();
      await exited;
    }
  }
}

function preapprovalParams() {
  return {
    name: "preapprove",
    arguments: {
      command: "git status",
      cwd: "/work",
      justification: "Loopback bridge integration test.",
    },
  };
}

test("MCP proxy handles JSON-RPC, preapproval, inactive bridge rejection, and cleanup", {
  timeout: 10000,
}, async t => {
  const agent = makeAgent();
  const settings = makeSettings({
    mode: "rules",
    hardDenyPatterns: "",
    allowPatterns: "^git status$",
  });
  const engine = new AutoModeEngine({ getSettings: () => settings });
  const { context } = makeContext();
  const bridge = new PreapprovalBridge(engine);
  bridge.registerAgent(agent, context);
  engine.registerBridge(agent.id, "mcp");
  t.after(() => bridge.close());

  const config = await bridge.mcpConfig(agent.id);
  assert.equal(config.type, "stdio");
  assert.equal(config.args?.[0], "-e");
  assert.match(config.env?.AUTO_MODE_AGENT_TOKEN ?? "", /^[a-f0-9]{64}$/);
  const client = McpClient.start(config);
  t.after(() => client.close());

  const initialized = await client.request("initialize", { protocolVersion: "2024-11-05" });
  const initializeResult = initialized.result as {
    protocolVersion: string;
    serverInfo: { name: string };
  };
  assert.equal(initializeResult.protocolVersion, "2024-11-05");
  assert.equal(initializeResult.serverInfo.name, "auto-mode");
  client.notify("notifications/initialized", {});
  assert.deepEqual((await client.request("ping", {})).result, {});

  const listed = await client.request("tools/list", {});
  const tools = (listed.result as { tools: Array<{ name: string }> }).tools;
  assert.equal(tools.length, 1);
  assert.equal(tools[0].name, "preapprove");

  const unknown = await client.request("unknown/method", {});
  assert.equal(unknown.error?.code, -32601);

  const called = await client.request("tools/call", preapprovalParams());
  const callResult = called.result as {
    structuredContent: { outcome: string; preapprovalId: string | null };
    isError: boolean;
  };
  assert.equal(callResult.structuredContent.outcome, "allowed");
  assert.ok(callResult.structuredContent.preapprovalId);
  assert.equal(callResult.isError, false);
  assert.equal(engine.status().preapprovals, 1);

  engine.clearBridge(agent.id);
  const inactive = await client.request("tools/call", preapprovalParams());
  const inactiveResult = inactive.result as {
    structuredContent: { outcome: string; message: string };
    isError: boolean;
  };
  assert.equal(inactiveResult.structuredContent.outcome, "error");
  assert.match(inactiveResult.structuredContent.message, /403/);
  assert.equal(inactiveResult.isError, true);
  assert.equal(engine.status().preapprovals, 1);

  await bridge.close();
  assert.deepEqual(bridge.status(), { mcpRunning: false, mcpPort: null });
});

test("one agent cannot use another agent's MCP token", { timeout: 10000 }, async t => {
  const first = makeAgent({ id: "agent-1" });
  const second = makeAgent({ id: "agent-2" });
  const settings = makeSettings({
    mode: "rules",
    hardDenyPatterns: "",
    allowPatterns: "^git status$",
  });
  const engine = new AutoModeEngine({ getSettings: () => settings });
  const { context } = makeContext();
  const bridge = new PreapprovalBridge(engine);
  bridge.registerAgent(first, context);
  bridge.registerAgent(second, context);
  engine.registerBridge(first.id, "mcp");
  engine.registerBridge(second.id, "mcp");
  t.after(() => bridge.close());

  const firstConfig = await bridge.mcpConfig(first.id);
  const secondConfig = await bridge.mcpConfig(second.id);
  assert.notEqual(
    firstConfig.env?.AUTO_MODE_AGENT_TOKEN,
    secondConfig.env?.AUTO_MODE_AGENT_TOKEN,
  );
  const spoofed = McpClient.start({
    ...secondConfig,
    env: {
      ...secondConfig.env,
      AUTO_MODE_AGENT_TOKEN: firstConfig.env?.AUTO_MODE_AGENT_TOKEN ?? "",
    },
  });
  t.after(() => spoofed.close());

  const response = await spoofed.request("tools/call", preapprovalParams());
  const result = response.result as {
    structuredContent: { outcome: string; message: string };
    isError: boolean;
  };
  assert.equal(result.structuredContent.outcome, "error");
  assert.match(result.structuredContent.message, /401/);
  assert.equal(result.isError, true);
  assert.equal(engine.status().preapprovals, 0);
});
