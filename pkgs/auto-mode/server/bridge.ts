import { createHmac, randomBytes, timingSafeEqual } from "node:crypto";
import { createServer, type Server } from "node:http";
import type { AddressInfo, Socket } from "node:net";
import type { McpStdioServerConfig } from "@getpaseo/protocol/agent-types";
import type {
  PluginHookAgent,
  PluginHookContext,
  PluginSessionOpenRequest,
} from "@getpaseo/plugin/server";
import type { AutoModeEngine } from "./engine";
import { redactText, truncate } from "./policy";
import { preapprovalInputSchema } from "./preapproval";

type PaseoApi = PluginHookContext["paseo"];

const MAX_BODY_BYTES = 1_000_000;
const MAX_AGENTS = 1000;

const PROXY_SOURCE = String.raw`
const http = require("node:http");
const port = process.env.AUTO_MODE_MCP_PORT;
const agentId = process.env.AUTO_MODE_AGENT_ID;
const token = process.env.AUTO_MODE_AGENT_TOKEN;
function send(message) {
  process.stdout.write(JSON.stringify(message) + "\n");
}
function result(id, value) {
  send({ jsonrpc: "2.0", id: id, result: value });
}
function failure(id, code, message) {
  send({ jsonrpc: "2.0", id: id, error: { code: code, message: message } });
}
function callBridge(input) {
  return new Promise((resolve, reject) => {
    const body = JSON.stringify({ agentId: agentId, token: token, input: input });
    const request = http.request({
      host: "127.0.0.1",
      port: Number(port),
      path: "/preapprove",
      method: "POST",
      headers: {
        "content-type": "application/json",
        "content-length": Buffer.byteLength(body),
      },
    }, response => {
      let text = "";
      response.setEncoding("utf8");
      response.on("data", chunk => { text += chunk; });
      response.on("end", () => {
        try {
          const value = JSON.parse(text);
          if (response.statusCode !== 200) {
            resolve({
              outcome: "error",
              message: "Auto Mode bridge returned HTTP " + response.statusCode + ".",
              justification: "The bridge request was not evaluated.",
              preapprovalId: null,
              challengeId: null,
              expiresAt: null,
            });
            return;
          }
          resolve(value);
        } catch {
          reject(new Error("Auto Mode bridge returned invalid JSON."));
        }
      });
    });
    request.on("error", reject);
    request.end(body);
  });
}
async function handle(message) {
  if (!message || message.jsonrpc !== "2.0" || typeof message.method !== "string") {
    failure(message && message.id !== undefined ? message.id : null, -32600, "Invalid request.");
    return;
  }
  const id = message.id;
  const params = message.params && typeof message.params === "object" ? message.params : {};
  if (message.method === "notifications/initialized" || message.method === "notifications/cancelled") {
    return;
  }
  if (message.method === "initialize") {
    result(id, {
      protocolVersion: typeof params.protocolVersion === "string" ? params.protocolVersion : "2024-11-05",
      capabilities: { tools: { listChanged: false } },
      serverInfo: { name: "auto-mode", version: "1.0.0" },
    });
    return;
  }
  if (id === undefined || id === null) return;
  if (message.method === "ping") {
    result(id, {});
    return;
  }
  if (message.method === "tools/list") {
    result(id, {
      tools: [{
        name: "preapprove",
        description: "Register exact-request intent with Auto Mode. This does not execute the command. Answer a challenge with the same request, its challengeId, and new justification.",
        inputSchema: {
          type: "object",
          properties: {
            tool: { type: "string" },
            command: { type: "string" },
            cwd: { type: "string" },
            input: { type: "object" },
            justification: { type: "string" },
            challengeId: { type: "string" },
            ttlSeconds: { type: "integer", minimum: 30, maximum: 3600 },
            singleUse: { type: "boolean" },
          },
          required: ["justification"],
          additionalProperties: false,
        },
      }],
    });
    return;
  }
  if (message.method === "tools/call") {
    if (params.name !== "preapprove") {
      failure(id, -32602, "Unknown tool.");
      return;
    }
    try {
      const value = await callBridge(params.arguments && typeof params.arguments === "object" ? params.arguments : {});
      result(id, {
        content: [{ type: "text", text: JSON.stringify(value) }],
        structuredContent: value,
        isError: value && value.outcome === "error",
      });
    } catch (error) {
      result(id, {
        content: [{ type: "text", text: error instanceof Error ? error.message : String(error) }],
        isError: true,
      });
    }
    return;
  }
  failure(id, -32601, "Method not found.");
}
let buffer = "";
process.stdin.setEncoding("utf8");
process.stdin.on("data", chunk => {
  buffer += chunk;
  let newline = buffer.indexOf("\n");
  while (newline >= 0) {
    const line = buffer.slice(0, newline).trim();
    buffer = buffer.slice(newline + 1);
    newline = buffer.indexOf("\n");
    if (!line) continue;
    let message;
    try {
      message = JSON.parse(line);
    } catch {
      failure(null, -32700, "Parse error.");
      continue;
    }
    void handle(message);
  }
});
`;

