import {
  CONTEXT_METADATA_KEY,
  MODE_METADATA_KEY,
  modeSchema,
  type AutoModeMode,
} from "../shared/settings";

export {
  CONTEXT_METADATA_KEY,
  MODE_METADATA_KEY,
};

export type EffectiveModeReason = "agent-override" | "background-default" | "host-default";

export interface EffectiveMode {
  mode: AutoModeMode;
  reason: EffectiveModeReason;
}

export function parseModeOverride(value: unknown): AutoModeMode | null {
  if (typeof value !== "string") return null;
  const parsed = modeSchema.safeParse(value);
  return parsed.success ? parsed.data : null;
}

export function parseContextOverride(value: unknown): string | null {
  return typeof value === "string" && value.length > 0 ? value : null;
}

/**
 * A background agent stays off unless its own metadata overrides the mode; a foreground agent
 * follows the host mode when no override is set.
 */
export function effectiveMode(
  hostMode: AutoModeMode,
  agent: { background: boolean; metadata: Record<string, unknown> },
): EffectiveMode {
  const override = parseModeOverride(agent.metadata[MODE_METADATA_KEY]);
  if (override !== null) {
    return { mode: override, reason: "agent-override" };
  }
  if (agent.background) {
    return { mode: "off", reason: "background-default" };
  }
  return { mode: hostMode, reason: "host-default" };
}
