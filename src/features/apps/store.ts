import { invoke } from "@tauri-apps/api/core";
import { createStore } from "../../lib/store";
import { holdOpen } from "../../notch/useNotchState";
import { isNative } from "../../platform/native";

export type AppKind = "exe" | "lnk";
export type AppSource = "indexed" | "added";

/** Raw entry returned by the Rust Start Menu index. */
export interface IndexedAppEntry {
  id: string;
  name: string;
  target_path: string;
  lnk_path: string;
}

/** User-added app persisted separately from the Start Menu index. */
export interface AddedApp {
  id: string;
  name: string;
  targetPath: string;
  lnkPath: string;
  kind: AppKind;
}

/** Unified app entry returned by the merged list selector/hook for AppsView and future views. */
export interface AppEntry {
  id: string;
  name: string;
  target_path: string;
  lnk_path: string;
  kind: AppKind;
  source: AppSource;
  available: boolean;
}

interface PickedAppResult {
  id: string;
  name: string;
  target_path: string;
  lnk_path: string;
  kind: string;
}

export type AddAppOutcome =
  | { status: "added"; app: AddedApp }
  | { status: "cancelled" }
  | { status: "error"; reason: "duplicate" | "missing" | "unsupported" | "failed" };

export const appsStore = createStore<IndexedAppEntry[]>([]);

/** User-added portable apps and shortcuts, persisted like other settings. */
export const addedApps = createStore<AddedApp[]>([], { persist: "apps-added" });

/** IDs of user-added apps whose files are currently missing on disk. */
export const unavailableApps = createStore<string[]>([]);

/** Pinned app IDs in the order they were pinned. */
export const pinnedApps = createStore<string[]>([], { persist: "apps-pinned" });

/** Recently launched app IDs, newest first. */
export const recentApps = createStore<string[]>([], { persist: "apps-recent" });

