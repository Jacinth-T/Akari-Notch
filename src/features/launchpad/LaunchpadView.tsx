import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { createPortal } from "react-dom";
import { AnimatePresence, motion } from "motion/react";
import { DotsNine, FolderOpen, ImageSquare, PencilSimple, Plus, ShieldCheck, Trash, X, type Icon } from "@phosphor-icons/react";
import { popover, springs } from "../../design/motion";
import { t } from "../../i18n";
import { HeaderActions, HeaderButton } from "../../notch/header";
import { dismissNotch, holdOpen } from "../../notch/useNotchState";
import { Button, Empty } from "../../ui/controls";
import { requestAppIcons, useAppIcon } from "../apps/icons";
import { appsStore, fetchApps, rankAppMatches, scoreApp, useApps, type AppEntry } from "../apps/store";
import {
  addLaunchpadEntry,
  checkLaunchpadTargetExists,
  classifyTargetSyntax,
  fetchPathIcon,
  isDuplicateLaunchpadEntry,
  launchLaunchpadEntry,
  launchLaunchpadEntryAdmin,
  launchpadEntries,
  persistWarning,
  pickLaunchpadIcon,
  pickLaunchpadTarget,
  removeLaunchpadEntry,
  reorderLaunchpadEntries,
  unavailableLaunchpadIds,
  updateLaunchpadEntry,
  type LaunchpadEntry,
} from "./store";

const MAX_SUGGESTIONS = 5;
const MENU_EDGE = 8;
const SUGGESTION_ROW_H = 30;
const TILE_ICON_SIZE = 56;
const TILE_ICON_RADIUS = Math.round(TILE_ICON_SIZE * 0.22);
const TILE_LETTER_FONT_SIZE = Math.round(TILE_ICON_SIZE * 0.24);
const GRID_COLS = 5;
const DRAG_THRESHOLD = 6;
const AUTOSCROLL_EDGE = 28;
const AUTOSCROLL_SPEED = 0.32;

interface GridGeometry {
  count: number;
  colX: number[];
  rowY: number[];
  scrollerLeft: number;
  scrollerTop: number;
  scrollerRight: number;
  scrollerBottom: number;
}

interface ActiveDragState {
  id: string;
  draftIds: string[];
  left: number;
  top: number;
  width: number;
  height: number;
}

interface DragSession {
  id: string;
  pointerId: number;
  startX: number;
  startY: number;
  lastX: number;
  lastY: number;
  active: boolean;
  holdActive: boolean;
  originalIds: string[];
  draftIds: string[];
  startRect: { left: number; top: number; width: number; height: number } | null;
  geom: GridGeometry | null;
  captureEl: HTMLElement | null;
  rafId: number | null;
  lastFrameTime: number;
}

function measureGridGeometry(
  scroller: HTMLElement,
  orderedIds: string[],
  tileEls: Map<string, HTMLElement>,
): GridGeometry | null {
  const count = orderedIds.length;
  if (count === 0) return null;

  const scrollerRect = scroller.getBoundingClientRect();
  const scrollLeft = scroller.scrollLeft;
  const scrollTop = scroller.scrollTop;

  const colX: number[] = [];
  const rowSums: number[] = [];
  const rowCounts: number[] = [];

  for (let i = 0; i < count; i++) {
    const el = tileEls.get(orderedIds[i]);
    if (!el) continue;
    const r = el.getBoundingClientRect();
    const cx = r.left - scrollerRect.left + scrollLeft + r.width / 2;
    const cy = r.top - scrollerRect.top + scrollTop + r.height / 2;
    const row = Math.floor(i / GRID_COLS);
    const col = i % GRID_COLS;
    if (row === 0) colX[col] = cx;
    rowSums[row] = (rowSums[row] ?? 0) + cy;
    rowCounts[row] = (rowCounts[row] ?? 0) + 1;
  }

  if (colX.length === 0) return null;
  if (colX.length >= 2 && colX.length < GRID_COLS) {
    const step = colX[1] - colX[0];
    for (let c = colX.length; c < GRID_COLS; c++) {
      colX[c] = colX[0] + c * step;
    }
  }

  const rowY = rowSums.map((sum, r) => sum / (rowCounts[r] || 1));
  return {
    count,
    colX,
    rowY,
    scrollerLeft: scrollerRect.left,
    scrollerTop: scrollerRect.top,
    scrollerRight: scrollerRect.right,
    scrollerBottom: scrollerRect.bottom,
  };
}

function findTargetSlot(geom: GridGeometry, scroller: HTMLElement, clientX: number, clientY: number): number {
  const px = clientX - geom.scrollerLeft + scroller.scrollLeft;
  const py = clientY - geom.scrollerTop + scroller.scrollTop;
  let bestRow = 0;
  let bestCol = 0;
  let bestDist = Infinity;

  for (let r = 0; r < geom.rowY.length; r++) {
    const dy = py - geom.rowY[r];
    for (let c = 0; c < geom.colX.length; c++) {
      const dx = px - geom.colX[c];
      const d2 = dx * dx + dy * dy;
      if (d2 < bestDist) {
        bestDist = d2;
        bestRow = r;
        bestCol = c;
      }
    }
  }

  return Math.min(geom.count - 1, bestRow * GRID_COLS + bestCol);
}

