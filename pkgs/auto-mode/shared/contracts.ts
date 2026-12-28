import { defineRpc } from "@getpaseo/plugin";
import { z } from "zod";
import { modeSchema, providerSchema } from "./settings";

export const decisionSchema = z.enum(["allow", "challenge", "deny", "ask"]);
export const outcomeSchema = z.enum(["allowed", "denied", "challenged", "pending", "observed", "error"]);

export const auditEntrySchema = z.object({
  id: z.string(),
  timestamp: z.string(),
  agentId: z.string(),
  agentTitle: z.string().nullable(),
  requestId: z.string().nullable(),
  mode: modeSchema,
  outcome: outcomeSchema,
  source: z.string(),
  summary: z.string(),
  justification: z.string(),
  provider: providerSchema.nullable(),
  model: z.string().nullable(),
  route: z.string().nullable().default(null),
  upstream: z.string().nullable().default(null),
  confidence: z.number().nullable(),
  margin: z.number().nullable(),
  probabilities: z.record(z.string(), z.number()).nullable(),
  challengeId: z.string().nullable(),
  preapprovalId: z.string().nullable(),
});

export const preapprovalResultSchema = z.object({
  outcome: outcomeSchema,
  message: z.string(),
  justification: z.string(),
  preapprovalId: z.string().nullable(),
  challengeId: z.string().nullable(),
  expiresAt: z.string().nullable(),
});

export const listDecisionsRpc = defineRpc({
  name: "auto-mode.list-decisions",
  input: z.object({ limit: z.number().int().min(1).max(200).default(20) }),
  output: z.object({ entries: z.array(auditEntrySchema) }),
});

export const testProviderRpc = defineRpc({
  name: "auto-mode.test-provider",
  input: z.object({}),
  output: z.object({
    ok: z.boolean(),
    message: z.string(),
    provider: providerSchema,
    model: z.string(),
    route: z.string().nullable().default(null),
    upstream: z.string().nullable().default(null),
    latencyMs: z.number(),
    decision: decisionSchema.nullable(),
    confidence: z.number().nullable(),
    justification: z.string(),
  }),
});

export const statusRpc = defineRpc({
  name: "auto-mode.status",
  input: z.object({}),
  output: z.object({
    mcpRunning: z.boolean(),
    mcpPort: z.number().nullable(),
    preapprovals: z.number(),
    challenges: z.number(),
    humanDenials: z.number(),
    audits: z.number(),
  }),
});

export const clearPreapprovalsRpc = defineRpc({
  name: "auto-mode.clear-preapprovals",
  input: z.object({ agentId: z.string().optional() }),
  output: z.object({ cleared: z.number() }),
});
