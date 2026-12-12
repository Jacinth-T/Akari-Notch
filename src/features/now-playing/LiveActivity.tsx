import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { AnimatePresence, motion } from "motion/react";
import { MusicNoteSimple } from "@phosphor-icons/react";
import { artwork as artworkSwap, content } from "../../design/motion";
import { useSmoothArtwork } from "./artwork";
import type { NowPlaying } from "../../platform/media";
import { Equalizer } from "./Equalizer";
import { NotchClockTime } from "../../notch/NotchClock";
import { LiveEdge } from "../../notch/liveEdges";
import { settings } from "../../settings/store";

const MARQUEE_GAP = 32;
const MARQUEE_PAUSE_S = 1;
const MARQUEE_SPEED_PX_S = 28;
const EDGE_MASK = "linear-gradient(90deg, transparent, #000 8px, #000 calc(100% - 8px), transparent)";

/**
 * Closed notch while music plays:
 * - clockWhileMusic OFF: cover on the left, "Title • Artist" centered or scrolling in the middle, equalizer on the right.
 * - clockWhileMusic ON: cover + truncated title on the left/middle, clock on the right.
 */
export function LiveActivity({ np }: { np: NowPlaying }) {
  const clockWhileMusic = settings.use().clockWhileMusic;
  const title = np.title.trim();
  const artist = np.artist.trim();
  const fullText = title && artist ? `${title} • ${artist}` : title || artist;

  return (
    <motion.div
      className="absolute inset-0 flex items-center justify-between px-[9px]"
      initial={{ opacity: 0, filter: "blur(4px)" }}
      animate={{ opacity: 1, filter: "blur(0px)", transition: content.enter }}
      exit={{ opacity: 0, filter: "blur(4px)", transition: content.exit }}
    >
      <LiveEdge side="left">
        <LiveArtwork artwork={np.artwork} />
      </LiveEdge>
      {clockWhileMusic ? (
        <span className="min-w-0 flex-1 truncate pl-[6px] pr-[8px] text-caption font-medium text-label select-none">
          {title}
        </span>
      ) : (
        <MarqueeText text={fullText} />
      )}
      <LiveEdge side="right">
        {clockWhileMusic ? <NotchClockTime /> : <Equalizer playing={np.isPlaying} />}
      </LiveEdge>
    </motion.div>
  );
}

function useReducedMotion(): boolean {
  const [reduced, setReduced] = useState(() => matchMedia("(prefers-reduced-motion: reduce)").matches);
  useEffect(() => {
    const mq = matchMedia("(prefers-reduced-motion: reduce)");
    const onChange = () => setReduced(mq.matches);
    mq.addEventListener("change", onChange);
    return () => mq.removeEventListener("change", onChange);
  }, []);
  return reduced;
}

/**
 * Centered single-line track label that stays static while it fits, scrolls smoothly
 * with a 1 s initial hold and edge fade when overflowing, and falls back to an ellipsis
 * under prefers-reduced-motion.
 */
function MarqueeText({ text }: { text: string }) {
  const reducedMotion = useReducedMotion();
  const viewportRef = useRef<HTMLDivElement>(null);
  const trackRef = useRef<HTMLDivElement>(null);
  const measureRef = useRef<HTMLSpanElement>(null);
  const [overflow, setOverflow] = useState<{ active: boolean; distance: number }>({ active: false, distance: 0 });

  useLayoutEffect(() => {
    if (reducedMotion || !text) {
      setOverflow((prev) => (prev.active ? { active: false, distance: 0 } : prev));
      return;
    }
    const viewport = viewportRef.current;
    const measure = measureRef.current;
    if (!viewport || !measure) return;

    const sync = () => {
      const vw = viewport.clientWidth;
      const tw = measure.getBoundingClientRect().width;
      const active = vw > 0 && tw > vw + 0.5;
      const distance = active ? tw + MARQUEE_GAP : 0;
      setOverflow((prev) => (prev.active === active && prev.distance === distance ? prev : { active, distance }));
    };

    sync();
    const ro = new ResizeObserver(sync);
    ro.observe(viewport);
    ro.observe(measure);
    return () => ro.disconnect();
  }, [text, reducedMotion]);

  useLayoutEffect(() => {
    const track = trackRef.current;
    if (!track || !overflow.active || overflow.distance <= 0 || reducedMotion) return;

    const scrollS = overflow.distance / MARQUEE_SPEED_PX_S;
    const totalS = MARQUEE_PAUSE_S + scrollS;
    const pauseOffset = MARQUEE_PAUSE_S / totalS;

    const anim = track.animate(
      [
        { transform: "translateX(0px)", offset: 0 },
        { transform: "translateX(0px)", offset: pauseOffset },
        { transform: `translateX(${-overflow.distance}px)`, offset: 1 },
      ],
      { duration: totalS * 1000, iterations: Infinity, easing: "linear" },
    );
    return () => anim.cancel();
  }, [text, overflow.active, overflow.distance, reducedMotion]);

  if (!text) return <div className="min-w-0 flex-1" />;

  if (reducedMotion) {
    return (
      <div className="mr-[4px] min-w-0 flex-1 overflow-hidden px-[8px]">
        <div className="truncate text-center text-caption font-medium text-label select-none">
          {text}
        </div>
      </div>
    );
  }

  const scrolling = overflow.active;

  return (
    <div
      className="mr-[4px] min-w-0 flex-1 overflow-hidden px-[8px]"
      style={{ maskImage: scrolling ? EDGE_MASK : undefined }}
    >
      <div ref={viewportRef} className="w-full">
        <div
          ref={trackRef}
          className={scrolling ? "flex w-max items-center" : "flex w-full justify-center"}
          style={scrolling ? { gap: MARQUEE_GAP } : undefined}
        >
          <span ref={measureRef} className="shrink-0 whitespace-nowrap text-caption font-medium text-label select-none">
            {text}
          </span>
          {scrolling && (
            <span aria-hidden className="shrink-0 whitespace-nowrap text-caption font-medium text-label select-none">
              {text}
            </span>
          )}
        </div>
      </div>
    </div>
  );
}

/**
 * Track or app change: the new cover (already decoded) fades in on top of the old one
 * with a blur bridge, the old one leaves a beat later. No cut, no gap, same calm
 * pace as the accent color of the equalizer.
 */
function LiveArtwork({ artwork: src }: { artwork: string | null }) {
  const artwork = useSmoothArtwork(src);
  return (
    <div className="relative size-5 shrink-0">
      <AnimatePresence initial={false}>
        <motion.div
          key={artwork ?? "placeholder"}
          className="absolute inset-0 flex items-center justify-center"
          initial={{ opacity: 0, transform: "scale(0.94)", filter: "blur(3px)" }}
          animate={{ opacity: 1, transform: "scale(1)", filter: "blur(0px)", transition: artworkSwap.enter }}
          exit={{ opacity: 0, filter: "blur(2px)", transition: artworkSwap.exit }}
        >
          {artwork ? (
            <img src={artwork} alt="" draggable={false} className="size-5 rounded-[5px] object-cover" />
          ) : (
            <MusicNoteSimple size={15} weight="fill" className="text-accent" />
          )}
        </motion.div>
      </AnimatePresence>
    </div>
  );
}
