import { useCallback, useSyncExternalStore } from "react";
import { invoke } from "@tauri-apps/api/core";
import { isNative } from "../../platform/native";
import { ensureAddedAppsSynced } from "./store";

/** In-memory icon cache: app id -> data URL (or null if extraction failed) */
const cache = new Map<string, string | null>();

/** Subscribers waiting for an app's icon to load */
const listeners = new Map<string, Set<() => void>>();

function notify(id: string) {
  const set = listeners.get(id);
  if (set) {
    for (const listener of set) {
      listener();
    }
  }
}

/** Currently in-flight app icon requests */
const inFlight = new Set<string>();

/** Queue of app IDs pending icon extraction */
let queue: string[] = [];
let activeWorkers = 0;
const MAX_CONCURRENT = 2;
let debounceTimer: ReturnType<typeof setTimeout> | null = null;

async function processQueue() {
  if (activeWorkers >= MAX_CONCURRENT || queue.length === 0) {
    return;
  }

  const id = queue.shift();
  if (!id) return;

  if (cache.has(id)) {
    // Already in cache, process next
    void processQueue();
    return;
  }

  activeWorkers++;
  inFlight.add(id);

  try {
    if (!isNative) {
      cache.set(id, null);
    } else {
      await ensureAddedAppsSynced();
      const dataUrl = await invoke<string | null>("get_app_icon", { id });
      cache.set(id, dataUrl);
    }
  } catch {
    cache.set(id, null);
  } finally {
    inFlight.delete(id);
    activeWorkers--;
    notify(id);
    // Process next item in queue
    void processQueue();
  }
}

function pumpQueue() {
  while (activeWorkers < MAX_CONCURRENT && queue.length > 0) {
    void processQueue();
  }
}

/**
 * Request icons for currently visible apps.
 * - Prioritizes current visible IDs.
 * - Drops any unstarted queued items that are no longer visible.
 * - Debounces slightly when searching to avoid queue thrashing while typing.
 */
export function requestAppIcons(visibleIds: string[], isSearching = false) {
  if (debounceTimer) {
    clearTimeout(debounceTimer);
    debounceTimer = null;
  }

  const run = () => {
    // Keep only unstarted items that are still in visibleIds
    const visibleSet = new Set(visibleIds);
    queue = queue.filter((id) => visibleSet.has(id));

    // Add new visible IDs that aren't cached, queued, or in flight
    for (const id of visibleIds) {
      if (!cache.has(id) && !inFlight.has(id) && !queue.includes(id)) {
        queue.push(id);
      }
    }

    pumpQueue();
  };

  if (isSearching) {
    debounceTimer = setTimeout(run, 50);
  } else {
    run();
  }
}

/**
 * Hook to retrieve the icon for a specific app ID.
 * Returns the data URL (or null if loading or failed) and whether loading is finished.
 */
export function useAppIcon(id: string): { icon: string | null; isLoaded: boolean } {
  const subscribe = useCallback(
    (onStoreChange: () => void) => {
      let set = listeners.get(id);
      if (!set) {
        set = new Set();
        listeners.set(id, set);
      }
      set.add(onStoreChange);
      return () => {
        set?.delete(onStoreChange);
        if (set?.size === 0) {
          listeners.delete(id);
        }
      };
    },
    [id]
  );

  const getSnapshot = useCallback(() => {
    return cache.has(id) ? cache.get(id)! : undefined;
  }, [id]);

  const value = useSyncExternalStore(subscribe, getSnapshot);

  return {
    icon: value ?? null,
    isLoaded: cache.has(id),
  };
}

/** Pre-populate or check cache (useful for tests or store initialization) */
export function getCachedAppIcon(id: string): string | null | undefined {
  return cache.get(id);
}

export function clearAppIconsCache() {
  cache.clear();
  inFlight.clear();
  queue = [];
}
