import { spawn, type ChildProcess } from "node:child_process";
import path from "node:path";
import { z } from "zod";
import { decisionSchema } from "../shared/contracts";
import { isAbsolutePath, type AutoModeSettings, type DecideConfig } from "../shared/settings";
import { redactText, truncate } from "./policy";

export type Decision = z.output<typeof decisionSchema>;

export interface ClassifierRequest {
  state: unknown;
  instructions: string;
  timeoutMs: number;
  signal?: AbortSignal;
}

export interface ClassifierResult {
  decision: Decision;
  confidence: number;
  margin: number | null;
  probabilities: Record<string, number> | null;
  justification: string;
  model: string;
  route?: string;
  upstream?: string;
  refusal?: boolean;
}

function errorText(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

function marginOf(
  probabilities: Record<string, number> | null,
  decision: Decision,
): number | null {
  if (!probabilities || typeof probabilities[decision] !== "number") return null;
  const others = Object.entries(probabilities)
    .filter(([key]) => key !== decision)
    .map(([, value]) => value);
  return others.length ? probabilities[decision] - Math.max(...others) : null;
}

function decideJustification(
  decision: Decision,
  confidence: number,
  margin: number | null,
): string {
  const marginText = margin === null ? "" : ` Margin over the next option: ${margin.toFixed(3)}.`;
  return `Decide selected ${decision}. Decision probability ${confidence.toFixed(3)}.${marginText}`;
}

export const STDIO_STDOUT_LIMIT_BYTES = 2 * 1024 * 1024;
export const STDIO_STDERR_LIMIT_BYTES = 64 * 1024;

const stdioEnvelopeSchema = z.object({
  route: z.string().min(1),
  upstream: z.string().min(1),
  model: z.string(),
  decision: decisionSchema,
  confidence: z.number().finite().min(0).max(1),
  margin: z.number().finite().min(-1).max(1).nullable(),
  probabilities: z.record(z.string(), z.number().finite().min(0).max(1)).nullable(),
  justification: z.string(),
  refusal: z.boolean(),
});

type StdioEnvelope = z.output<typeof stdioEnvelopeSchema>;

function classifierResultFromStdioEnvelope(envelope: StdioEnvelope): ClassifierResult {
  const { decision, confidence, margin, probabilities, refusal } = envelope;
  if (refusal) {
    if (decision !== "ask" || confidence !== 0 || margin !== null || probabilities !== null) {
      throw new Error("Decide returned an inconsistent refusal result.");
    }
  } else if (probabilities === null) {
    if (margin !== null) {
      throw new Error("Decide returned a margin without probabilities.");
    }
  } else {
    if (probabilities[decision] !== confidence) {
      throw new Error("Decide confidence does not match the selected raw probability.");
    }
    const expectedMargin = marginOf(probabilities, decision);
    const marginMatches = expectedMargin === null
      ? margin === null
      : margin !== null && Math.abs(margin - expectedMargin) <= 1e-9;
    if (!marginMatches) {
      throw new Error("Decide returned an inconsistent margin.");
    }
  }

  const justification = refusal
    ? "Decision provider refused the question; leaving the request pending."
    : envelope.justification.trim()
      ? envelope.justification
      : decideJustification(decision, confidence, margin);
  return {
    decision,
    confidence,
    margin,
    probabilities,
    justification: truncate(redactText(justification), 2000),
    model: envelope.model,
    route: envelope.route,
    upstream: envelope.upstream,
    ...(refusal ? { refusal: true } : {}),
  };
}

interface StdioExchange {
  stdout: string;
  stderr: string;
}

const inFlightStdioChildren = new Set<ChildProcess>();

let stdioShutdown = new AbortController();

export function inFlightStdioChildrenSnapshot(): readonly ChildProcess[] {
  return [...inFlightStdioChildren];
}

function forceKill(child: ChildProcess): boolean {
  try {
    return child.kill("SIGKILL");
  } catch {
    return false;
  }
}

function closeChildEnds(child: ChildProcess): void {
  child.stdin?.destroy();
  child.stdout?.destroy();
  child.stderr?.destroy();
}

export function terminateStdioChildren(): void {
  stdioShutdown.abort();
  for (const child of inFlightStdioChildren) {
    if (child.exitCode === null && child.signalCode === null) forceKill(child);
    closeChildEnds(child);
  }
}

export function resetStdioTeardownForTests(): void {
  stdioShutdown = new AbortController();
}

function stderrDetail(stderr: string): string {
  const text = truncate(redactText(stderr.trim()), 500);
  return text.length > 0 ? ` Stderr: ${text}` : "";
}

function runDecide(
  command: string,
  args: string[],
  payload: string,
  timeoutMs: number,
  signal: AbortSignal | undefined,
): Promise<StdioExchange> {
  if (stdioShutdown.signal.aborted) {
    throw new Error("Decide is shutting down; no new decide child was started.");
  }
  return new Promise<StdioExchange>((resolve, reject) => {
    let child: ChildProcess;
    try {
      child = spawn(command, args, { shell: false, env: {}, stdio: ["pipe", "pipe", "pipe"] });
    } catch (error) {
      reject(new Error(`Decide could not start: ${errorText(error)}`));
      return;
    }
    inFlightStdioChildren.add(child);

    const { stdin, stdout, stderr } = child;
    if (stdin === null || stdout === null || stderr === null) {
      inFlightStdioChildren.delete(child);
      forceKill(child);
      closeChildEnds(child);
      reject(new Error("Decide did not provide piped streams."));
      return;
    }

    let settled = false;
    let timedOut = false;
    let aborted = false;
    let stdoutOverflow = false;
    let stdoutBytes = 0;
    const stdoutChunks: Buffer[] = [];
    let stderrBytes = 0;
    const stderrChunks: Buffer[] = [];

    const settle = () => {
      if (settled) return true;
      settled = true;
      clearTimeout(timeoutTimer);
      signal?.removeEventListener("abort", onAbort);
      return false;
    };
    const succeed = (exchange: StdioExchange) => {
      if (settle()) return;
      resolve(exchange);
    };
    const fail = (error: Error) => {
      if (settle()) return;
      closeChildEnds(child);
      reject(error);
    };
    const killChild = () => {
      forceKill(child);
      closeChildEnds(child);
    };

    const timeoutTimer = setTimeout(() => {
      timedOut = true;
      killChild();
    }, timeoutMs);

    const onAbort = () => {
      aborted = true;
      killChild();
    };
    signal?.addEventListener("abort", onAbort, { once: true });

    child.on("error", error => {
      inFlightStdioChildren.delete(child);
      fail(new Error(`Decide could not start: ${errorText(error)}`));
    });
    child.once("close", () => {
      inFlightStdioChildren.delete(child);
      const stderrText = Buffer.concat(stderrChunks).toString("utf8");
      if (timedOut) {
        fail(new Error(`Decide timed out after ${timeoutMs} ms.`));
        return;
      }
      if (aborted) {
        fail(new Error("Decide was aborted."));
        return;
      }
      if (stdoutOverflow) {
        fail(new Error(`Decide stdout exceeded ${STDIO_STDOUT_LIMIT_BYTES} bytes.`));
        return;
      }
      if (child.exitCode !== 0) {
        const how = child.exitCode !== null
          ? `exited with code ${child.exitCode}`
          : `was terminated by signal ${child.signalCode ?? "unknown"}`;
        fail(new Error(`Decide ${how}.${stderrDetail(stderrText)}`));
        return;
      }
      succeed({
        stdout: Buffer.concat(stdoutChunks).toString("utf8"),
        stderr: stderrText,
      });
    });

    stdin.on("error", () => {});
    stdout.on("error", () => {});
    stderr.on("error", () => {});
    stdout.on("data", (chunk: Buffer) => {
      stdoutBytes += chunk.length;
      if (stdoutBytes > STDIO_STDOUT_LIMIT_BYTES) {
        stdoutOverflow = true;
        killChild();
        return;
      }
      stdoutChunks.push(chunk);
    });
    stderr.on("data", (chunk: Buffer) => {
      if (stderrBytes >= STDIO_STDERR_LIMIT_BYTES) return;
      const remaining = STDIO_STDERR_LIMIT_BYTES - stderrBytes;
      const accepted = chunk.length > remaining ? chunk.subarray(0, remaining) : chunk;
      stderrBytes += accepted.length;
      stderrChunks.push(accepted);
    });

    stdin.write(payload, "utf8");
    stdin.end();
  });
}

function appletCommand(command: string, applet: "decide-stdio" | "decide-routes"): string {
  const trimmed = command.trim();
  if (!isAbsolutePath(trimmed)) {
    throw new Error("Decide command must be an absolute path.");
  }
  return path.join(path.dirname(trimmed), applet);
}

async function classifyStdio(
  config: DecideConfig,
  input: ClassifierRequest,
): Promise<ClassifierResult> {
  if (input.signal?.aborted) throw new Error("Decide input was already aborted.");
  const binary = appletCommand(config.command, "decide-stdio");
  const args = ["--route", config.route];
  const payload = JSON.stringify({
    state: input.state,
    instructions: input.instructions,
    timeoutMs: input.timeoutMs,
  });
  const exchange = await runDecide(binary, args, payload, input.timeoutMs, input.signal);
  let raw: unknown;
  try {
    raw = JSON.parse(exchange.stdout);
  } catch {
    throw new Error(`Decide returned invalid JSON.${stderrDetail(exchange.stderr)}`);
  }
  const envelope = stdioEnvelopeSchema.safeParse(raw);
  if (!envelope.success) {
    throw new Error(`Decide returned an invalid envelope.${stderrDetail(exchange.stderr)}`);
  }
  if (envelope.data.route !== config.route) {
    throw new Error(
      `Decide answered on route "${envelope.data.route}" instead of the configured "${config.route}".`,
    );
  }
  return classifierResultFromStdioEnvelope(envelope.data);
}

export async function classifyWithDecide(
  settings: AutoModeSettings,
  input: ClassifierRequest,
): Promise<ClassifierResult> {
  return classifyStdio(settings.decide, input);
}

export const decideRouteSchema = z.object({
  name: z.string().min(1),
  upstream: z.string().min(1),
  model: z.string(),
});

export const decideRouteListingSchema = z.object({
  defaultRoute: z.string().min(1),
  routes: z.array(decideRouteSchema).min(1),
});

export type DecideRouteListing = z.output<typeof decideRouteListingSchema>;

const DECIDE_ROUTES_TIMEOUT_MS = 5000;

export async function listDecideRoutes(
  settings: AutoModeSettings,
  signal?: AbortSignal,
): Promise<DecideRouteListing> {
  const binary = appletCommand(settings.decide.command, "decide-routes");
  const exchange = await runDecide(
    binary,
    ["--json"],
    "",
    DECIDE_ROUTES_TIMEOUT_MS,
    signal,
  );
  let raw: unknown;
  try {
    raw = JSON.parse(exchange.stdout);
  } catch {
    throw new Error(`Decide returned invalid route JSON.${stderrDetail(exchange.stderr)}`);
  }
  const parsed = decideRouteListingSchema.safeParse(raw);
  if (!parsed.success) {
    throw new Error(`Decide returned an invalid route listing.${stderrDetail(exchange.stderr)}`);
  }
  return parsed.data;
}
