/*
 * Notch dimensions per state (CSS px = DIPs, scaled with Windows DPI).
 * Derived from NotchDrop (MIT) and the MacBook notch proportions.
 *
 *   w    width of the black body (without ears)
 *   h    height
 *   r    radius of the bottom corners
 *   ear  radius of the outward-curved "ears" at the top edge
 */
export interface NotchGeometry {
  w: number;
  h: number;
  r: number;
  ear: number;
}

/** Header height when open = height of the closed notch. */
export const HEADER_HEIGHT = 32;

/** Tool bar at the bottom of the open notch (like OmniNotch). */
export const DOCK_HEIGHT = 48;

/** Padding when open. Inner radii = r − PADDING (concentric). */
export const PADDING = 16;

/** Scale factor for the idle closed notch (1 = original 188×30). */
export const CLOSED_SCALE = 0.9;

function scaleGeometry(g: NotchGeometry, scale: number): NotchGeometry {
  const round = (v: number) => Math.round(v * scale * 10) / 10;
  return { w: round(g.w), h: round(g.h), r: round(g.r), ear: round(g.ear) };
}

export const geometry = {
  /** Idle: MacBook notch proportions, scaled by CLOSED_SCALE (base 188 × 30). */
  closed: scaleGeometry({ w: 188, h: 30, r: 10, ear: 6 }, CLOSED_SCALE),
  /** Hover: slightly larger, as feedback (scaled proportionally with closed). */
  peek: scaleGeometry({ w: 204, h: 34, r: 12, ear: 7 }, CLOSED_SCALE),
  /** Closed with a live activity (music): side slots for cover + equalizer. */
  live: { w: 284, h: 30, r: 10, ear: 6 },
  /** Gaming mode: wider slots for FPS/CPU on the left and GPU/RAM on the right. */
  gaming: { w: 436, h: 30, r: 10, ear: 6 },
  /** Focus mode "line": a thin strip at the screen edge, just enough to find it again. */
  line: { w: 150, h: 5, r: 2.5, ear: 3 },
  /** Hover on the line: it stays a line, just a touch bigger, then opens straight away. */
  linePeek: { w: 166, h: 7, r: 3.5, ear: 3.5 },
} satisfies Record<string, NotchGeometry>;

/** Open state: size comes from the active tab, radii are fixed. */
export function openGeometry(w: number, h: number): NotchGeometry {
  return { w, h, r: 30, ear: 14 };
}
