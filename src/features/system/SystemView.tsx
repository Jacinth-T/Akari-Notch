import { useEffect, useRef, useState } from "react";
import { motion } from "motion/react";
import { AppWindow, ArrowDown, ArrowUp, Cpu, Play, Stop, WifiHigh, type Icon } from "@phosphor-icons/react";
import { content, springs } from "../../design/motion";
import { formatBytes, LOCALE } from "../../lib/format";
import {
  fetchSystemApps,
  runSpeedTest,
  type MemoryMetric,
  type SpeedTestPhase,
  type SystemAppsSnapshot,
} from "../../platform/services";
import { Button, Skeleton } from "../../ui/controls";
import { GpuIcon, RamIcon } from "../../ui/icons";
import { system, useSystemShown } from "./store";

const APPS_POLL_MS = 3000;
const DOWNLOAD_CAP_BYTES = 50_000_000;
const UPLOAD_CAP_BYTES = 25_000_000;

type UiSpeedPhase = "idle" | SpeedTestPhase;

interface SpeedState {
  phase: UiSpeedPhase;
  downloadMbps: number | null;
  uploadMbps: number | null;
  downloadBytes: number;
  uploadBytes: number;
  downloadMaxBytes: number;
  uploadMaxBytes: number;
  progress: number;
  error: string | null;
}

const INITIAL_SPEED: SpeedState = {
  phase: "idle",
  downloadMbps: null,
  uploadMbps: null,
  downloadBytes: 0,
  uploadBytes: 0,
  downloadMaxBytes: DOWNLOAD_CAP_BYTES,
  uploadMaxBytes: UPLOAD_CAP_BYTES,
  progress: 0,
  error: null,
};

const METRIC_LABEL: Record<MemoryMetric, string> = {
  privateWorkingSet: "Private working set",
  workingSet: "Working set",
  mixed: "Private WS (mixed)",
};

/*
 *   ┌────────────────────────────┬────────────────────────────┐
 *   │ CPU                  23 %  │ RAM                  42 %  │
 *   │ Ryzen 7 7800X3D            │ 13.4 / 32 GB               │
 *   ├────────────────────────────┼────────────────────────────┤
 *   │ GPU                  31 %  │ Ping                14 ms  │
 *   │ RTX 4070 Ti · 2.9 / 12 GB  │ 1.1.1.1                    │
 *   └────────────────────────────┴────────────────────────────┘
 *   TOP APPS                              Private working set
 *   ┌─────────────────────────────────────────────────────────┐
 *   │ [i] Google Chrome                        18 proc  2.4 GB│
 *   │ ... (5 rows, refreshed every 3 s while open)            │
 *   └─────────────────────────────────────────────────────────┘
 *   SPEED TEST                           speed.cloudflare.com
 *   ┌─────────────────────────────────────────────────────────┐
 *   │ ↓ Download  280 Mbps | ↑ Upload  54.2 Mbps   [Run test] │
 *   │ ━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━                          │
 *   │ On demand · cap 50 MB down / 25 MB up, 10 s each        │
 *   └─────────────────────────────────────────────────────────┘
 */
