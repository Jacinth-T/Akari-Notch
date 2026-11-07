import { invoke } from "@tauri-apps/api/core";
import { createStore } from "../../lib/store";
import { isNative } from "../../platform/native";

export interface AppEntry {
  id: string;
  name: string;
  target_path: string;
  lnk_path: string;
}

export const appsStore = createStore<AppEntry[]>([]);

/** Pinned app IDs in the order they were pinned. */
export const pinnedApps = createStore<string[]>([], { persist: "apps-pinned" });

/** Recently launched app IDs, newest first. */
export const recentApps = createStore<string[]>([], { persist: "apps-recent" });

export function togglePinApp(id: string) {
  pinnedApps.set((prev) => {
    if (prev.includes(id)) {
      return prev.filter((p) => p !== id);
    }
    return [...prev, id];
  });
}

export function recordLaunch(id: string) {
  recentApps.set((prev) => {
    const next = prev.filter((r) => r !== id);
    next.unshift(id);
    return next.slice(0, 20);
  });
}

export async function fetchApps(): Promise<AppEntry[]> {
  if (!isNative) return [];
  const list = await invoke<AppEntry[]>("list_apps");
  appsStore.set(list);
  return list;
}

export async function refreshApps(): Promise<AppEntry[]> {
  if (!isNative) return [];
  const list = await invoke<AppEntry[]>("refresh_apps");
  if (list && Array.isArray(list) && list.length > 0) {
    appsStore.set(list);
    return list;
  }
  const reRead = await invoke<AppEntry[]>("list_apps");
  appsStore.set(reRead);
  return reRead;
}

let lastRefreshTime = 0;
const REFRESH_INTERVAL_MS = 60_000;

export async function checkFreshness(): Promise<void> {
  const now = Date.now();
  if (now - lastRefreshTime < REFRESH_INTERVAL_MS) {
    return;
  }
  lastRefreshTime = now;
  try {
    await refreshApps();
  } catch (err) {
    console.error("Failed to refresh apps index:", err);
  }
}

export async function launchApp(id: string): Promise<void> {
  if (!isNative) return;
  await invoke("launch_app", { id });
  recordLaunch(id);
}

/**
 * Fast fuzzy matching scorer.
 * Tier hierarchy:
 * 1. Exact match (1000)
 * 2. Prefix match (800)
 * 3. Word-prefix match (600)
 * 4. Substring match (400)
 * 5. Acronym match (300)
 * 6. Fuzzy subsequence match (100..200)
 * Returns 0 if not a match.
 */
export function scoreApp(name: string, query: string): number {
  const n = name.toLowerCase().trim();
  const q = query.toLowerCase().trim();
  if (!q) return 0;
  if (n === q) return 1000;
  if (n.startsWith(q)) return 800;

  const words = n.split(/[\s\-_\/.]+/);
  for (const w of words) {
    if (w.startsWith(q)) return 600;
  }

  const idx = n.indexOf(q);
  if (idx !== -1) return 400 - Math.min(idx, 50);

  if (words.length > 1) {
    const acronym = words.map((w) => w[0]).join("");
    if (acronym.startsWith(q)) return 300;
  }

  let qIdx = 0;
  let consecutive = 0;
  let maxConsecutive = 0;
  let firstIdx = -1;
  let lastIdx = -1;

  for (let i = 0; i < n.length && qIdx < q.length; i++) {
    if (n[i] === q[qIdx]) {
      if (firstIdx === -1) firstIdx = i;
      lastIdx = i;
      qIdx++;
      consecutive++;
      if (consecutive > maxConsecutive) maxConsecutive = consecutive;
    } else {
      consecutive = 0;
    }
  }

  if (qIdx === q.length) {
    const span = lastIdx - firstIdx + 1;
    return Math.max(50, 100 + maxConsecutive * 15 - span);
  }

  return 0;
}

export interface RankedAppMatch {
  app: AppEntry;
  score: number;
  isPinned: boolean;
  recentIdx: number;
}

/**
 * Ranks search matches according to:
 * 1. Pinned matches first
 * 2. Match score (exact > prefix > word-prefix > substring > acronym > fuzzy)
 * 3. Recently launched tie-breaker for identical scores
 * 4. Alphabetical tie-breaker
 */
export function rankAppMatches(matches: RankedAppMatch[]): AppEntry[] {
  return [...matches]
    .sort((a, b) => {
      // 1. Pinned apps rank first among matches
      if (a.isPinned !== b.isPinned) return a.isPinned ? -1 : 1;
      // 2. Higher match score
      if (b.score !== a.score) return b.score - a.score;
      // 3. Recently launched tie-breaker for identical scores
      const aRecent = a.recentIdx !== -1;
      const bRecent = b.recentIdx !== -1;
      if (aRecent !== bRecent) return aRecent ? -1 : 1;
      if (aRecent && bRecent && a.recentIdx !== b.recentIdx) return a.recentIdx - b.recentIdx;
      // 4. Alphabetical tie-breaker
      return a.app.name.localeCompare(b.app.name);
    })
    .map((m) => m.app);
}

let lastFocusRequestTime = 0;

/** Triggered on explicit user click / shortcut to focus the search box. */
export const appsFocusTrigger = createStore(0);

export function requestAppsFocus() {
  lastFocusRequestTime = Date.now();
  appsFocusTrigger.set((n) => n + 1);
}

export function consumeFocusRequest(windowMs = 600): boolean {
  const now = Date.now();
  if (now - lastFocusRequestTime <= windowMs) {
    lastFocusRequestTime = 0;
    return true;
  }
  return false;
}
