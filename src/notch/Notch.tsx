import { useEffect, useLayoutEffect, useRef, useState, type RefObject } from "react";
import { AnimatePresence, motion, type Transition } from "motion/react";
import { GearSix, PushPin, Selection } from "@phosphor-icons/react";
import { content, springs } from "../design/motion";
import { useNowPlaying } from "../platform/media";
import { isNative, keyboardFocus, onNativeBlur, onNativeHover, onShortcut, onTrayOpen, setHitRect, setMemoryLow } from "../platform/native";
import { PrivacyDots } from "../features/privacy/PrivacyDots";
import { FOCUS_CLICKS, focusMode, setFocusMode } from "./focus";
import { useDragToMove } from "./drag";
import { LiveSlot, useLiveActivity } from "./live";
import { DOCK_HEIGHT, HEADER_HEIGHT, geometry, openGeometry, type NotchGeometry } from "./geometry";
import { HeaderButton, headerSlot } from "./header";
import { sizeOverride } from "./size";
import { NotchShape } from "./NotchShape";
import { NotchClock, NotchClockTime } from "./NotchClock";
import { drop } from "../platform/drop";
import { settings } from "../settings/store";
import { nav, navigate } from "./nav";
import { update } from "../lib/update";
import { findTab, settingsTab, tabs, type NotchTab } from "./tabs";
import { holdOpen, pinned, togglePin, useNotchState, type NotchStatus } from "./useNotchState";
import { timer } from "../features/timer/store";
import { useFullscreen, useGamingLive } from "../features/system/gaming";
import { useDiscordCall } from "../features/discord/store";
import { checkFreshness, requestAppsFocus } from "../features/apps/store";

/** If the notch was closed at most this long, it reopens on the last used tool. */
const RESUME_MS = 60_000;
/** Closed this long → lower WebView2's memory target. */
const MEMORY_LOW_AFTER_MS = 20_000;

