import type { PluginServerContext } from "@getpaseo/plugin/server";

// Absolute paths: the daemon PATH comes from services.paseo, not from this plugin.
const MCP_LANGUAGE_SERVER = "/run/current-system/sw/bin/mcp-language-server";
const NIXD = "/run/current-system/sw/bin/nixd";
const NIB = "/run/current-system/sw/bin/nib";

// OpenCode V2 and Mistral Vibe have no native LSP; both accept MCP servers, which
// Paseo hosts per session (OpenCode through the bridge, ACP in session/new).
const PROVIDERS = new Set(["opencode", "mistral-vibe"]);

const SERVERS = {
  nixd: {
    type: "stdio" as const,
    command: MCP_LANGUAGE_SERVER,
    args: ["--workspace", ".", "--lsp", NIXD],
  },
  nib: {
    type: "stdio" as const,
    command: MCP_LANGUAGE_SERVER,
    args: ["--workspace", ".", "--lsp", NIB, "--", "lsp"],
  },
};

export default function contribute(server: PluginServerContext) {
  const remove = server.addHook("agent.open.before", async ({ request }) => {
    if (request.purpose === "history") return;
    if (!request.capabilities?.mcpServers) return;
    if (!PROVIDERS.has(request.provider)) return;
    return {
      ...request,
      mcpServers: {
        ...request.mcpServers,
        ...SERVERS,
      },
    };
  });
  return () => {
    remove();
  };
}
