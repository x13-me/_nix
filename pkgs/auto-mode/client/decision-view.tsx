import type { PluginTheme } from "@getpaseo/plugin";
import type { PluginClientContext, PluginTimelineItemProps } from "@getpaseo/plugin/client";
import { useState } from "react";
import { Pressable, Text, View } from "react-native";
import type { z } from "zod";
import { auditEntrySchema, outcomeSchema } from "../shared/contracts";
import {
  DECISION_HEADER_META_STYLE,
  DECISION_HEADER_STYLE,
  decisionExpansionHint,
  decisionIsExpanded,
  isCollapsibleDecision,
} from "./decision-card";
import { formatTimestamp, modeLabel, providerLabel } from "./text";

export type AuditEntry = z.output<typeof auditEntrySchema>;
export type AuditOutcome = z.output<typeof outcomeSchema>;

interface OutcomePresentation {
  label: string;
  tone: "success" | "danger" | "warning" | "accent" | "muted";
}

const OUTCOMES: Record<AuditOutcome, OutcomePresentation> = {
  allowed: { label: "Allowed", tone: "success" },
  denied: { label: "Denied", tone: "danger" },
  challenged: { label: "Challenged", tone: "warning" },
  pending: { label: "Left pending", tone: "muted" },
  observed: { label: "Observed", tone: "accent" },
  error: { label: "Provider error", tone: "danger" },
};

export function outcomeColor(theme: PluginTheme, outcome: AuditOutcome): string {
  switch (OUTCOMES[outcome].tone) {
    case "success":
      return theme.colors.statusSuccess;
    case "danger":
      return theme.colors.statusDanger;
    case "warning":
      return theme.colors.statusWarning;
    case "accent":
      return theme.colors.accent;
    case "muted":
      return theme.colors.foregroundMuted;
  }
}

export function OutcomeBadge({ theme, outcome }: { theme: PluginTheme; outcome: AuditOutcome }) {
  const color = outcomeColor(theme, outcome);
  const fontSize = theme.fontSize?.sm ?? 12;
  return (
    <View
      style={{
        borderColor: color,
        borderRadius: 999,
        borderWidth: 1,
        paddingHorizontal: 8,
        paddingVertical: 2,
      }}
    >
      <Text style={{ color, fontSize, fontWeight: "600" }}>{OUTCOMES[outcome].label}</Text>
    </View>
  );
}

/** One compact decision line for lists, such as the settings screen and the pill popover. */
export function DecisionRow({ theme, entry }: { theme: PluginTheme; entry: AuditEntry }) {
  const fontSize = theme.fontSize?.sm ?? 12;
  return (
    <View style={{ alignItems: "flex-start", flexDirection: "row", gap: 8 }}>
      <Text style={{ color: outcomeColor(theme, entry.outcome), fontSize, fontWeight: "600" }}>
        {OUTCOMES[entry.outcome].label}
      </Text>
      <View style={{ flex: 1, minHeight: 0 }}>
        <Text numberOfLines={2} style={{ color: theme.colors.foreground, fontSize }}>
          {entry.summary}
        </Text>
        <Text style={{ color: theme.colors.foregroundMuted, fontSize }}>
          {formatTimestamp(entry.timestamp)} · {entry.source}
        </Text>
      </View>
    </View>
  );
}

/** The agent timeline row for a recorded Auto Mode decision. */
export function AutoModeDecisionTimelineItem({ theme, item, timestamp }: PluginTimelineItemProps<AuditEntry>) {
  const entry = item.data;
  const base = theme.fontSize?.base ?? 14;
  const small = theme.fontSize?.sm ?? 12;
  const [observedExpanded, setObservedExpanded] = useState(false);
  const collapsible = isCollapsibleDecision(entry.outcome);
  const expanded = decisionIsExpanded(entry.outcome, observedExpanded);

  const details: string[] = [`Source: ${entry.source}`];
  if (entry.provider !== null) {
    const model = entry.model !== null && entry.model.length > 0 ? ` · Model: ${entry.model}` : "";
    details.push(`Provider: ${providerLabel(entry.provider)}${model}`);
  }
  const transport: string[] = [];
  if (entry.route !== null) transport.push(`Route: ${entry.route}`);
  if (entry.upstream !== null) transport.push(`Upstream: ${entry.upstream}`);
  if (transport.length > 0) {
    details.push(transport.join(" · "));
  }
  const scores: string[] = [];
  if (entry.confidence !== null) {
    scores.push(`Confidence: ${entry.confidence.toFixed(2)}`);
  }
  if (entry.margin !== null) {
    scores.push(`Margin: ${entry.margin.toFixed(2)}`);
  }
  if (scores.length > 0) {
    details.push(scores.join(" · "));
  }
  const ids: string[] = [];
  if (entry.challengeId !== null) {
    ids.push(`Challenge: ${entry.challengeId}`);
  }
  if (entry.preapprovalId !== null) {
    ids.push(`Preapproval: ${entry.preapprovalId}`);
  }
  if (ids.length > 0) {
    details.push(ids.join(" · "));
  }

  const cardStyle = {
    backgroundColor: theme.colors.surface1,
    borderColor: theme.colors.border,
    borderRadius: 8,
    borderWidth: 1,
    gap: 6,
    padding: 12,
  };
  const content = (
    <>
      <View style={DECISION_HEADER_STYLE}>
        <OutcomeBadge theme={theme} outcome={entry.outcome} />
        <View style={DECISION_HEADER_META_STYLE}>
          <Text style={{ color: theme.colors.foregroundMuted, fontSize: small, textAlign: "right" }}>
            Mode: {modeLabel(entry.mode)}
          </Text>
          <Text style={{ color: theme.colors.foregroundMuted, fontSize: small, textAlign: "right" }}>
            {formatTimestamp(timestamp)}
          </Text>
        </View>
      </View>
      <Text
        numberOfLines={collapsible && !expanded ? 1 : undefined}
        style={{ color: theme.colors.foreground, fontSize: base }}
      >
        {entry.summary}
      </Text>
      {expanded && entry.justification.length > 0 && (
        <Text style={{ color: theme.colors.foregroundMuted, fontSize: small }}>{entry.justification}</Text>
      )}
      {expanded && details.length > 0 && (
        <View style={{ gap: 2 }}>
          {details.map((line, index) => (
            <Text key={`${index}-${line}`} style={{ color: theme.colors.foregroundMuted, fontSize: small }}>
              {line}
            </Text>
          ))}
        </View>
      )}
      {collapsible && (
        <Text style={{ color: theme.colors.accent, fontSize: small }}>
          {decisionExpansionHint(expanded)}
        </Text>
      )}
    </>
  );

  if (!collapsible) {
    return <View style={cardStyle}>{content}</View>;
  }
  return (
    <Pressable
      accessibilityRole="button"
      accessibilityLabel={`${expanded ? "Collapse" : "Expand"} observed Auto Mode decision`}
      accessibilityState={{ expanded }}
      onPress={() => setObservedExpanded(value => !value)}
      style={cardStyle}
    >
      {content}
    </Pressable>
  );
}

export function registerDecisionTimelineRenderer(client: PluginClientContext) {
  return client.addTimelineRenderer({
    kind: "auto-mode-decision",
    version: 1,
    schema: auditEntrySchema,
    Component: AutoModeDecisionTimelineItem,
  });
}
