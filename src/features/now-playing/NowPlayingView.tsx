import { useEffect, useRef, useState } from "react";
import { AnimatePresence, motion, useMotionValue, useTransform } from "motion/react";
import { ArrowUpRight, MusicNoteSimple, Pause, Play, SkipBack, SkipForward } from "@phosphor-icons/react";
import { artwork as artworkSwap, content, fade, lyricsRoll, springs } from "../../design/motion";
import { useSmoothArtwork } from "./artwork";
import { useLyrics } from "./lyrics";
import { LyricScroll } from "./LyricScroll";
import { TitleMarquee } from "./TitleMarquee";
import { livePosition, media, useNowPlaying, type NowPlaying } from "../../platform/media";
import { settings } from "../../settings/store";
import { holdOpen } from "../../notch/useNotchState";
import { requestSize } from "../../notch/size";
import { findTab } from "../../notch/tabs";
import { MIXER_MAX_ROWS, MIXER_ROW, MixerList, MixerToggle, useMixer } from "./Mixer";
import { Equalizer } from "./Equalizer";

/** Body line-height (18 px) + vertical clearance (8 px) inside the 28 px bottom row. */
const LYRICS_BOX_H = 18 + 8;
/** Vertical roll distance in px (matches clip box height so lines clear the edge). */
const ROLL = LYRICS_BOX_H;
/** 1 = new line enters from below and old line exits upward; -1 reverses both. */
const LYRICS_ROLL_DIR = 1;

/*
 * Compact layout (base height 212 px: 36 header + 128 body + 48 dock):
 *   [Cover] Title / Artist   [⏮ ⏯ ⏭] [EQ]     ← cover+title opens the playing app
 *   0:52 ━━━━━━━━━━━━━━━━━━━━━━━━━━━━━ -3:10
 *   Lyrics     centred lyric line         [⌄]
 *   (mixer list, the notch grows down)
 */
export function NowPlayingView() {
  const np = useNowPlaying();
  const showLyrics = settings.use().showLyrics;
  const { hasLyrics, active: lyric } = useLyrics(np, showLyrics);
  const [mixerOpen, setMixerOpen] = useState(false);
  const mix = useMixer(mixerOpen, np?.appId);
  const source = mix.source?.name;

  // The mixer grows the notch by its rows (at most MIXER_MAX_ROWS, then it scrolls).
  const rows = Math.min(MIXER_MAX_ROWS, (mix.system ? 1 : 0) + Math.max(1, mix.apps.length));
  useEffect(() => {
    if (!mixerOpen || !np) return requestSize("media", null);
    const base = findTab("media")!.size;
    requestSize("media", { w: base.w, h: base.h + rows * MIXER_ROW + 14 });
  }, [mixerOpen, rows, !!np]);
  useEffect(() => () => requestSize("media", null), []);

  if (!np) return <Empty />;

  return (
    <div className="flex h-full flex-col px-5 pt-1">
      <div className="flex items-center gap-3">
        <button
          onClick={() => void media.openSource()}
          title={source ? `Open in ${source}` : "Open app"}
          className="group/source pressable flex min-w-0 flex-1 items-center gap-3 rounded-[12px] text-left"
        >
          <Artwork np={np} />
          <div className="relative min-w-0 flex-1">
            <AnimatePresence mode="popLayout" initial={false}>
              <motion.div
                key={np.title}
                initial={{ opacity: 0, filter: "blur(4px)" }}
                animate={{ opacity: 1, filter: "blur(0px)", transition: content.enter }}
                exit={{ opacity: 0, filter: "blur(4px)", transition: content.exit }}
              >
                <TitleMarquee text={np.title} className="text-title font-semibold" />
                <TitleMarquee text={np.artist} className="text-body text-label-2" />
              </motion.div>
            </AnimatePresence>
          </div>
        </button>
        <Controls playing={np.isPlaying} />
        <Equalizer playing={np.isPlaying} height={16} />
      </div>
      <Progress np={np} />
      <div className="mt-2 grid h-7 grid-cols-[64px_minmax(0,1fr)_64px] items-center gap-2.5">
        <div className="relative min-w-0">
          <AnimatePresence mode="popLayout" initial={false}>
            <motion.div
              key={showLyrics && hasLyrics ? "lyrics" : "mixer"}
              className="whitespace-nowrap text-footnote leading-5 text-label-2"
              initial={{ opacity: 0 }}
              animate={{ opacity: 1, transition: fade }}
              exit={{ opacity: 0, transition: fade }}
            >
              {showLyrics && hasLyrics ? "Lyrics" : "Mixer"}
            </motion.div>
          </AnimatePresence>
        </div>
        <div className="relative min-w-0 overflow-hidden" style={{ height: LYRICS_BOX_H }}>
          {showLyrics && hasLyrics && (
            <AnimatePresence mode="popLayout" initial={false}>
              {lyric && (
                <motion.div
                  key={lyric.key}
                  className="flex h-full w-full items-center"
                  initial={{ y: ROLL * LYRICS_ROLL_DIR, opacity: 0 }}
                  animate={{ y: 0, opacity: 1, transition: lyricsRoll }}
                  exit={{ y: -ROLL * LYRICS_ROLL_DIR, opacity: 0, transition: lyricsRoll }}
                >
                  <LyricScroll
                    text={lyric.text}
                    duration={lyric.duration}
                    playing={np.isPlaying}
                    romanized={lyric.romanized}
                  />
                </motion.div>
              )}
            </AnimatePresence>
          )}
        </div>
        <div className="justify-self-end">
          <MixerToggle open={mixerOpen} onToggle={() => setMixerOpen((o) => !o)} />
        </div>
      </div>
      <AnimatePresence>{mixerOpen && <MixerList key="mixer" data={mix} />}</AnimatePresence>
    </div>
  );
}

