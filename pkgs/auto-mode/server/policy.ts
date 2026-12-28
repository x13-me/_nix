import { createHash } from "node:crypto";
import type { PluginHookAgent } from "@getpaseo/plugin/server";
import type { AgentPermissionRequest } from "@getpaseo/protocol/agent-types";

export interface PreapprovalInput {
  tool?: string;
  command?: string;
  cwd?: string;
  input?: Record<string, unknown>;
  justification: string;
  challengeId?: string;
  ttlSeconds?: number;
  singleUse?: boolean;
}

export interface RequestFingerprint {
  key: string;
  kind: "shell" | "tool";
  tool: string;
  command: string | null;
  cwd: string;
  input: unknown;
  canonical: unknown;
}

interface ShellNameCommand {
  tool: string;
  command: string;
}

function shellNameCommand(request: AgentPermissionRequest): ShellNameCommand | null {
  if (request.mcp) return null;
  const match = /^(bash|sh|zsh|shell): ([\s\S]+)$/.exec(request.name);
  return match ? { tool: match[1], command: match[2] } : null;
}

export function shellCommand(request: AgentPermissionRequest): string | null {
  if (request.input) {
    if (typeof request.input.command === "string") return request.input.command;
    if (typeof request.input.cmd === "string") return request.input.cmd;
  }
  return shellNameCommand(request)?.command ?? null;
}

export function requestToolName(request: AgentPermissionRequest): string {
  if (request.mcp) return `${request.mcp.server}/${request.mcp.tool}`;
  return shellNameCommand(request)?.tool ?? request.name;
}

export function stableValue(value: unknown): unknown {
  if (value === undefined || value === null) return null;
  if (typeof value === "number" && !Number.isFinite(value)) return String(value);
  if (Array.isArray(value)) return value.map(stableValue);
  if (typeof value === "object") {
    return Object.fromEntries(
      Object.entries(value as Record<string, unknown>)
        .sort(([left], [right]) => left.localeCompare(right))
        .map(([key, item]) => [key, stableValue(item)]),
    );
  }
  return value;
}

export function stableStringify(value: unknown): string {
  return JSON.stringify(stableValue(value));
}

function fingerprintCanonical(canonical: unknown): string {
  return createHash("sha256").update(stableStringify(canonical)).digest("hex");
}

export function fingerprintRequest(
  request: AgentPermissionRequest,
  agent: PluginHookAgent,
): RequestFingerprint {
  const tool = requestToolName(request);
  const command = shellCommand(request);
  const input = request.input ?? {};
  const cwd = typeof input.cwd === "string" ? input.cwd : agent.cwd;
  const canonical = command !== null
    ? { kind: "shell", tool, command, cwd }
    : { kind: "tool", tool, input: stableValue(input) };
  return {
    key: fingerprintCanonical(canonical),
    kind: command !== null ? "shell" : "tool",
    tool,
    command,
    cwd,
    input: stableValue(input),
    canonical,
  };
}

export function fingerprintPreapproval(
  agent: PluginHookAgent,
  input: PreapprovalInput,
): RequestFingerprint {
  if (typeof input.command === "string") {
    const tool = input.tool?.trim() || "*";
    const cwd = input.cwd?.trim() || agent.cwd;
    const canonical = { kind: "shell", tool, command: input.command, cwd };
    return {
      key: fingerprintCanonical(canonical),
      kind: "shell",
      tool,
      command: input.command,
      cwd,
      input: { command: input.command, cwd },
      canonical,
    };
  }

  const tool = input.tool?.trim();
  if (!tool) throw new Error("Tool name is required when command is not supplied.");
  const canonical = { kind: "tool", tool, input: stableValue(input.input ?? {}) };
  return {
    key: fingerprintCanonical(canonical),
    kind: "tool",
    tool,
    command: null,
    cwd: agent.cwd,
    input: stableValue(input.input ?? {}),
    canonical,
  };
}

export function fingerprintMatches(
  expected: RequestFingerprint,
  actual: RequestFingerprint,
): boolean {
  if (expected.kind !== actual.kind) return false;
  if (expected.kind === "shell" && actual.kind === "shell") {
    return expected.command === actual.command
      && expected.cwd === actual.cwd
      && (expected.tool === "*" || expected.tool === actual.tool);
  }
  return expected.tool === actual.tool
    && stableStringify(expected.input) === stableStringify(actual.input);
}

export function requestSummary(request: AgentPermissionRequest, agent: PluginHookAgent): string {
  const fingerprint = fingerprintRequest(request, agent);
  const summary = fingerprint.command ?? `${fingerprint.tool} ${stableStringify(fingerprint.input)}`;
  return truncate(redactText(summary), 600);
}

export interface CompiledPattern {
  source: string;
  regex: RegExp;
}

export function parsePatterns(text: string): CompiledPattern[] {
  const patterns: CompiledPattern[] = [];
  for (const rawLine of text.split("\n")) {
    const line = rawLine.trim();
    if (!line || line.startsWith("#")) continue;
    let source = line;
    let flags = "i";
    if (line.startsWith("/")) {
      const end = line.lastIndexOf("/");
      if (end > 0) {
        source = line.slice(1, end);
        flags = line.slice(end + 1) || "i";
      }
    }
    if (!/^[imsu]*$/.test(flags)) {
      throw new Error(`Unsupported flags in pattern: ${line}`);
    }
    patterns.push({ source: line, regex: new RegExp(source, flags) });
  }
  return patterns;
}

export function matchingPattern(patterns: CompiledPattern[], value: string): string | null {
  for (const pattern of patterns) {
    if (pattern.regex.test(value)) return pattern.source;
  }
  return null;
}

const SENSITIVE_KEY = /(?:api[_-]?key|token|secret|password|authorization|cookie|credential|private[_-]?key|passphrase|session|(?:^|[_-])key(?:$|[_-]))/i;

export function redactText(text: string): string {
  return text
    .replace(/(bearer|basic)(\s+)[A-Za-z0-9._~+/=-]+/gi, "$1$2[redacted]")
    .replace(
      /(api[_-]?key|token|secret|password|authorization|cookie|credential|private[_-]?key|passphrase|session)(\s*["']?\s*[:=]\s*)(["']?)[^\s,"'}]+/gi,
      "$1$2$3[redacted]",
    )
    .replace(/\b(?:sk-[A-Za-z0-9_-]{8,}|sk_live_[A-Za-z0-9_-]+|xox[baprs]-[A-Za-z0-9-]+)\b/g, "[redacted]");
}

export function redactValue(value: unknown): unknown {
  if (typeof value === "string") return redactText(value);
  if (Array.isArray(value)) return value.map(redactValue);
  if (value && typeof value === "object") {
    return Object.fromEntries(
      Object.entries(value as Record<string, unknown>).map(([key, item]) => [
        key,
        SENSITIVE_KEY.test(key) ? "[redacted]" : redactValue(item),
      ]),
    );
  }
  return value;
}

export function truncate(text: string, limit: number): string {
  if (limit <= 0) return "";
  if (text.length <= limit) return text;
  const suffix = "\n[truncated]";
  if (limit <= suffix.length) return text.slice(0, limit);
  return `${text.slice(0, limit - suffix.length)}${suffix}`;
}
