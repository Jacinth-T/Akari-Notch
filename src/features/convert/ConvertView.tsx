import { useEffect, useState } from "react";
import { AnimatePresence, motion } from "motion/react";
import {
  ArrowsLeftRight,
  CheckCircle,
  File,
  FileAudio,
  FileText,
  FileVideo,
  Table,
  Folder,
  FolderOpen,
  ImageSquare,
  Sparkle,
  UploadSimple,
  WarningCircle,
  X,
  type Icon,
} from "@phosphor-icons/react";
import { content, fade, spin, springs } from "../../design/motion";
import { formatBytes } from "../../lib/format";
import { drop, takeDropped, usePasteFiles } from "../../platform/drop";
import { PasteHint } from "../shelf/ShelfView";
import { convertFiles, probeFiles, revealFile, type ConvertResult, type DroppedFile, type FileKind } from "../../platform/services";
import { Button, Segmented, Slider } from "../../ui/controls";
import { UnitsPanel } from "./units";
import { HeaderActions } from "../../notch/header";

const kindIcon: Record<FileKind, Icon> = { image: ImageSquare, audio: FileAudio, video: FileVideo, document: FileText, table: Table, folder: Folder, other: File };

/**
 * Target formats per file type. Video → MP3 extracts the audio. DDS = game texture
 * (BC3 with mipmaps). Documents: PDF input only gives the text; PDF output prints via Edge.
 */
const targets: Record<Exclude<FileKind, "other" | "folder">, string[]> = {
  image: ["png", "jpg", "webp", "ico", "bmp", "dds"],
  audio: ["mp3", "m4a", "wav", "flac"],
  video: ["mp4", "webm", "gif", "mp3"],
  document: ["pdf", "docx", "txt", "md", "html"],
  table: ["xlsx", "csv", "pdf", "json", "html"],
};

const gifTargets = ["mp4", "webm", "png", "jpg", "webp"];

const sizes = [
  { value: "0", label: "Original" },
  { value: "2048", label: "2048" },
  { value: "1024", label: "1024" },
  { value: "512", label: "512" },
];

/** Same binary MB unit as formatBytes (1 MB = 1024 × 1024 bytes). */
const BYTES_PER_MB = 1024 * 1024;
const maxSizePresets = [
  { value: "1", label: "1" },
  { value: "8", label: "8" },
  { value: "25", label: "25" },
  { value: "100", label: "100" },
  { value: "custom", label: "Custom" },
];

type Mode = "files" | "units";
type QualityMode = "quality" | "maxSize";

export function ConvertView() {
  const [mode, setMode] = useState<Mode>("files");
  return (
    <div className="flex h-full flex-col px-4 pt-1 pb-1">
      <HeaderActions>
        <Segmented
          id="convert-mode"
          size="sm"
          value={mode}
          onChange={setMode}
          options={[
            { value: "files", label: "Files" },
            { value: "units", label: "Units" },
          ]}
        />
      </HeaderActions>
      <div className="relative min-h-0 flex-1">
        <AnimatePresence mode="popLayout" initial={false}>
          <motion.div
            key={mode}
            className="absolute inset-0"
            initial={{ opacity: 0, filter: "blur(4px)" }}
            animate={{ opacity: 1, filter: "blur(0px)", transition: content.enter }}
            exit={{ opacity: 0, filter: "blur(4px)", transition: content.exit }}
          >
            {mode === "files" ? <FilesPanel /> : <UnitsPanel />}
          </motion.div>
        </AnimatePresence>
      </div>
    </div>
  );
}

