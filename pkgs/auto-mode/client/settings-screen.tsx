import type { PluginTheme } from "@getpaseo/plugin";
import type { PluginClientContext, PluginSurfaceProps } from "@getpaseo/plugin/client";
import { useRpc } from "@getpaseo/plugin/client";
import {
  Loading,
  ScrollView,
  SettingsAction,
  SettingsInput,
  SettingsSection,
  SettingsSelect,
} from "@getpaseo/plugin/client/ui";
import { useMutation, useQuery } from "@tanstack/react-query";
import { useMemo, useState } from "react";
import { Text, View } from "react-native";
import type { z } from "zod";
import {
  clearPreapprovalsRpc,
  decideRoutesRpc,
  listDecisionsRpc,
  statusRpc,
  testDecideRpc,
} from "../shared/contracts";
import { DecisionRow } from "./decision-view";
import {
  decideRoutesQueryKey,
  decisionsQueryKey,
  RECENT_DECISION_LIMIT,
  statusQueryKey,
} from "./query-keys";
import {
  draftFromSettings,
  parseSettingsDraft,
  type SettingsDraft,
} from "./settings-draft";
import { errorMessage, upstreamLabel } from "./text";
import { useAutoModeSettings, type AutoModeSettingsState } from "./use-auto-mode-settings";

type DecideTestResult = z.output<(typeof testDecideRpc)["output"]>;
type LoadedSettings = Extract<AutoModeSettingsState, { revision: string }>;

export function AutoModeSettingsScreen({ theme, host, layout }: PluginSurfaceProps) {
  const settings = useAutoModeSettings(host.id);
  const [reloadVersion, setReloadVersion] = useState(0);

  if (settings.status === "loading") {
    return (
      <View style={{ flex: 1, backgroundColor: theme.colors.surface0 }}>
        <Loading />
      </View>
    );
  }

  if (settings.status === "error") {
    return (
      <ScrollView
        style={{ flex: 1, backgroundColor: theme.colors.surface0 }}
        contentContainerStyle={{ padding: layout.compact ? 16 : 24 }}
      >
        <SettingsSection
          title="Auto Mode"
          info="The settings document could not be read from the daemon."
        >
          <Text style={{ color: theme.colors.statusDanger, fontSize: theme.fontSize?.base ?? 14 }}>
            {settings.error}
          </Text>
          <SettingsAction
            label="Retry"
            hint="Read the settings document from the daemon again."
            actionLabel="Reload"
            onPress={() => settings.reload()}
          />
        </SettingsSection>
      </ScrollView>
    );
  }

  return (
    <AutoModeSettingsEditor
      key={`${settings.revision}:${reloadVersion}`}
      settings={settings}
      theme={theme}
      layout={layout}
      onReload={() => {
        setReloadVersion(value => value + 1);
        settings.reload();
      }}
    />
  );
}

interface AutoModeSettingsEditorProps {
  settings: LoadedSettings;
  theme: PluginTheme;
  layout: PluginSurfaceProps["layout"];
  onReload(): void;
}