export function Notch() {
  const { status, open, close, dismiss, toggle, onPointerEnter, onPointerLeave } = useNotchState();
  const focus = focusMode.use();
  const { tools: toolSettings, display: displaySettings } = settings.use();
  // Focus mode as a line: no live activity, no dots, only the thin strip at the edge.
  const line = focus && displaySettings.focusStyle === "line";
  const timerDone = timer.use().finished;
  const visible = toolSettings.filter((t) => t.enabled).map((t) => findTab(t.id)).filter((t): t is NotchTab => !!t);
  const { tabId } = nav.use();
  // Hidden tool active (e.g. just disabled) → first visible one.
  const tab = tabId === settingsTab.id ? settingsTab : (visible.find((t) => t.id === tabId) ?? visible[0] ?? tabs[0]);
  const visibleRef = useRef(visible);
  visibleRef.current = visible;
  const tabIdRef = useRef(tab.id);
  tabIdRef.current = tab.id;
  const suppressAppsFocusRef = useRef(false);
  const np = useNowPlaying();
  const live = useLiveActivity();
  const gaming = useGamingLive();
  const call = useDiscordCall();
  const isFullscreen = useFullscreen();
  // Slim in full screen overrides the closed style unless gaming mode's stats bar is active (gaming wins).
  const slimInFullscreen = displaySettings.visibility === "slim-fullscreen" && isFullscreen && live.id !== "system";
  // Line as the normal closed look: hover and click work as usual, but nothing shows
  // while closed. Only a finished timer opens it into the notch, until dismissed.
  const idleLine = !focus && (slimInFullscreen ? "line" : displaySettings.idleStyle) === "line";
  const alert = idleLine && timerDone;

  // Like the Dynamic Island: opening jumps to the running activity's tool,
  // but only after a pause. Closed briefly (copying a key, grabbing a file) → you
  // land where you were, e.g. in the settings.
  // Layout effect runs before paint → no frame with the old tab size.
  const prevStatus = useRef(status);
  const closedAt = useRef(0);
  // A target tool from the tray (settings entry) takes priority over the live activity.
  const trayTab = useRef<string | null>(null);
  // Dragging files over the notch keeps quick-drop navigation intact during a call.
  const skipCallNav = useRef(false);
  useLayoutEffect(() => {
    if (status === "open" && prevStatus.current !== "open") {
      const resumed = Date.now() - closedAt.current < RESUME_MS;
      // While in a call (with Discord enabled), ignore RESUME_MS: gaming > finished timer > playing media > Discord.
      const callTarget = skipCallNav.current ? null : callOpenTab(!!call, gaming, timerDone, !!np?.isPlaying, visible);
      if (trayTab.current) navigate(trayTab.current);
      else if (callTarget) navigate(callTarget);
      else if (!resumed && live.id && visible.some((t) => t.id === live.id)) navigate(live.id);
      trayTab.current = null;
      skipCallNav.current = false;
    }
    if (status !== "open" && prevStatus.current === "open") closedAt.current = Date.now();
    prevStatus.current = status;
  });

  useQuickDrop(status, open, dismiss, skipCallNav);

  const override = sizeOverride.use();
  const size = override?.tabId === tab.id ? override : tab.size;
  // Live activity shown in the closed notch (the idle line only lets the timer alarm through).
  const shownLive = line ? null : idleLine ? (alert ? "timer" : null) : live.id;
  // The idle line never passes through the small notch: line → slightly bigger line on
  // hover → open, and straight back to the line on close.
  const lineIdle = idleLine && !alert;
  const showClock = status !== "open" && !line && !lineIdle && (shownLive === null || shownLive === "discord");
  const shape =
    line || (lineIdle && status === "closed")
      ? geometry.line
      : lineIdle && status === "peek"
        ? geometry.linePeek
        : shapeFor(status, shownLive, size);
  const tightHit = shape === geometry.line || shape === geometry.linePeek;
  const sticky = useStickyHitZone(status, size.h);
  const transition = useTransitionFor(status, shape);

  // Click outside closes (in the browser the fake desktop, in Tauri the window blur).
  const hitRef = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const onDown = (e: PointerEvent) => {
      if (!hitRef.current?.contains(e.target as Node)) dismiss();
    };
    window.addEventListener("pointerdown", onDown);
    const offBlur = onNativeBlur(() => {
      if (document.activeElement instanceof HTMLElement) {
        document.activeElement.blur();
      }
      dismiss();
    });
    return () => {
      window.removeEventListener("pointerdown", onDown);
      offBlur();
    };
  }, [dismiss]);

  useNativeBridge(hitRef, onPointerEnter, onPointerLeave);
  const drag = useDragToMove(status);

  // Focus mode on → notch closes, no more hover.
  useEffect(() => {
    if (focus) close();
  }, [focus, close]);

  // Slim in full screen active → collapse an open notch to the slim line.
  useEffect(() => {
    if (slimInFullscreen) close();
  }, [slimInFullscreen, close]);

  // Three quick clicks toggle focus mode (in the browser also off; natively Rust counts).
  const onClick = (e: React.MouseEvent) => {
    if (drag.moved()) return;
    if (e.detail >= FOCUS_CLICKS && !isInteractive(e.target)) return setFocusMode(!focus);
    if (!focus && status !== "open") open();
    if (tab.id === "apps") {
      keyboardFocus(true);
      requestAppsFocus();
      void checkFreshness();
    }
  };

  // Shortcut: opening takes focus (Esc, typing), closing gives it back.
  useEffect(
    () =>
      onShortcut(() => {
        if (toggle() === "open") {
          keyboardFocus(true);
          requestAppsFocus();
        }
      }),
    [toggle],
  );
  useEffect(
    () =>
      onTrayOpen((tab) => {
        // Only remember it while opening, otherwise it would stick for the next open.
        trayTab.current = status === "open" ? null : tab;
        if (tab) navigate(tab);
        open();
        keyboardFocus(true);
      }),
    [open, status],
  );
  useEffect(() => {
    if (status === "closed") keyboardFocus(false);
  }, [status]);

  // Closed for a while → WebView2 may trim memory; back to normal on the first touch
  // (peek), so the hover delay covers paging it back in before the notch opens.
  useEffect(() => {
    if (status !== "closed") return setMemoryLow(false);
    const id = window.setTimeout(() => setMemoryLow(true), MEMORY_LOW_AFTER_MS);
    return () => window.clearTimeout(id);
  }, [status]);

  // Shortcuts while open:
  // - ArrowLeft/ArrowRight: next/previous tab (Alt+Arrow from anywhere, plain Arrow when not in inputs/sliders/controls)
  // - 1–9: jump to tool by index (when not typing)
  useEffect(() => {
    if (status !== "open") return;

    const navigateTab = (key: "ArrowLeft" | "ArrowRight", tabsList: NotchTab[], currentTabId: string) => {
      const currentIndex = tabsList.findIndex((t) => t.id === currentTabId);
      let nextTab: NotchTab | undefined;

      if (key === "ArrowRight") {
        if (currentIndex === -1) {
          nextTab = tabsList[0];
        } else {
          nextTab = tabsList[(currentIndex + 1) % tabsList.length];
        }
      } else {
        if (currentIndex === -1) {
          nextTab = tabsList[tabsList.length - 1];
        } else {
          nextTab = tabsList[(currentIndex - 1 + tabsList.length) % tabsList.length];
        }
      }

      if (nextTab && nextTab.id !== currentTabId) {
        suppressAppsFocusRef.current = nextTab.id === "apps";
        if (document.activeElement instanceof HTMLElement && document.activeElement !== document.body) {
          document.activeElement.blur();
        }
        open();
        navigate(nextTab.id);
      }
    };

    const onKey = (e: KeyboardEvent) => {
      if (!document.hasFocus()) return;

      // Tab navigation via Arrow keys
      if (e.key === "ArrowLeft" || e.key === "ArrowRight") {
        if (e.ctrlKey || e.metaKey || e.shiftKey) return;
        const tabsList = visibleRef.current;
        if (tabsList.length === 0) return;

        if (e.altKey) {
          e.preventDefault();
          navigateTab(e.key, tabsList, tabIdRef.current);
          return;
        }

        if (!shouldIgnorePlainArrow(e, tabIdRef.current)) {
          e.preventDefault();
          navigateTab(e.key, tabsList, tabIdRef.current);
          return;
        }
        return;
      }

      // 1–9 switches tools while open and not typing.
      if (isTextField(e.target) || e.ctrlKey || e.altKey || e.metaKey) return;
      const targetTab = visibleRef.current[Number(e.key) - 1];
      if (targetTab) navigate(targetTab.id);
    };

    const onFocusIn = (e: FocusEvent) => {
      if (suppressAppsFocusRef.current && isSearchField(e.target)) {
        (e.target as HTMLElement).blur();
        suppressAppsFocusRef.current = false;
      }
    };

    const onPointerDown = () => {
      suppressAppsFocusRef.current = false;
    };

    window.addEventListener("keydown", onKey);
    window.addEventListener("focusin", onFocusIn);
    window.addEventListener("pointerdown", onPointerDown);

    return () => {
      suppressAppsFocusRef.current = false;
      window.removeEventListener("keydown", onKey);
      window.removeEventListener("focusin", onFocusIn);
      window.removeEventListener("pointerdown", onPointerDown);
    };
  }, [status]);

  return (
    <div
      className="pointer-events-none fixed inset-x-0 top-0 z-50 flex justify-center transition-opacity duration-200"
      // In the browser the notch moves inside the window; natively the whole window moves (display.rs).
      style={{ ["--accent" as string]: np?.accent, opacity: focus && !line ? 0.5 : 1, transform: isNative ? undefined : `translateX(${drag.offset}px)` }}
    >
      {/* Hit zone: bigger than the visible shape (Fitts) and flush with the top edge. */}
      <div
        ref={hitRef}
        data-notch-hit
        // The line is meant to stay out of the way: only a hair of extra hit zone, so
        // the cursor has to be on it (the normal notch gets the generous Fitts margin).
        className={`pointer-events-auto ${tightHit ? "px-1 pb-1" : "px-4 pb-3"}`}
        style={{ minHeight: sticky.minHeight, cursor: drag.dragging ? "grabbing" : undefined }}
        onPointerMove={sticky.onPointerMove}
        onPointerDown={focus ? undefined : drag.onPointerDown}
        // In Tauri, hover comes from the Rust poll (useNativeBridge), not the DOM.
        onPointerEnter={isNative || focus ? undefined : onPointerEnter}
        onPointerLeave={isNative || focus ? undefined : onPointerLeave}
        onClick={onClick}
      >
        <NotchShape geometry={shape} transition={transition} elevated={status === "open"}>
          <LiveSlot id={status === "open" ? null : shownLive} />
          <NotchClock visible={showClock} />
          {!line && !idleLine && <PrivacyDots />}

          <AnimatePresence>
            {status === "open" && (
              <motion.div
                key="open"
                className="absolute top-0 left-1/2 flex flex-col"
                style={{ width: size.w, height: size.h, marginLeft: -size.w / 2 }}
                // No scale here: scaling re-rasterizes the small dock icons at shifting subpixels every frame, which reads as jitter (issue #3).
                initial={{ opacity: 0, transform: "translateY(-6px)", filter: "blur(6px)" }}
                animate={{ opacity: 1, transform: "translateY(0px)", filter: "blur(0px)", transition: content.enter }}
                exit={{ opacity: 0, transform: "translateY(-4px)", filter: "blur(4px)", transition: content.exit }}
              >
                <Header tabId={tab.id} title={tab.label} onDragStart={drag.onPointerDown} />
                <div className="relative min-h-0 flex-1 overflow-clip">
                  <AnimatePresence mode="popLayout" initial={false}>
                    <motion.div
                      key={tab.id}
                      data-tab-view={tab.id}
                      className="absolute inset-0"
                      initial={{ opacity: 0, filter: "blur(4px)" }}
                      animate={{ opacity: 1, filter: "blur(0px)", transition: content.enter }}
                      exit={{ opacity: 0, filter: "blur(4px)", transition: content.exit }}
                    >
                      <tab.View />
                    </motion.div>
                  </AnimatePresence>
                </div>
                <Dock tabs={visible} activeId={tab.id} />
              </motion.div>
            )}
          </AnimatePresence>
        </NotchShape>
      </div>
    </div>
  );
}

