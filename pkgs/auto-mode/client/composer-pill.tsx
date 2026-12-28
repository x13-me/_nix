import type { PluginTheme } from "@getpaseo/plugin";
import type {
  PluginClientContext,
  PluginComposerPillItemProps,
  PluginComposerPillPopoverProps,
} from "@getpaseo/plugin/client";
import { useAgent, useComposers, usePaseo, useRpc } from "@getpaseo/plugin/client";
import { ComposerPill, ScrollView } from "@getpaseo/plugin/client/ui";
import { useQuery } from "@tanstack/react-query";
import { useMemo, useRef, useState } from "react";
import { Pressable, Text, View } from "react-native";
import { listDecisionsRpc } from "../shared/contracts";
import type { AutoModeMode } from "../shared/settings";
import { DecisionRow } from "./decision-view";
import {
  CONTEXT_METADATA_KEY,
  MODE_METADATA_KEY,
  effectiveMode,
  parseContextOverride,
  parseModeOverride,
} from "./effective-mode";
import { POPOVER_ROOT_STYLE, shouldShowPopoverTitle } from "./popover-layout";
import { decisionsQueryKey, RECENT_DECISION_LIMIT } from "./query-keys";
import { errorMessage, modeLabel } from "./text";
import { useAutoModeSettings, type AutoModeSettingsState } from "./use-auto-mode-settings";

interface AgentModeState {
  background: boolean;
  metadata: Record<string, unknown>;
}

type MetadataPatch = Record<string, string | null>;

const MODE_ROWS: readonly { value: AutoModeMode; description: string }[] = [
  { value: "off", description: "No automatic answers" },
  { value: "observe", description: "Record audits without answering" },
  { value: "rules", description: "Deterministic patterns only" },
  { value: "auto", description: "Provider classification" },
];

function useAgentModeState(agentId: string): AgentModeState | null {
  return useAgent(agentId, (snapshot) => ({
    background: snapshot.background,
    metadata: snapshot.metadata,
  }));
}

function pillLabel(settings: AutoModeSettingsState, agent: AgentModeState | null): string {
  if (settings.status !== "ready" && settings.status !== "invalid") {
    return "Auto Mode";
  }
  if (settings.status === "invalid") {
    return "Auto Mode: Invalid settings";
  }
  if (agent === null) {
    return `Auto Mode: ${modeLabel(settings.values.mode)}`;
  }
  const effective = effectiveMode(settings.values.mode, agent);
  if (effective.reason === "background-default") {
    return `Auto Mode: ${modeLabel(effective.mode)} (background)`;
  }
  return `Auto Mode: ${modeLabel(effective.mode)}`;
}

function pillTitle(settings: AutoModeSettingsState, agent: AgentModeState | null): string {
  if (settings.status === "loading") {
    return "Auto Mode";
  }
  if (settings.status === "error") {
    return "Auto Mode settings could not be read from the daemon";
  }
  if (settings.status === "invalid") {
    return "Auto Mode settings are invalid; open the popover for details";
  }
  const hostTitle = `Auto Mode: ${modeLabel(settings.values.mode)} (host mode)`;
  if (agent === null) {
    return hostTitle;
  }
  const effective = effectiveMode(settings.values.mode, agent);
  switch (effective.reason) {
    case "agent-override":
      return `Auto Mode: ${modeLabel(effective.mode)} (per-agent override)`;
    case "background-default":
      return "Auto Mode: Off (background agents stay off unless she sets a per-agent override)";
    case "host-default":
      return hostTitle;
  }
}

function popoverStatusLine(settings: AutoModeSettingsState, agent: AgentModeState | null): string {
  if (settings.status === "loading") {
    return "Reading Auto Mode settings from the daemon.";
  }
  if (settings.status === "error") {
    return `Auto Mode settings could not be read: ${settings.error}`;
  }
  if (agent === null) {
    return `Host mode: ${modeLabel(settings.values.mode)}. Agent details are unavailable.`;
  }
  const effective = effectiveMode(settings.values.mode, agent);
  switch (effective.reason) {
    case "agent-override":
      return `Effective mode: ${modeLabel(effective.mode)}, set by this agent's per-agent override.`;
    case "background-default":
      return `Effective mode: ${modeLabel(effective.mode)}. Background agents stay off unless she sets a per-agent override.`;
    case "host-default":
      return `Effective mode: ${modeLabel(effective.mode)}, following the host mode from Settings > Plugins > Auto Mode.`;
  }
}