/** Shared with the overview: clicking the activity flies the cover here. */
export const ARTWORK_LAYOUT_ID = "now-playing-artwork";

function Artwork({ np }: { np: NowPlaying }) {
  const artwork = useSmoothArtwork(np.artwork);
  return (
    // Outer wrapper flies (layout), inner one scales on pause; separate so they don't fight over transform.
    <motion.div layoutId={ARTWORK_LAYOUT_ID} transition={springs.morph} className="size-14 shrink-0">
      {/* Paused: the cover shrinks back slightly and dims, like Apple Music. */}
      <motion.div
        className="relative size-14 shrink-0"
        initial={false}
        animate={{ transform: np.isPlaying ? "scale(1)" : "scale(0.9)" }}
        transition={springs.snappy}
      >
        <AnimatePresence initial={false}>
          {artwork ? (
            <motion.img
              key={artwork}
              src={artwork}
              alt=""
              draggable={false}
              className="absolute inset-0 size-full rounded-[12px] object-cover"
              initial={{ opacity: 0, filter: "blur(4px)" }}
              animate={{ opacity: 1, filter: "blur(0px)", transition: artworkSwap.enter }}
              exit={{ opacity: 0, transition: artworkSwap.exit }}
            />
          ) : (
            // No cover (some browser players): a calm placeholder instead of a gap.
            <motion.div
              key="placeholder"
              className="absolute inset-0 flex items-center justify-center rounded-[12px] bg-fill-2 text-label-3"
              initial={{ opacity: 0 }}
              animate={{ opacity: 1, transition: artworkSwap.enter }}
              exit={{ opacity: 0, transition: artworkSwap.exit }}
            >
              <MusicNoteSimple size={22} weight="fill" />
            </motion.div>
          )}
        </AnimatePresence>
        <motion.div
          className="pointer-events-none absolute inset-0 rounded-[12px]"
          initial={false}
          animate={{ backgroundColor: np.isPlaying ? "rgb(0 0 0 / 0)" : "rgb(0 0 0 / 0.35)" }}
          transition={{ duration: 0.25 }}
        />
        {/* Hover: hint that a click opens the app. */}
        <span className="pointer-events-none absolute inset-0 flex items-center justify-center rounded-[12px] bg-black/45 text-label opacity-0 transition-opacity duration-150 group-hover/source:opacity-100">
          <ArrowUpRight size={20} weight="bold" />
        </span>
      </motion.div>
    </motion.div>
  );
}

/** Cap progress bar frame updates to ~30 fps (~33 ms); 31 ms avoids 60 Hz jitter dropping to 20 fps. */
const PROGRESS_FRAME_MS = 31;

/**
 * Progress + seeking. Drag or click to jump; while grabbed the bar gets thicker and
 * brighter and the times show the target (like Apple Music).
 * The seek only happens on release, one seek per gesture.
 */