/**
 * Tabs where the centered header clock is hidden:
 * - overview: already displays a large clock in the view body
 * - clipboard: 5-item filter segmented control crosses center when items exist
 * - trading: Demo badge + range segmented control crosses center (Live in German is tight)
 * - ask: long model name (up to max-w-40) can reach center
 */
const CLOCK_HIDDEN_TABS = new Set(["overview", "clipboard", "trading", "ask"]);

/** Header: tool title on the left, centered clock overlay, actions + pin on the right. */
function Header({ tabId, title, onDragStart }: { tabId: string; title: string; onDragStart: (e: React.PointerEvent) => void }) {
  const isPinned = pinned.use();
  const showClock = !CLOCK_HIDDEN_TABS.has(tabId);
  return (
    // Empty header space = drag handle.
    <div data-drag-handle onPointerDown={onDragStart} className="relative flex shrink-0 items-center justify-between gap-3 px-4" style={{ height: HEADER_HEIGHT + 4 }}>
      <div className="relative min-w-0 flex-1">
        <AnimatePresence mode="popLayout" initial={false}>
          <motion.h2
            key={title}
            className="truncate font-heading text-title font-semibold"
            initial={{ opacity: 0, filter: "blur(4px)" }}
            animate={{ opacity: 1, filter: "blur(0px)", transition: content.enter }}
            exit={{ opacity: 0, filter: "blur(4px)", transition: content.exit }}
          >
            {title}
          </motion.h2>
        </AnimatePresence>
      </div>
      {showClock && (
        <div className="pointer-events-none absolute inset-0 flex items-center justify-center">
          <NotchClockTime />
        </div>
      )}
      <div className="flex items-center gap-1">
        {/* Tools render here via <HeaderActions> (src/notch/header.tsx). The grid stacks old and new during a switch. */}
        <div ref={(el) => headerSlot.set(el)} className="grid" />
        <HeaderButton label="Focus mode (click 3× to exit)" onClick={() => setFocusMode(true)}>
          <Selection size={14} weight="bold" />
        </HeaderButton>
        <HeaderButton label={isPinned ? "Unpin" : "Keep open"} active={isPinned} onClick={togglePin}>
          <PushPin size={14} weight={isPinned ? "fill" : "bold"} />
        </HeaderButton>
      </div>
    </div>
  );
}

