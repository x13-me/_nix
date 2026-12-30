import assert from "node:assert/strict";
import test from "node:test";
import {
  AUTO_MODE_SETTINGS_VERSION,
  DEFAULT_SETTINGS,
  autoModeSettings,
  autoModeSettingsSchema,
  migrateAutoModeSettings,
} from "../shared/settings";

function legacyV2Document(activeTransport: "http" | "stdio" = "stdio"): Record<string, unknown> {
  const document = JSON.parse(JSON.stringify(DEFAULT_SETTINGS)) as Record<string, unknown>;
  delete document.decide;
  document.activeProvider = "sensenova";
  document.providers = {
    sensenova: activeTransport === "stdio"
      ? {
          transport: "stdio",
          command: "/opt/auto-mode-tests/decide",
          configPath: "/etc/decide/routes.json",
          route: "main",
          model: "sensenova-decision",
        }
      : {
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
  return document;
}

test("migrate removes the provider map and carries over an active stdio config as decide", () => {
  const legacy = legacyV2Document("stdio");
  const migrated = migrateAutoModeSettings(legacy, 2) as Record<string, unknown>;
  assert.equal("providers" in migrated, false);
  assert.equal("activeProvider" in migrated, false);
  assert.deepEqual(migrated.decide, {
    command: "/opt/auto-mode-tests/decide",
    route: "main",
  });
  const parsed = autoModeSettingsSchema.safeParse(migrated);
  assert.equal(parsed.success, true);
});

test("migrate uses the default decide block for an active HTTP provider", () => {
  const migrated = migrateAutoModeSettings(legacyV2Document("http"), 2) as Record<string, unknown>;
  assert.equal("providers" in migrated, false);
  assert.equal("activeProvider" in migrated, false);
  assert.deepEqual(migrated.decide, DEFAULT_SETTINGS.decide);
  assert.equal(autoModeSettingsSchema.safeParse(migrated).success, true);
});

test("migrate drops the removed configPath from a v3 decide block", () => {
  const v3 = {
    ...JSON.parse(JSON.stringify(DEFAULT_SETTINGS)),
    decide: {
      command: "/run/current-system/sw/bin/decide",
      configPath: "/etc/decide/routes.json",
      route: "sensenova",
    },
  } as Record<string, unknown>;
  const migrated = migrateAutoModeSettings(v3, 3) as Record<string, unknown>;
  assert.deepEqual(migrated.decide, {
    command: "/run/current-system/sw/bin/decide",
    route: "sensenova",
  });
  assert.equal(autoModeSettingsSchema.safeParse(migrated).success, true);
});

test("migrate leaves current-version documents untouched", () => {
  const current = { ...DEFAULT_SETTINGS };
  assert.equal(migrateAutoModeSettings(current, AUTO_MODE_SETTINGS_VERSION), current);
  assert.equal(migrateAutoModeSettings(current, AUTO_MODE_SETTINGS_VERSION + 1), current);
  assert.equal(migrateAutoModeSettings("not an object", 1), "not an object");
});

test("the settings definition is version 4 and carries the migration", () => {
  assert.equal(AUTO_MODE_SETTINGS_VERSION, 4);
  assert.equal(autoModeSettings.version, AUTO_MODE_SETTINGS_VERSION);
  assert.equal(typeof autoModeSettings.migrate, "function");
});

test("decide config rejects relative commands and empty routes", () => {
  const base = { ...DEFAULT_SETTINGS };
  assert.equal(autoModeSettingsSchema.safeParse({
    ...base,
    decide: { command: "decide", route: "sensenova" },
  }).success, false);
  assert.equal(autoModeSettingsSchema.safeParse({
    ...base,
    decide: { command: "/run/current-system/sw/bin/decide", route: "" },
  }).success, false);
  assert.equal(autoModeSettingsSchema.safeParse({
    ...base,
    decide: { command: "/run/current-system/sw/bin/decide", route: "sensenova" },
  }).success, true);
});

test("default settings round-trip through the v4 schema", () => {
  const parsed = autoModeSettingsSchema.safeParse(DEFAULT_SETTINGS);
  assert.equal(parsed.success, true);
  if (parsed.success) assert.deepEqual(parsed.data, DEFAULT_SETTINGS);
});

test("the default settings contain no provider map or config path", () => {
  const keys = Object.keys(DEFAULT_SETTINGS);
  assert.equal(keys.includes("providers"), false);
  assert.equal(keys.includes("activeProvider"), false);
  assert.deepEqual(DEFAULT_SETTINGS.decide, {
    command: "/run/current-system/sw/bin/decide",
    route: "sensenova",
  });
});