function ModeOptionRow({
  theme,
  label,
  description,
  active,
  disabled,
  onPress,
}: {
  theme: PluginTheme;
  label: string;
  description: string;
  active: boolean;
  disabled: boolean;
  onPress(): void;
}) {
  const base = theme.fontSize?.base ?? 14;
  const small = theme.fontSize?.sm ?? 12;
  return (
    <Pressable
      accessibilityRole="button"
      accessibilityLabel={label}
      accessibilityState={{ selected: active, disabled }}
      disabled={disabled}
      onPress={onPress}
      style={{
        alignItems: "center" as const,
        backgroundColor: active ? theme.colors.surface2 : theme.colors.surface1,
        borderColor: active ? theme.colors.accent : theme.colors.border,
        borderRadius: 8,
        borderWidth: 1,
        flexDirection: "row" as const,
        gap: 8,
        opacity: disabled ? 0.6 : 1,
        paddingHorizontal: 10,
        paddingVertical: 8,
      }}
    >
      <Text style={{ color: active ? theme.colors.accent : theme.colors.foreground, fontSize: base, fontWeight: "600" }}>
        {label}
      </Text>
      <Text
        style={{
          color: theme.colors.foregroundMuted,
          flex: 1,
          fontSize: small,
          textAlign: "right",
        }}
      >
        {description}
      </Text>
    </Pressable>
  );
}