function FilesPanel() {
  const { dragging } = drop.use();
  const [files, setFiles] = useState<DroppedFile[]>([]);
  const [ffmpeg, setFfmpeg] = useState(true);
  const [target, setTarget] = useState<string | null>(null);
  const [quality, setQuality] = useState(85);
  const [size, setSize] = useState("0");
  const [qualityMode, setQualityMode] = useState<QualityMode>("quality");
  const [maxMbPreset, setMaxMbPreset] = useState("8");
  const [customMb, setCustomMb] = useState("10");
  const [busy, setBusy] = useState(false);
  const [results, setResults] = useState<ConvertResult[] | null>(null);
  const [nothing, setNothing] = useState(false);
  usePasteFiles(() => {
    setNothing(true);
    setTimeout(() => setNothing(false), 1600);
  });

  // Take files as soon as they land on the notch (even if it was closed).
  const dropped = drop.use().dropped;
  useEffect(() => {
    const paths = takeDropped();
    if (!paths?.length) return;
    void probeFiles(paths).then((p) => {
      setFiles(p.files);
      setFfmpeg(p.ffmpeg);
      setResults(null);
      const kind = commonKind(p.files);
      const droppedAllGif = p.files.length > 0 && p.files.every((f) => f.ext === "gif");
      if (droppedAllGif) {
        setTarget(p.ffmpeg ? "mp4" : "png");
      } else {
        // Preselect a format none of the files has yet.
        setTarget(kind ? (targets[kind].find((t) => !p.files.some((f) => sameFormat(f.ext, t))) ?? targets[kind][0]) : null);
      }
    });
  }, [dropped]);

  const hasFolder = files.some((f) => f.kind === "folder");
  const kind = commonKind(files);
  const allGif = files.length > 0 && files.every((f) => f.ext === "gif");
  const hasGif = files.some((f) => f.ext === "gif");
  const options = allGif ? gifTargets : kind ? targets[kind] : [];
  const isVideoTarget = target === "mp4" || target === "webm";
  const needsFfmpeg = kind === "audio" || kind === "video" || (allGif && isVideoTarget);
  const showFirstFrameNote = hasGif && (target === "png" || target === "jpg" || target === "webp");
  const canMaxSize = supportsMaxSize(target);
  const usingMaxSize = canMaxSize && qualityMode === "maxSize";
  const showQuality = canMaxSize && !usingMaxSize;
  const rawMb = maxMbPreset === "custom" ? Number(customMb.trim().replace(",", ".")) : Number(maxMbPreset);
  const maxBytes = usingMaxSize && Number.isFinite(rawMb) && rawMb > 0 ? Math.round(rawMb * BYTES_PER_MB) : null;
  const invalidMaxSize = usingMaxSize && (maxBytes === null || maxBytes <= 0);

  // Files already in the target format are skipped unless compressing to a max file size.
  const pending = target ? files.filter((f) => usingMaxSize || !sameFormat(f.ext, target)) : [];

  const run = async () => {
    if (!target || pending.length === 0 || invalidMaxSize) return;
    setBusy(true);
    setResults(
      await convertFiles(
        pending.map((f) => f.path),
        target,
        quality,
        kind === "image" && !usingMaxSize && size !== "0" ? Number(size) : null,
        usingMaxSize ? maxBytes : null,
      ),
    );
    setBusy(false);
  };

  const reset = () => {
    setFiles([]);
    setResults(null);
    setTarget(null);
  };

  if (files.length === 0) {
    return (
      <motion.div
        className={`flex h-full flex-col items-center justify-center gap-1.5 rounded-[14px] border-[1.5px] border-dashed transition-colors duration-200 ${
          dragging ? "border-label-2 bg-fill-2" : "border-fill-3 bg-fill-1"
        }`}
        animate={{ transform: dragging ? "scale(1.015)" : "scale(1)" }}
        transition={springs.snappy}
      >
        <UploadSimple size={22} weight="bold" className={dragging ? "text-label" : "text-label-3"} />
        <span className="font-heading text-body text-label-2">{dragging ? "Release to convert" : "Drag images, audio, video, documents or spreadsheets here"}</span>
        <PasteHint nothing={nothing} />
      </motion.div>
    );
  }

  const done = results?.filter((r) => r.output) ?? [];
  const failed = results?.filter((r) => r.error) ?? [];

  return (
    <div className="flex h-full flex-col gap-2">
      <div className="min-h-0 flex-1 overflow-y-auto rounded-[12px] bg-fill-1 [scrollbar-width:none]">
        {files.map((f) => {
          const I = kindIcon[f.kind];
          const r = results?.find((x) => x.input === f.path);
          const skipped = !!target && !usingMaxSize && sameFormat(f.ext, target);
          return (
            <div key={f.path} className="flex h-8 items-center gap-2.5 border-b border-separator px-3 last:border-0">
              <I size={15} weight="duotone" className={`shrink-0 ${skipped ? "text-label-4" : "text-label-2"}`} />
              <span className={`min-w-0 flex-1 truncate text-footnote transition-colors duration-150 ${skipped ? "text-label-3" : "text-label"}`}>{f.name}</span>
              {skipped && <span className="text-caption text-label-4">{`already ${target?.toUpperCase() ?? ""}`}</span>}
              {f.kind !== "folder" && <span className="tabular text-caption text-label-3">{formatBytes(f.size)}</span>}
              <span className="flex w-4 justify-center">
                {busy && !r && !skipped && (
                  <motion.span className="flex text-label-3" animate={{ rotate: 360 }} transition={spin}>
                    <Sparkle size={12} weight="fill" />
                  </motion.span>
                )}
                {r?.output && <CheckCircle size={14} weight="fill" className="text-green" />}
                {r?.error && (
                  <span title={r.error}>
                    <WarningCircle size={14} weight="fill" className="text-red" />
                  </span>
                )}
              </span>
            </div>
          );
        })}
      </div>

      <AnimatePresence mode="popLayout" initial={false}>
        {results ? (
          <motion.div
            key="result"
            className="flex items-center gap-2"
            initial={{ opacity: 0, transform: "translateY(4px)" }}
            animate={{ opacity: 1, transform: "translateY(0px)", transition: content.enter }}
            exit={{ opacity: 0, transition: content.exit }}
          >
            <span className="min-w-0 flex-1 truncate text-footnote text-label-2">
              {done.length > 0 && (done.length === 1 ? "1 file converted" : `${done.length} files converted`)}
              {failed.length > 0 && <span className="text-red">{done.length ? " · " : ""}{`${failed.length} failed`} – {failed[0].error!}</span>}
            </span>
            {done[0]?.output && (
              <Button icon={FolderOpen} onClick={() => revealFile(done[0].output!)}>
                Show
              </Button>
            )}
            <Button onClick={reset}>New</Button>
          </motion.div>
        ) : (
          <motion.div key="options" className="flex flex-col gap-2" initial={{ opacity: 0 }} animate={{ opacity: 1, transition: content.enter }} exit={{ opacity: 0, transition: content.exit }}>
            {hasFolder ? (
              <div className="text-caption text-label-3">Folders cannot be converted.</div>
            ) : !kind ? (
              <div className="text-caption text-label-3">Mixed or unknown file types – please one kind at a time (e.g. only images or only documents).</div>
            ) : needsFfmpeg && !ffmpeg && !allGif ? (
              <div className="text-caption text-label-3">
                Audio/video needs ffmpeg: <span className="font-mono text-label-2">winget install Gyan.FFmpeg</span>
              </div>
            ) : (
              <div className="flex flex-col gap-1">
                <div className="flex items-center gap-1">
                  <ArrowsLeftRight size={13} weight="bold" className="mr-1 shrink-0 text-label-3" />
                  <div className="flex min-w-0 items-center gap-1">
                    {options.map((t) => (
                      <button
                        key={t}
                        onClick={() => setTarget(t)}
                        className={`pressable pressable-fill relative h-6 shrink-0 rounded-full px-2 text-caption font-semibold uppercase ${t === target ? "text-black" : "text-label-2"}`}
                      >
                        {t === target && <motion.span layoutId="convert-target" className="absolute inset-0 rounded-full bg-label" transition={springs.snappy} />}
                        <span className="relative">{t}</span>
                      </button>
                    ))}
                  </div>
                  {canMaxSize && (
                    <div className="ml-auto shrink-0">
                      <Segmented
                        id="convert-quality-mode"
                        size="sm"
                        value={qualityMode}
                        onChange={setQualityMode}
                        options={[
                          { value: "quality", label: "Quality" },
                          { value: "maxSize", label: "Max size" },
                        ]}
                      />
                    </div>
                  )}
                </div>
                {allGif && isVideoTarget && !ffmpeg && (
                  <div className="text-caption text-label-3">
                    MP4/WebM needs ffmpeg: <span className="font-mono text-label-2">winget install Gyan.FFmpeg</span>
                  </div>
                )}
                {showFirstFrameNote && (
                  <div className="text-caption text-label-3">First frame only for animated GIFs</div>
                )}
              </div>
            )}

            <div className="flex items-center gap-2.5">
              {kind === "image" && !(allGif && isVideoTarget) && !usingMaxSize && (
                <Segmented id="convert-size" size="sm" value={size} onChange={setSize} options={sizes} />
              )}
              {showQuality && (
                <div className="flex min-w-0 flex-1 items-center gap-2">
                  <span className="text-caption text-label-3">Quality</span>
                  <Slider label="Quality" value={quality} min={30} max={100} step={5} onChange={setQuality} />
                  <span className="tabular w-7 text-right text-caption text-label-2">{quality}</span>
                </div>
              )}
              {usingMaxSize && (
                <div className="flex min-w-0 flex-1 items-center gap-1.5">
                  <Segmented id="convert-max-mb" size="sm" value={maxMbPreset} onChange={setMaxMbPreset} options={maxSizePresets} />
                  {maxMbPreset === "custom" && (
                    <input
                      type="text"
                      inputMode="decimal"
                      aria-label="Custom max size in MB"
                      value={customMb}
                      onChange={(e) => setCustomMb(e.target.value)}
                      placeholder="MB"
                      className={`tabular h-5 w-12 rounded-full bg-fill-2 px-2 text-center text-caption text-label outline-none ${invalidMaxSize ? "ring-1 ring-red" : ""}`}
                    />
                  )}
                  <span className="shrink-0 text-caption text-label-3">MB</span>
                </div>
              )}
              <div className="ml-auto flex shrink-0 gap-1.5">
                <button aria-label="Clear" onClick={reset} className="pressable pressable-fill flex size-7 items-center justify-center rounded-full text-label-3">
                  <X size={12} weight="bold" />
                </button>
                <Button primary disabled={!target || busy || pending.length === 0 || invalidMaxSize || (needsFfmpeg && !ffmpeg)} onClick={() => void run()}>
                  {busy ? "Converting …" : pending.length > 1 ? `Convert ${pending.length}` : "Convert"}
                </Button>
              </div>
            </div>
          </motion.div>
        )}
      </AnimatePresence>
      <AnimatePresence>
        {dragging && (
          <motion.div
            className="pointer-events-none absolute inset-0 flex items-center justify-center rounded-[14px] border-[1.5px] border-dashed border-label-2 bg-black/70 text-body text-label"
            initial={{ opacity: 0 }}
            animate={{ opacity: 1 }}
            exit={{ opacity: 0 }}
            transition={fade}
          >
            Release to replace these files
          </motion.div>
        )}
      </AnimatePresence>
    </div>
  );
}

function supportsMaxSize(target: string | null): boolean {
  return target === "jpg" || target === "mp3" || target === "m4a" || target === "mp4" || target === "webm";
}

function sameFormat(ext: string, target: string): boolean {
  const norm = (e: string) => ({ jpeg: "jpg", tif: "tiff", htm: "html", markdown: "md", xlsm: "xlsx" })[e] ?? e;
  return norm(ext) === norm(target);
}

function commonKind(files: DroppedFile[]): Exclude<FileKind, "other" | "folder"> | null {
  const kinds = new Set(files.map((f) => f.kind));
  if (kinds.size !== 1) return null;
  const k = [...kinds][0];
  return k === "other" || k === "folder" ? null : k;
}
