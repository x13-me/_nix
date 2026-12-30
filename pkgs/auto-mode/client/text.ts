import type { ZodError } from "zod";
import type {
  AutoModeMode,
  AutoModeSettings,
} from "../shared/settings";

type AutoModeBridge = AutoModeSettings["bridge"];

export function errorMessage(error: unknown): string {
  if (error instanceof Error) return error.message;
  if (typeof error === "string") return error;
  return String(error);
}

export function describeZodIssues(error: ZodError): string {
  const issues = error.issues.map((issue) => {
    const path = issue.path.join(".");
    return path.length > 0 ? `${path}: ${issue.message}` : issue.message;
  });
  return issues.length > 0 ? issues.join("; ") : "the document did not match the expected shape";
}

/** UTC date and time without Intl, so every platform renders it the same. */
export function formatTimestamp(value: Date | string): string {
  const date = typeof value === "string" ? new Date(value) : value;
  if (Number.isNaN(date.getTime())) {
    return typeof value === "string" ? value : "unknown time";
  }
  const pad = (part: number) => String(part).padStart(2, "0");
  return (
    `${date.getUTCFullYear()}-${pad(date.getUTCMonth() + 1)}-${pad(date.getUTCDate())} ` +
    `${pad(date.getUTCHours())}:${pad(date.getUTCMinutes())}:${pad(date.getUTCSeconds())} UTC`
  );
}

export function modeLabel(mode: AutoModeMode): string {
  switch (mode) {
    case "off":
      return "Off";
    case "observe":
      return "Observe";
    case "rules":
      return "Rules";
    case "auto":
      return "Auto";
  }
}

export function bridgeLabel(bridge: AutoModeBridge): string {
  switch (bridge) {
    case "off":
      return "Off";
    case "auto":
      return "Automatic";
    case "native":
      return "Native tool";
    case "mcp":
      return "MCP server";
  }
}

export function upstreamLabel(upstream: string): string {
  switch (upstream) {
    case "sensenova":
      return "SenseNova Decision";
    case "parallel":
      return "Parallel Decisions";
    case "subq":
      return "SubQ Snap";
    case "decision-api":
      return "Decision API";
    case "openai-chat":
      return "OpenAI-compatible chat";
    case "nim":
      return "NVIDIA NIM";
    default:
      return upstream;
  }
}
