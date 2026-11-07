import { createStore } from "./store";
import { updater } from "../platform/services";

type Phase = "idle" | "checking" | "current" | "available" | "downloading" | "error";

export const update = createStore<{
  current: string | null;
  phase: Phase;
  /** New version, if available. */
  version: string | null;
  progress: number;
  checkedAt: number | null;
}>({ current: null, phase: "idle", version: null, progress: 0, checkedAt: null });

export async function checkForUpdate() {
  // No-op: automatic updates disabled
}

export async function installUpdate() {
  // No-op: automatic updates disabled
}

/** Sets current version from the native app on start. */
export function startUpdateWatch() {
  void updater.current().then((current) => update.set((s) => ({ ...s, current })));
}
