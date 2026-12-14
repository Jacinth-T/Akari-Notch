import { useEffect, useLayoutEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { createPortal } from "react-dom";
import { AnimatePresence, motion } from "motion/react";
import { DotsNine, FolderOpen, ImageSquare, PencilSimple, Plus, ShieldCheck, Trash, X, type Icon } from "@phosphor-icons/react";
import { popover } from "../../design/motion";
import { t } from "../../i18n";
import { HeaderActions, HeaderButton } from "../../notch/header";
import { dismissNotch } from "../../notch/useNotchState";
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
  const rootRef = useRef<HTMLDivElement>(null);

  const unavailableSet = useMemo(() => new Set(unavailableIds), [unavailableIds]);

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
        <div className="min-h-0 flex-1 overflow-y-auto pt-1 pb-2 [scrollbar-width:none]">
          <div className="grid grid-cols-5 gap-x-2.5 gap-y-3">
            {entries.map((entry) => (
              <LaunchpadTile
                key={entry.id}
                entry={entry}
                unavailable={unavailableSet.has(entry.id)}
                onClick={() => void handleLaunch(entry)}
                onContextMenu={(e) => {
                  e.preventDefault();
                  e.stopPropagation();
                  setContextMenu({ entry, x: e.clientX, y: e.clientY });
                }}
              />
            ))}
          </div>
        </div>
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
  onClick,
  onContextMenu,
}: {
  entry: LaunchpadEntry;
  unavailable: boolean;
  onClick: () => void;
  onContextMenu: (e: React.MouseEvent) => void;
}) {
  const [imgError, setImgError] = useState(false);

  useEffect(() => {
    setImgError(false);
  }, [entry.id, entry.icon]);

  const letter = (entry.title.trim()[0] || "?").toUpperCase();
  const showIcon = !!entry.icon && !imgError;

  return (
    <button
      type="button"
      onClick={onClick}
      onContextMenu={onContextMenu}
      title={entry.title}
      className={`pressable group flex flex-col items-center gap-1.5 rounded-[12px] px-1 py-1.5 text-center transition-colors hover:bg-fill-1 ${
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
    </button>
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
        <div className="text-footnote font-semibold text-label">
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
