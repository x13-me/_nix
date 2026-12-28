import type { PluginTheme } from "@getpaseo/plugin";
import type { PluginClientContext, PluginSurfaceProps } from "@getpaseo/plugin/client";
import { useRpc } from "@getpaseo/plugin/client";
import {
  Loading,
  ScrollView,
  SettingsAction,
  SettingsInput,
  SettingsRow,
  SettingsSection,
  SettingsSelect,
  SettingsSwitch,
  TextInput,
} from "@getpaseo/plugin/client/ui";
import { useMutation, useQuery } from "@tanstack/react-query";
import { useMemo, useState } from "react";
import { Text, View } from "react-native";
import type { z } from "zod";
import { clearPreapprovalsRpc, listDecisionsRpc, statusRpc, testProviderRpc } from "../shared/contracts";
import type { AutoModeMode, ProviderKind, ProviderTransport } from "../shared/settings";
import { DecisionRow } from "./decision-view";
import { decisionsQueryKey, RECENT_DECISION_LIMIT, statusQueryKey } from "./query-keys";
import {
  draftFromSettings,
  parseSettingsDraft,
  providerConfigKey,
  type AuthHeader,
  type AutoModeBridge,
  type ProviderConfigDraft,
  type ProviderKey,
  type SettingsDraft,
} from "./settings-draft";
import { authHeaderLabel, bridgeLabel, errorMessage, modeLabel, providerLabel, transportLabel } from "./text";
import { useAutoModeSettings, type AutoModeSettingsState } from "./use-auto-mode-settings";

type ProviderTestResult = z.output<(typeof testProviderRpc)["output"]>;
type LoadedSettings = Extract<AutoModeSettingsState, { revision: string }>;

const MODE_OPTIONS = (["off", "observe", "rules", "auto"] as const).map((value) => ({
  value,
  label: modeLabel(value),
}));

const BRIDGE_OPTIONS = (["off", "auto", "native", "mcp"] as const).map((value) => ({
  value,
  label: bridgeLabel(value),
}));

const PROVIDER_OPTIONS = (["sensenova", "parallel", "decision-api", "openai-chat"] as const).map((value) => ({
  value,
  label: providerLabel(value),
}));

const AUTH_OPTIONS = (["bearer", "x-api-key", "none"] as const).map((value) => ({
  value,
  label: authHeaderLabel(value),
}));

const TRANSPORT_OPTIONS = (["http", "stdio"] as const).map((value) => ({
  value,
  label: transportLabel(value),
}));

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
      hostId={host.id}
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
  hostId: string;
  onReload(): void;
}