export function SystemView() {
  useSystemShown({ ping: true });
  const { stats: s } = system.use();
  const [appsSnap, setAppsSnap] = useState<SystemAppsSnapshot | null>(null);
  const [appsError, setAppsError] = useState<string | null>(null);
  const [speed, setSpeed] = useState<SpeedState>(INITIAL_SPEED);
  const testAbortRef = useRef<AbortController | null>(null);

  // Refresh top 5 apps every 3 s only while this tab is mounted.
  useEffect(() => {
    let alive = true;
    let inFlight = false;
    const load = () => {
      if (inFlight) return;
      inFlight = true;
      void fetchSystemApps()
        .then((next) => {
          if (!alive) return;
          setAppsSnap(next);
          setAppsError(null);
        })
        .catch((err) => {
          if (!alive) return;
          setAppsError(err instanceof Error ? err.message : String(err));
        })
        .finally(() => {
          inFlight = false;
        });
    };
    load();
    const id = setInterval(load, APPS_POLL_MS);
    return () => {
      alive = false;
      clearInterval(id);
    };
  }, []);

  // Cancel any running speed test immediately when the tab closes or switches away.
  useEffect(() => {
    return () => {
      testAbortRef.current?.abort();
      testAbortRef.current = null;
    };
  }, []);

  const running = speed.phase === "download" || speed.phase === "upload";

  const startTest = () => {
    testAbortRef.current?.abort();
    const controller = new AbortController();
    testAbortRef.current = controller;
    setSpeed({ ...INITIAL_SPEED, phase: "download" });

    void runSpeedTest((p) => {
      if (controller.signal.aborted) return;
      setSpeed({
        phase: p.phase,
        downloadMbps: p.downloadMbps,
        uploadMbps: p.uploadMbps,
        downloadBytes: p.downloadBytes,
        uploadBytes: p.uploadBytes,
        downloadMaxBytes: p.downloadMaxBytes,
        uploadMaxBytes: p.uploadMaxBytes,
        progress: p.progress,
        error: p.error,
      });
    }, controller.signal)
      .catch((err) => {
        if (controller.signal.aborted) return;
        const msg = err instanceof Error ? err.message : String(err);
        setSpeed((prev) => ({
          ...prev,
          phase: "error",
          error: prev.error ?? msg,
        }));
      })
      .finally(() => {
        if (testAbortRef.current === controller) {
          testAbortRef.current = null;
        }
      });
  };

  const cancelTest = () => {
    const active = testAbortRef.current;
    testAbortRef.current = null;
    active?.abort();
    setSpeed((prev) => ({ ...prev, phase: "cancelled", progress: 0, error: null }));
  };

  const gb = (b: number) => (b / 1024 ** 3).toLocaleString(LOCALE, { maximumFractionDigits: 1 });
  const mem = s && s.memTotal > 0 ? (s.memUsed / s.memTotal) * 100 : 0;

  return (
    <div className="flex h-full flex-col gap-2.5 px-4 pt-1 pb-2">
      <motion.div
        className="grid grid-cols-2 overflow-hidden rounded-[14px] bg-fill-1"
        initial={{ opacity: 0, transform: "translateY(4px)" }}
        animate={{ opacity: 1, transform: "translateY(0px)" }}
        transition={content.enter}
      >
        <Readout
          icon={Cpu}
          label="CPU"
          detail={s?.cpuName || "Loading…"}
          value={s ? `${Math.round(s.cpu)} %` : "–"}
          level={s?.cpu ?? 0}
          className="border-r border-b border-separator"
        />
        <Readout
          icon={RamIcon}
          label="RAM"
          detail={s ? `${gb(s.memUsed)} / ${gb(s.memTotal)} GB` : "Loading…"}
          value={s ? `${Math.round(mem)} %` : "–"}
          level={s ? mem : 0}
          className="border-b border-separator"
        />
        <Readout
          icon={GpuIcon}
          label="GPU"
          detail={
            s
              ? [s.gpuName, s.gpuMemTotal ? `${gb(s.gpuMemUsed)} / ${gb(s.gpuMemTotal)} GB` : null].filter(Boolean).join(" · ") || "Not available"
              : "Loading…"
          }
          value={s ? (s.gpu === null ? "–" : `${Math.round(s.gpu)} %`) : "–"}
          level={s?.gpu ?? 0}
          className="border-r border-separator"
        />
        <Readout
          icon={WifiHigh}
          label="Ping"
          detail="1.1.1.1"
          value={s ? (s.ping === null ? "Offline" : `${s.ping} ms`) : "–"}
          level={s ? (s.ping === null ? 100 : s.ping >= 150 ? 95 : s.ping >= 60 ? 70 : 0) : 0}
        />
      </motion.div>

      <motion.section
        initial={{ opacity: 0, transform: "translateY(4px)" }}
        animate={{ opacity: 1, transform: "translateY(0px)" }}
        transition={{ ...content.enter, delay: 0.04 }}
      >
        <div className="mb-1 flex items-center justify-between px-1">
          <h3 className="font-heading text-caption font-medium tracking-wide text-label-3 uppercase">Top apps</h3>
          <span className="text-caption text-label-3">{appsSnap ? METRIC_LABEL[appsSnap.metric] : "Private working set"}</span>
        </div>
        <div className="divide-y divide-separator overflow-hidden rounded-[14px] bg-fill-1">
          {!appsSnap && !appsError &&
            Array.from({ length: 5 }, (_, i) => (
              <div key={i} className="flex h-[30px] items-center gap-2 px-3">
                <Skeleton className="size-4 shrink-0 rounded-[3px]" />
                <Skeleton className="h-3 flex-1 rounded-[4px]" />
                <Skeleton className="h-3 w-14 shrink-0 rounded-[4px]" />
              </div>
            ))}
          {!appsSnap && appsError && (
            <div className="flex h-[150px] items-center justify-center px-3 text-center text-caption text-red">{appsError}</div>
          )}
          {appsSnap && appsSnap.apps.length === 0 && (
            <div className="flex h-[150px] items-center justify-center px-3 text-caption text-label-3">No readable processes</div>
          )}
          {appsSnap &&
            appsSnap.apps.map((app) => (
              <div key={app.id} className="flex h-[30px] items-center gap-2 px-3">
                {app.icon ? (
                  <img src={app.icon} alt="" draggable={false} className="size-4 shrink-0 rounded-[3px] object-contain" />
                ) : (
                  <span className="flex size-4 shrink-0 items-center justify-center rounded-[3px] bg-fill-2 text-label-3">
                    <AppWindow size={11} weight="bold" />
                  </span>
                )}
                <span className="min-w-0 flex-1 truncate text-footnote text-label" title={`${app.name} (${app.id})`}>
                  {app.name}
                </span>
                {app.processes > 1 && <span className="tabular shrink-0 text-caption text-label-3">{app.processes} proc</span>}
                <span className="tabular w-[68px] shrink-0 text-right text-footnote font-medium text-label-2">{formatBytes(app.bytes, 1)}</span>
              </div>
            ))}
        </div>
      </motion.section>

      <motion.section
        initial={{ opacity: 0, transform: "translateY(4px)" }}
        animate={{ opacity: 1, transform: "translateY(0px)" }}
        transition={{ ...content.enter, delay: 0.08 }}
      >
        <div className="mb-1 flex items-center justify-between px-1">
          <h3 className="font-heading text-caption font-medium tracking-wide text-label-3 uppercase">Speed test</h3>
          <span className="text-caption text-label-3">speed.cloudflare.com</span>
        </div>
        <div className="flex flex-col gap-2 rounded-[14px] bg-fill-1 px-3 py-2.5">
          <div className="flex items-center gap-3">
            <SpeedStat icon={ArrowDown} label="Download" value={speed.downloadMbps} active={speed.phase === "download"} />
            <span aria-hidden className="h-7 w-px shrink-0 bg-separator" />
            <SpeedStat icon={ArrowUp} label="Upload" value={speed.uploadMbps} active={speed.phase === "upload"} />
            <Button primary={!running} icon={running ? Stop : Play} onClick={running ? cancelTest : startTest}>
              {running ? "Cancel" : "Run test"}
            </Button>
          </div>
          <div className="flex flex-col gap-1.5">
            <div className="relative h-1 w-full overflow-hidden rounded-full bg-fill-2">
              <motion.div
                className={`absolute inset-0 origin-left rounded-full ${
                  speed.phase === "done" ? "bg-green" : speed.phase === "error" ? "bg-red" : "bg-label"
                }`}
                initial={false}
                animate={{ transform: `scaleX(${speed.phase === "done" ? 1 : speed.phase === "idle" || speed.phase === "cancelled" ? 0 : speed.progress})` }}
                transition={springs.morph}
              />
            </div>
            <div
              className={`tabular min-h-[14px] text-caption ${
                speed.phase === "error" ? "line-clamp-2 break-words text-red" : "truncate text-label-3"
              }`}
              title={speedStatusText(speed)}
            >
              {speedStatusText(speed)}
            </div>
          </div>
        </div>
      </motion.section>
    </div>
  );
}

