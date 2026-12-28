import assert from "node:assert/strict";
import test from "node:test";
import {
  AUTO_MODE_SETTINGS_VERSION,
  DEFAULT_SETTINGS,
  autoModeSettings,
  autoModeSettingsSchema,
  defaultHttpProviderConfig,
  migrateAutoModeSettings,
  type StdioProviderConfig,
} from "../shared/settings";

/**
 * A stored v1 document: today's fields with no `transport` anywhere, exactly what the plugin
 * wrote before the stdio variant existed.
 */
function legacyV1Document(): Record<string, unknown> {
  const document = JSON.parse(JSON.stringify(DEFAULT_SETTINGS)) as Record<string, unknown>;
  const providers = document.providers as Record<string, Record<string, unknown>>;
  for (const config of Object.values(providers)) delete config.transport;
  return document;
}

function withDecisionApiConfig(config: unknown): unknown {
  return {
    ...DEFAULT_SETTINGS,
    providers: { ...DEFAULT_SETTINGS.providers, decisionApi: config },
  };
}

test("migrate adds transport http to every provider config of a v1 document", () => {
  const legacy = legacyV1Document();
  const legacyProviders = legacy.providers as Record<string, Record<string, unknown>>;
  legacyProviders.sensenova.baseUrl = "https://custom.example.test/v1";
  legacyProviders.sensenova.model = "custom-sensenova-model";
  legacyProviders.parallel.credentialEnv = "CUSTOM_PARALLEL_ENV";
  legacyProviders.decisionApi.endpointPath = "/custom-decisions";
  legacyProviders.openaiChat.jsonMode = false;
  legacy.timeoutMs = 5000;
  legacy.context = "Custom host context.";

  const migrated = migrateAutoModeSettings(legacy, 1) as Record<string, unknown>;
  const providers = migrated.providers as Record<string, Record<string, unknown>>;
  for (const key of ["sensenova", "parallel", "decisionApi", "openaiChat"] as const) {
    assert.equal(providers[key].transport, "http");
    assert.equal("transport" in legacyProviders[key], false);
  }
  assert.equal(providers.sensenova.baseUrl, "https://custom.example.test/v1");
  assert.equal(providers.sensenova.model, "custom-sensenova-model");
  assert.equal(providers.parallel.credentialEnv, "CUSTOM_PARALLEL_ENV");
  assert.equal(providers.decisionApi.endpointPath, "/custom-decisions");
  assert.equal(providers.openaiChat.jsonMode, false);
  assert.equal(migrated.timeoutMs, 5000);
  assert.equal(migrated.context, "Custom host context.");

  const parsed = autoModeSettingsSchema.safeParse(migrated);
  assert.equal(parsed.success, true);
  if (!parsed.success) return;
  const sensenova = parsed.data.providers.sensenova;
  assert.equal(sensenova.transport, "http");
  if (sensenova.transport === "http") {
    assert.equal(sensenova.baseUrl, "https://custom.example.test/v1");
    assert.equal(sensenova.model, "custom-sensenova-model");
  }
  const decisionApi = parsed.data.providers.decisionApi;
  assert.equal(decisionApi.transport, "http");
  if (decisionApi.transport === "http") {
    assert.equal(decisionApi.endpointPath, "/custom-decisions");
  }
});

test("migrate leaves current-version documents untouched", () => {
  const legacy = legacyV1Document();
  assert.equal(migrateAutoModeSettings(legacy, AUTO_MODE_SETTINGS_VERSION), legacy);
  assert.equal(migrateAutoModeSettings(legacy, AUTO_MODE_SETTINGS_VERSION + 1), legacy);
  assert.equal(migrateAutoModeSettings("not an object", 1), "not an object");
});

