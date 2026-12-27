import { createStore } from "../../lib/store";
import { fetchPrivacy, type PrivacyState } from "../../platform/services";
import { settings, updateSettings } from "../../settings/store";

/*
 * Mic/camera/screen use, polled once for the privacy dots and the presentation mode.
 * Only runs while one of them needs it.
 */
const POLL_MS = 1500;

export const privacy = createStore<PrivacyState>({ mic: false, camera: false, screen: false });

/** "Off for now" during an auto-detected recording; resets when the recording ends. */
const snoozed = createStore(false);

let poll: number | undefined;
let pollKey = "";

function syncPolling() {
  const s = settings.get();
  const micCamera = s.privacyDots;
  // Red dot in PrivacyDots/NotchClock also uses screen when privacyDots is on.
  const screen = s.privacyDots || s.presentation.auto;
  const needed = micCamera || screen;
  const key = `${micCamera}|${screen}`;
  if (!needed) {
    if (poll !== undefined) {
      window.clearInterval(poll);
      poll = undefined;
      pollKey = "";
      snoozed.set(false);
      privacy.set({ mic: false, camera: false, screen: false });
    }
    return;
  }
  if (poll !== undefined && pollKey === key) return;
  if (poll !== undefined) window.clearInterval(poll);
  pollKey = key;
  const load = () =>
    void fetchPrivacy({ micCamera, screen }).then((next) => {
      if (pollKey !== key) return;
      const prev = privacy.get();
      if (prev.mic === next.mic && prev.camera === next.camera && prev.screen === next.screen) return;
      if (!next.screen) snoozed.set(false);
      privacy.set(next);
    });
  load();
  poll = window.setInterval(load, POLL_MS);
}
settings.subscribe(syncPolling);
syncPolling();

function isPresenting(manual: boolean, auto: boolean, screen: boolean, off: boolean): boolean {
  return manual || (auto && screen && !off);
}

/**
 * Presentation mode: hides clipboard previews, balances and the vault.
 * On by hand, or automatically while the screen is recorded or shared.
 */
export function usePresenting(): boolean {
  const { manual, auto } = settings.use().presentation;
  const { screen } = privacy.use();
  const off = snoozed.use();
  return isPresenting(manual, auto, screen, off);
}

/** One switch for both cases: during an auto-detected recording "off" only lasts until it ends. */
export function togglePresentation() {
  const { manual, auto } = settings.get().presentation;
  const { screen } = privacy.get();
  if (isPresenting(manual, auto, screen, snoozed.get())) {
    if (manual) updateSettings((s) => ({ presentation: { ...s.presentation, manual: false } }));
    if (auto && screen) snoozed.set(true);
  } else {
    snoozed.set(false);
    updateSettings((s) => ({ presentation: { ...s.presentation, manual: true } }));
  }
}
