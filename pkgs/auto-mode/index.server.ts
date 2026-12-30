import type {
  PluginHookAgent,
  PluginServerContext,
  PluginSettingsState,
} from "@getpaseo/plugin/server";
import { defineAgentTool } from "@getpaseo/plugin/server";
import {
  clearPreapprovalsRpc,
  decideRoutesRpc,
  listDecisionsRpc,
  statusRpc,
  testDecideRpc,
} from "./shared/contracts";
import {
  autoModeSettings,
  autoModeSettingsSchema,
  DEFAULT_SETTINGS,
  type AutoModeSettings,
} from "./shared/settings";
import { PreapprovalBridge } from "./server/bridge";
import { AutoModeEngine, modeForAgent } from "./server/engine";
import { redactText, truncate } from "./server/policy";
import {
  MCP_PREAPPROVAL_TOOL,
  MCP_SERVER_NAME,
  NATIVE_PREAPPROVAL_TOOL,
  PREAPPROVAL_TOOL_DESCRIPTION,
  preapprovalInputSchema,
} from "./server/preapproval";
import {
  classifyWithDecide,
  listDecideRoutes,
  terminateStdioChildren,
} from "./server/decide";

function errorText(error: unknown): string {
  return truncate(
    redactText(error instanceof Error ? error.message : String(error)),
    2000,
  );
}

function bridgeInstructions(kind: "native" | "mcp"): string {
  const target = kind === "mcp"
    ? `${MCP_SERVER_NAME}/${MCP_PREAPPROVAL_TOOL}`
    : NATIVE_PREAPPROVAL_TOOL;
  return `Auto Mode preapproval is available through ${target}. Use it only to register intent, never as a way to execute a command. Supply the exact command and cwd, or the exact tool name and stably serialized input, plus a concrete justification covering purpose, scope, and reversibility. If Auto Mode returns a challenge, answer with the exact same request, the supplied challengeId, and new justification; a changed request or agent will be rejected. Hard-deny, always-ask, and human-denial decisions cannot be overridden. TTL is capped by host settings. Direct registrations that reach the provider and challenge rounds share a per-fingerprint budget within the challenge TTL window, regardless of outcome. For every simple ssh hostname command, the hostname prefix is stripped and the remote command is checked with the local rules while the full original request keeps its own fingerprint. Interactive SSH and unsupported options stay pending unless an exact preapproval explicitly allows them. No SSH host metadata is read or written. After an allowed result, retry the exact request before the returned expiry.`;
}

