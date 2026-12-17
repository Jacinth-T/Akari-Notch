import { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { isNative } from "../../platform/native";
import { livePosition, type NowPlaying } from "../../platform/media";

/** Switch lyric lines this many seconds early to tune perceived sync. */
export const LYRICS_LEAD_SEC = 0;

const FETCH_DEBOUNCE_MS = 300;

export interface LyricLine {
  time: number;
  text: string;
  romanized?: boolean;
}

/** Returns the index of the active lyric line at `position` seconds, or -1 before the first line. */
export function activeLyricIndex(lines: LyricLine[], position: number): number {
  for (let i = lines.length - 1; i >= 0; i--) {
    if (position >= lines[i].time - LYRICS_LEAD_SEC) return i;
  }
  return -1;
}

export interface ActiveLyric {
  /** Stable per-track-and-line key so repeated identical lines still animate. */
  key: string;
  text: string;
  romanized: boolean;
  /** Time until the next line in seconds (4 s fallback for the last line). */
  duration: number;
}

export interface LyricsResult {
  hasLyrics: boolean;
  active: ActiveLyric | null;
}

/**
 * Fetches and syncs LRC lines for the currently playing track while mounted and enabled.
 * Schedules one timeout to the next line boundary rather than polling.
 */
export function useLyrics(np: NowPlaying | null, enabled: boolean): LyricsResult {
  const [lines, setLines] = useState<LyricLine[] | null>(null);
  const [activeIndex, setActiveIndex] = useState(-1);
  const genRef = useRef(0);

  const title = np?.title ?? "";
  const artist = np?.artist ?? "";
  const duration = np?.duration ?? 0;
  const durKey = duration > 0 ? Math.max(1, Math.round(duration)) : 0;

  useEffect(() => {
    const gen = ++genRef.current;
    setLines(null);
    setActiveIndex(-1);

    if (!enabled || !isNative || !title || durKey <= 0) return;

    const debounceId = window.setTimeout(() => {
      void invoke<LyricLine[] | null>("lyrics_get", { title, artist, duration })
        .then((result) => {
          if (genRef.current === gen) setLines(result);
        })
        .catch(() => {
          if (genRef.current === gen) setLines(null);
        });
    }, FETCH_DEBOUNCE_MS);

    return () => {
      genRef.current++;
      window.clearTimeout(debounceId);
    };
  }, [enabled, title, artist, durKey]);

  const npRef = useRef(np);
  npRef.current = np;

  useEffect(() => {
    if (!enabled || !lines || lines.length === 0 || !npRef.current) {
      setActiveIndex(-1);
      return;
    }

    let timeoutId: number | undefined;

    const sync = () => {
      const current = npRef.current;
      if (!current) {
        setActiveIndex(-1);
        return;
      }
      const pos = livePosition(current);
      const idx = activeLyricIndex(lines, pos);
      setActiveIndex(idx);

      if (!current.isPlaying) return;
      const nextIdx = idx + 1;
      if (nextIdx >= lines.length) return;

      const nextAt = lines[nextIdx].time - LYRICS_LEAD_SEC;
      const delayMs = Math.max(1, Math.ceil((nextAt - pos) * 1000));
      timeoutId = window.setTimeout(sync, delayMs);
    };

    sync();
    return () => {
      if (timeoutId !== undefined) window.clearTimeout(timeoutId);
    };
  }, [enabled, lines, np?.position, np?.isPlaying, np?.updatedAt]);

const LAST_LINE_DURATION_S = 4;

  const hasLyrics = Boolean(enabled && lines && lines.length > 0);
  if (!hasLyrics || activeIndex < 0) return { hasLyrics, active: null };
  const line = lines![activeIndex];
  const nextLine = lines![activeIndex + 1];
  const lineDuration = nextLine ? Math.max(0, nextLine.time - line.time) : LAST_LINE_DURATION_S;
  return {
    hasLyrics,
    active: line?.text
      ? {
          key: `${genRef.current}:${activeIndex}`,
          text: line.text,
          romanized: Boolean(line.romanized),
          duration: lineDuration,
        }
      : null,
  };
}