/** Tool bar at the bottom (like OmniNotch). The gear at the end toggles between settings and the last tool. */
function Dock({ tabs, activeId }: { tabs: NotchTab[]; activeId: string }) {
  const lastTool = useRef(tabs[0]?.id);
  if (activeId !== settingsTab.id) lastTool.current = activeId;
  const inSettings = activeId === settingsTab.id;
  const updateReady = update.use().phase === "available";
  const badge = updateReady;

  return (
    <div className="flex shrink-0 items-center justify-center gap-0.5 px-4" style={{ height: DOCK_HEIGHT }}>
      {tabs.map((tab) => (
        <DockButton
          key={tab.id}
          label={tab.label}
          icon={tab.icon}
          active={tab.id === activeId}
          onClick={() => {
            navigate(tab.id);
            if (tab.id === "apps") {
              keyboardFocus(true);
              requestAppsFocus();
              void checkFreshness();
            }
          }}
        />
      ))}
      <span aria-hidden className="mx-1.5 h-4 w-px bg-separator" />
      <DockButton
        label={settingsTab.label}
        icon={GearSix}
        active={inSettings}
        badge={badge}
        onClick={() => (inSettings ? navigate(lastTool.current ?? tabs[0].id) : navigate(settingsTab.id))}
      />
    </div>
  );
}

