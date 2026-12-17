import { useCallback, useEffect, useState } from "react";
import { motion } from "motion/react";
import { ArrowClockwise, Gauge, SlidersHorizontal, WarningCircle } from "@phosphor-icons/react";
import { content, spin, springs } from "../../design/motion";
import { formatAgo, formatIn } from "../../lib/format";
import { HeaderActions, HeaderButton } from "../../notch/header";
import { navigate } from "../../notch/nav";
import { fetchUsage, type UsageId, type UsageProvider, type UsageWindow } from "../../platform/services";
import { settings } from "../../settings/store";
import { BrandLogo, brandName } from "../../ui/brands";
import { Button, Empty, Skeleton } from "../../ui/controls";

/** Rust caches per provider (Claude 5 min), so polling more often costs nothing. */
const POLL_MS = 60_000;

const windowLabel: Record<string, string> = {
  session: "Session",
  weekly: "Week",
  "weekly-opus": "Week · Opus",
  "weekly-sonnet": "Week · Sonnet",
  daily: "Today",
  monthly: "Month",
};

export const usageError: Record<string, string> = {
  "not-found": "Not found on this PC",
  "not-signed-in": "Not signed in",
  expired: "Sign-in expired – open the app briefly",
  "rate-limited": "Rate-limited – retrying in a few minutes",
  offline: "No connection",
  failed: "Fetch failed",
};

/*
 *   ┌ ✳ Claude  Max ───────┐ ┌ ⌘ ChatGPT  Plus ─────┐
 *   │ Session      44 %    │ │ Session      71 %    │
 *   │ ━━━━━━━━━──────────── │ │ ━━━━━━━━━━━━━━━───── │
 *   │ in 2 h     56 % left │ │ in 48 min  29 % left │
 *   └──────────────────────┘ └──────────────────────┘
 * Like OmniNotch: one card per provider, one bar per limit window.
 */
export function UsageView() {
  const enabled = settings.use().usage;
  const ids = (Object.keys(enabled) as UsageId[]).filter((id) => enabled[id]);
  const key = ids.join(",");
  const [providers, setProviders] = useState<UsageProvider[] | null>(null);
  const [loading, setLoading] = useState(false);
  const [now, setNow] = useState(Date.now);

  const load = useCallback(() => {
    setLoading(true);
    void fetchUsage(key ? key.split(",") : []).then((p) => {
      setProviders(p);
      setNow(Date.now());
      setLoading(false);
    });
  }, [key]);

  useEffect(() => {
    load();
    const poll = setInterval(load, POLL_MS);
    const tick = setInterval(() => setNow(Date.now()), 30_000);
    return () => {
      clearInterval(poll);
      clearInterval(tick);
    };
  }, [load]);

  const actions = (
    <HeaderActions>
      <HeaderButton label="Refresh" onClick={load}>
        <motion.span className="flex" animate={{ rotate: loading ? 360 : 0 }} transition={loading ? spin : { duration: 0 }}>
          <ArrowClockwise size={14} weight="bold" />
        </motion.span>
      </HeaderButton>
      <HeaderButton label="Manage providers" onClick={() => navigate("settings", "usage")}>
        <SlidersHorizontal size={14} weight="bold" />
      </HeaderButton>
    </HeaderActions>
  );

  if (ids.length === 0) {
    return (
      <Empty
        icon={Gauge}
        title="No providers enabled"
        text="Choose in Settings which AI plans to show."
        action={<Button onClick={() => navigate("settings", "usage")}>Choose providers</Button>}
      />
    );
  }

  const list: (Partial<UsageProvider> & { id: UsageId })[] = providers ?? ids.map((id) => ({ id }));
  return (
    <div className="flex h-full gap-2 overflow-x-auto px-4 pt-1 pb-2 [scrollbar-width:none]">
      {actions}
      {list.map((p, i) => (
        <motion.div
          key={p.id}
          className="flex min-w-[168px] flex-1 flex-col rounded-[14px] bg-fill-1 px-3 py-2.5"
          initial={{ opacity: 0, transform: "translateY(4px)" }}
          animate={{ opacity: 1, transform: "translateY(0px)" }}
          transition={{ ...content.enter, delay: 0.05 * i }}
        >
          <div className="mb-2 flex items-center gap-1.5">
            <BrandLogo id={p.id} size={14} className="shrink-0 text-label" />
            <span className="font-heading text-footnote font-semibold text-label">{brandName[p.id]}</span>
            {p.plan && <span className="truncate rounded-full bg-fill-2 px-1.5 text-caption text-label-2">{p.plan}</span>}
          </div>
          {!p.windows ? (
            <div className="flex flex-col gap-2">
              <Skeleton className="h-3 w-full" />
              <Skeleton className="h-3 w-3/4" />
            </div>
          ) : p.windows.length === 0 ? (
            <div className="flex flex-1 flex-col items-start justify-center gap-1 pb-2 text-caption text-label-3">
              <WarningCircle size={14} weight="bold" />
              {usageError[p.error ?? "failed"] ?? p.error ?? ""}
            </div>
          ) : (
            <>
              <div className="flex flex-col gap-2">
                {p.windows.map((w) => (
                  <WindowRow key={w.kind} w={w} now={now} />
                ))}
              </div>
              <div className="mt-auto pt-2 text-caption text-label-4" title={p.error ? (usageError[p.error] ?? "") : undefined}>
                {p.error ? `As of ${formatAgo(now - p.updatedAt!)}` : formatAgo(now - p.updatedAt!)}
              </div>
            </>
          )}
        </motion.div>
      ))}
    </div>
  );
}

function WindowRow({ w, now }: { w: UsageWindow; now: number }) {
  const used = Math.max(0, Math.min(100, w.usedPercent));
  const label = w.kind.startsWith("model:") ? w.kind.slice(6) : (windowLabel[w.kind] ?? w.kind);
  const fill = used >= 95 ? "var(--color-red)" : used >= 80 ? "var(--color-orange)" : "var(--color-label)";

  return (
    <div className="text-caption">
      <div className="mb-1 flex items-baseline justify-between gap-2">
        <span className="truncate text-label-2">{label}</span>
        <span className="tabular font-semibold text-label">{Math.round(used)} %</span>
      </div>
      <div className="relative h-[5px] overflow-hidden rounded-full bg-fill-2">
        <motion.div
          className="absolute inset-0 rounded-full"
          style={{ backgroundColor: fill }}
          initial={{ transform: "translateX(-100%)" }}
          animate={{ transform: `translateX(${used - 100}%)` }}
          transition={springs.morph}
        />
      </div>
      <div className="tabular mt-1 flex justify-between gap-2 text-label-3">
        <span className="truncate" title="Resets">{w.resetsAt ? formatIn(w.resetsAt - now) : ""}</span>
        <span className={`shrink-0 whitespace-nowrap ${used >= 95 ? "text-red" : ""}`}>{`${Math.round(100 - used)} % left`}</span>
      </div>
    </div>
  );
}