function moveIdToSlot(ids: string[], id: string, slot: number): string[] {
  const from = ids.indexOf(id);
  if (from === -1 || from === slot) return ids;
  const next = [...ids];
  next.splice(from, 1);
  next.splice(slot, 0, id);
  return next;
}

interface MenuPos {
  left: number;
  top: number;
}

interface DropdownPos {
  left: number;
  width: number;
  top?: number;
  bottom?: number;
  up: boolean;
  maxHeight: number;
}

type FormMode = { mode: "add" } | { mode: "edit"; entry: LaunchpadEntry };

interface ContextMenuState {
  entry: LaunchpadEntry | null;
  x: number;
  y: number;
}

export function LaunchpadView() {
  const entries = launchpadEntries.use();
  const unavailableIds = unavailableLaunchpadIds.use();
  const quotaExceeded = persistWarning.use();

  const [formMode, setFormMode] = useState<FormMode | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [contextMenu, setContextMenu] = useState<ContextMenuState | null>(null);
  const [dragState, setDragState] = useState<ActiveDragState | null>(null);
  const rootRef = useRef<HTMLDivElement>(null);
  const scrollerRef = useRef<HTMLDivElement>(null);
  const tileRefs = useRef<Map<string, HTMLElement>>(new Map());
  const dragSessionRef = useRef<DragSession | null>(null);
  const justDraggedRef = useRef(false);
  const dragCleanupRef = useRef<(() => void) | null>(null);

  const unavailableSet = useMemo(() => new Set(unavailableIds), [unavailableIds]);

  const displayedEntries = useMemo(() => {
    if (!dragState) return entries;
    const byId = new Map(entries.map((entry) => [entry.id, entry]));
    return dragState.draftIds
      .map((id) => byId.get(id))
      .filter((entry): entry is LaunchpadEntry => !!entry);
  }, [entries, dragState]);

  const draggedEntry = useMemo(
    () => (dragState ? entries.find((entry) => entry.id === dragState.id) ?? null : null),
    [entries, dragState],
  );

  useEffect(() => {
    return () => {
      dragCleanupRef.current?.();
    };
  }, []);

  const updateDragFromPointer = useCallback((session: DragSession, clientX: number, clientY: number) => {
    const scroller = scrollerRef.current;
    if (!scroller || !session.geom || !session.startRect) return;
    const slot = findTargetSlot(session.geom, scroller, clientX, clientY);
    session.draftIds = moveIdToSlot(session.draftIds, session.id, slot);
    setDragState({
      id: session.id,
      draftIds: session.draftIds,
      left: session.startRect.left + (clientX - session.startX),
      top: session.startRect.top + (clientY - session.startY),
      width: session.startRect.width,
      height: session.startRect.height,
    });
  }, []);

  const startTileDragArm = (entry: LaunchpadEntry, e: React.PointerEvent<HTMLButtonElement>) => {
    if (e.button !== 0 || contextMenu || formMode || dragSessionRef.current) return;

    const captureEl = e.currentTarget;
    const session: DragSession = {
      id: entry.id,
      pointerId: e.pointerId,
      startX: e.clientX,
      startY: e.clientY,
      lastX: e.clientX,
      lastY: e.clientY,
      active: false,
      holdActive: false,
      originalIds: entries.map((item) => item.id),
      draftIds: entries.map((item) => item.id),
      startRect: null,
      geom: null,
      captureEl,
      rafId: null,
      lastFrameTime: 0,
    };
    dragSessionRef.current = session;

    const stepAutoscroll = (now: number) => {
      const s = dragSessionRef.current;
      const scroller = scrollerRef.current;
      if (!s || !s.active || !scroller) return;

      const dt = s.lastFrameTime ? Math.min(50, now - s.lastFrameTime) : 16;
      s.lastFrameTime = now;

      const r = scroller.getBoundingClientRect();
      let delta = 0;
      if (s.lastX >= r.left - 32 && s.lastX <= r.right + 32) {
        if (s.lastY < r.top + AUTOSCROLL_EDGE && s.lastY >= r.top - 48) {
          const ratio = Math.min(1, (r.top + AUTOSCROLL_EDGE - s.lastY) / AUTOSCROLL_EDGE);
          delta = -dt * AUTOSCROLL_SPEED * ratio;
        } else if (s.lastY > r.bottom - AUTOSCROLL_EDGE && s.lastY <= r.bottom + 48) {
          const ratio = Math.min(1, (s.lastY - (r.bottom - AUTOSCROLL_EDGE)) / AUTOSCROLL_EDGE);
          delta = dt * AUTOSCROLL_SPEED * ratio;
        }
      }

      if (delta !== 0) {
        const prev = scroller.scrollTop;
        scroller.scrollTop += delta;
        if (scroller.scrollTop !== prev) {
          updateDragFromPointer(s, s.lastX, s.lastY);
        }
      }

      s.rafId = window.requestAnimationFrame(stepAutoscroll);
    };

    const finish = (commit: boolean) => {
      const s = dragSessionRef.current;
      if (!s) return;
      dragSessionRef.current = null;
      dragCleanupRef.current = null;

      if (s.rafId !== null) {
        window.cancelAnimationFrame(s.rafId);
        s.rafId = null;
      }
      window.removeEventListener("pointermove", onMove);
      window.removeEventListener("pointerup", onUp);
      window.removeEventListener("pointercancel", onCancel);
      window.removeEventListener("keydown", onKeyDown, true);

      try {
        if (s.captureEl?.hasPointerCapture(s.pointerId)) {
          s.captureEl.releasePointerCapture(s.pointerId);
        }
      } catch {
        // ignore
      }

      if (s.active) {
        justDraggedRef.current = true;
        window.setTimeout(() => {
          justDraggedRef.current = false;
        }, 0);
        setDragState(null);
        if (commit && s.draftIds.some((id, idx) => id !== s.originalIds[idx])) {
          reorderLaunchpadEntries(s.draftIds);
        }
      }

      if (s.holdActive) {
        holdOpen(false);
      }
    };

    const onMove = (ev: PointerEvent) => {
      const s = dragSessionRef.current;
      if (!s || ev.pointerId !== s.pointerId) return;
      s.lastX = ev.clientX;
      s.lastY = ev.clientY;

      if (!s.active) {
        if (Math.hypot(ev.clientX - s.startX, ev.clientY - s.startY) <= DRAG_THRESHOLD) return;
        const scroller = scrollerRef.current;
        if (!scroller) return;
        const geom = measureGridGeometry(scroller, s.originalIds, tileRefs.current);
        if (!geom) return;
        const rect = s.captureEl?.getBoundingClientRect();
        if (!rect) return;

        s.active = true;
        s.holdActive = true;
        s.geom = geom;
        s.startRect = { left: rect.left, top: rect.top, width: rect.width, height: rect.height };
        holdOpen(true);
        try {
          s.captureEl?.setPointerCapture(s.pointerId);
        } catch {
          // ignore
        }
        s.lastFrameTime = performance.now();
        s.rafId = window.requestAnimationFrame(stepAutoscroll);
      }

      updateDragFromPointer(s, ev.clientX, ev.clientY);
    };

    const onUp = (ev: PointerEvent) => {
      const s = dragSessionRef.current;
      if (!s || ev.pointerId !== s.pointerId) return;
      finish(true);
    };

    const onCancel = (ev: PointerEvent) => {
      const s = dragSessionRef.current;
      if (!s || ev.pointerId !== s.pointerId) return;
      finish(false);
    };

    const onKeyDown = (ev: KeyboardEvent) => {
      const s = dragSessionRef.current;
      if (!s || !s.active || ev.key !== "Escape") return;
      ev.preventDefault();
      ev.stopPropagation();
      finish(false);
    };

    dragCleanupRef.current = () => finish(false);
    window.addEventListener("pointermove", onMove);
    window.addEventListener("pointerup", onUp);
    window.addEventListener("pointercancel", onCancel);
    window.addEventListener("keydown", onKeyDown, true);
  };

  useEffect(() => {
    if (!notice) return;
    const id = window.setTimeout(() => setNotice(null), 4000);
    return () => window.clearTimeout(id);
  }, [notice]);

  useEffect(() => {
    if (quotaExceeded) {
      setNotice(t("Speicher voll – Eintrag konnte nicht dauerhaft gespeichert werden"));
      persistWarning.set(false);
    }
  }, [quotaExceeded]);

  const handleLaunch = async (entry: LaunchpadEntry) => {
    if (justDraggedRef.current) return;
    setContextMenu(null);
    try {
      if (document.activeElement instanceof HTMLElement) {
        document.activeElement.blur();
      }
      await launchLaunchpadEntry(entry);
      dismissNotch();
    } catch (err) {
      setNotice(err === "missing" ? t("Datei existiert nicht mehr") : t("App konnte nicht gestartet werden"));
    }
  };

  const handleLaunchAdmin = async (entry: LaunchpadEntry) => {
    setContextMenu(null);
    if (entry.kind === "url") return;
    try {
      if (document.activeElement instanceof HTMLElement) {
        document.activeElement.blur();
      }
      const launched = await launchLaunchpadEntryAdmin(entry);
      if (launched) {
        dismissNotch();
      }
    } catch (err) {
      setNotice(err === "missing" ? t("Datei existiert nicht mehr") : t("App konnte nicht gestartet werden"));
    }
  };

  const openAddForm = () => {
    setContextMenu(null);
    setFormMode({ mode: "add" });
  };

  const openEditForm = (entry: LaunchpadEntry) => {
    setContextMenu(null);
    setFormMode({ mode: "edit", entry });
  };

  const handleEmptyContextMenu = (e: React.MouseEvent) => {
    e.preventDefault();
    e.stopPropagation();
    if (dragSessionRef.current?.active) return;
    setContextMenu({ entry: null, x: e.clientX, y: e.clientY });
  };

  return (
    <div
      ref={rootRef}
      onContextMenu={!formMode ? handleEmptyContextMenu : undefined}
      className="flex h-full flex-col px-4 pt-1 pb-2"
    >
      {!formMode && (
        <HeaderActions>
          <HeaderButton label={t("App hinzufügen")} onClick={openAddForm}>
            <Plus size={14} weight="bold" />
          </HeaderButton>
        </HeaderActions>
      )}

      {notice && (
        <div className="mb-1.5 flex shrink-0 items-center justify-between gap-2 rounded-[8px] bg-fill-1 px-2.5 py-1 text-caption text-red">
          <span className="truncate">{notice}</span>
          <button
            type="button"
            aria-label={t("Schließen")}
            onClick={() => setNotice(null)}
            className="pressable flex size-4 shrink-0 items-center justify-center rounded-full text-label-3 hover:text-label"
          >
            <X size={11} weight="bold" />
          </button>
        </div>
      )}

      {formMode ? (
        <EntryForm
          key={formMode.mode === "edit" ? formMode.entry.id : "add"}
          initialEntry={formMode.mode === "edit" ? formMode.entry : undefined}
          onCancel={() => setFormMode(null)}
          onSaved={() => setFormMode(null)}
        />
      ) : entries.length === 0 ? (
        <Empty
          icon={DotsNine}
          title={t("Noch keine Apps im Launchpad")}
          text={t("Füge Programme, Verknüpfungen oder Weblinks als große Kacheln hinzu.")}
          action={
            <Button primary icon={Plus} onClick={openAddForm}>
              {t("App hinzufügen")}
            </Button>
          }
        />
      ) : (
        <div
          ref={scrollerRef}
          className="min-h-0 flex-1 overflow-y-auto pt-1 pb-2 [scrollbar-width:none]"
        >
          <div data-no-drag="" className="grid grid-cols-5 gap-x-2.5 gap-y-3">
            {displayedEntries.map((entry) => {
              const isDragged = dragState?.id === entry.id;
              return (
                <motion.div
                  key={entry.id}
                  ref={(el) => {
                    if (el) tileRefs.current.set(entry.id, el);
                    else tileRefs.current.delete(entry.id);
                  }}
                  layout="position"
                  transition={springs.snappy}
                >
                  <LaunchpadTile
                    entry={entry}
                    unavailable={unavailableSet.has(entry.id)}
                    hidden={isDragged}
                    onClick={() => void handleLaunch(entry)}
                    onPointerDown={(e) => startTileDragArm(entry, e)}
                    onContextMenu={(e) => {
                      e.preventDefault();
                      e.stopPropagation();
                      if (dragSessionRef.current?.active) return;
                      setContextMenu({ entry, x: e.clientX, y: e.clientY });
                    }}
                  />
                </motion.div>
              );
            })}
          </div>
        </div>
      )}

      {dragState &&
        draggedEntry &&
        createPortal(
          <div
            className="pointer-events-none fixed z-[60]"
            style={{
              left: dragState.left,
              top: dragState.top,
              width: dragState.width,
              height: dragState.height,
            }}
          >
            <div className="scale-[1.06] rounded-[12px] bg-elevated/90 shadow-[0_10px_28px_rgb(0_0_0/0.6)] ring-1 ring-separator">
              <LaunchpadTileContent entry={draggedEntry} unavailable={unavailableSet.has(draggedEntry.id)} />
            </div>
          </div>,
          rootRef.current?.closest("[data-notch-hit]") ?? document.body,
        )}

      {contextMenu && (
        <LaunchpadContextMenu
          anchor={rootRef.current}
          entry={contextMenu.entry}
          x={contextMenu.x}
          y={contextMenu.y}
          onClose={() => setContextMenu(null)}
          onEdit={() => contextMenu.entry && openEditForm(contextMenu.entry)}
          onRunAdmin={() => contextMenu.entry && void handleLaunchAdmin(contextMenu.entry)}
          onAddNew={openAddForm}
          onDelete={() => {
            if (contextMenu.entry) removeLaunchpadEntry(contextMenu.entry.id);
            setContextMenu(null);
          }}
        />
      )}
    </div>
  );
}