function DockButton(props: { label: string; icon: NotchTab["icon"]; active: boolean; onClick: () => void; badge?: boolean }) {
  const I = props.icon;
  return (
    <button
      aria-label={props.label}
      title={props.label}
      onClick={props.onClick}
      className={`pressable relative flex h-8 w-8 items-center justify-center rounded-[10px] ${
        props.active ? "text-label" : "text-label-3 hover:text-label-2"
      }`}
    >
      {props.active && <motion.span layoutId="dock-pill" className="absolute inset-0 rounded-[10px] bg-fill-2" transition={springs.snappy} />}
      <I size={16} weight={props.active ? "fill" : "bold"} className="relative" />
      {/* Badge dot (e.g. update available) at the icon's top right. */}
      <AnimatePresence>
        {props.badge && (
          <motion.span
            className="absolute top-1 right-1 size-[7px] rounded-full bg-link ring-2 ring-notch"
            initial={{ opacity: 0, transform: "scale(0.9)" }}
            animate={{ opacity: 1, transform: "scale(1)" }}
            exit={{ opacity: 0, transform: "scale(0.9)" }}
            transition={springs.snappy}
          />
        )}
      </AnimatePresence>
    </button>
  );
}

/**
 * With the dock at the bottom, a shorter tool moves it up, so the cursor would
 * suddenly be outside and the notch would close. So the hit zone only shrinks
 * once the cursor is back over the shape (or the notch closes).
 * Applies natively too: Rust gets this zone's rectangle.
 */
function useStickyHitZone(status: NotchStatus, height: number) {
  const [minHeight, setMinHeight] = useState<number | undefined>(undefined);
  const prev = useRef(height);
  useLayoutEffect(() => {
    if (status !== "open") setMinHeight(undefined);
    else if (height < prev.current) {
      const from = prev.current + HIT_PAD_BOTTOM;
      setMinHeight((m) => Math.max(m ?? 0, from));
    }
    prev.current = height;
  }, [status, height]);

  const onPointerMove = (e: React.PointerEvent<HTMLDivElement>) => {
    if (minHeight === undefined) return;
    const shapeBottom = e.currentTarget.getBoundingClientRect().top + height;
    if (e.clientY < shapeBottom) setMinHeight(undefined);
  };
  return { minHeight, onPointerMove };
}

/** pb-3 of the hit zone. */
const HIT_PAD_BOTTOM = 12;

function shapeFor(status: NotchStatus, live: string | null, size: { w: number; h: number }): NotchGeometry {
  if (status === "open") return openGeometry(size.w, size.h);
  const base = live === "system" ? geometry.gaming : live ? geometry.live : geometry.closed;
  if (status === "peek") {
    // Hover nudge relative to the current width so it also fits the live state.
    const bump = geometry.peek.w - geometry.closed.w;
    return { ...geometry.peek, w: base.w + bump };
  }
  return base;
}

/** Picks the spring for the transition (open ≠ close ≠ morph). */
function useTransitionFor(status: NotchStatus, shape: NotchGeometry): Transition {
  const prev = useRef(status);
  const key = `${shape.w}x${shape.h}`;
  const prevKey = useRef(key);

  let t: Transition;
  if (status === "open") t = prev.current === "open" ? springs.morph : springs.open;
  else if (status === "peek") t = springs.peek;
  else t = prev.current === "open" ? springs.close : springs.morph;

  // Only switch when the shape actually changes, otherwise the running spring continues.
  const stable = useRef(t);
  if (prevKey.current !== key) stable.current = t;

  useEffect(() => {
    prev.current = status;
    prevKey.current = key;
  });

  return stable.current;
}

/** Tab to open while in a Discord call (ignores RESUME_MS); null keeps normal open logic. */
function callOpenTab(inCall: boolean, gaming: boolean, timerDone: boolean, musicPlaying: boolean, visible: NotchTab[]): string | null {
  if (!inCall || !visible.some((t) => t.id === "discord")) return null;
  if (gaming && visible.some((t) => t.id === "system")) return "system";
  if (timerDone && visible.some((t) => t.id === "timer")) return "timer";
  if (musicPlaying && visible.some((t) => t.id === "media")) return "media";
  return "discord";
}

