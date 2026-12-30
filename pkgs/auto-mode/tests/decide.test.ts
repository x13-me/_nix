import assert from "node:assert/strict";
import { mkdtemp, readFile, readdir, rmdir, unlink, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import path from "node:path";
import test, { after, before, type TestContext } from "node:test";
import {
  classifyWithDecide,
  inFlightStdioChildrenSnapshot,
  resetStdioTeardownForTests,
  STDIO_STDERR_LIMIT_BYTES,
  STDIO_STDOUT_LIMIT_BYTES,
  terminateStdioChildren,
} from "../server/decide";
import {
  createDecide,
  decideRecordPath,
  decideSettings,
  DECIDE_MODEL,
  DECIDE_UPSTREAM,
} from "./helpers";

interface DecideRecord {
  pid: number;
  argv: string[];
  env: Record<string, string>;
  stdin: string;
}

let decide = "";
let removeDecide: (() => Promise<void>) | null = null;

before(async () => {
  const fixture = await createDecide();
  decide = fixture.path;
  removeDecide = fixture.remove;
});

after(async () => {
  await removeDecide?.();
});

const classifierInput = {
  state: { test: true, nested: { b: 2, a: 1 } },
  instructions: "Decide classification test.",
  timeoutMs: 10000,
};

const exactStdin = JSON.stringify({
  state: classifierInput.state,
  instructions: classifierInput.instructions,
  timeoutMs: classifierInput.timeoutMs,
});

async function tempDirectory(t: TestContext): Promise<string> {
  const directory = await mkdtemp(path.join(tmpdir(), "auto-mode-stdio-"));
  t.after(async () => {
    for (const entry of await readdir(directory)) {
      await unlink(path.join(directory, entry));
    }
    await rmdir(directory);
  });
  return directory;
}

async function readRecord(): Promise<DecideRecord> {
  return JSON.parse(await readFile(decideRecordPath(decide), "utf8")) as DecideRecord;
}

function setTestEnvironment(t: TestContext, name: string, value: string): void {
  const previous = process.env[name];
  process.env[name] = value;
  t.after(() => {
    if (previous === undefined) delete process.env[name];
    else process.env[name] = previous;
  });
}

test("each classification spawns one real child with exact stdin and verbatim argv", { timeout: 30000 }, async () => {
  const first = await classifyWithDecide(
    decideSettings(decide, "allow"),
    classifierInput,
  );
  assert.equal(first.decision, "allow");
  assert.equal(first.confidence, 0.92);
  assert.ok(Math.abs((first.margin ?? 0) - 0.89) < 1e-9);
  assert.equal(first.route, "allow");
  assert.equal(first.upstream, DECIDE_UPSTREAM);
  assert.equal(first.model, DECIDE_MODEL);
  const firstRecord = await readRecord();

  const second = await classifyWithDecide(
    decideSettings(decide, "allow"),
    classifierInput,
  );
  assert.equal(second.decision, "allow");
  const secondRecord = await readRecord();

  assert.deepEqual(firstRecord.argv, ["--route", "allow"]);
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

test("metacharacters in the route pass through argv verbatim", { timeout: 30000 }, async () => {
  const metacharRoute = "allow; $HOME 'single' \"double\" |& <tag> `id` #comment";
  const result = await classifyWithDecide(
    decideSettings(decide, metacharRoute),
    classifierInput,
  );
  assert.equal(result.decision, "allow");
  assert.equal(result.route, metacharRoute);
  assert.equal(result.upstream, DECIDE_UPSTREAM);
  const record = await readRecord();
  assert.deepEqual(record.argv, ["--route", metacharRoute]);
  assert.equal(record.stdin, exactStdin);
});

test("the child environment is empty and never inherits daemon secrets", { timeout: 30000 }, async t => {
  setTestEnvironment(t, "AUTO_MODE_DECIDE_TEST_SECRET", "daemon-secret-value");
  const result = await classifyWithDecide(
    decideSettings(decide, "allow"),
    classifierInput,
  );
  assert.equal(result.decision, "allow");
  const record = await readRecord();
  assert.deepEqual(record.env, {});
  assert.equal(JSON.stringify(record).includes("daemon-secret-value"), false);
});

test("stdout above 2 MiB fails the classification and kills the child", { timeout: 30000 }, async () => {
  await assert.rejects(
    classifyWithDecide(decideSettings(decide, "big-stdout"), classifierInput),
    /stdout exceeded 2097152 bytes/,
  );
  const record = await readRecord();
  assert.throws(() => process.kill(record.pid, 0), /ESRCH/);
  assert.deepEqual(inFlightStdioChildrenSnapshot(), []);
});

test("large stderr is drained with a bound and does not block the envelope", { timeout: 30000 }, async () => {
  const result = await classifyWithDecide(
    decideSettings(decide, "stderr-flood"),
    classifierInput,
  );
  assert.equal(result.decision, "allow");
  assert.equal(result.justification, "Decide allow.");
  assert.equal(result.route, "stderr-flood");
  const record = await readRecord();
  assert.equal(record.stdin, exactStdin);
});

test("the stdio output bounds are pinned", () => {
  assert.equal(STDIO_STDOUT_LIMIT_BYTES, 2 * 1024 * 1024);
  assert.equal(STDIO_STDERR_LIMIT_BYTES, 64 * 1024);
  assert.ok(2 * 1024 * 1024 > STDIO_STDERR_LIMIT_BYTES);
});

test("stdout of exactly 2 MiB is accepted at the boundary", { timeout: 30000 }, async () => {
  const atLimit = STDIO_STDOUT_LIMIT_BYTES;
  const result = await classifyWithDecide(
    decideSettings(decide, `stdout-limit-${atLimit}`),
    classifierInput,
  );
  assert.equal(result.decision, "allow");
  assert.equal(result.route, `stdout-limit-${atLimit}`);
  assert.equal(result.upstream, DECIDE_UPSTREAM);
  assert.equal(result.model, DECIDE_MODEL);
  assert.deepEqual(inFlightStdioChildrenSnapshot(), []);
});

test("stdout one byte over 2 MiB is rejected at the boundary", { timeout: 30000 }, async () => {
  const overLimit = STDIO_STDOUT_LIMIT_BYTES + 1;
  await assert.rejects(
    classifyWithDecide(decideSettings(decide, `stdout-limit-${overLimit}`), classifierInput),
    new RegExp(`stdout exceeded ${STDIO_STDOUT_LIMIT_BYTES} bytes`),
  );
  assert.deepEqual(inFlightStdioChildrenSnapshot(), []);
});

test("a hanging decide is really killed at the timeout", { timeout: 30000 }, async () => {
  const pending = classifyWithDecide(
    decideSettings(decide, "hang"),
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
    classifyWithDecide(
      decideSettings(decide, "allow"),
      { ...classifierInput, timeoutMs: 30000, signal: controller.signal },
    ),
    /already aborted/,
  );
  assert.deepEqual(inFlightStdioChildrenSnapshot(), []);
});

test("an abort mid-classification kills the child with the real signal path", { timeout: 30000 }, async () => {
  const controller = new AbortController();
  const pending = classifyWithDecide(
    decideSettings(decide, "hang"),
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

test("a missing decide command fails without a PATH lookup", { timeout: 30000 }, async () => {
  await assert.rejects(
    classifyWithDecide(
      decideSettings("/opt/auto-mode-missing/decide", "allow"),
      classifierInput,
    ),
    /could not start/,
  );
  assert.deepEqual(inFlightStdioChildrenSnapshot(), []);
});

test("a nonzero exit code fails the classification with bounded stderr detail", { timeout: 30000 }, async () => {
  await assert.rejects(
    classifyWithDecide(decideSettings(decide, "exit-code"), classifierInput),
    /exited with code 3\.\s+Stderr: decide exploded/,
  );
});

test("malformed stdout fails the classification", { timeout: 30000 }, async () => {
  await assert.rejects(
    classifyWithDecide(decideSettings(decide, "bad-json"), classifierInput),
    /invalid JSON/,
  );
});

test("stdout without a complete envelope fails the classification", { timeout: 30000 }, async () => {
  await assert.rejects(
    classifyWithDecide(decideSettings(decide, "bad-envelope"), classifierInput),
    /invalid envelope/,
  );
});

test("an envelope without decision and confidence is not a result", { timeout: 30000 }, async () => {
  await assert.rejects(
    classifyWithDecide(decideSettings(decide, "missing-confidence"), classifierInput),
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
      classifyWithDecide(decideSettings(decide, route), classifierInput),
      expected,
    );
  }
  assert.deepEqual(inFlightStdioChildrenSnapshot(), []);
});

test("a canonical chat result needs no probabilities or margin", { timeout: 30000 }, async () => {
  const result = await classifyWithDecide(decideSettings(decide, "chat-result"), classifierInput);
  assert.equal(result.decision, "allow");
  assert.equal(result.confidence, 0.8);
  assert.equal(result.margin, null);
  assert.equal(result.probabilities, null);
  assert.match(result.justification, /Decide selected allow/);
});

test("an envelope answering on the wrong route fails the classification", { timeout: 30000 }, async () => {
  await assert.rejects(
    classifyWithDecide(decideSettings(decide, "route-mismatch"), classifierInput),
    /answered on route "wrong-route" instead of the configured "route-mismatch"/,
  );
  assert.deepEqual(inFlightStdioChildrenSnapshot(), []);
});

test("a non-absolute command fails before any spawn", { timeout: 30000 }, async () => {
  await assert.rejects(
    classifyWithDecide(decideSettings("decide", "allow"), classifierInput),
    /must be an absolute path/,
  );
  assert.deepEqual(inFlightStdioChildrenSnapshot(), []);
});

test("a launcher wrapper passes only the route through to decide-stdio", { timeout: 30000 }, async t => {
  const directory = await tempDirectory(t);
  const launcher = path.join(directory, "decide-stdio");
  const launcherSource = [
    `#!${process.execPath}`,
    "const { spawn } = require(\"node:child_process\");",
    `const child = spawn(${JSON.stringify(decide)}, process.argv.slice(2), { stdio: \"inherit\" });`,
    "child.on(\"exit\", (code, signal) => process.exit(code ?? (signal === null ? 0 : 1)));",
  ].join("\n");
  await writeFile(launcher, launcherSource, { mode: 0o755 });

  const result = await classifyWithDecide(
    decideSettings(path.join(directory, "decide"), "allow"),
    classifierInput,
  );
  assert.equal(result.decision, "allow");
  assert.equal(result.model, DECIDE_MODEL);
  const record = await readRecord();
  assert.deepEqual(record.argv, ["--route", "allow"]);
  assert.equal(record.stdin, exactStdin);
  assert.deepEqual(record.env, {});
});

test("teardown kills in-flight children and no resuming classification can spawn afterwards", { timeout: 30000 }, async t => {
  t.after(() => resetStdioTeardownForTests());
  const inFlight = classifyWithDecide(
    decideSettings(decide, "hang"),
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
    return classifyWithDecide(
      decideSettings(decide, "allow"),
      classifierInput,
    );
  })();
  const resumedRejection = assert.rejects(resumed, /shutting down/);

  terminateStdioChildren();
  await assert.rejects(inFlight, /terminated by signal SIGKILL/);
  assert.throws(() => process.kill(pid, 0), /ESRCH/);
  await resumedRejection;
  await assert.rejects(
    classifyWithDecide(decideSettings(decide, "allow"), classifierInput),
    /shutting down/,
  );
  assert.deepEqual(inFlightStdioChildrenSnapshot(), []);
});