function AutoModeSettingsEditor({ settings, theme, layout, onReload }: AutoModeSettingsEditorProps) {
  const { values, problem, save, saving, saveError } = settings;
  const [draft, setDraft] = useState<SettingsDraft>(() => draftFromSettings(values));
  const [formErrors, setFormErrors] = useState<Record<string, string>>({});

  const readStatus = useRpc(statusRpc);
  const readDecisions = useRpc(listDecisionsRpc);
  const readDecideRoutes = useRpc(decideRoutesRpc);
  const runDecideTest = useRpc(testDecideRpc);
  const runClearPreapprovals = useRpc(clearPreapprovalsRpc);

  const statusQuery = useQuery({
    queryKey: statusQueryKey(settings.revision),
    queryFn: () => readStatus({}),
    retry: false,
  });
  const decisionsQuery = useQuery({
    queryKey: decisionsQueryKey(settings.revision),
    queryFn: () => readDecisions({ limit: RECENT_DECISION_LIMIT }),
    retry: false,
  });
  const decideRoutesQuery = useQuery({
    queryKey: decideRoutesQueryKey(settings.revision),
    queryFn: () => readDecideRoutes({}),
    retry: false,
  });
  const decideTest = useMutation({ mutationFn: () => runDecideTest({}) });
  const clearPreapprovals = useMutation({
    mutationFn: () => runClearPreapprovals({}),
    onSuccess: () => {
      void statusQuery.refetch();
    },
  });

  const styles = useMemo(
    () => ({
      note: { color: theme.colors.foregroundMuted, fontSize: theme.fontSize?.sm ?? 12 },
      error: { color: theme.colors.statusDanger, fontSize: theme.fontSize?.base ?? 14 },
      success: { color: theme.colors.statusSuccess, fontSize: theme.fontSize?.base ?? 14 },
      warningCard: {
        backgroundColor: theme.colors.surface1,
        borderColor: theme.colors.statusWarning,
        borderRadius: 8,
        borderWidth: 1,
        gap: 4,
        padding: 12,
      },
      warningTitle: {
        color: theme.colors.statusWarning,
        fontSize: theme.fontSize?.base ?? 14,
        fontWeight: "600" as const,
      },
      statusList: { gap: 4 },
      entryList: { gap: 12 },
    }),
    [theme],
  );

  function setField<K extends keyof SettingsDraft>(key: K, value: SettingsDraft[K]): void {
    setDraft((current) => {
      const next = { ...current };
      next[key] = value;
      return next;
    });
  }

  const onSave = (): void => {
    const parsed = parseSettingsDraft(draft);
    if (!parsed.ok) {
      setFormErrors(parsed.errors);
      return;
    }
    setFormErrors({});
    void save(parsed.values);
  };

  const onRefresh = (): void => {
    void statusQuery.refetch();
    void decisionsQuery.refetch();
  };

  const routeOptions = useMemo(() => {
    const routes = decideRoutesQuery.data?.ok === true ? decideRoutesQuery.data.routes : [];
    const options = routes.map((route) => ({
      label: route.model.length > 0 ? `${route.name} · ${route.model}` : route.name,
      value: route.name,
    }));
    if (!options.some((option) => option.value === draft.decide.route)) {
      options.unshift({ label: draft.decide.route, value: draft.decide.route });
    }
    return options;
  }, [decideRoutesQuery.data, draft.decide.route]);

  const routeError = decideRoutesQuery.isError
    ? errorMessage(decideRoutesQuery.error)
    : decideRoutesQuery.data?.ok === false
      ? decideRoutesQuery.data.error
      : null;

  return (
    <ScrollView
      style={{ flex: 1, backgroundColor: theme.colors.surface0 }}
      contentContainerStyle={{ padding: layout.compact ? 16 : 24, gap: 16 }}
    >
      {problem !== null && (
        <View style={styles.warningCard}>
          <Text style={styles.warningTitle}>Stored settings could not be read</Text>
          <Text style={styles.note}>{problem}</Text>
          <Text style={styles.note}>
            The fields below start from the defaults; saving replaces the stored data.
          </Text>
        </View>
      )}

      <SettingsSection
        title="Provider"
        info="Routes are built into the decide binary; select the route used for classifications. Use Test decide to check the saved route."
      >
        <SettingsSelect
          label="Route"
          hint="Decide route used for classifications. The list comes from the saved decide binary."
          error={routeError}
          value={draft.decide.route}
          options={routeOptions}
          onValueChange={(route) => setField("decide", { ...draft.decide, route })}
        />
        <SettingsAction
          label="Test decide"
          hint="Sends one test decision request using the saved configuration."
          actionLabel={decideTest.isPending ? "Testing" : "Test decide"}
          disabled={decideTest.isPending}
          onPress={() => decideTest.mutate()}
        />
        {decideTest.data !== undefined && <DecideTestResultPanel theme={theme} result={decideTest.data} />}
        {decideTest.isError && <Text style={styles.error}>{errorMessage(decideTest.error)}</Text>}
      </SettingsSection>

      <SettingsSection
        title="Scores"
        info="Confidence thresholds and margin applied to decide classifications."
      >
        <SettingsInput
          label="Allow threshold"
          hint="Minimum confidence to allow a request, from 0.5 to 1."
          error={formErrors.allowThreshold ?? null}
          initialValue={draft.allowThreshold}
          onChangeText={(text) => setField("allowThreshold", text)}
          placeholder="0.9"
        />
        <SettingsInput
          label="Deny threshold"
          hint="Confidence at or above which a request is denied, from 0.5 to 1."
          error={formErrors.denyThreshold ?? null}
          initialValue={draft.denyThreshold}
          onChangeText={(text) => setField("denyThreshold", text)}
          placeholder="0.95"
        />
        <SettingsInput
          label="Challenge threshold"
          hint="Confidence at or above which the agent is challenged to revise, from 0.5 to 1."
          error={formErrors.challengeThreshold ?? null}
          initialValue={draft.challengeThreshold}
          onChangeText={(text) => setField("challengeThreshold", text)}
          placeholder="0.7"
        />
        <SettingsInput
          label="Minimum margin"
          hint="Required confidence gap over the next option, from 0 to 1."
          error={formErrors.minMargin ?? null}
          initialValue={draft.minMargin}
          onChangeText={(text) => setField("minMargin", text)}
          placeholder="0.2"
        />
      </SettingsSection>

      <SettingsSection title="Status">
        {statusQuery.isPending && <Text style={styles.note}>Reading daemon status.</Text>}
        {statusQuery.isError && <Text style={styles.error}>{errorMessage(statusQuery.error)}</Text>}
        {statusQuery.data !== undefined && (
          <View style={styles.statusList}>
            <StatusLine
              theme={theme}
              label="MCP bridge"
              value={
                statusQuery.data.mcpRunning && statusQuery.data.mcpPort !== null
                  ? `running on port ${statusQuery.data.mcpPort}`
                  : "not running"
              }
            />
            <StatusLine theme={theme} label="Held preapprovals" value={String(statusQuery.data.preapprovals)} />
            <StatusLine theme={theme} label="Open challenges" value={String(statusQuery.data.challenges)} />
            <StatusLine theme={theme} label="Human denials" value={String(statusQuery.data.humanDenials)} />
            <StatusLine theme={theme} label="Recorded audits" value={String(statusQuery.data.audits)} />
          </View>
        )}
        <SettingsAction
          label="Refresh"
          hint="Read the current status and recent decisions again."
          actionLabel="Refresh"
          onPress={onRefresh}
        />
        <SettingsAction
          label="Clear preapprovals"
          hint="Clears every held preapproval; her agents ask again for each command."
          actionLabel={clearPreapprovals.isPending ? "Clearing" : "Clear preapprovals"}
          disabled={clearPreapprovals.isPending}
          onPress={() => clearPreapprovals.mutate()}
        />
        {clearPreapprovals.data !== undefined && (
          <Text style={styles.success}>
            Cleared {clearPreapprovals.data.cleared} preapproval
            {clearPreapprovals.data.cleared === 1 ? "" : "s"}.
          </Text>
        )}
        {clearPreapprovals.isError && <Text style={styles.error}>{errorMessage(clearPreapprovals.error)}</Text>}
      </SettingsSection>

      <SettingsSection title="Recent decisions">
        {decisionsQuery.isPending && <Text style={styles.note}>Reading recent decisions.</Text>}
        {decisionsQuery.isError && <Text style={styles.error}>{errorMessage(decisionsQuery.error)}</Text>}
        {decisionsQuery.data !== undefined && decisionsQuery.data.entries.length === 0 && (
          <Text style={styles.note}>No Auto Mode decisions recorded yet.</Text>
        )}
        {decisionsQuery.data !== undefined && decisionsQuery.data.entries.length > 0 && (
          <View style={styles.entryList}>
            {decisionsQuery.data.entries.map((entry) => (
              <DecisionRow key={entry.id} theme={theme} entry={entry} />
            ))}
          </View>
        )}
      </SettingsSection>

      <SettingsSection title="Save">
        {saveError !== null && <Text style={styles.error}>{saveError}</Text>}
        {formErrors.document !== undefined && <Text style={styles.error}>{formErrors.document}</Text>}
        <SettingsAction
          label="Save changes"
          hint="Writes the complete settings document to the daemon."
          actionLabel={saving ? "Saving" : "Save changes"}
          disabled={saving}
          onPress={onSave}
        />
        <SettingsAction
          label="Reload"
          hint="Read the stored document again. Reloading replaces the fields on this screen with the stored values."
          actionLabel="Reload"
          disabled={saving}
          onPress={onReload}
        />
      </SettingsSection>
    </ScrollView>
  );
}