function AutoModePopover({ theme, host, layout, agentId, close }: PluginComposerPillPopoverProps) {
  const settings = useAutoModeSettings(host.id);
  const paseo = usePaseo();
  const agent = useAgentModeState(agentId);
  const composers = useComposers({ agentId });
  const composer = composers.length > 0 ? composers[0] : null;
  const readDecisions = useRpc(listDecisionsRpc);
  const decisionsQuery = useQuery({
    queryKey: decisionsQueryKey(host.id),
    queryFn: () => readDecisions({ limit: RECENT_DECISION_LIMIT }),
    retry: false,
  });
  const [busy, setBusy] = useState(false);
  const writeBusy = useRef(false);
  const [writeError, setWriteError] = useState<string | null>(null);

  const metadata: Record<string, unknown> = agent?.metadata ?? {};
  const override = parseModeOverride(metadata[MODE_METADATA_KEY]);
  const hasOverrideKey = MODE_METADATA_KEY in metadata && metadata[MODE_METADATA_KEY] !== null;
  const contextOverride = parseContextOverride(metadata[CONTEXT_METADATA_KEY]);
  const recentEntries = useMemo(() => {
    const entries = decisionsQuery.data?.entries ?? [];
    return entries.filter((entry) => entry.agentId === agentId).slice(0, 5);
  }, [decisionsQuery.data, agentId]);

  const writeMetadata = async (patch: MetadataPatch): Promise<boolean> => {
    if (busy || writeBusy.current) {
      return false;
    }
    writeBusy.current = true;
    setBusy(true);
    setWriteError(null);
    try {
      if (composer !== null) {
        await composer.setMetadata(patch);
      } else {
        await paseo.agents.ref(agentId).setMetadata(patch);
      }
      return true;
    } catch (error) {
      setWriteError(errorMessage(error));
      return false;
    } finally {
      writeBusy.current = false;
      setBusy(false);
    }
  };

  const applyOverride = async (mode: AutoModeMode | null): Promise<void> => {
    await writeMetadata({ [MODE_METADATA_KEY]: mode });
  };

  const styles = useMemo(
    () => ({
      root: POPOVER_ROOT_STYLE,
      content: { gap: 10, padding: 12 },
      header: { gap: 2 },
      title: { color: theme.colors.foreground, fontSize: theme.fontSize?.lg ?? 16, fontWeight: "600" as const },
      note: { color: theme.colors.foregroundMuted, fontSize: theme.fontSize?.sm ?? 12 },
      sectionLabel: {
        color: theme.colors.foregroundMuted,
        fontSize: theme.fontSize?.sm ?? 12,
        fontWeight: "600" as const,
      },
      error: { color: theme.colors.statusDanger, fontSize: theme.fontSize?.sm ?? 12 },
      warning: { color: theme.colors.statusWarning, fontSize: theme.fontSize?.sm ?? 12 },
      controls: { gap: 6 },
      listSection: { gap: 6 },
      decisionList: {
        borderColor: theme.colors.border,
        borderRadius: 8,
        borderWidth: 1,
      },
      listContent: { gap: 10, padding: 10 },
      done: {
        alignItems: "center" as const,
        backgroundColor: theme.colors.surface2,
        borderRadius: 8,
        paddingVertical: 10,
      },
      doneText: { color: theme.colors.foreground, fontSize: theme.fontSize?.base ?? 14 },
    }),
    [theme],
  );

  return (
    <ScrollView
      style={styles.root}
      contentContainerStyle={styles.content}
    >
      <View style={styles.header}>
        {shouldShowPopoverTitle(layout.compact) && <Text style={styles.title}>Auto Mode</Text>}
        <Text style={styles.note}>{popoverStatusLine(settings, agent)}</Text>
      </View>
      {contextOverride !== null && <Text style={styles.note}>Per-agent context: {contextOverride}</Text>}
      {hasOverrideKey && override === null && (
        <Text style={styles.warning}>
          The per-agent override value is not a valid mode, so Auto Mode ignores it.
        </Text>
      )}
      {settings.status === "invalid" && <Text style={styles.warning}>{settings.problem}</Text>}
      {settings.status === "error" && <Text style={styles.error}>{settings.error}</Text>}
      <View style={styles.controls}>
        <Text style={styles.sectionLabel}>Per-agent mode override</Text>
        {MODE_ROWS.map((row) => (
          <ModeOptionRow
            key={row.value}
            theme={theme}
            label={modeLabel(row.value)}
            description={row.description}
            active={override === row.value}
            disabled={busy}
            onPress={() => void applyOverride(row.value)}
          />
        ))}
        {hasOverrideKey && (
          <ModeOptionRow
            theme={theme}
            label="Remove override"
            description="Follow the host mode again"
            active={false}
            disabled={busy}
            onPress={() => void applyOverride(null)}
          />
        )}
        {composer === null && (
          <Text style={styles.note}>
            The composer is unavailable, so changes use the agent metadata API directly.
          </Text>
        )}
        {writeError !== null && <Text style={styles.error}>{writeError}</Text>}
      </View>
      <View style={styles.listSection}>
        <Text style={styles.sectionLabel}>Recent decisions for this agent</Text>
        <View style={[styles.decisionList, styles.listContent]}>
          {recentEntries.length === 0 && (
            <Text style={styles.note}>No Auto Mode decisions recorded for this agent yet.</Text>
          )}
          {recentEntries.map((entry) => (
            <DecisionRow key={entry.id} theme={theme} entry={entry} />
          ))}
        </View>
      </View>
      <Pressable
        accessibilityRole="button"
        accessibilityLabel="Close Auto Mode"
        onPress={close}
        style={styles.done}
      >
        <Text style={styles.doneText}>Done</Text>
      </Pressable>
    </ScrollView>
  );
}

export function AutoModeComposerPill({ host, agentId, openPopover }: PluginComposerPillItemProps) {
  const settings = useAutoModeSettings(host.id);
  const agent = useAgentModeState(agentId);

  return (
    <ComposerPill
      icon="ShieldCheck"
      label={pillLabel(settings, agent)}
      title={pillTitle(settings, agent)}
      onPress={() => openPopover(AutoModePopover)}
    />
  );
}

export function registerAutoModeComposerPill(client: PluginClientContext) {
  return client.addComposerPillItem({
    id: "auto-mode",
    title: "Auto Mode",
    Component: AutoModeComposerPill,
  });
}