class HttpError extends Error {
  constructor(readonly status: number, message: string) {
    super(message);
  }
}

export class PreapprovalBridge {
  private readonly masterSecret = randomBytes(32);
  private readonly sockets = new Set<Socket>();
  private readonly agents = new Map<string, PluginHookAgent>();
  private readonly controllers = new Set<AbortController>();
  private server: Server | null = null;
  private startPromise: Promise<void> | null = null;
  private port: number | null = null;
  private paseo: PaseoApi | null = null;

  constructor(private readonly engine: AutoModeEngine) {}

  registerAgent(agent: PluginHookAgent, context?: { paseo: PaseoApi }): void {
    this.agents.delete(agent.id);
    this.agents.set(agent.id, agent);
    while (this.agents.size > MAX_AGENTS) {
      const oldest = this.agents.keys().next().value;
      if (oldest === undefined) break;
      this.agents.delete(oldest);
    }
    if (context) this.paseo = context.paseo;
  }

  registerOpen(request: PluginSessionOpenRequest, context: PluginHookContext): void {
    this.registerAgent({
      id: request.agentId,
      workspaceId: request.workspaceId,
      parentAgentId: null,
      provider: request.provider,
      cwd: request.cwd,
      title: request.title,
      background: request.background,
      metadata: { ...request.metadata },
    }, context);
  }

  clearAgent(agentId: string): void {
    this.agents.delete(agentId);
  }

  setPaseo(paseo: PaseoApi): void {
    this.paseo = paseo;
  }

  status(): { mcpRunning: boolean; mcpPort: number | null } {
    return {
      mcpRunning: this.server?.listening ?? false,
      mcpPort: this.port,
    };
  }

  async mcpConfig(agentId: string): Promise<McpStdioServerConfig> {
    await this.start();
    if (this.port === null) throw new Error("Auto Mode MCP bridge has no port.");
    return {
      type: "stdio",
      command: process.execPath,
      args: ["-e", PROXY_SOURCE],
      env: {
        AUTO_MODE_MCP_PORT: String(this.port),
        AUTO_MODE_AGENT_ID: agentId,
        AUTO_MODE_AGENT_TOKEN: this.tokenFor(agentId),
      },
    };
  }

  async close(): Promise<void> {
    if (this.startPromise) {
      try {
        await this.startPromise;
      } catch {
        // The failed listener has no resources to release.
      }
    }
    for (const controller of this.controllers) controller.abort();
    this.controllers.clear();
    for (const socket of this.sockets) socket.destroy();
    this.sockets.clear();
    const server = this.server;
    this.server = null;
    this.startPromise = null;
    this.port = null;
    if (!server) return;
    await new Promise<void>(resolve => {
      server.close(() => resolve());
    });
  }

  private tokenFor(agentId: string): string {
    return createHmac("sha256", this.masterSecret).update(agentId).digest("hex");
  }