function LaunchpadTile({
  entry,
  unavailable,
  hidden,
  onClick,
  onPointerDown,
  onContextMenu,
}: {
  entry: LaunchpadEntry;
  unavailable: boolean;
  hidden?: boolean;
  onClick: () => void;
  onPointerDown: (e: React.PointerEvent<HTMLButtonElement>) => void;
  onContextMenu: (e: React.MouseEvent) => void;
}) {
  return (
    <button
      type="button"
      onClick={onClick}
      onPointerDown={onPointerDown}
      onContextMenu={onContextMenu}
      title={entry.title}
      className={`pressable group w-full touch-none rounded-[12px] transition-colors hover:bg-fill-1 ${
        hidden ? "opacity-0" : ""
      }`}
    >
      <LaunchpadTileContent entry={entry} unavailable={unavailable} />
    </button>
  );
}

function LaunchpadTileContent({
  entry,
  unavailable,
}: {
  entry: LaunchpadEntry;
  unavailable: boolean;
}) {
  const [imgError, setImgError] = useState(false);

  useEffect(() => {
    setImgError(false);
  }, [entry.id, entry.icon]);

  const letter = (entry.title.trim()[0] || "?").toUpperCase();
  const showIcon = !!entry.icon && !imgError;

  return (
    <div
      className={`flex flex-col items-center gap-1.5 px-1 py-1.5 text-center ${
        unavailable ? "opacity-50" : ""
      }`}
    >
      <div
        className="flex shrink-0 items-center justify-center"
        style={{ width: TILE_ICON_SIZE, height: TILE_ICON_SIZE }}
      >
        {showIcon ? (
          <img
            src={entry.icon!}
            alt=""
            draggable={false}
            onError={() => setImgError(true)}
            className="object-contain"
            style={{
              width: TILE_ICON_SIZE,
              height: TILE_ICON_SIZE,
              borderRadius: TILE_ICON_RADIUS,
            }}
          />
        ) : (
          <span
            className="flex items-center justify-center bg-fill-2 font-semibold text-label-2 uppercase select-none"
            style={{
              width: TILE_ICON_SIZE,
              height: TILE_ICON_SIZE,
              borderRadius: TILE_ICON_RADIUS,
              fontSize: TILE_LETTER_FONT_SIZE,
            }}
          >
            {letter}
          </span>
        )}
      </div>
      <span className="line-clamp-2 w-full break-words text-caption leading-[16px] text-label-2 select-none group-hover:text-label">
        {entry.title}
      </span>
    </div>
  );
}

