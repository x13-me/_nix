import { settingsRpc } from "@getpaseo/plugin";
import { useRpc } from "@getpaseo/plugin/client";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import type { z } from "zod";
import { useCallback } from "react";
import {
  AUTO_MODE_SETTINGS_ID,
  autoModeSettingsSchema,
  DEFAULT_SETTINGS,
  type AutoModeSettings,
} from "../shared/settings";
import { settingsQueryKey } from "./query-keys";
import { describeZodIssues, errorMessage } from "./text";

const { read: readSettingsRpc, write: writeSettingsRpc } = settingsRpc(AUTO_MODE_SETTINGS_ID);

type SettingsReadResult = z.output<(typeof readSettingsRpc)["output"]>;
type SettingsWriteResult = z.output<(typeof writeSettingsRpc)["output"]>;
type SavedWriteResult = Extract<SettingsWriteResult, { status: "saved" }>;
type SettingsRead = (input: {}) => Promise<SettingsReadResult>;

/**
 * The settings document as the daemon holds it. `problem` is present only when the stored
 * document could not be parsed; `values` then holds the defaults.
 */
export type StoredSettingsDocument =
  | { status: "ready"; revision: string; values: AutoModeSettings; problem: null }
  | { status: "invalid"; revision: string; values: AutoModeSettings; problem: string };

export interface AutoModeSettingsCommon {
  saving: boolean;
  saveError: string | null;
  /** Saves a complete document against the displayed revision. Never throws. */
  save(values: AutoModeSettings): Promise<boolean>;
  reload(): void;
}

export type AutoModeSettingsState =
  | (AutoModeSettingsCommon & { status: "loading" })
  | (AutoModeSettingsCommon & { status: "error"; error: string })
  | (AutoModeSettingsCommon & { status: "ready"; revision: string; values: AutoModeSettings; problem: null })
  | (AutoModeSettingsCommon & {
      status: "invalid";
      revision: string;
      values: AutoModeSettings;
      problem: string;
    });

export type LoadedAutoModeSettings = Extract<AutoModeSettingsState, { revision: string }>;

async function readStoredDocument(read: SettingsRead): Promise<StoredSettingsDocument> {
  const result = await read({});
  if (result.status === "ready") {
    const parsed = autoModeSettingsSchema.safeParse(result.values);
    if (parsed.success) {
      return { status: "ready", revision: result.revision, values: parsed.data, problem: null };
    }
    return {
      status: "invalid",
      revision: result.revision,
      values: DEFAULT_SETTINGS,
      problem: `The stored settings do not match the current schema: ${describeZodIssues(parsed.error)}`,
    };
  }
  return { status: "invalid", revision: result.revision, values: DEFAULT_SETTINGS, problem: result.error };
}

function savedDocument(result: SavedWriteResult, fallback: AutoModeSettings): StoredSettingsDocument {
  const parsed = autoModeSettingsSchema.safeParse(result.values);
  return {
    status: "ready",
    revision: result.revision,
    values: parsed.success ? parsed.data : fallback,
    problem: null,
  };
}

function nullableError(error: Error | null): string | null {
  return error === null ? null : error.message;
}

/**
 * The installed plugin package declares `useSettings` in its types but ships no runtime export,
 * so this hook does the same job with `useRpc` plus the settings RPC contracts: it reads the
 * stored document, parses it with the settings schema, and saves complete documents against the
 * revision the surface displays. Every surface on one host shares one cached read.
 */
export function useAutoModeSettings(hostId: string): AutoModeSettingsState {
  const read = useRpc(readSettingsRpc);
  const write = useRpc(writeSettingsRpc);
  const queryClient = useQueryClient();

  const query = useQuery({
    queryKey: settingsQueryKey(hostId),
    queryFn: () => readStoredDocument(read),
    // A background refetch would silently replace a document she is editing, so the read is
    // refreshed only through reload() and by save() writing the new revision into the cache.
    staleTime: Infinity,
    retry: false,
    refetchOnMount: false,
    refetchOnReconnect: false,
    refetchOnWindowFocus: false,
  });

  const saveMutation = useMutation({
    mutationFn: async (input: { revision: string; values: AutoModeSettings }) => {
      const result = await write({ revision: input.revision, values: input.values });
      if (result.status === "conflict") {
        throw new Error("Settings changed elsewhere. Reload for the current revision before retrying; your draft is preserved until then.");
      }
      if (result.status !== "saved") {
        throw new Error(result.error);
      }
      return result;
    },
    onSuccess: (result, variables) => {
      queryClient.setQueryData(settingsQueryKey(hostId), savedDocument(result, variables.values));
    },
  });

  const save = useCallback(
    async (values: AutoModeSettings): Promise<boolean> => {
      const stored = query.data;
      if (!stored) {
        return false;
      }
      try {
        await saveMutation.mutateAsync({ revision: stored.revision, values });
        return true;
      } catch {
        return false;
      }
    },
    [query.data, saveMutation],
  );

  const reload = useCallback(() => {
    void queryClient.invalidateQueries({ queryKey: settingsQueryKey(hostId) });
  }, [hostId, queryClient]);

  const saving = saveMutation.isPending;
  const saveError = nullableError(saveMutation.error);

  if (query.isPending) {
    return { status: "loading", saving, saveError, save, reload };
  }
  if (query.isError) {
    return {
      status: "error",
      error: query.error === null ? "The settings document could not be read." : errorMessage(query.error),
      saving,
      saveError,
      save,
      reload,
    };
  }
  const stored = query.data;
  if (stored.status === "invalid") {
    return {
      status: "invalid",
      revision: stored.revision,
      values: stored.values,
      problem: stored.problem,
      saving,
      saveError,
      save,
      reload,
    };
  }
  return { status: "ready", revision: stored.revision, values: stored.values, problem: null, saving, saveError, save, reload };
}
