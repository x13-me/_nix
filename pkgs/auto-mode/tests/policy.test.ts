import assert from "node:assert/strict";
import test from "node:test";
import {
  fingerprintMatches,
  fingerprintPreapproval,
  fingerprintRequest,
  parsePatterns,
  redactText,
  redactValue,
  stableStringify,
  truncate,
} from "../server/policy";
import { makeAgent, makeRequest } from "./helpers";

test("stable serialization sorts object keys recursively", () => {
  assert.equal(
    stableStringify({ b: 1, a: { d: 2, c: 3 } }),
    '{"a":{"c":3,"d":2},"b":1}',
  );
});

test("shell preapprovals match exact command and cwd with optional tool wildcard", () => {
  const agent = makeAgent();
  const expected = fingerprintPreapproval(agent, {
    tool: "*",
    command: "git status",
    cwd: "/work",
    justification: "test",
  });
  assert.equal(fingerprintMatches(expected, fingerprintRequest(makeRequest(), agent)), true);
  assert.equal(fingerprintMatches(expected, fingerprintRequest(makeRequest({
    name: "sh",
  }), agent)), true);
  assert.equal(fingerprintMatches(expected, fingerprintRequest(makeRequest({
    input: { command: "git status --short", cwd: "/work" },
  }), agent)), false);
  assert.equal(fingerprintMatches(expected, fingerprintRequest(makeRequest({
    input: { command: "git status", cwd: "/other" },
  }), agent)), false);
});

test("shell names with embedded commands match input-command fingerprints", () => {
  const agent = makeAgent();
  const fromInput = fingerprintRequest(makeRequest({
    name: "bash",
    input: { command: "ssh newhost git status", cwd: "/work" },
  }), agent);
  const fromName = fingerprintRequest(makeRequest({
    name: "bash: ssh newhost git status",
    input: {},
  }), agent);

  assert.equal(fromName.kind, "shell");
  assert.equal(fromName.tool, "bash");
  assert.equal(fromName.command, "ssh newhost git status");
  assert.equal(fromName.key, fromInput.key);
  assert.deepEqual(fromName.canonical, fromInput.canonical);
});

test("explicit shell input wins and MCP names are not parsed as shell", () => {
  const agent = makeAgent();
  const explicit = fingerprintRequest(makeRequest({
    name: "bash: ssh ignored",
    input: { command: "git status", cwd: "/work" },
  }), agent);
  assert.equal(explicit.kind, "shell");
  assert.equal(explicit.tool, "bash");
  assert.equal(explicit.command, "git status");

  const mcp = fingerprintRequest(makeRequest({
    name: "bash: ssh ignored",
    input: {},
    mcp: { server: "auto-mode", tool: "preapprove" },
  }), agent);
  assert.equal(mcp.kind, "tool");
  assert.equal(mcp.tool, "auto-mode/preapprove");
  assert.equal(mcp.command, null);
});

test("non-shell fingerprints use exact tool and stable input", () => {
  const agent = makeAgent();
  const expected = fingerprintPreapproval(agent, {
    tool: "read_file",
    input: { path: "/tmp/a", options: { b: 2, a: 1 } },
    justification: "test",
  });
  const matching = makeRequest({
    name: "read_file",
    input: { options: { a: 1, b: 2 }, path: "/tmp/a" },
  });
  assert.equal(fingerprintMatches(expected, fingerprintRequest(matching, agent)), true);
  assert.equal(fingerprintMatches(expected, fingerprintRequest(makeRequest({
    name: "write_file",
    input: { options: { a: 1, b: 2 }, path: "/tmp/a" },
  }), agent)), false);
  assert.equal(fingerprintMatches(expected, fingerprintRequest(makeRequest({
    name: "read_file",
    input: { options: { a: 1, b: 2 }, path: "/tmp/b" },
  }), agent)), false);
});

test("recursive redaction covers sensitive keys and string credentials", () => {
  const redacted = redactValue({
    apiKey: "key-secret",
    nested: { password: "password-secret", safe: "visible" },
    text: "Bearer abcdefgh token=token-secret",
  });
  const serialized = stableStringify(redacted);
  assert.equal(serialized.includes("key-secret"), false);
  assert.equal(serialized.includes("password-secret"), false);
  assert.equal(serialized.includes("token-secret"), false);
  assert.equal(serialized.includes("abcdefgh"), false);
  assert.equal(serialized.includes("visible"), true);
  assert.equal(redactText("token=token-secret").includes("token-secret"), false);
});

test("redaction covers JSON-quoted pairs, Basic auth, and additional secret keys", () => {
  const text = redactText(
    '{"api_key": "json-secret", "safe": "visible"} Authorization: Basic am9objpzZWNyZXQ= private_key=private-secret',
  );
  assert.equal(text.includes("json-secret"), false);
  assert.equal(text.includes("am9objpzZWNyZXQ="), false);
  assert.equal(text.includes("private-secret"), false);
  assert.equal(text.includes("visible"), true);

  const serialized = stableStringify(redactValue({
    private_key: "private-secret",
    passphrase: "pass-secret",
    session: "session-secret",
    keyboard: "visible",
  }));
  assert.equal(serialized.includes("private-secret"), false);
  assert.equal(serialized.includes("pass-secret"), false);
  assert.equal(serialized.includes("session-secret"), false);
  assert.equal(serialized.includes("visible"), true);
});

test("truncation never exceeds the requested budget", () => {
  const text = "x".repeat(100);
  assert.equal(truncate(text, 0), "");
  assert.equal(truncate(text, 5).length, 5);
  assert.equal(truncate(text, 20).length, 20);
  assert.equal(truncate(text, 20).endsWith("[truncated]"), true);
  assert.equal(truncate("short", 20), "short");
});

test("pattern parsing rejects unsupported flags", () => {
  assert.equal(parsePatterns("/git status/i").length, 1);
  assert.throws(() => parsePatterns("/git status/g"), /Unsupported flags/);
});