/** Traffic-light colors only when it gets critical, otherwise everything stays monochrome. */
export function levelColor(level: number): string {
  return level >= 90 ? "var(--color-red)" : level >= 70 ? "var(--color-orange)" : "var(--color-label)";
}

function Readout(props: { icon: Icon; label: string; detail: string; value: string; level: number; className?: string }) {
  const I = props.icon;
  const color = levelColor(props.level);
  return (
    <div className={`flex h-[44px] items-center justify-between gap-2.5 px-3 ${props.className ?? ""}`}>
      <div className="min-w-0">
        <div className="flex items-center gap-1.5">
          <I size={13} weight="bold" className="shrink-0 text-label-3" />
          <span className="text-footnote font-medium text-label">{props.label}</span>
        </div>
        <div className="tabular truncate pl-[19px] text-caption text-label-3" title={props.detail}>
          {props.detail}
        </div>
      </div>
      <span className="tabular shrink-0 text-right text-body font-semibold transition-colors duration-300" style={{ color }}>
        {props.value}
      </span>
    </div>
  );
}

function SpeedStat({ icon: I, label, value, active }: { icon: Icon; label: string; value: number | null; active: boolean }) {
  return (
    <div className="flex min-w-0 flex-1 items-center gap-2">
      <I size={14} weight="bold" className={`shrink-0 transition-colors duration-200 ${active ? "text-label" : "text-label-3"}`} />
      <div className="min-w-0">
        <div className="text-caption text-label-3">{label}</div>
        <div className="tabular truncate text-body font-semibold text-label">{formatMbps(value)}</div>
      </div>
    </div>
  );
}

function formatMbps(value: number | null): string {
  if (value === null || !Number.isFinite(value)) return "–";
  const digits = value >= 100 ? 0 : 1;
  return `${value.toLocaleString(LOCALE, { minimumFractionDigits: digits, maximumFractionDigits: digits })} Mbps`;
}

function formatMb(bytes: number): string {
  return `${(bytes / 1_000_000).toLocaleString(LOCALE, { maximumFractionDigits: 1 })} MB`;
}

function speedStatusText(s: SpeedState): string {
  switch (s.phase) {
    case "idle":
      return `On demand · cap ${formatMb(s.downloadMaxBytes)} down / ${formatMb(s.uploadMaxBytes)} up, 10 s each`;
    case "download":
      return `Downloading… ${formatMb(s.downloadBytes)} / ${formatMb(s.downloadMaxBytes)}`;
    case "upload":
      return `Uploading… ${formatMb(s.uploadBytes)} / ${formatMb(s.uploadMaxBytes)}`;
    case "done":
      return `Done · ${formatMb(s.downloadBytes)} down, ${formatMb(s.uploadBytes)} up`;
    case "cancelled":
      return "Cancelled";
    case "error":
      return s.error || "Speed test failed";
  }
}
