import { z } from "zod";
import type { AgentPermissionRequest } from "@getpaseo/protocol/agent-types";

export const preapprovalInputSchema = z.object({
  tool: z.string().trim().min(1).max(200).optional(),
  command: z.string().min(1).max(100000).optional(),
  cwd: z.string().trim().min(1).max(4096).optional(),
  input: z.record(z.string(), z.unknown()).optional(),
  justification: z.string().trim().min(1).max(10000),
  challengeId: z.string().trim().min(1).max(100).optional(),
  ttlSeconds: z.number().int().min(30).max(3600).optional(),
  singleUse: z.boolean().optional(),
}).refine(value => Boolean(value.command) !== Boolean(value.input), {
  message: "Supply exactly one of command or input.",
});

export type ValidPreapprovalInput = z.output<typeof preapprovalInputSchema>;

export const NATIVE_PREAPPROVAL_TOOL = "auto_mode_preapprove";
export const MCP_SERVER_NAME = "auto-mode";
export const MCP_PREAPPROVAL_TOOL = "preapprove";

export function isPreapprovalRequest(request: AgentPermissionRequest): boolean {
  if (request.mcp) {
    return request.mcp.server === MCP_SERVER_NAME && request.mcp.tool === MCP_PREAPPROVAL_TOOL;
  }
  return request.name === NATIVE_PREAPPROVAL_TOOL;
}

export const PREAPPROVAL_TOOL_DESCRIPTION = `Register an intended tool call or shell command for Auto Mode evaluation. Supply the exact command (or exact tool name and input), plus a concrete justification covering purpose, scope, and reversibility. If the result is allowed, a bounded approval is loaded for the matching later permission request; this tool does not execute the command. Approvals are single-use by default, reuse requires explicit singleUse false, and TTL is capped by host settings. To answer a challenge, supply the same command and its challengeId with new justification. Direct registrations that reach the provider and challenge rounds share a per-agent and fingerprint budget within the challenge TTL window, regardless of outcome. For every simple ssh hostname command, the hostname prefix is stripped and the remote command is checked with the local rules while the full original request keeps its own fingerprint. Interactive SSH and unsupported options stay pending unless an exact preapproval explicitly allows them. No SSH host metadata is read or written. Hard-deny, always-ask, and human-denial decisions cannot be overridden.`;