export default function contribute(server: PluginServerContext) {
  const settingsHandle = server.registerSettings(autoModeSettings);
  let currentSettings: AutoModeSettings = DEFAULT_SETTINGS;
  let stopped = false;

  const applySettings = (state: PluginSettingsState<typeof autoModeSettingsSchema>) => {
    if (stopped) return;
    currentSettings = state.status === "ready"
      ? state.values
      : { ...DEFAULT_SETTINGS, mode: "off" };
  };

  void settingsHandle.read().then(applySettings).catch(() => {
    if (!stopped) currentSettings = { ...DEFAULT_SETTINGS, mode: "off" };
  });
  const unsubscribe = settingsHandle.subscribe(applySettings);

  const engine = new AutoModeEngine({ getSettings: () => currentSettings });
  const bridge = new PreapprovalBridge(engine);
  const removers: Array<() => void> = [];

  const nativeTool = defineAgentTool({
    name: NATIVE_PREAPPROVAL_TOOL,
    description: PREAPPROVAL_TOOL_DESCRIPTION,
    input: preapprovalInputSchema,
    async execute(input, { agent, paseo, signal }) {
      if (!engine.bridgeActive(agent.id, "native")) {
        return {
          text: "Auto Mode bridge is not active for this agent.",
          structuredContent: {
            outcome: "error",
            message: "Auto Mode bridge is not active for this agent.",
            justification: "No preapproval was evaluated.",
            preapprovalId: null,
            challengeId: null,
            expiresAt: null,
          },
          isError: true,
        };
      }
      bridge.registerAgent(agent, { paseo });
      const result = await engine.registerPreapproval(agent, input, { paseo, signal });
      return {
        text: result.message,
        structuredContent: result,
        isError: result.outcome === "error",
      };
    },
  });

  removers.push(server.addHook("agent.open.before", async ({ request }, context) => {
    engine.clearBridge(request.agentId);
    bridge.registerOpen(request, context);
    const settings = currentSettings;
    const agent: PluginHookAgent = {
      id: request.agentId,
      workspaceId: request.workspaceId,
      parentAgentId: null,
      provider: request.provider,
      cwd: request.cwd,
      title: request.title,
      background: request.background,
      metadata: { ...request.metadata },
    };
    const mode = modeForAgent(agent, settings);
    if (mode === "off" || settings.bridge === "off" || request.purpose === "history") return;

    const nativeEnabled = request.capabilities.tools
      && !request.capabilities.disabledTools.includes(NATIVE_PREAPPROVAL_TOOL);
    let kind: "native" | "mcp" | null = null;
    if (settings.bridge === "mcp" && request.capabilities.mcpServers) kind = "mcp";
    if (settings.bridge === "native" && nativeEnabled) kind = "native";
    if (settings.bridge === "auto") {
      if (request.capabilities.mcpServers) kind = "mcp";
      else if (nativeEnabled) kind = "native";
    }
    if (!kind) return;

    const next = { ...request };
    if (kind === "mcp") {
      next.mcpServers = {
        ...request.mcpServers,
        [MCP_SERVER_NAME]: await bridge.mcpConfig(request.agentId),
      };
    } else {
      next.tools = [...request.tools, nativeTool];
    }
    engine.registerBridge(request.agentId, kind);
    if (request.capabilities.appendSystemPrompt) {
      next.appendSystemPrompt = [
        ...(request.appendSystemPrompt ?? []),
        bridgeInstructions(kind),
      ];
    }
    return next;
  }));

  removers.push(server.addHook("agent.permission.before", async ({ agent, request }, context) => {
    bridge.registerAgent(agent, context);
    await engine.handlePermission(agent, request, context);
  }));

  removers.push(server.addHook("agent.permission.after", async (
    { agent, requestId, resolution },
    context,
  ) => {
    bridge.registerAgent(agent, context);
    await engine.handlePermissionAfter(agent, requestId, resolution, context);
  }));

  removers.push(server.addHook("agent.close.after", async ({ agent }) => {
    engine.clearBridge(agent.id);
    bridge.clearAgent(agent.id);
  }));

  server.handle(listDecisionsRpc, async ({ limit }, { paseo }) => {
    bridge.setPaseo(paseo);
    return { entries: engine.listDecisions(limit) };
  });

  server.handle(statusRpc, async (_input, { paseo }) => {
    bridge.setPaseo(paseo);
    return { ...bridge.status(), ...engine.status() };
  });

  server.handle(clearPreapprovalsRpc, async ({ agentId }, { paseo }) => {
    bridge.setPaseo(paseo);
    return { cleared: engine.clearPreapprovals(agentId) };
  });

  server.handle(decideRoutesRpc, async (_input, { paseo }) => {
    bridge.setPaseo(paseo);
    try {
      const state = await settingsHandle.read();
      applySettings(state);
      if (state.status !== "ready") {
        return {
          ok: false,
          defaultRoute: null,
          routes: [],
          error: state.status === "invalid" ? state.error : "Settings could not be read.",
        };
      }
      const listing = await listDecideRoutes(currentSettings);
      return {
        ok: true,
        defaultRoute: listing.defaultRoute,
        routes: listing.routes,
        error: null,
      };
    } catch (error) {
      return {
        ok: false,
        defaultRoute: null,
        routes: [],
        error: errorText(error),
      };
    }
  });

  server.handle(testDecideRpc, async (_input, { paseo }) => {
    bridge.setPaseo(paseo);
    const started = Date.now();
    try {
      const state = await settingsHandle.read();
      applySettings(state);
      const settings = currentSettings;
      if (state.status !== "ready") {
        return {
          ok: false,
          message: "Settings are not valid.",
          model: "",
          route: null,
          upstream: null,
          latencyMs: Date.now() - started,
          decision: null,
          confidence: null,
          justification: state.status === "invalid" ? state.error : "Settings could not be read.",
        };
      }
      const result = await classifyWithDecide(settings, {
        state: { test: true, request: "Synthetic Auto Mode decide connectivity test." },
        instructions: "Evaluate only this synthetic connectivity test. Return one cautious decision; no real permission request is being approved.",
        timeoutMs: settings.timeoutMs,
      });
      return {
        ok: !result.refusal,
        message: result.refusal ? "Decide refused the test." : "Decide returned a valid decision.",
        model: result.model,
        route: result.route ?? null,
        upstream: result.upstream ?? null,
        latencyMs: Date.now() - started,
        decision: result.decision,
        confidence: result.confidence,
        justification: truncate(redactText(result.justification), 2000),
      };
    } catch (error) {
      return {
        ok: false,
        message: "Decide test failed.",
        model: "",
        route: null,
        upstream: null,
        latencyMs: Date.now() - started,
        decision: null,
        confidence: null,
        justification: errorText(error),
      };
    }
  });

  return async () => {
    stopped = true;
    for (const remove of removers) remove();
    await unsubscribe();
    await bridge.close();
    terminateStdioChildren();
  };
}
