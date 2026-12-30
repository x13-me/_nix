import { mkdtemp, rmdir, unlink, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import path from "node:path";
import type { PaseoApi } from "@getpaseo/client";
import type {
  AgentPermissionRequest,
  AgentPermissionResponse,
} from "@getpaseo/protocol/agent-types";
import type { PluginTimelineItem } from "@getpaseo/plugin";
import type { PluginHookAgent, PluginHookContext } from "@getpaseo/plugin/server";
import {
  DEFAULT_SETTINGS,
  type AutoModeSettings,
} from "../shared/settings";
import type { ClassifierResult } from "../server/decide";

export const DECIDE_UPSTREAM = "decide-test-upstream";
export const DECIDE_MODEL = "decide-test-model";

/**
 * A stand-in decide binary: it records its pid, argv, environment, and exact stdin next to
 * itself (record.json), then answers per route. It is installed as the multi-call trio
 * decide/decide-stdio/decide-routes, so the plugin resolves the sibling applet. Routes
 * starting with a known name select the behavior, so metacharacter-laden routes still
 * classify.
 */
const DECIDE_SOURCE = `
const fs = require("node:fs");
const path = require("node:path");
function argValue(flag) {
  const index = process.argv.indexOf(flag);
  return index >= 0 ? process.argv[index + 1] : null;
}
const route = argValue("--route") || "";
if (path.basename(process.argv[1]) === "decide-routes") {
  process.stdout.write(JSON.stringify({
    defaultRoute: "allow",
    routes: [
      { name: "allow", upstream: "${DECIDE_UPSTREAM}", model: "${DECIDE_MODEL}" },
      { name: "refusal", upstream: "${DECIDE_UPSTREAM}", model: "${DECIDE_MODEL}" },
    ],
  }), () => process.exit(0));
} else {
let input = "";
process.stdin.setEncoding("utf8");
process.stdin.on("data", (chunk) => { input += chunk; });
process.stdin.on("end", () => {
  const recordPath = path.join(path.dirname(process.argv[1]), "record.json");
  fs.writeFileSync(recordPath, JSON.stringify({
    pid: process.pid,
    argv: process.argv.slice(2),
    env: process.env,
    stdin: input,
  }));
  respond(route);
});
}
function emit(value) {
  process.stdout.write(JSON.stringify(value), () => process.exit(0));
}
function envelope(result) {
  return {
    route: route,
    upstream: "${DECIDE_UPSTREAM}",
    model: "${DECIDE_MODEL}",
    ...result,
  };
}
function allowResult() {
  return {
    decision: "allow",
    confidence: 0.92,
    margin: 0.89,
    probabilities: { allow: 0.92, deny: 0.03, ask: 0.03, challenge: 0.02 },
    justification: "Decide allow.",
    refusal: false,
  };
}
function refusalResult() {
  return {
    decision: "ask",
    confidence: 0,
    margin: null,
    probabilities: null,
    justification: "Decide refused.",
    refusal: true,
  };
}
function writeChunks(stream, chunk, count, done) {
  if (count <= 0) { done(); return; }
  stream.write(chunk, () => writeChunks(stream, chunk, count - 1, done));
}
function respond(route) {
  if (route.startsWith("allow")) { emit(envelope(allowResult())); return; }
  if (route.startsWith("refusal")) {
    emit(envelope(refusalResult()));
    return;
  }
  if (route.startsWith("hang")) { setInterval(() => {}, 60000); return; }
  if (route.startsWith("big-stdout")) {
    writeChunks(process.stdout, "x".repeat(512 * 1024), 8, () => process.exit(0));
    return;
  }
  if (route.startsWith("stdout-limit-")) {
    const target = Number(route.slice("stdout-limit-".length));
    const build = (justification) => JSON.stringify({
      route: route,
      upstream: "${DECIDE_UPSTREAM}",
      model: "${DECIDE_MODEL}",
      ...allowResult(),
      justification: justification,
    });
    const base = build("");
    if (!Number.isInteger(target) || target < 0 || target < base.length) {
      process.stdout.write("x".repeat(Math.max(0, target)), () => process.exit(0));
      return;
    }
    process.stdout.write(build("p".repeat(target - base.length)), () => process.exit(0));
    return;
  }
  if (route.startsWith("stderr-flood")) {
    writeChunks(process.stderr, "n".repeat(32 * 1024), 64, () => emit(envelope(allowResult())));
    return;
  }
  if (route.startsWith("exit-code")) {
    process.stderr.write("decide exploded\\n", () => process.exit(3));
    return;
  }
  if (route.startsWith("bad-json")) {
    process.stdout.write("this is not json", () => process.exit(0));
    return;
  }
  if (route.startsWith("bad-envelope")) {
    process.stdout.write(JSON.stringify({ route: route }), () => process.exit(0));
    return;
  }
  if (route.startsWith("route-mismatch")) {
    process.stdout.write(JSON.stringify({
      route: "wrong-route",
      upstream: "${DECIDE_UPSTREAM}",
      model: "${DECIDE_MODEL}",
      ...allowResult(),
    }), () => process.exit(0));
    return;
  }
  if (route.startsWith("model-mismatch")) {
    process.stdout.write(JSON.stringify({
      route: route,
      upstream: "${DECIDE_UPSTREAM}",
      model: "wrong-model",
      ...allowResult(),
    }), () => process.exit(0));
    return;
  }
  if (route.startsWith("missing-confidence")) {
    const result = allowResult();
    delete result.confidence;
    emit(envelope(result));
    return;
  }
  if (route.startsWith("confidence-mismatch")) {
    emit(envelope({ ...allowResult(), confidence: 0.5 }));
    return;
  }
  if (route.startsWith("margin-mismatch")) {
    emit(envelope({ ...allowResult(), margin: 0.1 }));
    return;
  }
  if (route.startsWith("invalid-refusal")) {
    emit(envelope({ ...refusalResult(), decision: "allow" }));
    return;
  }
  if (route.startsWith("chat-result")) {
    emit(envelope({
      ...allowResult(),
      confidence: 0.8,
      margin: null,
      probabilities: null,
      justification: "",
    }));
    return;
  }
  process.stderr.write("unknown route " + route + "\\n", () => process.exit(64));
}
`;

/** Writes the decide binary as an executable with a shebang pointing at this Node binary. */
export async function createDecide(): Promise<{
  path: string;
  remove(): Promise<void>;
}> {
  const directory = await mkdtemp(path.join(tmpdir(), "auto-mode-decide-"));
  const file = path.join(directory, "decide");
  const source = `#!${process.execPath}\n${DECIDE_SOURCE}`;
  for (const name of ["decide", "decide-stdio", "decide-routes"]) {
    await writeFile(path.join(directory, name), source, { mode: 0o755 });
  }
  return {
    path: file,
    remove: async () => {
      await unlink(path.join(directory, "record.json")).catch(() => {});
      for (const name of ["decide", "decide-stdio", "decide-routes"]) {
        await unlink(path.join(directory, name));
      }
      await rmdir(directory);
    },
  };
}

export function decideSettings(
  command: string,
  route: string,
): AutoModeSettings {
  return {
    ...DEFAULT_SETTINGS,
    mode: "auto",
    decide: { command, route },
  };
}

export function decideRecordPath(command: string): string {
  return path.join(path.dirname(command), "record.json");
}

export function makeAgent(overrides: Partial<PluginHookAgent> = {}): PluginHookAgent {
  return {
    id: "agent-1",
    workspaceId: "workspace-1",
    parentAgentId: null,
    provider: "test-provider",
    cwd: "/work",
    title: "Test agent",
    background: false,
    metadata: {},
    ...overrides,
  };
}

export function makeRequest(
  overrides: Partial<AgentPermissionRequest> = {},
): AgentPermissionRequest {
  return {
    id: "request-1",
    provider: "test-provider",
    name: "bash",
    kind: "tool",
    input: { command: "git status", cwd: "/work" },
    ...overrides,
  };
}

export function makeSettings(
  overrides: Partial<AutoModeSettings> = {},
): AutoModeSettings {
  return {
    ...DEFAULT_SETTINGS,
    mode: "auto",
    appendAuditTimeline: false,
    ...overrides,
  };
}

export function classifierResult(
  overrides: Partial<ClassifierResult> = {},
): ClassifierResult {
  return {
    decision: "allow",
    confidence: 0.99,
    margin: null,
    probabilities: null,
    justification: "Allowed by the test classifier.",
    model: "test-model",
    ...overrides,
  };
}

interface MakeContextOptions {
  initialMetadata?: Record<string, unknown>;
}

export function makeContext(options: MakeContextOptions = {}): {
  context: PluginHookContext;
  responses: Array<{ requestId: string; response: AgentPermissionResponse }>;
  timeline: PluginTimelineItem[];
  refetchCount: () => number;
  setTranscriptEntries: (entries: Array<{ item: unknown }>) => void;
  metadataWrites: Array<Record<string, unknown>>;
  getCurrentMetadata: () => Record<string, unknown>;
} {
  const responses: Array<{ requestId: string; response: AgentPermissionResponse }> = [];
  const timeline: PluginTimelineItem[] = [];
  const metadataWrites: Array<Record<string, unknown>> = [];
  let currentMetadata: Record<string, unknown> = { ...(options.initialMetadata ?? {}) };
  let refetches = 0;
  let transcriptEntries: Array<{ item: unknown }> = [];
  const applyMetadata = (patch: Record<string, unknown>) => {
    for (const [key, value] of Object.entries(patch)) {
      if (value === null) delete currentMetadata[key];
      else currentMetadata[key] = value;
    }
  };
  const paseo = {
    agents: {
      ref: (_agentId: string) => ({
        setMetadata: async (patch: Record<string, unknown>) => {
          metadataWrites.push(patch);
          applyMetadata(patch);
        },
        respondToPermission: async (options: {
          requestId: string;
          response: AgentPermissionResponse;
        }) => {
          responses.push(options);
        },
        timeline: {
          append: async (item: PluginTimelineItem) => {
            timeline.push(item);
            return { seq: timeline.length, epoch: "test-epoch" };
          },
          refetch: async () => {
            refetches += 1;
            return { entries: transcriptEntries };
          },
        },
      }),
    },
  } as unknown as PaseoApi;
  return {
    context: { paseo, signal: new AbortController().signal },
    responses,
    timeline,
    refetchCount: () => refetches,
    setTranscriptEntries: entries => {
      transcriptEntries = entries;
    },
    metadataWrites,
    getCurrentMetadata: () => currentMetadata,
  };
}

export function deferred<T>(): {
  promise: Promise<T>;
  resolve: (value: T) => void;
  reject: (error: unknown) => void;
} {
  let resolve!: (value: T) => void;
  let reject!: (error: unknown) => void;
  const promise = new Promise<T>((resolvePromise, rejectPromise) => {
    resolve = resolvePromise;
    reject = rejectPromise;
  });
  return { promise, resolve, reject };
}