function LaunchpadContextMenu({
  anchor,
  entry,
  x,
  y,
  onClose,
  onEdit,
  onRunAdmin,
  onAddNew,
  onDelete,
}: {
  anchor: HTMLElement | null;
  entry: LaunchpadEntry | null;
  x: number;
  y: number;
  onClose: () => void;
  onEdit: () => void;
  onRunAdmin: () => void;
  onAddNew: () => void;
  onDelete: () => void;
}) {
  const menuRef = useRef<HTMLDivElement>(null);
  const [pos, setPos] = useState<MenuPos | null>(null);

  useLayoutEffect(() => {
    const host = anchor?.closest("[data-notch-hit]") ?? document.body;
    const bounds = host.getBoundingClientRect();
    const menuW = menuRef.current?.offsetWidth ?? 168;
    const menuH = menuRef.current?.offsetHeight ?? 36;
    const minLeft = bounds.left + MENU_EDGE;
    const maxLeft = Math.max(minLeft, bounds.right - menuW - MENU_EDGE);
    const minTop = bounds.top + MENU_EDGE;
    const maxTop = Math.max(minTop, bounds.bottom - menuH - MENU_EDGE);

    setPos({
      left: Math.min(Math.max(x, minLeft), maxLeft),
      top: Math.min(Math.max(y, minTop), maxTop),
    });
  }, [anchor, x, y, entry?.id, entry?.kind]);

  useEffect(() => {
    const onDown = (e: PointerEvent) => {
      if (!menuRef.current?.contains(e.target as Node)) onClose();
    };
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.preventDefault();
        e.stopPropagation();
        onClose();
      }
    };
    const onScroll = () => onClose();

    window.addEventListener("pointerdown", onDown);
    window.addEventListener("keydown", onKey, true);
    window.addEventListener("resize", onClose);
    window.addEventListener("scroll", onScroll, true);
    return () => {
      window.removeEventListener("pointerdown", onDown);
      window.removeEventListener("keydown", onKey, true);
      window.removeEventListener("resize", onClose);
      window.removeEventListener("scroll", onScroll, true);
    };
  }, [onClose]);

  const host = anchor?.closest("[data-notch-hit]") ?? document.body;

  return createPortal(
    <motion.div
      ref={menuRef}
      onContextMenu={(e) => {
        e.preventDefault();
        e.stopPropagation();
      }}
      className="pointer-events-auto fixed z-[60] min-w-[164px] rounded-[10px] bg-elevated p-1 shadow-[0_10px_30px_rgb(0_0_0/0.6)] ring-1 ring-separator"
      style={{
        left: pos?.left ?? x,
        top: pos?.top ?? y,
        visibility: pos ? "visible" : "hidden",
      }}
      initial={{ opacity: 0, transform: "scale(0.96)" }}
      animate={{ opacity: 1, transform: "scale(1)", transition: popover.enter }}
      exit={{ opacity: 0, transform: "scale(0.98)", transition: popover.exit }}
    >
      {entry ? (
        <>
          <ContextMenuItem icon={PencilSimple} label={t("Bearbeiten")} onClick={onEdit} />
          {entry.kind !== "url" && (
            <ContextMenuItem icon={ShieldCheck} label={t("Als Administrator ausführen")} onClick={onRunAdmin} />
          )}
          <ContextMenuItem icon={Plus} label={t("Neue App hinzufügen")} onClick={onAddNew} />
          <div className="my-1 h-px bg-separator" />
          <ContextMenuItem icon={Trash} label={t("Löschen")} onClick={onDelete} danger />
        </>
      ) : (
        <ContextMenuItem icon={Plus} label={t("Neue App hinzufügen")} onClick={onAddNew} />
      )}
    </motion.div>,
    host,
  );
}