function DecideTestResultPanel({ theme, result }: { theme: PluginTheme; result: DecideTestResult }) {
  const base = theme.fontSize?.base ?? 14;
  const small = theme.fontSize?.sm ?? 12;
  return (
    <View
      style={{
        backgroundColor: theme.colors.surface1,
        borderColor: result.ok ? theme.colors.statusSuccess : theme.colors.statusDanger,
        borderRadius: 8,
        borderWidth: 1,
        gap: 4,
        padding: 12,
      }}
    >
      <Text
        style={{
          color: result.ok ? theme.colors.statusSuccess : theme.colors.statusDanger,
          fontSize: base,
          fontWeight: "600",
        }}
      >
        {result.ok ? "Decide test succeeded" : "Decide test failed"}
      </Text>
      <Text style={{ color: theme.colors.foregroundMuted, fontSize: small }}>{result.message}</Text>
      <Text style={{ color: theme.colors.foregroundMuted, fontSize: small }}>
        {upstreamLabel(result.upstream ?? "decide")}
        {result.model.length > 0 ? ` · ${result.model}` : ""} · {result.latencyMs} ms
      </Text>
      {result.route !== null && (
        <Text style={{ color: theme.colors.foregroundMuted, fontSize: small }}>
          Route: {result.route}
        </Text>
      )}
      {result.decision !== null && (
        <Text style={{ color: theme.colors.foreground, fontSize: small }}>
          Test decision: {result.decision}
          {result.confidence !== null ? ` (confidence ${result.confidence.toFixed(2)})` : ""}
        </Text>
      )}
      {result.justification.length > 0 && (
        <Text style={{ color: theme.colors.foregroundMuted, fontSize: small }}>{result.justification}</Text>
      )}
    </View>
  );
}

function StatusLine({ theme, label, value }: { theme: PluginTheme; label: string; value: string }) {
  return (
    <Text style={{ color: theme.colors.foreground, fontSize: theme.fontSize?.base ?? 14 }}>
      {label}: <Text style={{ color: theme.colors.foregroundMuted }}>{value}</Text>
    </Text>
  );
}

export function registerSettingsScreen(client: PluginClientContext) {
  return client.addSettingsScreen({
    id: "main",
    title: "Auto Mode",
    icon: "ShieldCheck",
    Component: AutoModeSettingsScreen,
  });
}