  private tokenMatches(agentId: string, token: string): boolean {
    const expected = Buffer.from(this.tokenFor(agentId));
    const provided = Buffer.from(token);
    return expected.length === provided.length && timingSafeEqual(expected, provided);
  }

  private async start(): Promise<void> {
    if (this.server?.listening) return;
    if (this.startPromise) return this.startPromise;
    this.startPromise = new Promise<void>((resolve, reject) => {
      const server = createServer((request, response) => {
        void this.handleHttp(request, response);
      });
      this.server = server;
      server.on("connection", socket => {
        this.sockets.add(socket);
        socket.on("close", () => this.sockets.delete(socket));
      });
      server.once("error", reject);
      server.listen(0, "127.0.0.1", () => {
        server.off("error", reject);
        const address = server.address() as AddressInfo | null;
        if (!address) {
          reject(new Error("Auto Mode MCP bridge did not bind to a port."));
          return;
        }
        this.port = address.port;
        resolve();
      });
    }).catch(error => {
      this.server = null;
      this.startPromise = null;
      this.port = null;
      throw error;
    });
    return this.startPromise;
  }

  private async handleHttp(
    request: import("node:http").IncomingMessage,
    response: import("node:http").ServerResponse,
  ): Promise<void> {
    try {
      if (request.method !== "POST" || request.url !== "/preapprove") {
        throw new HttpError(404, "Not found.");
      }
      const chunks: Buffer[] = [];
      let size = 0;
      for await (const chunk of request) {
        const buffer = Buffer.isBuffer(chunk) ? chunk : Buffer.from(chunk);
        size += buffer.length;
        if (size > MAX_BODY_BYTES) throw new HttpError(413, "Bridge request is too large.");
        chunks.push(buffer);
      }
      let body: unknown;
      try {
        body = JSON.parse(Buffer.concat(chunks).toString("utf8"));
      } catch {
        throw new HttpError(400, "Invalid bridge JSON.");
      }
      if (!body || typeof body !== "object" || Array.isArray(body)) {
        throw new HttpError(400, "Invalid bridge request.");
      }
      const value = body as Record<string, unknown>;
      if (typeof value.agentId !== "string" || typeof value.token !== "string") {
        throw new HttpError(400, "Invalid bridge identity.");
      }
      const agent = this.agents.get(value.agentId);
      if (!agent) throw new HttpError(404, "Unknown agent.");
      if (!this.tokenMatches(value.agentId, value.token)) {
        throw new HttpError(401, "Invalid bridge token.");
      }
      if (!this.engine.bridgeActive(value.agentId, "mcp")) {
        throw new HttpError(403, "Bridge is not active for this agent.");
      }
      const input = preapprovalInputSchema.safeParse(value.input);
      if (!input.success) throw new HttpError(400, "Invalid preapproval input.");
      if (!this.paseo) throw new HttpError(503, "Bridge context is unavailable.");

      const controller = new AbortController();
      this.controllers.add(controller);
      request.once("aborted", () => controller.abort());
      try {
        const result = await this.engine.registerPreapproval(agent, input.data, {
          paseo: this.paseo,
          signal: controller.signal,
        });
        response.writeHead(200, { "content-type": "application/json" });
        response.end(JSON.stringify(result));
      } finally {
        this.controllers.delete(controller);
      }
    } catch (error) {
      const status = error instanceof HttpError ? error.status : 500;
      const message = error instanceof HttpError ? error.message : "Bridge request failed.";
      if (!response.headersSent) {
        response.writeHead(status, { "content-type": "application/json" });
        response.end(JSON.stringify({
          outcome: "error",
          message,
          justification: "The bridge request was not evaluated.",
          preapprovalId: null,
          challengeId: null,
          expiresAt: null,
        }));
      } else {
        response.end();
      }
      if (status === 500) {
        console.error(`Auto Mode bridge failure: ${truncate(redactText(error instanceof Error ? error.message : String(error)), 1000)}`);
      }
    }
  }
}
