import { defineSettings } from "@getpaseo/plugin";
import { z } from "zod";

export const AUTO_MODE_SETTINGS_ID = "auto-mode";
export const CONTEXT_METADATA_KEY = "auto-mode/context";
export const MODE_METADATA_KEY = "auto-mode/mode";

export const modeSchema = z.enum(["off", "observe", "rules", "auto"]);
export const sshHostnameSchema = z.string()
  .min(1)
  .max(253)
  .regex(/^[A-Za-z0-9_][A-Za-z0-9_.-]*(?:@[A-Za-z0-9_][A-Za-z0-9_.-]*)?$/);
export const bridgeSchema = z.enum(["off", "auto", "native", "mcp"]);

/**
 * Absolute-path check that works in shared code: the client bundle has no `node:path`, so a
 * leading slash or a Windows drive prefix is checked textually.
 */
export function isAbsolutePath(value: string): boolean {
  return value.startsWith("/") || /^[A-Za-z]:[\\/]/.test(value);
}

export const decideConfigSchema = z.object({
  command: z.string().min(1).refine(isAbsolutePath, {
    message: "Decide command must be an absolute path.",
  }),
  route: z.string().min(1),
});

const settingsObjectSchema = z.object({
  mode: modeSchema,
  bridge: bridgeSchema,
  decide: decideConfigSchema,
  context: z.string(),
  includeAgent: z.boolean(),
  includeTranscript: z.boolean(),
  transcriptEntries: z.number().int().min(1).max(100),
  maxContextChars: z.number().int().min(1000).max(100000),
  allowThreshold: z.number().min(0.5).max(1),
  denyThreshold: z.number().min(0.5).max(1),
  challengeThreshold: z.number().min(0.5).max(1),
  minMargin: z.number().min(0).max(1),
  timeoutMs: z.number().int().min(1000).max(25000),
  maxChallenges: z.number().int().min(0).max(5),
  preapprovalTtlSeconds: z.number().int().min(30).max(3600),
  challengeTtlSeconds: z.number().int().min(60).max(3600),
  hardDenyPatterns: z.string(),
  askPatterns: z.string(),
  allowPatterns: z.string(),
  denyInterrupt: z.boolean(),
  appendAuditTimeline: z.boolean(),
});

export type AutoModeSettings = z.output<typeof settingsObjectSchema>;
export type DecideConfig = z.output<typeof decideConfigSchema>;
export type AutoModeMode = z.output<typeof modeSchema>;

export const DEFAULT_HARD_DENY_PATTERNS = [
  String.raw`\brm\s+(?:-[a-z]*r[a-z]*f|-[a-z]*f[a-z]*r)(?:\s|$)`,
  String.raw`\bgit\s+push\b[^;\n]*--force\b`,
  String.raw`\bgit\s+reset\s+--hard\b`,
  String.raw`\bsudo\b`,
  String.raw`\bdd\s+[^;\n]*\bof=/dev/`,
  String.raw`\b(?:mkfs|fdisk|parted)\b`,
  String.raw`\b(?:shutdown|poweroff|reboot)\b`,
  String.raw`\b(?:curl|wget)\b[^;\n]*\|\s*(?:sh|bash|zsh|python(?:3)?)\b`,
  String.raw`\bchmod\s+(?:-[a-z]*r[a-z]*\s+)?777\b`,
].join("\n");

export const DEFAULT_SETTINGS: AutoModeSettings = {
  mode: "off",
  bridge: "auto",
  decide: {
    command: "/run/current-system/sw/bin/decide",
    route: "sensenova",
  },
  context: "",
  includeAgent: true,
  includeTranscript: false,
  transcriptEntries: 20,
  maxContextChars: 20000,
  allowThreshold: 0.9,
  denyThreshold: 0.95,
  challengeThreshold: 0.7,
  minMargin: 0.2,
  timeoutMs: 12000,
  maxChallenges: 2,
  preapprovalTtlSeconds: 300,
  challengeTtlSeconds: 900,
  hardDenyPatterns: DEFAULT_HARD_DENY_PATTERNS,
  askPatterns: "",
  allowPatterns: "",
  denyInterrupt: false,
  appendAuditTimeline: true,
};

export const autoModeSettingsSchema = settingsObjectSchema.default(DEFAULT_SETTINGS);

export const AUTO_MODE_SETTINGS_VERSION = 4;

const LEGACY_PROVIDER_CONFIG_KEYS: Record<string, string> = {
  sensenova: "sensenova",
  parallel: "parallel",
  subq: "subq",
  "decision-api": "decisionApi",
  "openai-chat": "openaiChat",
};

function isRecord(value: unknown): value is Record<string, unknown> {
  return value !== null && typeof value === "object" && !Array.isArray(value);
}

export function migrateAutoModeSettings(values: unknown, fromVersion: number): unknown {
  if (fromVersion >= AUTO_MODE_SETTINGS_VERSION || !isRecord(values)) {
    return values;
  }
  const next: Record<string, unknown> = { ...values };
  const providers = isRecord(values.providers) ? values.providers : null;
  const activeProvider = typeof values.activeProvider === "string" ? values.activeProvider : null;
  const activeKey = activeProvider === null ? null : LEGACY_PROVIDER_CONFIG_KEYS[activeProvider] ?? null;
  const legacy = providers !== null && activeKey !== null && isRecord(providers[activeKey])
    ? providers[activeKey]
    : null;

  delete next.providers;
  delete next.activeProvider;
  if (!isRecord(next.decide)) {
    if (legacy !== null && legacy.transport === "stdio") {
      next.decide = {
        command: legacy.command,
        route: legacy.route,
      };
    } else {
      next.decide = DEFAULT_SETTINGS.decide;
    }
  } else {
    const decide: Record<string, unknown> = { ...next.decide };
    delete decide.configPath;
    next.decide = decide;
  }
  return next;
}

export const autoModeSettings = defineSettings({
  id: AUTO_MODE_SETTINGS_ID,
  scope: "host",
  version: AUTO_MODE_SETTINGS_VERSION,
  schema: autoModeSettingsSchema,
  migrate: migrateAutoModeSettings,
});
