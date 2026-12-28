export const DECISION_HEADER_STYLE = {
  alignItems: "center",
  flexDirection: "row",
  flexWrap: "wrap",
  gap: 8,
} as const;

export const DECISION_HEADER_META_STYLE = {
  flexBasis: 180,
  flexGrow: 1,
  flexShrink: 1,
  gap: 2,
  minWidth: 0,
} as const;

export function isCollapsibleDecision(outcome: string): boolean {
  return outcome === "observed";
}

export function decisionIsExpanded(outcome: string, observedExpanded: boolean): boolean {
  return !isCollapsibleDecision(outcome) || observedExpanded;
}

export function decisionExpansionHint(expanded: boolean): string {
  return expanded ? "Tap to collapse" : "Tap to expand";
}