function ContextMenuItem({
  icon: I,
  label,
  onClick,
  danger,
}: {
  icon: Icon;
  label: string;
  onClick: () => void;
  danger?: boolean;
}) {
  return (
    <button
      type="button"
      onClick={onClick}
      className={`flex h-7 w-full items-center gap-2 rounded-[6px] px-2 text-left text-footnote hover:bg-fill-2 ${
        danger ? "text-red" : "text-label-2 hover:text-label"
      }`}
    >
      <I size={13} weight="bold" />
      <span>{label}</span>
    </button>
  );
}

function EntryForm({
  initialEntry,
  onCancel,
  onSaved,
}: {
  initialEntry?: LaunchpadEntry;
  onCancel: () => void;
  onSaved: () => void;
}) {
  const isEditing = !!initialEntry;
  const mergedApps = useApps();
  const [title, setTitle] = useState(initialEntry?.title ?? "");
  const [target, setTarget] = useState(initialEntry?.target ?? "");
  const [icon, setIcon] = useState<string | null>(initialEntry?.icon ?? null);
  const [iconLabel, setIconLabel] = useState(initialEntry?.icon ? initialEntry.title : "");
  const [sourceAppId, setSourceAppId] = useState<string | undefined>(initialEntry?.sourceAppId);
  const [group, setGroup] = useState(initialEntry?.group ?? "");

  const [suggestionsOpen, setSuggestionsOpen] = useState(false);
  const [formError, setFormError] = useState<string | null>(null);
  const [targetStatus, setTargetStatus] = useState<"idle" | "checking" | "valid" | "missing" | "unsupported">("idle");
  const [picking, setPicking] = useState(false);
  const [submitting, setSubmitting] = useState(false);

  const titleWrapRef = useRef<HTMLDivElement>(null);
  const titleInputRef = useRef<HTMLInputElement>(null);
  const dropdownRef = useRef<HTMLDivElement>(null);
  const [dropdownPos, setDropdownPos] = useState<DropdownPos | null>(null);
  const iconReqSeq = useRef(0);

  // Ensure merged apps index is loaded when Launchpad opens before AppsView
  useEffect(() => {
    if (appsStore.get().length === 0) {
      void fetchApps();
    }
  }, []);

  const suggestions = useMemo(() => {
    const q = title.trim();
    if (!q) return [];
    const scored = mergedApps
      .map((app) => ({
        app,
        score: scoreApp(app.name, q),
        isPinned: false,
        recentIdx: -1,
      }))
      .filter((m) => m.score > 0);
    return rankAppMatches(scored).slice(0, MAX_SUGGESTIONS);
  }, [mergedApps, title]);

  // Request small 64px icons for visible suggestions
  useEffect(() => {
    if (!suggestionsOpen || suggestions.length === 0) return;
    requestAppIcons(
      suggestions.map((s) => s.id),
      true,
    );
  }, [suggestions, suggestionsOpen]);

  // Measure dropdown bounds inside [data-notch-hit]
  const measureDropdown = () => {
    const trigger = titleWrapRef.current?.getBoundingClientRect();
    if (!trigger) return;
    const bounds = titleWrapRef.current?.closest("[data-notch-hit]")?.getBoundingClientRect();
    const minY = (bounds?.top ?? 0) + MENU_EDGE;
    const maxY = Math.min(bounds?.bottom ?? window.innerHeight, window.innerHeight) - MENU_EDGE;
    const wanted = Math.min(180, suggestions.length * SUGGESTION_ROW_H + 8);
    const below = maxY - trigger.bottom - 4;
    const above = trigger.top - minY - 4;
    const up = below < wanted && above > below;
    const room = up ? above : below;
    setDropdownPos({
      left: trigger.left,
      width: trigger.width,
      up,
      maxHeight: Math.max(SUGGESTION_ROW_H + 8, Math.min(wanted, room)),
      ...(up
        ? { bottom: window.innerHeight - trigger.top + 4 }
        : { top: trigger.bottom + 4 }),
    });
  };

  useLayoutEffect(() => {
    if (suggestionsOpen && suggestions.length > 0) {
      measureDropdown();
    } else {
      setDropdownPos(null);
    }
  }, [suggestionsOpen, suggestions.length]); // eslint-disable-line react-hooks/exhaustive-deps

  // Close dropdown on outside click, resize, or scroll outside dropdown
  useEffect(() => {
    if (!suggestionsOpen) return;
    const close = () => setSuggestionsOpen(false);
    const onDown = (e: PointerEvent) => {
      const node = e.target as Node;
      if (!titleWrapRef.current?.contains(node) && !dropdownRef.current?.contains(node)) {
        setSuggestionsOpen(false);
      }
    };
    const onScroll = (e: Event) => {
      if (!dropdownRef.current?.contains(e.target as Node)) {
        setSuggestionsOpen(false);
      }
    };
    window.addEventListener("pointerdown", onDown);
    window.addEventListener("resize", close);
    window.addEventListener("scroll", onScroll, true);
    return () => {
      window.removeEventListener("pointerdown", onDown);
      window.removeEventListener("resize", close);
      window.removeEventListener("scroll", onScroll, true);
    };
  }, [suggestionsOpen]);

  // Escape closes suggestions dropdown first (stopPropagation), then closes form (stopPropagation)
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key !== "Escape") return;
      e.preventDefault();
      e.stopPropagation();
      if (suggestionsOpen && suggestions.length > 0) {
        setSuggestionsOpen(false);
      } else {
        onCancel();
      }
    };
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  }, [suggestionsOpen, suggestions.length, onCancel]);

  // Validate Target syntax and file existence (for .exe / .lnk)
  useEffect(() => {
    const syntax = classifyTargetSyntax(target);
    if (!syntax.valid) {
      setTargetStatus(syntax.reason === "empty" ? "idle" : "unsupported");
      return;
    }

    if (syntax.kind === "url") {
      setTargetStatus("valid");
      return;
    }

    let cancelled = false;
    setTargetStatus("checking");
    const timer = window.setTimeout(() => {
      void checkLaunchpadTargetExists(syntax.target).then((exists) => {
        if (!cancelled) {
          setTargetStatus(exists ? "valid" : "missing");
        }
      });
    }, 150);

    return () => {
      cancelled = true;
      window.clearTimeout(timer);
    };
  }, [target]);

  const targetErrorText =
    targetStatus === "unsupported"
      ? t("Nur .exe, .lnk oder http(s)://-URLs werden unterstützt")
      : targetStatus === "missing"
        ? t("Datei existiert nicht mehr")
        : null;

  const canSubmit =
    !submitting &&
    !picking &&
    title.trim().length > 0 &&
    targetStatus === "valid";

  const handleSelectSuggestion = (app: AppEntry) => {
    const chosenTarget = app.lnk_path || app.target_path;
    setTitle(app.name);
    setTarget(chosenTarget);
    setSourceAppId(app.id);
    setIconLabel(app.name);
    setSuggestionsOpen(false);
    setFormError(null);

    const seq = ++iconReqSeq.current;
    void fetchPathIcon(chosenTarget).then((dataUrl) => {
      if (iconReqSeq.current === seq) {
        setIcon(dataUrl);
      }
    });
  };

  const handleBrowseTarget = async () => {
    if (picking) return;
    setPicking(true);
    setFormError(null);
    try {
      const picked = await pickLaunchpadTarget();
      if (!picked) return;
      const chosenPath = picked.lnk_path || picked.target_path;
      setTarget(chosenPath);
      setSourceAppId(undefined);
      if (!title.trim()) {
        setTitle(picked.name);
      }
      setIconLabel(picked.name);
      const seq = ++iconReqSeq.current;
      void fetchPathIcon(chosenPath).then((dataUrl) => {
        if (iconReqSeq.current === seq) {
          setIcon(dataUrl);
        }
      });
    } catch (err) {
      setFormError(
        err === "missing"
          ? t("Datei existiert nicht mehr")
          : err === "unsupported"
            ? t("Nur .exe, .lnk oder http(s)://-URLs werden unterstützt")
            : t("Datei konnte nicht ausgewählt werden"),
      );
    } finally {
      setPicking(false);
    }
  };

  const handleBrowseIcon = async () => {
    if (picking) return;
    setPicking(true);
    setFormError(null);
    try {
      const dataUrl = await pickLaunchpadIcon();
      if (!dataUrl) return;
      iconReqSeq.current++;
      setIcon(dataUrl);
      setIconLabel(t("Eigenes Bild"));
    } catch {
      setFormError(t("Bild konnte nicht geladen werden"));
    } finally {
      setPicking(false);
    }
  };

  const handleSubmit = async () => {
    const cleanTitle = title.trim();
    const syntax = classifyTargetSyntax(target);
    if (!cleanTitle) {
      setFormError(t("Bitte einen Titel eingeben"));
      return;
    }
    if (!syntax.valid) {
      setFormError(t("Nur .exe, .lnk oder http(s)://-URLs werden unterstützt"));
      return;
    }

    setSubmitting(true);
    setFormError(null);
    try {
      if (syntax.kind !== "url") {
        const exists = await checkLaunchpadTargetExists(syntax.target);
        if (!exists) {
          setTargetStatus("missing");
          setFormError(t("Datei existiert nicht mehr"));
          return;
        }
      }

      if (isDuplicateLaunchpadEntry(cleanTitle, syntax.target, syntax.kind, initialEntry?.id)) {
        setFormError(t("Eintrag ist bereits vorhanden"));
        return;
      }

      const cleanGroup = group.trim();
      const payload = {
        title: cleanTitle,
        target: syntax.target,
        kind: syntax.kind,
        icon,
        ...(sourceAppId ? { sourceAppId } : {}),
        ...(cleanGroup ? { group: cleanGroup } : {}),
      };
      if (initialEntry) {
        updateLaunchpadEntry(initialEntry.id, payload);
      } else {
        addLaunchpadEntry(payload);
      }
      onSaved();
    } finally {
      setSubmitting(false);
    }
  };

  const host = titleWrapRef.current?.closest("[data-notch-hit]") ?? document.body;

  return (
    <div className="flex min-h-0 flex-1 flex-col justify-between gap-2 overflow-y-auto pt-1 pb-1 [scrollbar-width:none]">
      <div className="flex flex-col gap-2">
        <div className="font-heading text-footnote font-semibold text-label">
          {isEditing ? t("App bearbeiten") : t("Neue App hinzufügen")}
        </div>
        <FormRow label={t("Titel")}>
          <div ref={titleWrapRef} className="relative flex-1">
            <input
              ref={titleInputRef}
              type="text"
              spellCheck={false}
              autoComplete="off"
              autoFocus
              value={title}
              onClick={() => {
                if (title.trim().length > 0) setSuggestionsOpen(true);
              }}
              onChange={(e) => {
                setTitle(e.target.value);
                setSuggestionsOpen(e.target.value.trim().length > 0);
                setFormError(null);
              }}
              onKeyDown={(e) => {
                if (e.key === "Enter" && canSubmit) {
                  e.preventDefault();
                  void handleSubmit();
                }
              }}
              placeholder={t("App-Name eingeben …")}
              className="h-7 w-full rounded-[8px] bg-fill-2 px-2.5 text-footnote text-label outline-none placeholder:text-label-4"
            />
          </div>
        </FormRow>

        <FormRow label={t("Ziel")}>
          <div className="flex flex-1 items-center gap-1.5">
            <input
              type="text"
              spellCheck={false}
              autoComplete="off"
              value={target}
              onChange={(e) => {
                setTarget(e.target.value);
                setSourceAppId(undefined);
                setFormError(null);
              }}
              onKeyDown={(e) => {
                if (e.key === "Enter" && canSubmit) {
                  e.preventDefault();
                  void handleSubmit();
                }
              }}
              placeholder={t("Pfad (.exe / .lnk) oder https://…")}
              className="h-7 min-w-0 flex-1 rounded-[8px] bg-fill-2 px-2.5 text-footnote text-label outline-none placeholder:text-label-4"
            />
            <Button onClick={() => void handleBrowseTarget()} disabled={picking} icon={FolderOpen}>
              {t("Durchsuchen")}
            </Button>
          </div>
        </FormRow>

        <FormRow label={t("Icon")}>
          <div className="flex flex-1 items-center justify-between gap-2">
            <div className="flex min-w-0 items-center gap-2">
              {icon ? (
                <img src={icon} alt="" draggable={false} className="size-7 shrink-0 rounded-[7px] bg-fill-2 object-contain" />
              ) : (
                <span className="flex size-7 shrink-0 items-center justify-center rounded-[7px] bg-fill-2 text-caption font-semibold text-label-3 uppercase">
                  {(title.trim()[0] || "?").toUpperCase()}
                </span>
              )}
              <span className="truncate text-caption text-label-3">
                {icon ? iconLabel || t("Ausgewählt") : t("Standard-Buchstabe")}
              </span>
            </div>
            <div className="flex items-center gap-1">
              {icon && (
                <button
                  type="button"
                  title={t("Leeren")}
                  aria-label={t("Leeren")}
                  onClick={() => {
                    iconReqSeq.current++;
                    setIcon(null);
                    setIconLabel("");
                  }}
                  className="pressable flex size-7 items-center justify-center rounded-full bg-fill-1 text-label-3 hover:text-label"
                >
                  <X size={12} weight="bold" />
                </button>
              )}
              <Button onClick={() => void handleBrowseIcon()} disabled={picking} icon={ImageSquare}>
                {t("Icon wählen")}
              </Button>
            </div>
          </div>
        </FormRow>

        <FormRow label={t("Gruppe")}>
          <input
            type="text"
            spellCheck={false}
            autoComplete="off"
            value={group}
            onChange={(e) => setGroup(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Enter" && canSubmit) {
                e.preventDefault();
                void handleSubmit();
              }
            }}
            placeholder={t("optional")}
            className="h-7 flex-1 rounded-[8px] bg-fill-2 px-2.5 text-footnote text-label outline-none placeholder:text-label-4"
          />
        </FormRow>

        {(formError || targetErrorText) && (
          <div className="rounded-[8px] bg-fill-1 px-2.5 py-1 text-caption text-red">
            {formError || targetErrorText}
          </div>
        )}
      </div>

      <div className="flex items-center justify-end gap-1.5 pt-1">
        <Button onClick={onCancel}>
          {t("Abbrechen")}
        </Button>
        <Button primary disabled={!canSubmit} onClick={() => void handleSubmit()}>
          {isEditing ? t("Sichern") : t("Hinzufügen")}
        </Button>
      </div>

      {createPortal(
        <AnimatePresence>
          {suggestionsOpen && suggestions.length > 0 && dropdownPos && (
            <motion.div
              ref={dropdownRef}
              className="pointer-events-auto fixed z-[60] overflow-y-auto rounded-[10px] bg-elevated p-1 shadow-[0_10px_30px_rgb(0_0_0/0.6)] ring-1 ring-separator [scrollbar-width:none]"
              style={{
                left: dropdownPos.left,
                width: dropdownPos.width,
                top: dropdownPos.top,
                bottom: dropdownPos.bottom,
                maxHeight: dropdownPos.maxHeight,
                transformOrigin: dropdownPos.up ? "50% 100%" : "50% 0",
              }}
              initial={{
                opacity: 0,
                transform: `scale(0.96) translateY(${dropdownPos.up ? 2 : -2}px)`,
              }}
              animate={{
                opacity: 1,
                transform: "scale(1) translateY(0px)",
                transition: popover.enter,
              }}
              exit={{
                opacity: 0,
                transform: "scale(0.98)",
                transition: popover.exit,
              }}
            >
              {suggestions.map((app) => (
                <SuggestionRow
                  key={app.id}
                  app={app}
                  onSelect={() => handleSelectSuggestion(app)}
                />
              ))}
            </motion.div>
          )}
        </AnimatePresence>,
        host,
      )}
    </div>
  );
}

function SuggestionRow({ app, onSelect }: { app: AppEntry; onSelect: () => void }) {
  const { icon } = useAppIcon(app.id);
  const letter = (app.name.trim()[0] || "?").toUpperCase();

  return (
    <button
      type="button"
      onMouseDown={(e) => e.preventDefault()}
      onClick={onSelect}
      className="flex h-[30px] w-full items-center gap-2 rounded-[6px] px-2 text-left text-footnote text-label-2 hover:bg-fill-2 hover:text-label"
    >
      {icon ? (
        <img src={icon} alt="" draggable={false} className="size-4 shrink-0 rounded-[4px] object-contain" />
      ) : (
        <span className="flex size-4 shrink-0 items-center justify-center rounded-[4px] bg-fill-2 text-[10px] font-semibold text-label-3 uppercase">
          {letter}
        </span>
      )}
      <span className="truncate">{app.name}</span>
    </button>
  );
}

function FormRow({ label, children }: { label: string; children: ReactNode }) {
  return (
    <div className="flex items-center gap-3">
      <span className="w-16 shrink-0 text-footnote text-label-2">{label}</span>
      {children}
    </div>
  );
}
