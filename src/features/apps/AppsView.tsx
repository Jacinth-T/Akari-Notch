import { useEffect, useMemo, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { MagnifyingGlass, PushPin, X } from "@phosphor-icons/react";
import { motion } from "motion/react";
import { springs } from "../../design/motion";
import { t } from "../../i18n";
import { requestSize } from "../../notch/size";
import { dismissNotch } from "../../notch/useNotchState";
import { isNative, keyboardFocus } from "../../platform/native";
import { requestAppIcons, useAppIcon } from "./icons";
import {
  appsStore,
  appsFocusTrigger,
  checkFreshness,
  consumeFocusRequest,
  fetchApps,
  launchApp,
  pinnedApps,
  rankAppMatches,
  recentApps,
  scoreApp,
  togglePinApp,
  type AppEntry,
} from "./store";

const MAX_RESULTS = 8;
const BASE_HEIGHT = 160;
const ITEM_HEIGHT = 34;
const HEADER_HEIGHT = 24;

/**
 * Awaits native window focus, then focuses the input element.
 * If document.hasFocus() is not immediately true, retries over animation frames (cap ~10).
 */
async function focusSearchInput(input: HTMLInputElement | null) {
  if (!input) return;
  if (isNative) {
    try {
      await invoke("keyboard_focus", { focus: true });
    } catch {
      // ignore
    }
  } else {
    keyboardFocus(true);
  }

  let frame = 0;
  const maxFrames = 10;

  const tryFocus = () => {
    if (!input.isConnected) return;
    if (document.hasFocus() || frame >= maxFrames) {
      input.focus();
      return;
    }
    frame++;
    requestAnimationFrame(tryFocus);
  };

  tryFocus();
}

export function AppsView() {
  const apps = appsStore.use();
  const pinnedIds = pinnedApps.use();
  const recentIds = recentApps.use();

  const [query, setQuery] = useState("");
  const [selectedIndex, setSelectedIndex] = useState(0);
  const inputRef = useRef<HTMLInputElement>(null);
  const itemRefs = useRef<(HTMLButtonElement | null)[]>([]);

  // Load apps index & trigger 60s freshness check in background
  useEffect(() => {
    if (appsStore.get().length === 0) {
      void fetchApps();
    }
    void checkFreshness();
  }, []);

  // Focus input on mount if requested within last ~600ms or if document already has focus.
  // Hover-open does NOT focus (neither condition is met).
  useEffect(() => {
    const shouldFocus = consumeFocusRequest(600) || document.hasFocus();
    if (shouldFocus) {
      void focusSearchInput(inputRef.current);
    }
  }, []);

  // Focus input when explicitly requested while mounted (dock button click, notch body click, shortcut)
  useEffect(() => {
    return appsFocusTrigger.subscribe(() => {
      void focusSearchInput(inputRef.current);
    });
  }, []);

  useEffect(() => {
    return () => {
      if (document.activeElement === inputRef.current) {
        inputRef.current?.blur();
      }
    };
  }, []);

  // Map of known apps for O(1) lookup
  const appMap = useMemo(() => {
    const map = new Map<string, AppEntry>();
    for (const a of apps) map.set(a.id, a);
    return map;
  }, [apps]);

  const pinnedSet = useMemo(() => new Set(pinnedIds), [pinnedIds]);

  // When query is empty: Pinned apps, then last 8 launched (excluding pinned)
  const { pinnedSection, recentSection, matchingResults, allSelectable } = useMemo(() => {
    const trimmed = query.trim();
    if (!trimmed) {
      const pinnedList = pinnedIds
        .map((id) => appMap.get(id))
        .filter((a): a is AppEntry => !!a);

      const recentList = recentIds
        .filter((id) => !pinnedSet.has(id))
        .map((id) => appMap.get(id))
        .filter((a): a is AppEntry => !!a)
        .slice(0, MAX_RESULTS);

      // Fallback: if no pinned or recent apps yet, show first 8 alphabetical apps
      const fallbackList =
        pinnedList.length === 0 && recentList.length === 0
          ? apps.slice(0, MAX_RESULTS)
          : [];

      return {
        pinnedSection: pinnedList,
        recentSection: recentList,
        matchingResults: fallbackList,
        allSelectable:
          pinnedList.length > 0 || recentList.length > 0
            ? [...pinnedList, ...recentList]
            : fallbackList,
      };
    }

    // Matching query: rank pinned first, then match score, then recency tie-breaker, then alphabetical
    const scored = apps
      .map((app) => ({
        app,
        score: scoreApp(app.name, trimmed),
        isPinned: pinnedSet.has(app.id),
        recentIdx: recentIds.indexOf(app.id),
      }))
      .filter((m) => m.score > 0);

    const matches = rankAppMatches(scored).slice(0, MAX_RESULTS);

    return {
      pinnedSection: [],
      recentSection: [],
      matchingResults: matches,
      allSelectable: matches,
    };
  }, [apps, appMap, pinnedIds, pinnedSet, recentIds, query]);

  // Keep selected index within bounds
  useEffect(() => {
    setSelectedIndex((idx) => {
      if (allSelectable.length === 0) return 0;
      return Math.min(idx, allSelectable.length - 1);
    });
  }, [allSelectable.length]);

  // Request icons only for rows currently visible, debounced when searching
  useEffect(() => {
    const isSearching = query.trim().length > 0;
    const ids = allSelectable.map((a) => a.id);
    requestAppIcons(ids, isSearching);
  }, [allSelectable, query]);

  // Adapt notch height to result count
  useEffect(() => {
    const isSearching = query.trim().length > 0;
    const count = allSelectable.length;
    let targetH = BASE_HEIGHT;
    if (count === 0) {
      targetH = 220;
    } else if (isSearching) {
      targetH = Math.min(520, Math.max(240, 150 + count * ITEM_HEIGHT));
    } else {
      const headers = (pinnedSection.length > 0 ? 1 : 0) + (recentSection.length > 0 ? 1 : 0);
      targetH = Math.min(520, Math.max(250, 140 + count * ITEM_HEIGHT + headers * HEADER_HEIGHT));
    }
    requestSize("apps", { w: 520, h: targetH });
  }, [allSelectable.length, pinnedSection.length, recentSection.length, query]);

  // Reset size on unmount
  useEffect(() => () => requestSize("apps", null), []);

  // Scroll selected item into view
  useEffect(() => {
    itemRefs.current[selectedIndex]?.scrollIntoView({ block: "nearest" });
  }, [selectedIndex]);

  const handleLaunch = async (app: AppEntry) => {
    try {
      inputRef.current?.blur();
      await launchApp(app.id);
      dismissNotch();
    } catch (err) {
      console.error(err);
    }
  };

  const handleKeyDown = (e: React.KeyboardEvent) => {
    if (e.key === "ArrowDown") {
      e.preventDefault();
      if (allSelectable.length > 0) {
        setSelectedIndex((i) => (i + 1) % allSelectable.length);
      }
    } else if (e.key === "ArrowUp") {
      e.preventDefault();
      if (allSelectable.length > 0) {
        setSelectedIndex((i) => (i - 1 + allSelectable.length) % allSelectable.length);
      }
    } else if (e.key === "Enter") {
      e.preventDefault();
      const current = allSelectable[selectedIndex];
      if (current) {
        void handleLaunch(current);
      }
    } else if (e.key === "Escape") {
      if (query.length > 0) {
        // Esc clears the query first
        e.preventDefault();
        e.stopPropagation();
        setQuery("");
        setSelectedIndex(0);
      }
      // If query is empty, let event bubble to useNotchState to close notch
    } else if (e.ctrlKey && e.key.toLowerCase() === "p") {
      e.preventDefault();
      const current = allSelectable[selectedIndex];
      if (current) {
        togglePinApp(current.id);
      }
    }
  };

  let globalRowIndex = 0;

  return (
    <div className="flex h-full flex-col px-4 pt-1 pb-1">
      {/* Search Input Bar */}
      <div className="relative mb-1.5 flex items-center shrink-0">
        <MagnifyingGlass
          size={15}
          weight="bold"
          className="absolute left-3 text-label-3 pointer-events-none"
        />
        <input
          ref={inputRef}
          data-search=""
          value={query}
          onFocus={() => void checkFreshness()}
          onChange={(e) => {
            setQuery(e.target.value);
            setSelectedIndex(0);
          }}
          onKeyDown={handleKeyDown}
          placeholder={t("Apps durchsuchen …")}
          className="w-full rounded-[12px] bg-fill-1 py-2 pr-8 pl-9 text-body text-label outline-none placeholder:text-label-4"
        />
        {query.length > 0 && (
          <button
            title={t("Leeren")}
            onClick={() => {
              setQuery("");
              setSelectedIndex(0);
              inputRef.current?.focus();
            }}
            className="pressable absolute right-2.5 flex size-5 items-center justify-center rounded-full text-label-3 hover:text-label"
          >
            <X size={12} weight="bold" />
          </button>
        )}
      </div>

      {/* Results / Sections List */}
      <div className="flex-1 overflow-y-auto min-h-0 [scrollbar-width:none]">
        {allSelectable.length === 0 ? (
          <div className="flex h-24 items-center justify-center text-footnote text-label-3">
            {t("Keine Apps gefunden")}
          </div>
        ) : query.trim() ? (
          // Matching results
          <div className="flex flex-col gap-0.5">
            {matchingResults.map((app, idx) => (
              <AppRow
                key={app.id}
                app={app}
                isPinned={pinnedSet.has(app.id)}
                isSelected={selectedIndex === idx}
                ref={(el) => {
                  itemRefs.current[idx] = el;
                }}
                onSelect={() => void handleLaunch(app)}
                onTogglePin={() => togglePinApp(app.id)}
                onMouseEnter={() => setSelectedIndex(idx)}
              />
            ))}
          </div>
        ) : (
          // Empty query: Pinned apps then Recent apps
          <div className="flex flex-col gap-2">
            {pinnedSection.length > 0 && (
              <div>
                <div className="px-2.5 py-1 text-caption font-semibold tracking-wider text-label-3 uppercase">
                  {t("Angepinnt")}
                </div>
                <div className="flex flex-col gap-0.5">
                  {pinnedSection.map((app) => {
                    const idx = globalRowIndex++;
                    return (
                      <AppRow
                        key={app.id}
                        app={app}
                        isPinned={true}
                        isSelected={selectedIndex === idx}
                        ref={(el) => {
                          itemRefs.current[idx] = el;
                        }}
                        onSelect={() => void handleLaunch(app)}
                        onTogglePin={() => togglePinApp(app.id)}
                        onMouseEnter={() => setSelectedIndex(idx)}
                      />
                    );
                  })}
                </div>
              </div>
            )}

            {recentSection.length > 0 && (
              <div>
                <div className="px-2.5 py-1 text-caption font-semibold tracking-wider text-label-3 uppercase">
                  {t("Zuletzt geöffnet")}
                </div>
                <div className="flex flex-col gap-0.5">
                  {recentSection.map((app) => {
                    const idx = globalRowIndex++;
                    return (
                      <AppRow
                        key={app.id}
                        app={app}
                        isPinned={false}
                        isSelected={selectedIndex === idx}
                        ref={(el) => {
                          itemRefs.current[idx] = el;
                        }}
                        onSelect={() => void handleLaunch(app)}
                        onTogglePin={() => togglePinApp(app.id)}
                        onMouseEnter={() => setSelectedIndex(idx)}
                      />
                    );
                  })}
                </div>
              </div>
            )}

            {pinnedSection.length === 0 && recentSection.length === 0 && (
              <div className="flex flex-col gap-0.5">
                {matchingResults.map((app, idx) => (
                  <AppRow
                    key={app.id}
                    app={app}
                    isPinned={false}
                    isSelected={selectedIndex === idx}
                    ref={(el) => {
                      itemRefs.current[idx] = el;
                    }}
                    onSelect={() => void handleLaunch(app)}
                    onTogglePin={() => togglePinApp(app.id)}
                    onMouseEnter={() => setSelectedIndex(idx)}
                  />
                ))}
              </div>
            )}
          </div>
        )}
      </div>
    </div>
  );
}

interface AppRowProps {
  app: AppEntry;
  isPinned: boolean;
  isSelected: boolean;
  ref: (el: HTMLButtonElement | null) => void;
  onSelect: () => void;
  onTogglePin: () => void;
  onMouseEnter: () => void;
}

function AppRow({
  app,
  isPinned,
  isSelected,
  ref,
  onSelect,
  onTogglePin,
  onMouseEnter,
}: AppRowProps) {
  const { icon } = useAppIcon(app.id);
  const [imgError, setImgError] = useState(false);

  useEffect(() => {
    setImgError(false);
  }, [app.id, icon]);

  const letter = (app.name.trim()[0] || "?").toUpperCase();
  const showIcon = !!icon && !imgError;

  return (
    <button
      ref={ref}
      onClick={onSelect}
      onMouseEnter={onMouseEnter}
      className={`group relative flex h-8 w-full items-center justify-between rounded-[8px] px-2.5 text-left text-body transition-colors duration-150 ${
        isSelected ? "text-label" : "text-label-2 hover:text-label"
      }`}
    >
      {isSelected && (
        <motion.span
          layoutId="app-selection-pill"
          className="absolute inset-0 rounded-[8px] bg-fill-2"
          transition={springs.snappy}
        />
      )}
      <div className="relative flex min-w-0 items-center gap-2.5 flex-1">
        <div className="relative flex size-6 shrink-0 items-center justify-center">
          {showIcon ? (
            <img
              src={icon}
              alt=""
              draggable={false}
              onError={() => setImgError(true)}
              className="size-6 shrink-0 rounded-[6px] object-contain"
            />
          ) : (
            <span className="flex size-6 shrink-0 items-center justify-center rounded-[6px] bg-fill-2 text-caption font-semibold text-label-2 select-none uppercase">
              {letter}
            </span>
          )}
        </div>
        <span className="truncate select-none">{app.name}</span>
        {isPinned && (
          <PushPin
            size={11}
            weight="fill"
            className="text-label-3 shrink-0"
          />
        )}
      </div>
      <div
        className="relative z-10 shrink-0"
        onPointerDown={(e) => e.stopPropagation()}
      >
        <button
          title={isPinned ? t("Lösen") : t("Anheften")}
          onClick={(e) => {
            e.stopPropagation();
            onTogglePin();
          }}
          className={`pressable flex size-6 items-center justify-center rounded-[6px] text-label-3 hover:text-label transition-opacity ${
            isPinned || isSelected ? "opacity-100" : "opacity-0 group-hover:opacity-100"
          }`}
        >
          <PushPin size={13} weight={isPinned ? "fill" : "bold"} />
        </button>
      </div>
    </button>
  );
}
