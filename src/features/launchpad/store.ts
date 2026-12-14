import { invoke } from "@tauri-apps/api/core";
import { createStore } from "../../lib/store";
import { holdOpen } from "../../notch/useNotchState";
import { isNative } from "../../platform/native";

export type LaunchpadKind = "exe" | "lnk" | "url";

export interface LaunchpadEntry {
  id: string;
  title: string;
  target: string;
  kind: LaunchpadKind;
  icon: string | null;
  sourceAppId?: string;
  group?: string;
  createdAt: number;
}

export interface PickedTarget {
  id: string;
  name: string;
  target_path: string;
  lnk_path: string;
  kind: string;
}

export const persistWarning = createStore(false);

export const launchpadEntries = createStore<LaunchpadEntry[]>([], {
  persist: "launchpad",
  onPersistError: () => persistWarning.set(true),
});

/** Session-only IDs of Launchpad entries whose target failed to launch as missing. */
export const unavailableLaunchpadIds = createStore<string[]>([]);

export type TargetSyntaxResult =
  | { valid: true; kind: LaunchpadKind; target: string }
  | { valid: false; reason: "empty" | "unsupported" };

/**
 * Validates typed Target syntax:
 * - http:// or https:// URL with a non-empty hostname and no whitespace/control characters
 * - Windows absolute/UNC file path ending in .exe or .lnk without shell metacharacters
 */
