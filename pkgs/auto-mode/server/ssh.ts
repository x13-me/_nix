import { sshHostnameSchema } from "../shared/settings";
import type { RequestFingerprint } from "./policy";

export type SshEvaluation =
  | { kind: "remote"; hostname: string; command: string }
  | { kind: "interactive"; hostname: string }
  | { kind: "unsupported" };

const LOCAL_SHELL_SYNTAX = new Set([
  "'",
  '"',
  "$",
  "`",
  ";",
  "&",
  "|",
  "<",
  ">",
  "\\",
  "*",
  "?",
  "[",
  "]",
  "~",
  "#",
  "(",
  ")",
  "{",
  "}",
  "\n",
  "\r",
]);

function hasLocalShellSyntax(value: string): boolean {
  for (const character of value) {
    if (LOCAL_SHELL_SYNTAX.has(character)) return true;
  }
  return false;
}

function normalizeRemoteCommand(raw: string): string | null {
  const trimmed = raw.trim();
  if (!trimmed) return null;
  const quote = trimmed[0];
  if (quote === "'") {
    if (trimmed.length < 2 || trimmed[trimmed.length - 1] !== "'") return null;
    const inner = trimmed.slice(1, -1);
    if (!inner.trim() || inner.includes("'")) return null;
    return inner.trim();
  }
  if (quote === '"') {
    if (trimmed.length < 2 || trimmed[trimmed.length - 1] !== '"') return null;
    const inner = trimmed.slice(1, -1);
    if (!inner.trim() || hasLocalShellSyntax(inner)) return null;
    return inner.trim();
  }
  if (hasLocalShellSyntax(trimmed)) return null;
  return trimmed;
}

export function parseSimpleSshCommand(command: string): SshEvaluation | null {
  const trimmed = command.trim();
  if (!/^ssh(?:\s+|$)/.test(trimmed)) return null;
  const match = /^ssh\s+(\S+)(?:\s+([\s\S]+))?$/.exec(trimmed);
  if (!match) return { kind: "unsupported" };
  const hostname = match[1];
  if (hostname.startsWith("-") || !sshHostnameSchema.safeParse(hostname).success) {
    return { kind: "unsupported" };
  }
  if (match[2] === undefined) return { kind: "interactive", hostname };
  const remoteCommand = normalizeRemoteCommand(match[2]);
  if (remoteCommand === null) return { kind: "unsupported" };
  return { kind: "remote", hostname, command: remoteCommand };
}

export function sshEvaluationForRequest(
  fingerprint: RequestFingerprint,
): SshEvaluation | null {
  return fingerprint.command === null ? null : parseSimpleSshCommand(fingerprint.command);
}
