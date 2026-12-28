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
export const providerSchema = z.enum(["sensenova", "parallel", "decision-api", "openai-chat"]);
export const authHeaderSchema = z.enum(["bearer", "x-api-key", "none"]);
export const providerTransportSchema = z.enum(["http", "stdio"]);

/**
 * Absolute-path check that works in shared code: the client bundle has no `node:path`, so a
 * leading slash or a Windows drive prefix is checked textually.
 */
export function isAbsolutePath(value: string): boolean {
  return value.startsWith("/") || /^[A-Za-z]:[\\/]/.test(value);
}

export const httpProviderConfigSchema = z.object({
  transport: z.literal("http"),
  baseUrl: z.string().min(1),
  endpointPath: z.string().min(1),
  model: z.string(),
  credentialEnv: z.string(),
  credentialFile: z.string(),
  authHeader: authHeaderSchema,
  jsonMode: z.boolean(),
});

export const stdioProviderConfigSchema = z.object({
  transport: z.literal("stdio"),
  command: z.string().min(1).refine(isAbsolutePath, {
    message: "Stdio provider command must be an absolute path.",
  }),
  configPath: z.string().refine(value => value === "" || isAbsolutePath(value), {
    message: "Stdio provider config path must be an absolute path when set.",
  }),
  route: z.string().min(1),
  model: z.string(),
});

export const providerConfigSchema = z.discriminatedUnion("transport", [
  httpProviderConfigSchema,
  stdioProviderConfigSchema,
]);

/** Legacy documents were written before `transport` existed; every field they carry is HTTP. */
function withHttpTransportDefault(value: unknown): unknown {
  if (value === null || typeof value !== "object" || Array.isArray(value)) return value;
  const record = value as Record<string, unknown>;
  if (record.transport !== undefined) return value;
  return { ...record, transport: "http" };
}

const tolerantProviderConfigSchema = z.preprocess(withHttpTransportDefault, providerConfigSchema);

const settingsObjectSchema = z.object({
  mode: modeSchema,
  bridge: bridgeSchema,
  activeProvider: providerSchema,
  providers: z.object({
    sensenova: tolerantProviderConfigSchema,
    parallel: tolerantProviderConfigSchema,
    decisionApi: tolerantProviderConfigSchema,
    openaiChat: tolerantProviderConfigSchema,
  }),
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
export type HttpProviderConfig = z.output<typeof httpProviderConfigSchema>;
export type StdioProviderConfig = z.output<typeof stdioProviderConfigSchema>;
export type ProviderConfig = HttpProviderConfig | StdioProviderConfig;
export type ProviderTransport = z.output<typeof providerTransportSchema>;
export type ProviderKind = z.output<typeof providerSchema>;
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

/** The settings-document key that holds one provider kind's config. */
export type ProviderConfigKey = "sensenova" | "parallel" | "decisionApi" | "openaiChat";

export function providerConfigKeyFor(provider: ProviderKind): ProviderConfigKey {
  switch (provider) {
    case "sensenova":
      return "sensenova";
    case "parallel":
      return "parallel";
    case "decision-api":
      return "decisionApi";
    case "openai-chat":
      return "openaiChat";
  }
}

const DEFAULT_HTTP_PROVIDER_CONFIGS: Record<ProviderConfigKey, HttpProviderConfig> = {
  sensenova: {
    transport: "http",
    baseUrl: "https://token.sensenova.ai/sensenova-decision/v1",
    endpointPath: "/systemone",
    model: "sensenova-decision",
    credentialEnv: "SENSENOVA_API_KEY",
    credentialFile: "",
    authHeader: "bearer",
    jsonMode: true,
  },
  parallel: {
    transport: "http",
    baseUrl: "https://api.parallel.ai/v1",
    endpointPath: "/decisions",
    model: "",
    credentialEnv: "PARALLEL_API_KEY",
    credentialFile: "",
    authHeader: "x-api-key",
    jsonMode: true,
  },
  decisionApi: {
    transport: "http",
    baseUrl: "http://127.0.0.1:18777/v1",
    endpointPath: "/decisions",
    model: "SenseNova-Decision",
    credentialEnv: "",
    credentialFile: "",
    authHeader: "none",
    jsonMode: true,
  },
  openaiChat: {
    transport: "http",
    baseUrl: "https://api.openai.com/v1",
    endpointPath: "/chat/completions",
    model: "",
    credentialEnv: "OPENAI_API_KEY",
    credentialFile: "",
    authHeader: "bearer",
    jsonMode: true,
  },
};

/** The built-in HTTP config of one provider kind, with optional field overrides. */
export function defaultHttpProviderConfig(
  provider: ProviderKind,
  overrides: Partial<HttpProviderConfig> = {},
): HttpProviderConfig {
  return { ...DEFAULT_HTTP_PROVIDER_CONFIGS[providerConfigKeyFor(provider)], ...overrides };
}

export const DEFAULT_SETTINGS: AutoModeSettings = {
  mode: "off",
  bridge: "auto",
  activeProvider: "sensenova",
  providers: DEFAULT_HTTP_PROVIDER_CONFIGS,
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

export const AUTO_MODE_SETTINGS_VERSION = 2;

const PROVIDER_CONFIG_KEYS: readonly ProviderConfigKey[] = [
  "sensenova",
  "parallel",
  "decisionApi",
  "openaiChat",
];

function isRecord(value: unknown): value is Record<string, unknown> {
  return value !== null && typeof value === "object" && !Array.isArray(value);
}

/**
 * Converts a stored v1 document, whose provider configs carry only HTTP fields, into the v2
 * envelope by adding `transport: "http"` to every provider config. Anything else is returned
 * untouched so the schema check, not the migration, decides whether it is readable.
 */
export function migrateAutoModeSettings(values: unknown, fromVersion: number): unknown {
  if (fromVersion >= AUTO_MODE_SETTINGS_VERSION || !isRecord(values) || !isRecord(values.providers)) {
    return values;
  }
  const providers: Record<string, unknown> = { ...values.providers };
  for (const key of PROVIDER_CONFIG_KEYS) {
    const config = providers[key];
    if (!isRecord(config) || config.transport !== undefined) continue;
    providers[key] = { ...config, transport: "http" };
  }
  return { ...values, providers };
}

export const autoModeSettings = defineSettings({
  id: AUTO_MODE_SETTINGS_ID,
  scope: "host",
  version: AUTO_MODE_SETTINGS_VERSION,
  schema: autoModeSettingsSchema,
  migrate: migrateAutoModeSettings,
});

export function providerConfigFor(settings: AutoModeSettings): ProviderConfig {
  return settings.providers[providerConfigKeyFor(settings.activeProvider)];
}