export function classifyTargetSyntax(raw: string): TargetSyntaxResult {
  const trimmed = raw.trim();
  if (!trimmed) return { valid: false, reason: "empty" };

  if (/^https?:\/\//i.test(trimmed)) {
    if (/[\s\u0000-\u001f]/.test(trimmed)) {
      return { valid: false, reason: "unsupported" };
    }
    try {
      const url = new URL(trimmed);
      if ((url.protocol === "http:" || url.protocol === "https:") && url.hostname.length > 0) {
        return { valid: true, kind: "url", target: trimmed };
      }
    } catch {
      return { valid: false, reason: "unsupported" };
    }
    return { valid: false, reason: "unsupported" };
  }

  if (/[|&;<>`"\n\r\u0000-\u001f]/.test(trimmed)) {
    return { valid: false, reason: "unsupported" };
  }

  const filePathMatch = /^(?:[a-zA-Z]:[\\/]|\\\\[^\\]+\\).+\.(exe|lnk)$/i.exec(trimmed);
  if (!filePathMatch) {
    return { valid: false, reason: "unsupported" };
  }

  const kind: LaunchpadKind = filePathMatch[1].toLowerCase() === "exe" ? "exe" : "lnk";
  return { valid: true, kind, target: trimmed };
}

function normalizeTargetKey(target: string, kind: LaunchpadKind): string {
  const trimmed = target.trim();
  if (kind === "url") {
    try {
      const u = new URL(trimmed);
      return `${u.protocol}//${u.host}${u.pathname}${u.search}${u.hash}`;
    } catch {
      return trimmed.toLowerCase();
    }
  }
  return trimmed.replace(/^\\\\\?\\/, "").replace(/\//g, "\\").toLowerCase();
}

export function isDuplicateLaunchpadEntry(
  title: string,
  target: string,
  kind: LaunchpadKind,
  excludeId?: string,
): boolean {
  const normTitle = title.trim().toLowerCase();
  const normTarget = normalizeTargetKey(target, kind);
  return launchpadEntries.get().some(
    (entry) =>
      entry.id !== excludeId &&
      entry.title.trim().toLowerCase() === normTitle &&
      normalizeTargetKey(entry.target, entry.kind) === normTarget,
  );
}

export async function checkLaunchpadTargetExists(path: string): Promise<boolean> {
  if (!isNative) return true;
  try {
    return await invoke<boolean>("check_launchpad_target", { path });
  } catch {
    return false;
  }
}

export async function fetchPathIcon(path: string): Promise<string | null> {
  if (!isNative || !path.trim()) return null;
  try {
    return await invoke<string | null>("get_path_icon", { path });
  } catch {
    return null;
  }
}

async function withModalHold<T>(fn: () => Promise<T>): Promise<T> {
  holdOpen(true);
  try {
    return await fn();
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

export async function pickLaunchpadTarget(): Promise<PickedTarget | null> {
  if (!isNative) return null;
  return withModalHold(() => invoke<PickedTarget | null>("pick_launchpad_target"));
}

export async function pickLaunchpadIcon(): Promise<string | null> {
  if (!isNative) return null;
  return withModalHold(() => invoke<string | null>("pick_launchpad_icon"));
}

export function addLaunchpadEntry(input: Omit<LaunchpadEntry, "id" | "createdAt">): LaunchpadEntry {
  persistWarning.set(false);
  const id =
    typeof crypto !== "undefined" && typeof crypto.randomUUID === "function"
      ? crypto.randomUUID()
      : `${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 8)}`;

  const entry: LaunchpadEntry = {
    ...input,
    id,
    createdAt: Date.now(),
  };

  launchpadEntries.set((prev) => [...prev, entry]);
  return entry;
}

export function updateLaunchpadEntry(
  id: string,
  input: Omit<LaunchpadEntry, "id" | "createdAt">,
): LaunchpadEntry | null {
  persistWarning.set(false);
  let updated: LaunchpadEntry | null = null;
  launchpadEntries.set((prev) =>
    prev.map((entry) => {
      if (entry.id !== id) return entry;
      updated = {
        id: entry.id,
        createdAt: entry.createdAt,
        title: input.title,
        target: input.target,
        kind: input.kind,
        icon: input.icon,
        ...(input.sourceAppId ? { sourceAppId: input.sourceAppId } : {}),
        ...(input.group ? { group: input.group } : {}),
      };
      return updated;
    }),
  );
  unavailableLaunchpadIds.set((prev) => prev.filter((u) => u !== id));
  return updated;
}

export function removeLaunchpadEntry(id: string) {
  launchpadEntries.set((prev) => prev.filter((e) => e.id !== id));
  unavailableLaunchpadIds.set((prev) => prev.filter((u) => u !== id));
}

export function reorderLaunchpadEntries(orderedIds: string[]) {
  launchpadEntries.set((prev) => {
    const byId = new Map(prev.map((entry) => [entry.id, entry]));
    const next: LaunchpadEntry[] = [];
    for (const id of orderedIds) {
      const entry = byId.get(id);
      if (entry) {
        next.push(entry);
        byId.delete(id);
      }
    }
    for (const remaining of byId.values()) {
      next.push(remaining);
    }
    return next;
  });
}

export async function launchLaunchpadEntry(entry: LaunchpadEntry): Promise<void> {
  if (!isNative) return;
  try {
    await invoke("launch_target", { target: entry.target, kind: entry.kind });
    unavailableLaunchpadIds.set((prev) => prev.filter((u) => u !== entry.id));
  } catch (err) {
    if (err === "missing") {
      unavailableLaunchpadIds.set((prev) => (prev.includes(entry.id) ? prev : [...prev, entry.id]));
    }
    throw err;
  }
}

export async function launchLaunchpadEntryAdmin(entry: LaunchpadEntry): Promise<boolean> {
  if (entry.kind === "url") throw "unsupported";
  if (!isNative) return true;

  holdOpen(true);
  let launched = false;
  try {
    launched = await invoke<boolean>("launch_target_admin", {
      target: entry.target,
      kind: entry.kind,
    });
    if (launched) {
      unavailableLaunchpadIds.set((prev) => prev.filter((u) => u !== entry.id));
    }
    return launched;
  } catch (err) {
    if (err === "missing") {
      unavailableLaunchpadIds.set((prev) => (prev.includes(entry.id) ? prev : [...prev, entry.id]));
    }
    throw err;
  } finally {
    if (!launched) {
      await new Promise<void>((resolve) => requestAnimationFrame(() => resolve()));
      if (!document.hasFocus()) {
        try {
          await invoke("keyboard_focus", { focus: true });
        } catch {
          // ignore
        }
        await new Promise<void>((resolve) => requestAnimationFrame(() => resolve()));
      }
    }
    holdOpen(false);
  }
}
