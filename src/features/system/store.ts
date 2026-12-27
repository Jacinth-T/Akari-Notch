import { useEffect } from "react";
import { createStore } from "../../lib/store";
import { fetchSystem, type SystemStats } from "../../platform/services";

export interface SystemState {
  stats: SystemStats | null;
}

/**
 * Live system metrics shared by the Hardware tab and gaming mode.
 * No background polling: only polls once a second while at least one consumer
 * is mounted. ICMP ping is only requested while a ping consumer is mounted.
 */
export const system = createStore<SystemState>({ stats: null });

const POLL_MS = 1000;

let timer: ReturnType<typeof setInterval> | null = null;
let timerPing = false;
let pollGen = 0;
/** Mounted views requesting stats (GPU/CPU/RAM) and ping. */
const shown = createStore({ gpu: 0, ping: 0 });

function poll() {
  const { gpu, ping } = shown.get();
  if (gpu <= 0 && ping <= 0) return;
  const needPing = ping > 0;
  const gen = pollGen;
  void fetchSystem(true, needPing).then((next) => {
    if (gen !== pollGen) return;
    system.set({ stats: next });
  });
}

function apply() {
  const { gpu, ping } = shown.get();
  const active = gpu > 0 || ping > 0;
  const needPing = ping > 0;
  if (!active) {
    pollGen++;
    if (timer) clearInterval(timer);
    timer = null;
    timerPing = false;
    return;
  }
  if (timer && timerPing === needPing) return;
  pollGen++;
  if (timer) clearInterval(timer);
  // Fetch immediately when a consumer mounts or ping turns on/off.
  timerPing = needPing;
  poll();
  timer = setInterval(poll, POLL_MS);
}

export function startSystemPolling() {
  apply();
  shown.subscribe(apply);
}

/** Poll live stats once a second while mounted. Pass `{ ping: false }` when ping is not displayed. */
export function useSystemShown(opts?: { ping?: boolean }) {
  const needPing = opts?.ping ?? true;
  useEffect(() => {
    shown.set((s) => ({ gpu: s.gpu + 1, ping: s.ping + (needPing ? 1 : 0) }));
    return () => shown.set((s) => ({ gpu: s.gpu - 1, ping: s.ping - (needPing ? 1 : 0) }));
  }, [needPing]);
}
