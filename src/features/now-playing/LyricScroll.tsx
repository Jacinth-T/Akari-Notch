import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { useReducedMotion } from "motion/react";

/** Start horizontal scroll after the 0.44 s vertical roll finishes settling. */
const START_DELAY_S = 0.6;
/** End scroll slightly before the next lyric line arrives. */
const END_BUFFER_S = 0.3;
/** Minimum remaining window required to bother scrolling; shorter lines truncate. */
const MIN_AVAILABLE_S = 0.8;
const SCROLL_SPEED_PX_S = 40;

const MASK_RIGHT = "linear-gradient(90deg, #000 0, #000 calc(100% - 8px), transparent)";
const MASK_BOTH = "linear-gradient(90deg, transparent, #000 8px, #000 calc(100% - 8px), transparent)";
const MASK_LEFT = "linear-gradient(90deg, transparent, #000 8px, #000 100%)";

type Edge = "none" | "start" | "middle" | "end";

const EDGE_MASKS: Record<Edge, string | undefined> = {
  none: undefined,
  start: MASK_RIGHT,
  middle: MASK_BOTH,
  end: MASK_LEFT,
};

/**
 * Single-line lyric display that centers short lines and smoothly scrolls overflowing
 * lines horizontally once after the vertical roll settles, pausing when playback pauses.
 */
export function LyricScroll(props: {
  text: string;
  duration: number;
  playing: boolean;
  romanized: boolean;
}) {
  const reducedMotion = Boolean(useReducedMotion());
  const viewportRef = useRef<HTMLDivElement>(null);
  const measureRef = useRef<HTMLSpanElement>(null);
  const scrollRef = useRef<HTMLSpanElement>(null);
  const animRef = useRef<Animation | null>(null);
  const [overflowPx, setOverflowPx] = useState(0);
  const [edge, setEdge] = useState<Edge>("none");

  const available = props.duration - START_DELAY_S - END_BUFFER_S;
  const canScroll = !reducedMotion && overflowPx > 0.5 && available >= MIN_AVAILABLE_S;

  useLayoutEffect(() => {
    if (reducedMotion || !props.text) {
      setOverflowPx(0);
      return;
    }
    const viewport = viewportRef.current;
    const measure = measureRef.current;
    if (!viewport || !measure) return;

    const sync = () => {
      const vw = viewport.getBoundingClientRect().width;
      const tw = measure.getBoundingClientRect().width;
      const raw = vw > 0 ? tw - vw : 0;
      const diff = raw > 0.5 ? Math.ceil(raw) : 0;
      setOverflowPx((prev) => (prev === diff ? prev : diff));
    };

    sync();
    const ro = new ResizeObserver(sync);
    ro.observe(viewport);
    ro.observe(measure);
    return () => ro.disconnect();
  }, [props.text, props.romanized, reducedMotion]);

  const playingRef = useRef(props.playing);
  playingRef.current = props.playing;

  useLayoutEffect(() => {
    const el = scrollRef.current;
    animRef.current?.cancel();
    animRef.current = null;

    if (!el || !canScroll) {
      setEdge("none");
      return;
    }

    const scrollS = Math.min(overflowPx / SCROLL_SPEED_PX_S, available);
    const totalS = START_DELAY_S + scrollS;
    const startOffset = START_DELAY_S / totalS;

    setEdge("start");
    const anim = el.animate(
      [
        { transform: "translateX(0px)", offset: 0 },
        { transform: "translateX(0px)", offset: startOffset },
        { transform: `translateX(${-overflowPx}px)`, offset: 1 },
      ],
      { duration: totalS * 1000, easing: "linear", fill: "forwards" },
    );
    anim.onfinish = () => setEdge("end");
    if (!playingRef.current) anim.pause();
    animRef.current = anim;

    return () => {
      anim.cancel();
      if (animRef.current === anim) animRef.current = null;
    };
  }, [canScroll, overflowPx, available, props.text]);

  // Sync play/pause state and keep left/right edge mask aligned with current scroll phase.
  useEffect(() => {
    const anim = animRef.current;
    if (!anim || !canScroll) return;

    if (!props.playing) {
      if (anim.playState === "running") anim.pause();
      return;
    }

    if (anim.playState !== "finished") anim.play();
    const nowMs = Number(anim.currentTime ?? 0);
    const delayMs = START_DELAY_S * 1000;
    if (anim.playState === "finished") {
      setEdge("end");
      return;
    }
    if (nowMs >= delayMs) {
      setEdge("middle");
      return;
    }
    setEdge("start");
    const id = window.setTimeout(() => setEdge("middle"), Math.max(0, delayMs - nowMs));
    return () => window.clearTimeout(id);
  }, [props.playing, canScroll, overflowPx, available, props.text]);

  const textStyle = `px-1 text-body text-label ${props.romanized ? "italic" : ""}`;

  return (
    <div
      ref={viewportRef}
      className="relative flex h-full w-full items-center overflow-hidden"
      style={{ maskImage: canScroll ? EDGE_MASKS[edge] : undefined }}
    >
      {/* Hidden unwrapped probe so ResizeObserver always measures natural text width. */}
      <span
        ref={measureRef}
        aria-hidden
        className={`pointer-events-none invisible absolute top-0 left-0 whitespace-nowrap ${textStyle}`}
      >
        {props.text}
      </span>
      {canScroll ? (
        <span ref={scrollRef} className={`inline-block shrink-0 whitespace-nowrap ${textStyle}`}>
          {props.text}
        </span>
      ) : (
        <span className={`w-full truncate text-center ${textStyle}`}>
          {props.text}
        </span>
      )}
    </div>
  );
}
