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
import { Skeleton } from "../../ui/controls";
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

const METRIC_INFO: Record<MemoryMetric, { label: string; tip: string }> = {
  privateWorkingSet: { label: "Private WS", tip: "Private working set (exclusive physical RAM per process)" },
  workingSet: { label: "Working set", tip: "Working set (fallback; private working set unavailable)" },
  mixed: { label: "Mixed WS", tip: "Private working set with working set fallback for some processes" },
};

/*
 *   ┌────────────────────────────┬────────────────────────────┐
 *   │ CPU                  23 %  │ RAM                  42 %  │
 *   │ Ryzen 7 7800X3D            │ 13.4 / 32 GB               │
 *   ├────────────────────────────┼────────────────────────────┤
 *   │ GPU                  31 %  │ Ping                14 ms  │
 *   │ RTX 4070 Ti · 2.9 / 12 GB  │ 1.1.1.1                    │
 *   └────────────────────────────┴────────────────────────────┘
 *   TOP APPS             Private WS   SPEED TEST      Cloudflare
 *   ┌──────────────────────────────┐  ┌────────────────────────┐
 *   │ [i] Google Chrome     2.4 GB │  │ ↓ Download    280 Mbps │
 *   │ [i] Visual Studio ... 1.3 GB │  │ ────────────────────── │
 *   │ [i] Discord           640 MB │  │ ↑ Upload     54.2 Mbps │
 *   │ [i] Spotify           410 MB │  │ ━━━━━━━━━━━━━━━━       │
 *   │ [i] Steam             320 MB │  │ 50/25 MB · 10 s max    │
 *   └──────────────────────────────┘  │ [      Run test      ] │
 *                                     └────────────────────────┘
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
  const metric = METRIC_INFO[appsSnap?.metric ?? "privateWorkingSet"];
  const status = speedStatus(speed);

  return (
    <div className="flex h-full flex-col gap-2.5 px-4 pt-1 pb-2">
      <motion.div
        className="grid shrink-0 grid-cols-2 overflow-hidden rounded-[14px] bg-fill-1"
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

      <div className="flex items-stretch gap-2.5">
        <motion.section
          className="flex w-[360px] shrink-0 flex-col"
          initial={{ opacity: 0, transform: "translateY(4px)" }}
          animate={{ opacity: 1, transform: "translateY(0px)" }}
          transition={{ ...content.enter, delay: 0.04 }}
        >
          <div className="mb-1 flex h-4 items-center justify-between gap-2 px-1">
            <h3 className="font-heading text-caption font-medium tracking-wide text-label-3 uppercase">Top apps</h3>
            <span className="truncate text-caption text-label-3" title={metric.tip}>
              {metric.label}
            </span>
          </div>
          <div className="h-[180px] divide-y divide-separator overflow-hidden rounded-[14px] bg-fill-1">
            {!appsSnap && !appsError &&
              Array.from({ length: 5 }, (_, i) => (
                <div key={i} className="flex h-[36px] items-center gap-2 px-3">
                  <Skeleton className="size-4 shrink-0 rounded-[3px]" />
                  <Skeleton className="h-3 flex-1 rounded-[4px]" />
                  <Skeleton className="h-3 w-14 shrink-0 rounded-[4px]" />
                </div>
              ))}
            {!appsSnap && appsError && (
              <div className="flex h-full items-center justify-center px-3 text-center text-caption text-red" title={appsError}>
                <span className="line-clamp-3 break-words">{appsError}</span>
              </div>
            )}
            {appsSnap && appsSnap.apps.length === 0 && (
              <div className="flex h-full items-center justify-center px-3 text-caption text-label-3">No readable processes</div>
            )}
            {appsSnap &&
              appsSnap.apps.map((app) => (
                <div
                  key={app.id}
                  className="flex h-[36px] items-center gap-2 px-3"
                  title={`${app.name} (${app.id})${app.processes > 1 ? ` · ${app.processes} processes` : ""}`}
                >
                  {app.icon ? (
                    <img src={app.icon} alt="" draggable={false} className="size-4 shrink-0 rounded-[3px] object-contain" />
                  ) : (
                    <span className="flex size-4 shrink-0 items-center justify-center rounded-[3px] bg-fill-2 text-label-3">
                      <AppWindow size={11} weight="bold" />
                    </span>
                  )}
                  <span className="min-w-0 flex-1 truncate text-footnote text-label">{app.name}</span>
                  <span className="tabular w-[64px] shrink-0 text-right text-footnote font-medium text-label-2">{formatBytes(app.bytes, 1)}</span>
                </div>
              ))}
          </div>
        </motion.section>

        <motion.section
          className="flex min-w-0 flex-1 flex-col"
          initial={{ opacity: 0, transform: "translateY(4px)" }}
          animate={{ opacity: 1, transform: "translateY(0px)" }}
          transition={{ ...content.enter, delay: 0.08 }}
        >
          <div className="mb-1 flex h-4 items-center justify-between gap-2 px-1">
            <h3 className="font-heading text-caption font-medium tracking-wide text-label-3 uppercase">Speed test</h3>
            <span className="truncate text-caption text-label-3" title="Endpoint: https://speed.cloudflare.com/__down and /__up">
              Cloudflare
            </span>
          </div>
          <div className="flex h-[180px] flex-col overflow-hidden rounded-[14px] bg-fill-1 px-3 py-2.5">
            <div className="flex flex-col gap-1.5">
              <SpeedStat icon={ArrowDown} label="Download" value={speed.downloadMbps} active={speed.phase === "download"} />
              <span aria-hidden className="h-px w-full bg-separator" />
              <SpeedStat icon={ArrowUp} label="Upload" value={speed.uploadMbps} active={speed.phase === "upload"} />
            </div>
            <div className="mt-3.5 flex flex-col gap-1">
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
                className={`tabular h-[28px] overflow-hidden text-caption leading-[14px] ${
                  speed.phase === "error" ? "line-clamp-2 break-words text-red" : "line-clamp-2 text-label-3"
                }`}
                title={status.tip}
              >
                {status.label}
              </div>
            </div>
            <button
              onClick={running ? cancelTest : startTest}
              className={`pressable mt-auto flex h-7 w-full shrink-0 items-center justify-center gap-1.5 rounded-full px-3 text-footnote font-medium ${
                running ? "pressable-fill bg-fill-2 text-label" : "bg-label text-black"
              }`}
            >
              {running ? <Stop size={13} weight="bold" /> : <Play size={13} weight="bold" />}
              {running ? "Cancel" : "Run test"}
            </button>
          </div>
        </motion.section>
      </div>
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
    <div className="flex min-w-0 flex-col gap-0.5">
      <div className="flex items-center gap-1">
        <I size={12} weight="bold" className={`shrink-0 transition-colors duration-200 ${active ? "text-label" : "text-label-3"}`} />
        <span className="truncate text-caption text-label-3">{label}</span>
      </div>
      <div className="tabular truncate pl-4 text-body font-semibold text-label">{formatMbps(value)}</div>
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

function speedStatus(s: SpeedState): { label: string; tip: string } {
  const dlCap = (s.downloadMaxBytes / 1_000_000).toLocaleString(LOCALE, { maximumFractionDigits: 0 });
  const ulCap = (s.uploadMaxBytes / 1_000_000).toLocaleString(LOCALE, { maximumFractionDigits: 0 });
  switch (s.phase) {
    case "idle":
      return {
        label: `${dlCap}/${ulCap} MB · 10 s max`,
        tip: `On demand against speed.cloudflare.com · cap ${formatMb(s.downloadMaxBytes)} download / ${formatMb(s.uploadMaxBytes)} upload, 10 s per phase`,
      };
    case "download":
      return {
        label: `Down ${formatMb(s.downloadBytes)} / ${formatMb(s.downloadMaxBytes)}`,
        tip: `Downloading from speed.cloudflare.com · ${formatMb(s.downloadBytes)} / ${formatMb(s.downloadMaxBytes)} (10 s cap)`,
      };
    case "upload":
      return {
        label: `Up ${formatMb(s.uploadBytes)} / ${formatMb(s.uploadMaxBytes)}`,
        tip: `Uploading to speed.cloudflare.com · ${formatMb(s.uploadBytes)} / ${formatMb(s.uploadMaxBytes)} (10 s cap)`,
      };
    case "done":
      return {
        label: `Done · ${formatMb(s.downloadBytes)} / ${formatMb(s.uploadBytes)}`,
        tip: `Completed · ${formatMb(s.downloadBytes)} downloaded, ${formatMb(s.uploadBytes)} uploaded`,
      };
    case "cancelled":
      return {
        label: "Cancelled",
        tip: "Speed test cancelled",
      };
    case "error": {
      const msg = s.error || "Speed test failed";
      return { label: msg, tip: msg };
    }
  }
}