function normalizeAppPath(p: string): string {
  return p.trim().replace(/^\\\\\?\\/, "").replace(/\//g, "\\").toLowerCase();
}

function dedupeKey(targetPath: string, lnkPath: string): string {
  return normalizeAppPath(targetPath || lnkPath);
}

function buildMergedApps(): AppEntry[] {
  const indexed = appsStore.get();
  const added = addedApps.get();
  const unavailableSet = new Set(unavailableApps.get());
  const seenIds = new Set<string>();
  const merged: AppEntry[] = [];

  for (const item of indexed) {
    if (seenIds.has(item.id)) continue;
    seenIds.add(item.id);
    merged.push({
      ...item,
      kind: "lnk",
      source: "indexed",
      available: true,
    });
  }

  for (const item of added) {
    if (seenIds.has(item.id)) continue;
    seenIds.add(item.id);
    merged.push({
      id: item.id,
      name: item.name,
      target_path: item.targetPath,
      lnk_path: item.lnkPath || item.targetPath,
      kind: item.kind === "exe" ? "exe" : "lnk",
      source: "added",
      available: !unavailableSet.has(item.id),
    });
  }

  merged.sort((a, b) => a.name.localeCompare(b.name, undefined, { sensitivity: "base" }));
  return merged;
}

/** Single merged list of Start Menu indexed apps plus user-added apps with a uniform shape. */
export const mergedAppsStore = createStore<AppEntry[]>(buildMergedApps());

function rebuildMergedApps() {
  mergedAppsStore.set(buildMergedApps());
}

appsStore.subscribe(rebuildMergedApps);
addedApps.subscribe(rebuildMergedApps);
unavailableApps.subscribe(rebuildMergedApps);

/** Selector returning the merged list of indexed and user-added apps. */
export function getMergedApps(): AppEntry[] {
  return mergedAppsStore.get();
}

/** React hook returning the merged list of indexed and user-added apps. */
export function useApps(): AppEntry[] {
  return mergedAppsStore.use();
}

function toBackendEntries(list: AddedApp[]): IndexedAppEntry[] {
  return list.map((a) => ({
    id: a.id,
    name: a.name,
    target_path: a.targetPath,
    lnk_path: a.lnkPath || a.targetPath,
  }));
}

let syncPromise: Promise<void> | null = null;

export function syncAddedApps(): Promise<void> {
  if (!isNative) return Promise.resolve();
  const run = invoke<string[]>("sync_added_apps", { apps: toBackendEntries(addedApps.get()) })
    .then((missing) => {
      unavailableApps.set(missing);
    })
    .catch((err) => {
      console.error("Failed to sync added apps:", err);
    });
  syncPromise = run;
  return run;
}

export async function ensureAddedAppsSynced(): Promise<void> {
  if (!isNative) return;
  if (!syncPromise) {
    await syncAddedApps();
    return;
  }
  await syncPromise;
}

if (isNative) {
  void syncAddedApps();
}

export async function checkAddedAppsAvailability(): Promise<void> {
  if (!isNative || addedApps.get().length === 0) return;
  await ensureAddedAppsSynced();
  try {
    const missing = await invoke<string[]>("check_added_apps");
    unavailableApps.set(missing);
  } catch (err) {
    console.error("Failed to check added apps:", err);
  }
}

export async function pickAndAddApp(): Promise<AddAppOutcome> {
  if (!isNative) return { status: "cancelled" };

  holdOpen(true);
  try {
    const picked = await invoke<PickedAppResult | null>("pick_app_file");
    if (!picked) {
      return { status: "cancelled" };
    }

    const pickedTargetKey = dedupeKey(picked.target_path, picked.lnk_path);
    const pickedLnkKey = normalizeAppPath(picked.lnk_path);
    const existing = getMergedApps();
    const isDuplicate = existing.some((a) => {
      const existingKey = dedupeKey(a.target_path, a.lnk_path);
      if (pickedTargetKey && existingKey && pickedTargetKey === existingKey) return true;
      if (pickedLnkKey && normalizeAppPath(a.lnk_path) === pickedLnkKey) return true;
      return false;
    });
    if (isDuplicate) {
      return { status: "error", reason: "duplicate" };
    }

    const nextEntry: AddedApp = {
      id: picked.id,
      name: picked.name,
      targetPath: picked.target_path,
      lnkPath: picked.lnk_path,
      kind: picked.kind === "exe" ? "exe" : "lnk",
    };

    const nextList = [...addedApps.get(), nextEntry];
    const missing = await invoke<string[]>("sync_added_apps", { apps: toBackendEntries(nextList) });
    unavailableApps.set(missing);
    addedApps.set(nextList);

    return { status: "added", app: nextEntry };
  } catch (err) {
    if (err === "missing") return { status: "error", reason: "missing" };
    if (err === "unsupported") return { status: "error", reason: "unsupported" };
    console.error("Failed to add app:", err);
    return { status: "error", reason: "failed" };
  } finally {
    await new Promise<void>((resolve) => requestAnimationFrame(() => resolve()));
    if (!document.hasFocus()) {
      try {
        await invoke("keyboard_focus", { focus: true });
      } catch {
        // ignore
      }
      await new Promise<void>((resolve) => requestAnimationFrame(() => resolve()));
    }
    holdOpen(false);
  }
}

export function removeAddedApp(id: string) {
  if (!addedApps.get().some((a) => a.id === id)) return;
  addedApps.set((prev) => prev.filter((a) => a.id !== id));
  pinnedApps.set((prev) => prev.filter((p) => p !== id));
  recentApps.set((prev) => prev.filter((r) => r !== id));
  unavailableApps.set((prev) => prev.filter((u) => u !== id));
  void syncAddedApps();
}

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
  if (!isNative) return getMergedApps();
  const [list] = await Promise.all([
    invoke<IndexedAppEntry[]>("list_apps"),
    ensureAddedAppsSynced(),
  ]);
  appsStore.set(list);
  return getMergedApps();
}

export async function refreshApps(): Promise<AppEntry[]> {
  if (!isNative) return getMergedApps();
  const list = await invoke<IndexedAppEntry[]>("refresh_apps");
  if (list && Array.isArray(list) && list.length > 0) {
    appsStore.set(list);
    return getMergedApps();
  }
  const reRead = await invoke<IndexedAppEntry[]>("list_apps");
  appsStore.set(reRead);
  return getMergedApps();
}

let lastRefreshTime = 0;
const REFRESH_INTERVAL_MS = 60_000;

export async function checkFreshness(): Promise<void> {
  void checkAddedAppsAvailability();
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
  await ensureAddedAppsSynced();
  try {
    await invoke("launch_app", { id });
  } catch (err) {
    if (err === "missing" && addedApps.get().some((a) => a.id === id)) {
      unavailableApps.set((prev) => (prev.includes(id) ? prev : [...prev, id]));
    }
    throw err;
  }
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
