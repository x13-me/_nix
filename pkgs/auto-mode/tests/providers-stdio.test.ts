import assert from "node:assert/strict";
import { mkdtemp, readFile, readdir, rmdir, unlink, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import path from "node:path";
import test, { after, before, type TestContext } from "node:test";
import { DEFAULT_SETTINGS, defaultHttpProviderConfig, type AutoModeSettings } from "../shared/settings";
import {
  classifyWithProvider,
  inFlightStdioChildrenSnapshot,
  resetStdioTeardownForTests,
  STDIO_STDERR_LIMIT_BYTES,
  STDIO_STDOUT_LIMIT_BYTES,
  terminateStdioChildren,
} from "../server/providers";
import {
  createTranslator,
  makeSettings,
  stdioSettings,
  TRANSLATOR_MODEL,
  TRANSLATOR_UPSTREAM,
} from "./helpers";

interface TranslatorRecord {
  pid: number;
  argv: string[];
  env: Record<string, string>;
  stdin: string;
}

let translator = "";
let removeTranslator: (() => Promise<void>) | null = null;

before(async () => {
  const fixture = await createTranslator();
  translator = fixture.path;
  removeTranslator = fixture.remove;
});

after(async () => {
  await removeTranslator?.();
});

const classifierInput = {
  state: { test: true, nested: { b: 2, a: 1 } },
  instructions: "Stdio classification test.",
  timeoutMs: 10000,
};

const exactStdin = JSON.stringify({
  state: classifierInput.state,
  instructions: classifierInput.instructions,
  timeoutMs: classifierInput.timeoutMs,
});

async function recordDirectory(t: TestContext): Promise<string> {
  const directory = await mkdtemp(path.join(tmpdir(), "auto-mode-stdio-"));
  t.after(async () => {
    for (const entry of await readdir(directory)) {
      await unlink(path.join(directory, entry));
    }
    await rmdir(directory);
  });
  return directory;
}

async function readRecord(configPath: string): Promise<TranslatorRecord> {
  return JSON.parse(await readFile(configPath, "utf8")) as TranslatorRecord;
}

function setTestEnvironment(t: TestContext, name: string, value: string): void {
  const previous = process.env[name];
  process.env[name] = value;
  t.after(() => {
    if (previous === undefined) delete process.env[name];
    else process.env[name] = previous;
  });
}

function httpNativeSettings(): AutoModeSettings {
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

test("each classification spawns one real child with exact stdin and verbatim argv", { timeout: 30000 }, async t => {
  const directory = await recordDirectory(t);
  const firstConfig = path.join(directory, "first-record.json");
  const secondConfig = path.join(directory, "second-record.json");

  const first = await classifyWithProvider(
    stdioSettings(translator, "allow", firstConfig),
    classifierInput,
  );
  assert.equal(first.decision, "allow");
  assert.equal(first.confidence, 0.92);
  assert.ok(Math.abs((first.margin ?? 0) - 0.89) < 1e-9);
  assert.equal(first.route, "allow");
  assert.equal(first.upstream, TRANSLATOR_UPSTREAM);
  assert.equal(first.model, TRANSLATOR_MODEL);

  const second = await classifyWithProvider(
    stdioSettings(translator, "allow", secondConfig),
    classifierInput,
  );
  assert.equal(second.decision, "allow");

  const firstRecord = await readRecord(firstConfig);
  const secondRecord = await readRecord(secondConfig);
  assert.deepEqual(firstRecord.argv, ["--config", firstConfig, "stdio", "--route", "allow"]);
  assert.equal(firstRecord.stdin, exactStdin);
  const parsedStdin = JSON.parse(firstRecord.stdin) as Record<string, unknown>;
  assert.deepEqual(Object.keys(parsedStdin), ["state", "instructions", "timeoutMs"]);
  assert.deepEqual(parsedStdin, {
    state: classifierInput.state,
    instructions: classifierInput.instructions,
    timeoutMs: classifierInput.timeoutMs,
  });
  assert.ok(Number.isInteger(firstRecord.pid));
  assert.ok(Number.isInteger(secondRecord.pid));
  assert.notEqual(firstRecord.pid, secondRecord.pid);
  assert.deepEqual(inFlightStdioChildrenSnapshot(), []);
});

test("metacharacters in route and config path pass through argv verbatim", { timeout: 30000 }, async t => {
  const directory = await recordDirectory(t);
  const metacharConfig = path.join(directory, `conf ig 'quoted' "double" $HOME.json`);
  const metacharRoute = "allow; $HOME 'single' \"double\" |& <tag> `id` #comment";
  const result = await classifyWithProvider(
    stdioSettings(translator, metacharRoute, metacharConfig),
    classifierInput,
  );
  assert.equal(result.decision, "allow");
  assert.equal(result.route, metacharRoute);
  assert.equal(result.upstream, TRANSLATOR_UPSTREAM);
  const record = await readRecord(metacharConfig);
  assert.deepEqual(record.argv, ["--config", metacharConfig, "stdio", "--route", metacharRoute]);
  assert.equal(record.stdin, exactStdin);
});

test("the child environment is empty and never inherits daemon secrets", { timeout: 30000 }, async t => {
  const directory = await recordDirectory(t);
  const configPath = path.join(directory, "env-record.json");
  setTestEnvironment(t, "AUTO_MODE_TRANSLATOR_TEST_SECRET", "daemon-secret-value");
  const result = await classifyWithProvider(
    stdioSettings(translator, "allow", configPath),
    classifierInput,
  );
  assert.equal(result.decision, "allow");
  const record = await readRecord(configPath);
  assert.deepEqual(record.env, {});
  assert.equal(JSON.stringify(record).includes("daemon-secret-value"), false);
});

test("stdout above 2 MiB fails the classification and kills the child", { timeout: 30000 }, async t => {
  const directory = await recordDirectory(t);
  const configPath = path.join(directory, "big-stdout-record.json");
  await assert.rejects(
    classifyWithProvider(stdioSettings(translator, "big-stdout", configPath), classifierInput),
    /stdout exceeded 2097152 bytes/,
  );
  const record = await readRecord(configPath);
  assert.throws(() => process.kill(record.pid, 0), /ESRCH/);
  assert.deepEqual(inFlightStdioChildrenSnapshot(), []);
});

test("large stderr is drained with a bound and does not block the envelope", { timeout: 30000 }, async t => {
  const directory = await recordDirectory(t);
  const configPath = path.join(directory, "stderr-record.json");
  const result = await classifyWithProvider(
    stdioSettings(translator, "stderr-flood", configPath),
    classifierInput,
  );
  assert.equal(result.decision, "allow");
  assert.equal(result.justification, "Translator allow.");
  assert.equal(result.route, "stderr-flood");
  const record = await readRecord(configPath);
  assert.equal(record.stdin, exactStdin);
});

test("the stdio output bounds are pinned", () => {
  assert.equal(STDIO_STDOUT_LIMIT_BYTES, 2 * 1024 * 1024);
  assert.equal(STDIO_STDERR_LIMIT_BYTES, 64 * 1024);
  assert.ok(2 * 1024 * 1024 > STDIO_STDERR_LIMIT_BYTES);
});

test("stdout of exactly 2 MiB is accepted at the boundary", { timeout: 30000 }, async () => {
  const atLimit = STDIO_STDOUT_LIMIT_BYTES;
  const result = await classifyWithProvider(
    stdioSettings(translator, `stdout-limit-${atLimit}`),
    classifierInput,
  );
  assert.equal(result.decision, "allow");
  assert.equal(result.route, `stdout-limit-${atLimit}`);
  assert.equal(result.upstream, TRANSLATOR_UPSTREAM);
  assert.equal(result.model, TRANSLATOR_MODEL);
  assert.deepEqual(inFlightStdioChildrenSnapshot(), []);
});

test("stdout one byte over 2 MiB is rejected at the boundary", { timeout: 30000 }, async () => {
  const overLimit = STDIO_STDOUT_LIMIT_BYTES + 1;
  await assert.rejects(
    classifyWithProvider(stdioSettings(translator, `stdout-limit-${overLimit}`), classifierInput),
    new RegExp(`stdout exceeded ${STDIO_STDOUT_LIMIT_BYTES} bytes`),
  );
  assert.deepEqual(inFlightStdioChildrenSnapshot(), []);
});

test("a hanging translator is really killed at the timeout", { timeout: 30000 }, async t => {
  const directory = await recordDirectory(t);
  const configPath = path.join(directory, "hang-record.json");
  const pending = classifyWithProvider(
    stdioSettings(translator, "hang", configPath),
    { ...classifierInput, timeoutMs: 700 },
  );
  const children = inFlightStdioChildrenSnapshot();
  assert.equal(children.length, 1);
  const pid = children[0].pid;
  assert.ok(pid !== undefined);
  await assert.rejects(pending, /timed out after 700 ms/);
  assert.deepEqual(inFlightStdioChildrenSnapshot(), []);
  assert.throws(() => process.kill(pid, 0), /ESRCH/);
});

test("an already-aborted classification fails before any spawn", { timeout: 30000 }, async () => {
  const controller = new AbortController();
  controller.abort();
  await assert.rejects(
    classifyWithProvider(
      stdioSettings(translator, "allow"),
      { ...classifierInput, timeoutMs: 30000, signal: controller.signal },
    ),
    /already aborted/,
  );
  assert.deepEqual(inFlightStdioChildrenSnapshot(), []);
});

test("an abort mid-classification kills the child with the real signal path", { timeout: 30000 }, async t => {
  const directory = await recordDirectory(t);
  const controller = new AbortController();
  const pending = classifyWithProvider(
    stdioSettings(translator, "hang", path.join(directory, "abort-record.json")),
    { ...classifierInput, timeoutMs: 30000, signal: controller.signal },
  );
  const children = inFlightStdioChildrenSnapshot();
  assert.equal(children.length, 1);
  const pid = children[0].pid;
  assert.ok(pid !== undefined);
  controller.abort();
  await assert.rejects(pending, /was aborted/);
  assert.deepEqual(inFlightStdioChildrenSnapshot(), []);
  assert.throws(() => process.kill(pid, 0), /ESRCH/);
});

test("a missing translator command fails without a PATH lookup", { timeout: 30000 }, async () => {
  await assert.rejects(
    classifyWithProvider(
      stdioSettings("/opt/auto-mode-missing/decision-translator", "allow"),
      classifierInput,
    ),
    /could not start/,
  );
  assert.deepEqual(inFlightStdioChildrenSnapshot(), []);
});

test("a nonzero exit code fails the classification with bounded stderr detail", { timeout: 30000 }, async t => {
  const directory = await recordDirectory(t);
  const configPath = path.join(directory, "exit-record.json");
  await assert.rejects(
    classifyWithProvider(stdioSettings(translator, "exit-code", configPath), classifierInput),
    /exited with code 3\.\s+Stderr: translator exploded/,
  );
});

test("malformed stdout fails the classification", { timeout: 30000 }, async t => {
  const directory = await recordDirectory(t);
  const configPath = path.join(directory, "bad-json-record.json");
  await assert.rejects(
    classifyWithProvider(stdioSettings(translator, "bad-json", configPath), classifierInput),
    /invalid JSON/,
  );
});

test("stdout without a complete envelope fails the classification", { timeout: 30000 }, async t => {
  const directory = await recordDirectory(t);
  const configPath = path.join(directory, "bad-envelope-record.json");
  await assert.rejects(
    classifyWithProvider(stdioSettings(translator, "bad-envelope", configPath), classifierInput),
    /invalid envelope/,
  );
});

test("an envelope without decision and confidence is not a result", { timeout: 30000 }, async () => {
  await assert.rejects(
    classifyWithProvider(stdioSettings(translator, "missing-confidence"), classifierInput),
    /invalid envelope/,
  );
});

test("inconsistent confidence, margin, and refusal envelopes fail closed", { timeout: 30000 }, async () => {
  for (const [route, expected] of [
    ["confidence-mismatch", /selected raw probability/],
    ["margin-mismatch", /inconsistent margin/],
    ["invalid-refusal", /inconsistent refusal/],
  ] as const) {
    await assert.rejects(
      classifyWithProvider(stdioSettings(translator, route), classifierInput),
      expected,
    );
  }
  assert.deepEqual(inFlightStdioChildrenSnapshot(), []);
});

test("a canonical chat result needs no probabilities or margin", { timeout: 30000 }, async () => {
  const result = await classifyWithProvider(stdioSettings(translator, "chat-result"), classifierInput);
  assert.equal(result.decision, "allow");
  assert.equal(result.confidence, 0.8);
  assert.equal(result.margin, null);
  assert.equal(result.probabilities, null);
  assert.match(result.justification, /Decision provider selected allow/);
});

test("an envelope answering on the wrong route fails the classification", { timeout: 30000 }, async t => {
  const directory = await recordDirectory(t);
  const configPath = path.join(directory, "route-mismatch-record.json");
  await assert.rejects(
    classifyWithProvider(stdioSettings(translator, "route-mismatch", configPath), classifierInput),
    /answered on route "wrong-route" instead of the configured "route-mismatch"/,
  );
  assert.deepEqual(inFlightStdioChildrenSnapshot(), []);
});

test("a nonempty configured model must match the envelope model", { timeout: 30000 }, async t => {
  const directory = await recordDirectory(t);
  const configPath = path.join(directory, "model-mismatch-record.json");
  const matching = await classifyWithProvider(
    stdioSettings(translator, "allow", "", TRANSLATOR_MODEL),
    classifierInput,
  );
  assert.equal(matching.model, TRANSLATOR_MODEL);

  const emptyModel = await classifyWithProvider(
    stdioSettings(translator, "allow"),
    classifierInput,
  );
  assert.equal(emptyModel.model, TRANSLATOR_MODEL);

  await assert.rejects(
    classifyWithProvider(
      stdioSettings(translator, "model-mismatch", configPath, "settings-model"),
      classifierInput,
    ),
    /answered with model "wrong-model" instead of the configured "settings-model"/,
  );
  assert.deepEqual(inFlightStdioChildrenSnapshot(), []);
});

test("a non-absolute command or config path fails before any spawn", { timeout: 30000 }, async () => {
  await assert.rejects(
    classifyWithProvider(stdioSettings("decision-translator", "allow"), classifierInput),
    /must be an absolute path/,
  );
  await assert.rejects(
    classifyWithProvider(
      stdioSettings("/opt/auto-mode-tests/decision-translator", "allow", "relative-config.json"),
      classifierInput,
    ),
    /must be an absolute path when set/,
  );
  assert.deepEqual(inFlightStdioChildrenSnapshot(), []);
});

test("an empty config path starts the launcher with only stdio and the route", { timeout: 30000 }, async t => {
  const directory = await recordDirectory(t);
  const recordPath = path.join(directory, "launcher-record.json");
  const launcher = path.join(directory, "launcher");
  const launcherSource = [
    `#!${process.execPath}`,
    "const { spawn } = require(\"node:child_process\");",
    `const child = spawn(${JSON.stringify(translator)}, ["--config", ${JSON.stringify(recordPath)}, ...process.argv.slice(2)], { stdio: \"inherit\" });`,
    "child.on(\"exit\", (code, signal) => process.exit(code ?? (signal === null ? 0 : 1)));",
  ].join("\n");
  await writeFile(launcher, launcherSource, { mode: 0o755 });

  const result = await classifyWithProvider(
    stdioSettings(launcher, "allow", ""),
    classifierInput,
  );
  assert.equal(result.decision, "allow");
  assert.equal(result.model, TRANSLATOR_MODEL);
  const record = await readRecord(recordPath);
  assert.deepEqual(record.argv, ["--config", recordPath, "stdio", "--route", "allow"]);
  assert.equal(record.stdin, exactStdin);
  assert.deepEqual(record.env, {});
});

test("refusals and answers keep native parity with the HTTP transport", { timeout: 30000 }, async t => {
  const originalFetch = globalThis.fetch;
  t.after(() => {
    globalThis.fetch = originalFetch;
  });

  const nativeAnswer = {
    permission: {
      choice: "allow",
      probabilities: { allow: 0.92, deny: 0.03, ask: 0.03, challenge: 0.02 },
      justification: "Translator allow.",
    },
  };
  globalThis.fetch = async () => new Response(JSON.stringify({ answers: nativeAnswer }), {
    status: 200,
    headers: { "content-type": "application/json" },
  });
  const http = await classifyWithProvider(httpNativeSettings(), classifierInput);
  assert.equal(http.route, undefined);
  assert.equal(http.upstream, undefined);

  const stdio = await classifyWithProvider(stdioSettings(translator, "allow"), classifierInput);
  assert.equal(stdio.decision, http.decision);
  assert.equal(stdio.confidence, http.confidence);
  assert.equal(stdio.margin, http.margin);
  assert.deepEqual(stdio.probabilities, http.probabilities);
  assert.equal(stdio.justification, http.justification);
  assert.equal(stdio.provider, http.provider);
  assert.notEqual(stdio.model, http.model);
  assert.equal(stdio.route, "allow");
  assert.equal(stdio.upstream, TRANSLATOR_UPSTREAM);

  const refusalAnswer = { permission: { type: "refusal", refusal: "Translator refused." } };
  globalThis.fetch = async () => new Response(JSON.stringify({ answers: refusalAnswer }), {
    status: 200,
    headers: { "content-type": "application/json" },
  });
  const httpRefusal = await classifyWithProvider(httpNativeSettings(), classifierInput);
  const stdioRefusal = await classifyWithProvider(
    stdioSettings(translator, "refusal"),
    classifierInput,
  );
  assert.equal(httpRefusal.decision, "ask");
  assert.equal(httpRefusal.refusal, true);
  assert.equal(stdioRefusal.decision, httpRefusal.decision);
  assert.equal(stdioRefusal.refusal, httpRefusal.refusal);
  assert.equal(stdioRefusal.confidence, httpRefusal.confidence);
  assert.equal(stdioRefusal.margin, httpRefusal.margin);
  assert.equal(stdioRefusal.probabilities, httpRefusal.probabilities);
  assert.equal(stdioRefusal.justification, httpRefusal.justification);
  assert.equal(stdioRefusal.route, "refusal");
});

test("teardown kills in-flight children and no resuming classification can spawn afterwards", { timeout: 30000 }, async t => {
  t.after(() => resetStdioTeardownForTests());
  const directory = await recordDirectory(t);
  const inFlight = classifyWithProvider(
    stdioSettings(translator, "hang", path.join(directory, "teardown-record.json")),
    { ...classifierInput, timeoutMs: 30000 },
  );
  const children = inFlightStdioChildrenSnapshot();
  assert.equal(children.length, 1);
  const pid = children[0].pid;
  assert.ok(pid !== undefined);

  // A classification suspended at an await before its provider call, like an engine evaluation
  // resuming from a transcript read: it runs after teardown returns and must not spawn. The
  // expectation is attached before teardown so its rejection never looks unhandled.
  const resumed = (async () => {
    await Promise.resolve();
    return classifyWithProvider(
      stdioSettings(translator, "allow", path.join(directory, "resumed-record.json")),
      classifierInput,
    );
  })();
  const resumedRejection = assert.rejects(resumed, /shutting down/);

  terminateStdioChildren();
  await assert.rejects(inFlight, /terminated by signal SIGKILL/);
  assert.throws(() => process.kill(pid, 0), /ESRCH/);
  await resumedRejection;
  await assert.rejects(
    classifyWithProvider(stdioSettings(translator, "allow"), classifierInput),
    /shutting down/,
  );
  assert.deepEqual(inFlightStdioChildrenSnapshot(), []);
});