test("the schema tolerates legacy documents that were never migrated", () => {
  const parsed = autoModeSettingsSchema.safeParse(legacyV1Document());
  assert.equal(parsed.success, true);
  if (!parsed.success) return;
  const sensenova = parsed.data.providers.sensenova;
  assert.equal(sensenova.transport, "http");
  if (sensenova.transport === "http") {
    assert.equal(sensenova.baseUrl, defaultHttpProviderConfig("sensenova").baseUrl);
    assert.equal(sensenova.credentialEnv, defaultHttpProviderConfig("sensenova").credentialEnv);
  }
  assert.equal(parsed.data.providers.openaiChat.transport, "http");
});

test("the settings definition is version 2 and carries the migration", () => {
  assert.equal(AUTO_MODE_SETTINGS_VERSION, 2);
  assert.equal(autoModeSettings.version, AUTO_MODE_SETTINGS_VERSION);
  assert.equal(typeof autoModeSettings.migrate, "function");
});

test("stdio provider configs keep their own fields and expose model", () => {
  const stdio: StdioProviderConfig = {
    transport: "stdio",
    command: "/opt/auto-mode-tests/decision-translator",
    configPath: "/opt/auto-mode-tests/translator-config.json",
    route: "default",
    model: "translator-model",
  };
  const parsed = autoModeSettingsSchema.safeParse(withDecisionApiConfig(stdio));
  assert.equal(parsed.success, true);
  if (!parsed.success) return;
  const config = parsed.data.providers.decisionApi;
  assert.equal(config.transport, "stdio");
  if (config.transport !== "stdio") return;
  assert.equal(config.command, "/opt/auto-mode-tests/decision-translator");
  assert.equal(config.configPath, "/opt/auto-mode-tests/translator-config.json");
  assert.equal(config.route, "default");
  assert.equal(config.model, "translator-model");
});

test("an empty configPath is valid and means the launcher supplies the config", () => {
  const parsed = autoModeSettingsSchema.safeParse(withDecisionApiConfig({
    transport: "stdio",
    command: "/opt/auto-mode-tests/decision-translator",
    configPath: "",
    route: "default",
    model: "translator-model",
  }));
  assert.equal(parsed.success, true);
});

test("stdio configs reject relative commands, relative config paths, and empty routes", () => {
  const command = "/opt/auto-mode-tests/decision-translator";
  assert.equal(autoModeSettingsSchema.safeParse(withDecisionApiConfig({
    transport: "stdio",
    command: "decision-translator",
    configPath: "",
    route: "default",
    model: "m",
  })).success, false);
  assert.equal(autoModeSettingsSchema.safeParse(withDecisionApiConfig({
    transport: "stdio",
    command,
    configPath: "relative/config.json",
    route: "default",
    model: "m",
  })).success, false);
  assert.equal(autoModeSettingsSchema.safeParse(withDecisionApiConfig({
    transport: "stdio",
    command,
    configPath: "",
    route: "",
    model: "m",
  })).success, false);
});

test("unknown transport values are rejected", () => {
  assert.equal(autoModeSettingsSchema.safeParse(withDecisionApiConfig({
    transport: "grpc",
    baseUrl: "https://example.test/v1",
    endpointPath: "/decisions",
    model: "m",
    credentialEnv: "",
    credentialFile: "",
    authHeader: "none",
    jsonMode: true,
  })).success, false);
});

test("default settings round-trip through the v2 schema", () => {
  const parsed = autoModeSettingsSchema.safeParse(DEFAULT_SETTINGS);
  assert.equal(parsed.success, true);
  if (parsed.success) assert.deepEqual(parsed.data, DEFAULT_SETTINGS);
});

test("the SenseNova default targets the hosted SystemOne endpoint", () => {
  const sensenova = defaultHttpProviderConfig("sensenova");
  assert.equal(sensenova.baseUrl, "https://token.sensenova.ai/sensenova-decision/v1");
  assert.equal(sensenova.endpointPath, "/systemone");
  assert.equal(sensenova.model, "sensenova-decision");
  assert.equal(sensenova.authHeader, "bearer");
  const endpoint = `${sensenova.baseUrl.replace(/\/+$/, "")}/${sensenova.endpointPath.replace(/^\/+/, "")}`;
  assert.equal(endpoint, "https://token.sensenova.ai/sensenova-decision/v1/systemone");
});