/**
 * Quick drop: drag files over the notch and it opens on Shelf or Converter
 * (whichever was used last).
 * A cancelled drag closes it again if it only opened for that.
 */
function useQuickDrop(status: NotchStatus, open: () => void, dismiss: () => void, skipCallNav: RefObject<boolean>) {
  const openedByDrag = useRef(false);
  // Drops land in the last used file tool (Shelf or Converter).
  const fileTool = useRef<"shelf" | "convert">("convert");
  useEffect(
    () =>
      nav.subscribe(() => {
        const id = nav.get().tabId;
        if (id === "shelf" || id === "convert") fileTool.current = id;
      }),
    [],
  );
  const holding = useRef(false);
  const statusRef = useRef(status);
  statusRef.current = status;

  useEffect(
    () =>
      drop.subscribe(() => {
        const { dragging, dropped } = drop.get();
        if (dragging && !holding.current) {
          holding.current = true;
          holdOpen(true);
          if (statusRef.current !== "open") {
            openedByDrag.current = true;
            skipCallNav.current = true;
            open();
          }
          const current = nav.get().tabId;
          if (current !== "shelf" && current !== "convert") navigate(fileTool.current);
        } else if (!dragging && holding.current) {
          // Drag over: dropped → stay open, cancelled → close again.
          holding.current = false;
          holdOpen(false);
          skipCallNav.current = false;
          if (!dropped?.length && openedByDrag.current) dismiss();
          openedByDrag.current = false;
        }
      }),
    [open, dismiss, skipCallNav],
  );
}

/**
 * Link to the native shell: reports the hit zone to Rust (click-through), receives
 * hover from the Rust poll and keeps the window clickable while typing.
 */
function useNativeBridge(
  hitRef: RefObject<HTMLDivElement | null>,
  onEnter: () => void,
  onLeave: () => void,
) {
  useEffect(() => {
    const el = hitRef.current;
    if (!isNative || !el) return;

    // The shape's size is animated by a spring → ResizeObserver fires every frame.
    const report = () => {
      const r = el.getBoundingClientRect();
      setHitRect({ x: r.x, y: r.y, w: r.width, h: r.height });
    };
    const ro = new ResizeObserver(report);
    ro.observe(el);
    report();

    const offHover = onNativeHover((inside) => (inside ? onEnter() : onLeave()));
    // Text field focused → hold (clickable, no collapse) until focus leaves.
    let typing = false;
    const onFocusIn = (e: FocusEvent) => {
      if (isSearchField(e.target)) return;
      if (isTextField(e.target) && !typing) holdOpen((typing = true));
    };
    const onFocusOut = (e: FocusEvent) => {
      if (typing && !isTextField(e.relatedTarget)) holdOpen((typing = false));
    };
    el.addEventListener("focusin", onFocusIn);
    el.addEventListener("focusout", onFocusOut);

    return () => {
      ro.disconnect();
      offHover();
      el.removeEventListener("focusin", onFocusIn);
      el.removeEventListener("focusout", onFocusOut);
      if (typing) holdOpen(false);
    };
  }, [hitRef, onEnter, onLeave]);
}

function isInteractive(el: EventTarget | null): boolean {
  return el instanceof Element && !!el.closest("button, input, textarea, a, [role=slider]");
}

function isSearchField(el: EventTarget | null): boolean {
  return el instanceof HTMLElement && el.dataset.search !== undefined;
}

function isTextField(el: EventTarget | null): boolean {
  return el instanceof HTMLInputElement || el instanceof HTMLTextAreaElement;
}

function shouldIgnorePlainArrow(e: KeyboardEvent, currentTabId: string): boolean {
  if (e.defaultPrevented) return true;

  // Settings tab is excluded from plain arrows (sidebar and content handle navigation internally)
  if (currentTabId === settingsTab.id) return true;

  const target = e.target;
  if (!(target instanceof Element)) return false;

  // Form controls, editable elements, and sliders
  if (
    target.closest(
      "input, textarea, select, [contenteditable]:not([contenteditable='false']), [role='slider'], input[type='range']"
    ) ||
    (target as HTMLElement).isContentEditable
  ) {
    return true;
  }

  // Components that handle arrow keys or have internal lists/controls
  if (
    target.closest(
      '[data-tab-view="apps"], [data-tab-view="settings"], [data-tab-view="timer"], [data-search]'
    )
  ) {
    return true;
  }

  return false;
}
