import { useLayoutEffect, useRef, useState } from "react";
import { useReducedMotion } from "motion/react";

const MARQUEE_GAP = 32;
const MARQUEE_PAUSE_S = 1;
const MARQUEE_SPEED_PX_S = 28;
const EDGE_MASK = "linear-gradient(90deg, transparent, #000 8px, #000 calc(100% - 8px), transparent)";

/**
 * Left-aligned single-line label for NowPlayingView title/artist.
 * Stays static with ellipsis under reduced motion or when it fits; loops with
 * an 8 px edge fade and 1 s initial hold when overflowing.
 */
export function TitleMarquee(props: { text: string; className: string }) {
  const reducedMotion = Boolean(useReducedMotion());
  const viewportRef = useRef<HTMLDivElement>(null);
  const trackRef = useRef<HTMLDivElement>(null);
  const measureRef = useRef<HTMLSpanElement>(null);
  const [overflow, setOverflow] = useState<{ active: boolean; distance: number }>({ active: false, distance: 0 });

  useLayoutEffect(() => {
    if (reducedMotion || !props.text) {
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
  }, [props.text, reducedMotion]);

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
  }, [props.text, overflow.active, overflow.distance, reducedMotion]);

  if (reducedMotion) {
    return (
      <div title={props.text} className={`truncate ${props.className}`}>
        {props.text}
      </div>
    );
  }

  const scrolling = overflow.active;

  return (
    <div
      title={props.text}
      className={scrolling ? "-mx-2 overflow-hidden px-2" : "overflow-hidden"}
      style={{ maskImage: scrolling ? EDGE_MASK : undefined }}
    >
      <div ref={viewportRef} className="relative w-full">
        {/* Hidden unwrapped probe so ResizeObserver always measures natural text width. */}
        <span
          ref={measureRef}
          aria-hidden
          className={`pointer-events-none invisible absolute top-0 left-0 whitespace-nowrap ${props.className}`}
        >
          {props.text}
        </span>
        {scrolling ? (
          <div ref={trackRef} className="flex w-max items-center" style={{ gap: MARQUEE_GAP }}>
            <span className={`shrink-0 whitespace-nowrap ${props.className}`}>{props.text}</span>
            <span aria-hidden className={`shrink-0 whitespace-nowrap ${props.className}`}>
              {props.text}
            </span>
          </div>
        ) : (
          <span className={`block truncate ${props.className}`}>{props.text}</span>
        )}
      </div>
    </div>
  );
}
