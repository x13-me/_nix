/**
 * Shared TanStack Query keys, so every Auto Mode surface on a host reads the same cache.
 */
export const RECENT_DECISION_LIMIT = 20;

export function settingsQueryKey(hostId: string) {
  return ["auto-mode", hostId, "settings"] as const;
}

export function statusQueryKey(hostId: string) {
  return ["auto-mode", hostId, "status"] as const;
}

export function decisionsQueryKey(hostId: string) {
  return ["auto-mode", hostId, "decisions", RECENT_DECISION_LIMIT] as const;
}

export function decideRoutesQueryKey(revision: string) {
  return ["auto-mode", revision, "decide-routes"] as const;
}