function Progress({ np }: { np: NowPlaying }) {
  const track = useRef<HTMLDivElement>(null);
  // Target position (0..1) while dragging; ref for the frame loop, state for the times.
  const scrubRef = useRef<number | null>(null);
  const [scrub, setScrub] = useState<number | null>(null);
  const [hover, setHover] = useState(false);
  const npRef = useRef(np);
  npRef.current = np;

  const ratio = () => {
    const n = npRef.current;
    return scrubRef.current ?? (n.duration > 0 ? livePosition(n) / n.duration : 0);
  };
  const progress = useMotionValue(ratio());
  const running = np.isPlaying && np.duration > 0;
  useEffect(() => {
    progress.set(ratio());
    if (!running) return;
    let frame = 0;
    let last = performance.now();
    const step = (now: number) => {
      if (now - last >= PROGRESS_FRAME_MS) {
        last = now;
        progress.set(ratio());
      }
      frame = requestAnimationFrame(step);
    };
    frame = requestAnimationFrame(step);
    return () => cancelAnimationFrame(frame);
  }, [running, np.position, np.duration, np.updatedAt, np.title, progress]);
  // Translate instead of stretch: no distorted round end, no raster artifacts while seeking.
  const transform = useTransform(progress, (p) => `translateX(${((p - 1) * 100).toFixed(3)}%)`);

  const [, tick] = useState(0);
  useEffect(() => {
    if (!running) return;
    const id = setInterval(() => tick((n) => n + 1), 1000);
    return () => clearInterval(id);
  }, [running]);

  // Unknown duration (live stream): keep the row as a placeholder so nothing jumps.
  if (np.duration <= 0) return <div className="mt-3.5 h-[14px]" />;

  const pos = scrub !== null ? scrub * np.duration : livePosition(np);
  const active = scrub !== null || (hover && np.canSeek);

  const at = (clientX: number) => {
    const r = track.current!.getBoundingClientRect();
    return Math.min(1, Math.max(0, (clientX - r.left) / r.width));
  };
  const move = (clientX: number) => {
    scrubRef.current = at(clientX);
    progress.set(scrubRef.current);
    setScrub(scrubRef.current);
  };
  const end = (commit: boolean) => {
    if (scrubRef.current === null) return;
    const target = scrubRef.current;
    scrubRef.current = null;
    if (commit) {
      progress.set(target);
      media.seek(target * np.duration);
    } else {
      progress.set(ratio());
    }
    setScrub(null);
    holdOpen(false);
  };

  return (
    <div className="mt-3.5 flex items-center gap-2.5">
      <span className={`tabular w-9 text-caption font-medium transition-colors duration-150 ${scrub !== null ? "text-label" : "text-label-3"}`}>
        {format(pos)}
      </span>
      {/* Hit area taller than the bar so it's easy to grab. */}
      <div
        ref={track}
        className={`relative flex h-4 flex-1 items-center ${np.canSeek ? "touch-none" : ""}`}
        onPointerEnter={() => setHover(true)}
        onPointerLeave={() => setHover(false)}
        onPointerDown={(e) => {
          if (!np.canSeek || e.button !== 0) return;
          e.currentTarget.setPointerCapture(e.pointerId);
          holdOpen(true);
          move(e.clientX);
        }}
        onPointerMove={(e) => scrubRef.current !== null && move(e.clientX)}
        onPointerUp={() => end(true)}
        onPointerCancel={() => end(false)}
        onLostPointerCapture={() => end(true)}
      >
        <div
          className={`relative w-full overflow-hidden rounded-full bg-fill-2 transition-[height] duration-150 ease-out ${active ? "h-[9px]" : "h-[5px]"}`}
        >
          <motion.div
            className={`absolute inset-0 rounded-full transition-colors duration-150 ${active ? "bg-label" : "bg-label-2"}`}
            style={{ transform }}
          />
        </div>
      </div>
      <span className={`tabular w-9 text-right text-caption font-medium transition-colors duration-150 ${scrub !== null ? "text-label" : "text-label-3"}`}>
        -{format(np.duration - pos)}
      </span>
    </div>
  );
}

function Controls({ playing }: { playing: boolean }) {
  return (
    <div className="flex shrink-0 items-center gap-1">
      <IconButton label="Previous" onClick={media.previous}>
        <SkipBack size={16} weight="fill" />
      </IconButton>
      <IconButton size="md" label={playing ? "Pause" : "Play"} onClick={media.toggle}>
        <AnimatePresence mode="popLayout" initial={false}>
          <motion.span
            key={playing ? "pause" : "play"}
            className="flex"
            initial={{ opacity: 0, transform: "scale(0.6)", filter: "blur(3px)" }}
            animate={{ opacity: 1, transform: "scale(1)", filter: "blur(0px)" }}
            exit={{ opacity: 0, transform: "scale(0.6)", filter: "blur(3px)" }}
            transition={{ duration: 0.16, ease: [0.23, 1, 0.32, 1] }}
          >
            {playing ? <Pause size={20} weight="fill" /> : <Play size={20} weight="fill" />}
          </motion.span>
        </AnimatePresence>
      </IconButton>
      <IconButton label="Next" onClick={media.next}>
        <SkipForward size={16} weight="fill" />
      </IconButton>
    </div>
  );
}

function IconButton(props: { label: string; size?: "sm" | "md"; onClick: () => void; children: React.ReactNode }) {
  return (
    <button
      aria-label={props.label}
      onClick={props.onClick}
      className={`pressable pressable-fill flex items-center justify-center rounded-full text-label ${
        props.size === "md" ? "size-9" : "size-8"
      }`}
    >
      {props.children}
    </button>
  );
}

function Empty() {
  return (
    <div className="flex h-full items-center justify-center font-heading text-body text-label-3">Nothing playing</div>
  );
}

function format(seconds: number): string {
  const s = Math.max(0, Math.floor(seconds));
  return `${Math.floor(s / 60)}:${String(s % 60).padStart(2, "0")}`;
}
