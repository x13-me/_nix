import {
  autoModeSettingsSchema,
  type AutoModeMode,
  type AutoModeSettings,
  type DecideConfig,
} from "../shared/settings";
import { describeZodIssues } from "./text";

export type AutoModeBridge = AutoModeSettings["bridge"];

export type NumberFieldKey =
  | "transcriptEntries"
  | "maxContextChars"
  | "allowThreshold"
  | "denyThreshold"
  | "challengeThreshold"
  | "minMargin"
  | "timeoutMs"
  | "maxChallenges"
  | "preapprovalTtlSeconds"
  | "challengeTtlSeconds";

export interface NumberFieldSpec {
  readonly key: NumberFieldKey;
  readonly label: string;
  readonly min: number;
  readonly max: number;
  readonly integer: boolean;
}

export const NUMBER_FIELDS: readonly NumberFieldSpec[] = [
  { key: "transcriptEntries", label: "Transcript entries", min: 1, max: 100, integer: true },
  { key: "maxContextChars", label: "Context budget", min: 1000, max: 100000, integer: true },
  { key: "allowThreshold", label: "Allow threshold", min: 0.5, max: 1, integer: false },
  { key: "denyThreshold", label: "Deny threshold", min: 0.5, max: 1, integer: false },
  { key: "challengeThreshold", label: "Challenge threshold", min: 0.5, max: 1, integer: false },
  { key: "minMargin", label: "Minimum margin", min: 0, max: 1, integer: false },
  { key: "timeoutMs", label: "Provider timeout", min: 1000, max: 25000, integer: true },
  { key: "maxChallenges", label: "Max automated attempts", min: 0, max: 5, integer: true },
  { key: "preapprovalTtlSeconds", label: "Preapproval TTL", min: 30, max: 3600, integer: true },
  { key: "challengeTtlSeconds", label: "Challenge TTL", min: 60, max: 3600, integer: true },
];

export interface SettingsDraft {
  mode: AutoModeMode;
  bridge: AutoModeBridge;
  decide: DecideConfig;
  context: string;
  includeAgent: boolean;
  includeTranscript: boolean;
  transcriptEntries: string;
  maxContextChars: string;
  allowThreshold: string;
  denyThreshold: string;
  challengeThreshold: string;
  minMargin: string;
  timeoutMs: string;
  maxChallenges: string;
  preapprovalTtlSeconds: string;
  challengeTtlSeconds: string;
  hardDenyPatterns: string;
  askPatterns: string;
  allowPatterns: string;
  denyInterrupt: boolean;
  appendAuditTimeline: boolean;
}

export function draftFromSettings(values: AutoModeSettings): SettingsDraft {
  return {
    mode: values.mode,
    bridge: values.bridge,
    decide: { ...values.decide },
    context: values.context,
    includeAgent: values.includeAgent,
    includeTranscript: values.includeTranscript,
    transcriptEntries: String(values.transcriptEntries),
    maxContextChars: String(values.maxContextChars),
    allowThreshold: String(values.allowThreshold),
    denyThreshold: String(values.denyThreshold),
    challengeThreshold: String(values.challengeThreshold),
    minMargin: String(values.minMargin),
    timeoutMs: String(values.timeoutMs),
    maxChallenges: String(values.maxChallenges),
    preapprovalTtlSeconds: String(values.preapprovalTtlSeconds),
    challengeTtlSeconds: String(values.challengeTtlSeconds),
    hardDenyPatterns: values.hardDenyPatterns,
    askPatterns: values.askPatterns,
    allowPatterns: values.allowPatterns,
    denyInterrupt: values.denyInterrupt,
    appendAuditTimeline: values.appendAuditTimeline,
  };
}

function parseNumberField(
  text: string,
  field: NumberFieldSpec,
): { ok: true; value: number } | { ok: false; error: string } {
  const trimmed = text.trim();
  const value = Number(trimmed);
  if (trimmed.length === 0 || !Number.isFinite(value)) {
    return { ok: false, error: `${field.label}: enter a number.` };
  }
  if (value < field.min || value > field.max) {
    return { ok: false, error: `${field.label}: enter a number between ${field.min} and ${field.max}.` };
  }
  if (field.integer && !Number.isInteger(value)) {
    return { ok: false, error: `${field.label}: enter a whole number.` };
  }
  return { ok: true, value };
}

function isCompleteNumberRecord(
  record: Partial<Record<NumberFieldKey, number>>,
): record is Record<NumberFieldKey, number> {
  return NUMBER_FIELDS.every((field) => typeof record[field.key] === "number");
}

export type DraftParseResult =
  | { ok: true; values: AutoModeSettings }
  | { ok: false; errors: Record<string, string> };

/**
 * Turns the editable draft into one complete settings document, or reports every field problem.
 * The schema check stays as the last gate so the saved document can never drift from the contract.
 */
export function parseSettingsDraft(draft: SettingsDraft): DraftParseResult {
  const errors: Record<string, string> = {};
  const numbers: Partial<Record<NumberFieldKey, number>> = {};
  for (const field of NUMBER_FIELDS) {
    const parsed = parseNumberField(draft[field.key], field);
    if (parsed.ok) {
      numbers[field.key] = parsed.value;
    } else {
      errors[field.key] = parsed.error;
    }
  }
  if (Object.keys(errors).length > 0) {
    return { ok: false, errors };
  }
  if (!isCompleteNumberRecord(numbers)) {
    return { ok: false, errors: { document: "The number fields could not be read; check each one." } };
  }
  const candidate: AutoModeSettings = {
    mode: draft.mode,
    bridge: draft.bridge,
    decide: draft.decide,
    context: draft.context,
    includeAgent: draft.includeAgent,
    includeTranscript: draft.includeTranscript,
    transcriptEntries: numbers.transcriptEntries,
    maxContextChars: numbers.maxContextChars,
    allowThreshold: numbers.allowThreshold,
    denyThreshold: numbers.denyThreshold,
    challengeThreshold: numbers.challengeThreshold,
    minMargin: numbers.minMargin,
    timeoutMs: numbers.timeoutMs,
    maxChallenges: numbers.maxChallenges,
    preapprovalTtlSeconds: numbers.preapprovalTtlSeconds,
    challengeTtlSeconds: numbers.challengeTtlSeconds,
    hardDenyPatterns: draft.hardDenyPatterns,
    askPatterns: draft.askPatterns,
    allowPatterns: draft.allowPatterns,
    denyInterrupt: draft.denyInterrupt,
    appendAuditTimeline: draft.appendAuditTimeline,
  };
  const checked = autoModeSettingsSchema.safeParse(candidate);
  if (!checked.success) {
    return {
      ok: false,
      errors: { document: `The document failed its schema check: ${describeZodIssues(checked.error)}` },
    };
  }
  return { ok: true, values: checked.data };
}