function AutoModeSettingsEditor({ settings, theme, layout, hostId, onReload }: AutoModeSettingsEditorProps) {
  const { values, problem, save, saving, saveError } = settings;
  const [draft, setDraft] = useState<SettingsDraft>(() => draftFromSettings(values));
  const [formErrors, setFormErrors] = useState<Record<string, string>>({});

  const readStatus = useRpc(statusRpc);
  const readDecisions = useRpc(listDecisionsRpc);
  const runProviderTest = useRpc(testProviderRpc);
  const runClearPreapprovals = useRpc(clearPreapprovalsRpc);

  const statusQuery = useQuery({
    queryKey: statusQueryKey(hostId),
    queryFn: () => readStatus({}),
    retry: false,
  });
  const decisionsQuery = useQuery({
    queryKey: decisionsQueryKey(hostId),
    queryFn: () => readDecisions({ limit: RECENT_DECISION_LIMIT }),
    retry: false,
  });
  const providerTest = useMutation({ mutationFn: () => runProviderTest({}) });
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

  function setProviderField<K extends keyof ProviderConfigDraft>(key: K, value: ProviderConfigDraft[K]): void {
    setDraft((current) => {
      const configKey = providerConfigKey(current.activeProvider);
      const providers: Record<ProviderKey, ProviderConfigDraft> = { ...current.providers };
      const config: ProviderConfigDraft = { ...providers[configKey] };
      config[key] = value;
      providers[configKey] = config;
      return { ...current, providers };
    });
  }

  const activeProviderDraft = draft.providers[providerConfigKey(draft.activeProvider)];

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

      <SettingsSection title="Behavior">
        <SettingsSelect<AutoModeMode>
          label="Mode"
          hint="Observe records deterministic audits without provider calls or answers. Rules applies only deterministic patterns. Auto adds provider classification after the rules."
          value={draft.mode}
          options={MODE_OPTIONS}
          onValueChange={(mode) => setField("mode", mode)}
        />
        <SettingsSelect<AutoModeBridge>
          label="Preapproval bridge"
          hint="How agents register preapprovals: a native tool, an MCP server, or automatic."
          value={draft.bridge}
          options={BRIDGE_OPTIONS}
          onValueChange={(bridge) => setField("bridge", bridge)}
        />
        <SettingsSwitch
          label="Deny interrupt"
          hint="Interrupt the agent's turn after a denial instead of letting it continue."
          value={draft.denyInterrupt}
          onValueChange={(interrupt) => setField("denyInterrupt", interrupt)}
        />
        <SettingsSwitch
          label="Audit timeline"
          hint="Append an audit entry to the agent timeline for every classified decision."
          value={draft.appendAuditTimeline}
          onValueChange={(append) => setField("appendAuditTimeline", append)}
        />
      </SettingsSection>

      <SettingsSection title="Decision provider">
        <SettingsSelect<ProviderKind>
          label="Active provider"
          hint="The provider that classifies requests in auto mode. Its fields are shown below."
          value={draft.activeProvider}
          options={PROVIDER_OPTIONS}
          onValueChange={(provider) => setField("activeProvider", provider)}
        />
        <SettingsSelect<ProviderTransport>
          label="Transport"
          hint="HTTP API calls a decision endpoint. Stdio runs a local translator command once per classification."
          value={activeProviderDraft.transport}
          options={TRANSPORT_OPTIONS}
          onValueChange={(transport) => setProviderField("transport", transport)}
        />
        <View key={`${draft.activeProvider}:${activeProviderDraft.transport}`}>
          <SettingsInput
            label="Model"
            hint="Model name for providers that require one; leave empty when the provider has none."
            initialValue={activeProviderDraft.model}
            onChangeText={(text) => setProviderField("model", text)}
            placeholder="decision-model"
          />
          {activeProviderDraft.transport === "stdio" ? (
            <>
              <SettingsInput
                label="Command"
                hint="Absolute path to the translator executable on the daemon. It runs with an empty environment and no PATH lookup, so a script must start with an absolute shebang; #!/usr/bin/env cannot resolve an interpreter."
                error={formErrors.providerCommand ?? null}
                initialValue={activeProviderDraft.command}
                onChangeText={(text) => setProviderField("command", text)}
                placeholder="/absolute/path/to/decide"
              />
              <SettingsInput
                label="Config path"
                hint="Optional absolute path passed as --config. Leave it empty when the launcher already supplies the config."
                error={formErrors.providerConfigPath ?? null}
                initialValue={activeProviderDraft.configPath}
                onChangeText={(text) => setProviderField("configPath", text)}
                placeholder="/absolute/path/to/translator-config.json"
              />
              <SettingsInput
                label="Route"
                hint="The explicit route the translator is started with: stdio --route <route>."
                error={formErrors.providerRoute ?? null}
                initialValue={activeProviderDraft.route}
                onChangeText={(text) => setProviderField("route", text)}
                placeholder="default"
              />
            </>
          ) : (
            <>
              <SettingsInput
                label="Base URL"
                hint="Provider URL root. The daemon requires HTTPS, or HTTP on loopback."
                error={formErrors.providerBaseUrl ?? null}
                initialValue={activeProviderDraft.baseUrl}
                onChangeText={(text) => setProviderField("baseUrl", text)}
                placeholder="https://api.example.com/v1"
              />
              <SettingsInput
                label="Endpoint path"
                hint="Appended to the base URL, such as /systemone, /decisions, or /chat/completions."
                error={formErrors.providerEndpointPath ?? null}
                initialValue={activeProviderDraft.endpointPath}
                onChangeText={(text) => setProviderField("endpointPath", text)}
                placeholder="/decisions"
              />
              <SettingsInput
                label="Credential environment variable"
                hint="The variable name that holds the credential. Its value is read on the daemon, never typed here."
                initialValue={activeProviderDraft.credentialEnv}
                onChangeText={(text) => setProviderField("credentialEnv", text)}
                placeholder="PROVIDER_API_KEY"
              />
              <SettingsInput
                label="Credential file"
                hint="Optional absolute path to a credential file on the daemon. A file takes precedence over the environment variable."
                initialValue={activeProviderDraft.credentialFile}
                onChangeText={(text) => setProviderField("credentialFile", text)}
                placeholder="/absolute/path/on/the/daemon"
              />
              <SettingsSelect<AuthHeader>
                label="Authorization header"
                hint="How the credential is sent with each provider request."
                value={activeProviderDraft.authHeader}
                options={AUTH_OPTIONS}
                onValueChange={(header) => setProviderField("authHeader", header)}
              />
              <SettingsSwitch
                label="JSON mode"
                hint="Request a structured JSON response, for chat providers that support it."
                value={activeProviderDraft.jsonMode}
                onValueChange={(jsonMode) => setProviderField("jsonMode", jsonMode)}
              />
            </>
          )}
          <SettingsAction
            label="Test provider"
            hint="Sends one test decision request using the saved configuration."
            actionLabel={providerTest.isPending ? "Testing" : "Test provider"}
            disabled={providerTest.isPending}
            onPress={() => providerTest.mutate()}
          />
          {providerTest.data !== undefined && <ProviderTestResultPanel theme={theme} result={providerTest.data} />}
          {providerTest.isError && <Text style={styles.error}>{errorMessage(providerTest.error)}</Text>}
        </View>
      </SettingsSection>

      <SettingsSection title="Context">
        <MultilineField
          theme={theme}
          label="Static context"
          hint="Context offered to the decision provider on every request."
          value={draft.context}
          onChangeText={(text) => setField("context", text)}
          placeholder="House rules the classifier should weigh"
          lines={3}
        />
        <SettingsSwitch
          label="Include agent metadata"
          hint="Send the agent's details to the provider with each request."
          value={draft.includeAgent}
          onValueChange={(include) => setField("includeAgent", include)}
        />
        <SettingsSwitch
          label="Include transcript"
          hint="Send the agent's recent transcript entries to the provider. Secrets are redacted first."
          value={draft.includeTranscript}
          onValueChange={(include) => setField("includeTranscript", include)}
        />
        <SettingsInput
          label="Transcript entries"
          hint="Recent transcript entries to include, from 1 to 100."
          error={formErrors.transcriptEntries ?? null}
          initialValue={draft.transcriptEntries}
          onChangeText={(text) => setField("transcriptEntries", text)}
          placeholder="20"
        />
        <SettingsInput
          label="Context budget"
          hint="Maximum total context characters sent to the provider, from 1000 to 100000."
          error={formErrors.maxContextChars ?? null}
          initialValue={draft.maxContextChars}
          onChangeText={(text) => setField("maxContextChars", text)}
          placeholder="20000"
        />
      </SettingsSection>

      <SettingsSection title="Thresholds">
        <SettingsInput
          label="Allow threshold"
          hint="Minimum provider confidence to allow a request, from 0.5 to 1."
          error={formErrors.allowThreshold ?? null}
          initialValue={draft.allowThreshold}
          onChangeText={(text) => setField("allowThreshold", text)}
          placeholder="0.9"
        />
        <SettingsInput
          label="Deny threshold"
          hint="Provider confidence at or above which a request is denied, from 0.5 to 1."
          error={formErrors.denyThreshold ?? null}
          initialValue={draft.denyThreshold}
          onChangeText={(text) => setField("denyThreshold", text)}
          placeholder="0.95"
        />
        <SettingsInput
          label="Challenge threshold"
          hint="Provider confidence at or above which the agent is challenged to revise, from 0.5 to 1."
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
        <SettingsInput
          label="Provider timeout"
          hint="Provider request timeout in milliseconds, from 1000 to 25000."
          error={formErrors.timeoutMs ?? null}
          initialValue={draft.timeoutMs}
          onChangeText={(text) => setField("timeoutMs", text)}
          placeholder="12000"
        />
      </SettingsSection>

      <SettingsSection title="Challenge loop">
        <SettingsInput
          label="Max automated attempts"
          hint="Direct provider attempts and challenge rounds per fingerprint within the challenge TTL window, from 0 to 5."
          error={formErrors.maxChallenges ?? null}
          initialValue={draft.maxChallenges}
          onChangeText={(text) => setField("maxChallenges", text)}
          placeholder="2"
        />
        <SettingsInput
          label="Preapproval TTL"
          hint="Host maximum seconds for a granted preapproval, from 30 to 3600. Tool requests cannot exceed it."
          error={formErrors.preapprovalTtlSeconds ?? null}
          initialValue={draft.preapprovalTtlSeconds}
          onChangeText={(text) => setField("preapprovalTtlSeconds", text)}
          placeholder="300"
        />
        <SettingsInput
          label="Challenge TTL"
          hint="Seconds in the challenge answer and fingerprint budget window, from 60 to 3600."
          error={formErrors.challengeTtlSeconds ?? null}
          initialValue={draft.challengeTtlSeconds}
          onChangeText={(text) => setField("challengeTtlSeconds", text)}
          placeholder="900"
        />
      </SettingsSection>

      <SettingsSection
        title="Patterns"
        info="Regular expressions, one per line, evaluated against the request summary in order: hard deny, always ask, allow."
      >
        <MultilineField
          theme={theme}
          label="Hard-deny patterns"
          hint="Always denied. No challenge or preapproval can override a hard deny."
          value={draft.hardDenyPatterns}
          onChangeText={(text) => setField("hardDenyPatterns", text)}
          lines={6}
        />
        <MultilineField
          theme={theme}
          label="Always-ask patterns"
          hint="Always left pending for her decision."
          value={draft.askPatterns}
          onChangeText={(text) => setField("askPatterns", text)}
          lines={4}
        />
        <MultilineField
          theme={theme}
          label="Allow patterns"
          hint="Allowed without consulting the provider when no earlier rule matched."
          value={draft.allowPatterns}
          onChangeText={(text) => setField("allowPatterns", text)}
          lines={4}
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

function MultilineField({
  theme,
  label,
  hint,
  error,
  value,
  onChangeText,
  placeholder,
  lines,
}: {
  theme: PluginTheme;
  label: string;
  hint?: string;
  error?: string | null;
  value: string;
  onChangeText(text: string): void;
  placeholder?: string;
  lines: number;
}) {
  return (
    <SettingsRow label={label} hint={hint} error={error ?? null}>
      <TextInput
        value={value}
        onChangeText={onChangeText}
        placeholder={placeholder}
        placeholderTextColor={theme.colors.foregroundMuted}
        multiline
        style={{
          backgroundColor: theme.colors.surface2,
          borderColor: error ? theme.colors.statusDanger : theme.colors.border,
          borderRadius: 8,
          borderWidth: 1,
          color: theme.colors.foreground,
          fontSize: theme.fontSize?.base ?? 14,
          minHeight: 20 * lines + 20,
          padding: 10,
          textAlignVertical: "top",
        }}
      />
    </SettingsRow>
  );
}

function ProviderTestResultPanel({ theme, result }: { theme: PluginTheme; result: ProviderTestResult }) {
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
        {result.ok ? "Provider test succeeded" : "Provider test failed"}
      </Text>
      <Text style={{ color: theme.colors.foregroundMuted, fontSize: small }}>{result.message}</Text>
      <Text style={{ color: theme.colors.foregroundMuted, fontSize: small }}>
        {providerLabel(result.provider)}
        {result.model.length > 0 ? ` · ${result.model}` : ""} · {result.latencyMs} ms
      </Text>
      {(result.route !== null || result.upstream !== null) && (
        <Text style={{ color: theme.colors.foregroundMuted, fontSize: small }}>
          {[
            result.route !== null ? `Route: ${result.route}` : null,
            result.upstream !== null ? `Upstream: ${result.upstream}` : null,
          ].filter((part): part is string => part !== null).join(" · ")}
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
