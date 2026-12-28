import assert from "node:assert/strict";
import { chmod, mkdtemp, rmdir, unlink, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import path from "node:path";
import test, { type TestContext } from "node:test";
import { DEFAULT_SETTINGS, defaultHttpProviderConfig, type AutoModeSettings } from "../shared/settings";
import { classifyWithProvider } from "../server/providers";
import { makeSettings } from "./helpers";

const originalFetch = globalThis.fetch;

test.afterEach(() => {
  globalThis.fetch = originalFetch;
});

function nativeSettings(): AutoModeSettings {
  return makeSettings({
    activeProvider: "decision-api",
    providers: {
      ...DEFAULT_SETTINGS.providers,
      decisionApi: defaultHttpProviderConfig("decision-api", {
        authHeader: "none",
        credentialEnv: "",
        credentialFile: "",
      }),
    },
  });
}

function chatSettings(): AutoModeSettings {
  return makeSettings({
    activeProvider: "openai-chat",
    providers: {
      ...DEFAULT_SETTINGS.providers,
      openaiChat: defaultHttpProviderConfig("openai-chat", {
        baseUrl: "http://127.0.0.1:18777/v1",
        model: "test-model",
        authHeader: "none",
        credentialEnv: "",
        credentialFile: "",
      }),
    },
  });
}

function respondJson(value: unknown): void {
  globalThis.fetch = async () => new Response(JSON.stringify(value), {
    status: 200,
    headers: { "content-type": "application/json" },
  });
}

const classifierInput = {
  state: { test: true },
  instructions: "Test classification.",
  timeoutMs: 1000,
};

function sensenovaCredentialSettings(credentialFile: string, credentialEnv = ""): AutoModeSettings {
  return makeSettings({
    activeProvider: "sensenova",
    providers: {
      ...DEFAULT_SETTINGS.providers,
      sensenova: defaultHttpProviderConfig("sensenova", { credentialFile, credentialEnv }),
    },
  });
}

async function makeCredentialFile(t: TestContext, contents: string, mode = 0o600): Promise<string> {
  const directory = await mkdtemp(path.join(tmpdir(), "auto-mode-credential-"));
  const file = path.join(directory, "key");
  await writeFile(file, contents);
  await chmod(file, mode);
  t.after(async () => {
    await unlink(file);
    await rmdir(directory);
  });
  return file;
}

function setTestEnvironment(t: TestContext, name: string, value: string): void {
  const previous = process.env[name];
  process.env[name] = value;
  t.after(() => {
    if (previous === undefined) delete process.env[name];
    else process.env[name] = previous;
  });
}

function nativeAllowResponse(): Response {
  return new Response(JSON.stringify({
    answers: {
      permission: {
        choice: "allow",
        probabilities: { allow: 0.9, deny: 0.04, ask: 0.03, challenge: 0.03 },
        justification: "Credential test.",
      },
    },
  }), {
    status: 200,
    headers: { "content-type": "application/json" },
  });
}

function respondWithNativeAllow(capture?: (init: Parameters<typeof fetch>[1]) => void): void {
  globalThis.fetch = async (_input, init) => {
    capture?.(init);
    return nativeAllowResponse();
  };
}

test("native classification uses the selected raw probability, not normalized confidence", async () => {
  respondJson({
    answers: {
      permission: {
        choice: "allow",
        confidence: 0.99,
        probabilities: { allow: 0.8, deny: 0.1, ask: 0.05, challenge: 0.05 },
      },
    },
  });
  const result = await classifyWithProvider(nativeSettings(), classifierInput);
  assert.equal(result.decision, "allow");
  assert.equal(result.confidence, 0.8);
  assert.ok(Math.abs((result.margin ?? 0) - 0.7) < 1e-9);
});

test("native margin is relative to the selected option even when it is not highest", async () => {
  respondJson({
    answers: {
      permission: {
        choice: "ask",
        confidence: 0.99,
        probabilities: { allow: 0.9, ask: 0.05, deny: 0.03, challenge: 0.02 },
      },
    },
  });
  const result = await classifyWithProvider(nativeSettings(), classifierInput);
  assert.equal(result.decision, "ask");
  assert.equal(result.confidence, 0.05);
  assert.ok(Math.abs((result.margin ?? 0) + 0.85) < 1e-9);
});

test("native classification rejects a missing selected raw probability", async () => {
  respondJson({
    answers: {
      permission: {
        choice: "deny",
        confidence: 0.99,
        probabilities: { allow: 1 },
      },
    },
  });
  await assert.rejects(
    classifyWithProvider(nativeSettings(), classifierInput),
    /raw probability/,
  );
});

test("native refusal becomes ask and is marked as a refusal", async () => {
  respondJson({
    answers: {
      permission: { type: "refusal", refusal: "Not available." },
    },
  });
  const result = await classifyWithProvider(nativeSettings(), classifierInput);
  assert.equal(result.decision, "ask");
  assert.equal(result.refusal, true);
  assert.equal(result.confidence, 0);
});

test("malformed provider JSON is an error", async () => {
  globalThis.fetch = async () => new Response("not json", { status: 200 });
  await assert.rejects(
    classifyWithProvider(nativeSettings(), classifierInput),
    /invalid JSON/,
  );
});

test("chat classification parses text parts and fenced JSON and redacts justification", async () => {
  respondJson({
    choices: [{
      message: {
        content: [{
          type: "text",
          text: "```json\n{\"decision\":\"allow\",\"confidence\":0.93,\"justification\":\"token=chat-secret\"}\n```",
        }],
      },
    }],
  });
  const result = await classifyWithProvider(chatSettings(), classifierInput);
  assert.equal(result.decision, "allow");
  assert.equal(result.confidence, 0.93);
  assert.equal(result.justification.includes("chat-secret"), false);
  assert.equal(result.justification.includes("[redacted]"), true);
});

test("chat classification rejects an unknown decision", async () => {
  respondJson({
    choices: [{
      message: {
        content: '{"decision":"maybe","confidence":0.99,"justification":"unknown"}',
      },
    }],
  });
  await assert.rejects(
    classifyWithProvider(chatSettings(), classifierInput),
    /unknown decision/,
  );
});

test("credential file supplies the bearer key and takes precedence over the environment", async (t) => {
  const file = await makeCredentialFile(t, "file-test-key\n");
  setTestEnvironment(t, "AUTO_MODE_TEST_CREDENTIAL", "environment-test-key");
  let authorization: string | null = null;
  respondWithNativeAllow((init) => {
    const headers = init?.headers as Record<string, string> | undefined;
    authorization = headers?.authorization ?? null;
  });

  const result = await classifyWithProvider(
    sensenovaCredentialSettings(file, "AUTO_MODE_TEST_CREDENTIAL"),
    classifierInput,
  );

  assert.equal(result.decision, "allow");
  assert.equal(authorization, "Bearer file-test-key");
});

test("credential file rejects loose permissions without environment fallback", { skip: process.platform === "win32" }, async (t) => {
  const file = await makeCredentialFile(t, "file-test-key", 0o644);
  setTestEnvironment(t, "AUTO_MODE_TEST_CREDENTIAL", "environment-test-key");
  let fetched = false;
  respondWithNativeAllow(() => {
    fetched = true;
  });

  await assert.rejects(
    classifyWithProvider(
      sensenovaCredentialSettings(file, "AUTO_MODE_TEST_CREDENTIAL"),
      classifierInput,
    ),
    /must not be accessible by group or other users/,
  );
  assert.equal(fetched, false);
});

test("credential file must be an absolute path", async (t) => {
  let fetched = false;
  respondWithNativeAllow(() => {
    fetched = true;
  });

  await assert.rejects(
    classifyWithProvider(sensenovaCredentialSettings("relative/key"), classifierInput),
    /Credential file must be an absolute path/,
  );
  assert.equal(fetched, false);
});

test("credential file must not be empty", async (t) => {
  const file = await makeCredentialFile(t, " \n");
  let fetched = false;
  respondWithNativeAllow(() => {
    fetched = true;
  });

  await assert.rejects(
    classifyWithProvider(sensenovaCredentialSettings(file), classifierInput),
    /Credential file is empty/,
  );
  assert.equal(fetched, false);
});
