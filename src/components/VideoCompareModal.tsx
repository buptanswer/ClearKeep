import { useEffect, useRef, useState } from "react";
import { openPath } from "@tauri-apps/plugin-opener";
import {
  AlertTriangle,
  ExternalLink,
  FolderOpen,
  Pause,
  Play,
  RotateCcw,
  Star,
  X,
} from "lucide-react";
import { api, formatBytes, formatDuration, videoUrl } from "../lib";
import type { DuplicateGroup } from "../types";

interface VideoCompareModalProps {
  group: DuplicateGroup;
  onClose: () => void;
  onSwapKeep: (groupId: string, itemId: number) => void;
}

export function VideoCompareModal({
  group,
  onClose,
  onSwapKeep,
}: VideoCompareModalProps) {
  const leftRef = useRef<HTMLVideoElement>(null);
  const rightRef = useRef<HTMLVideoElement>(null);
  const [playing, setPlaying] = useState(false);
  const [currentTime, setCurrentTime] = useState(0);
  const [duration, setDuration] = useState(0);
  const [codecErr, setCodecErr] = useState<Record<number, boolean>>({});

  const items = group.items;
  const keepItem = items.find((i) => i.recommendedKeep) ?? items[0];
  const [compareIdx, setCompareIdx] = useState(() =>
    Math.max(
      0,
      items.findIndex((i) => i.id !== keepItem.id),
    ),
  );
  const otherItem = items[compareIdx] ?? items[1] ?? items[0];

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") onClose();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onClose]);

  const togglePlay = async () => {
    const l = leftRef.current;
    const r = rightRef.current;
    if (playing) {
      l?.pause();
      r?.pause();
      setPlaying(false);
    } else {
      const t = Math.min(l?.currentTime ?? 0, r?.currentTime ?? 0);
      if (l) l.currentTime = t;
      if (r) r.currentTime = t;
      await Promise.allSettled([l?.play(), r?.play()]);
      setPlaying(true);
    }
  };

  const handleSeek = (t: number) => {
    setCurrentTime(t);
    if (leftRef.current) leftRef.current.currentTime = t;
    if (rightRef.current) rightRef.current.currentTime = t;
  };

  const handleRestart = () => {
    handleSeek(0);
  };

  const maxDur =
    duration ||
    Math.max(
      keepItem.media?.durationSecs ?? 0,
      otherItem.media?.durationSecs ?? 0,
    );

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/75 p-4 backdrop-blur-sm">
      <div className="ck-card flex h-[88vh] w-full max-w-6xl flex-col overflow-hidden rounded-2xl shadow-2xl">
        {/* Header */}
        <div className="flex flex-wrap items-center justify-between gap-3 border-b border-[var(--ck-border)] px-5 py-3">
          <div className="flex items-center gap-3">
            <h3 className="text-sm font-semibold">视频同步播放对比</h3>
            {items.length > 2 && (
              <select
                value={compareIdx}
                onChange={(e) => setCompareIdx(Number(e.target.value))}
                className="ck-surface-subtle rounded-lg px-2 py-1 text-xs outline-none"
              >
                {items.map((it, idx) =>
                  it.id !== keepItem.id ? (
                    <option key={it.id} value={idx}>
                      对比：{it.fileName}
                    </option>
                  ) : null,
                )}
              </select>
            )}
          </div>
          <button
            type="button"
            onClick={onClose}
            className="rounded-lg p-1.5 text-[var(--ck-text-muted)] hover:bg-slate-500/10 hover:text-[var(--ck-text)]"
          >
            <X className="h-4 w-4" />
          </button>
        </div>

        {/* Dual Players */}
        <div className="grid flex-1 grid-cols-1 gap-2 overflow-hidden bg-slate-950 p-3 md:grid-cols-2">
          {[
            { item: keepItem, ref: leftRef, label: "★ 保留", mute: false },
            { item: otherItem, ref: rightRef, label: "对比", mute: true },
          ].map(({ item, ref, label, mute }) => (
            <div
              key={item.id}
              className="relative flex flex-col overflow-hidden rounded-xl border border-white/10 bg-black"
            >
              <div className="absolute top-2.5 left-2.5 z-10 rounded-md bg-black/75 px-2 py-0.5 text-[11px] font-medium text-white backdrop-blur-sm">
                {label}：{item.fileName} ({item.media?.width}×{item.media?.height})
              </div>
              {codecErr[item.id] ? (
                <div className="flex flex-1 flex-col items-center justify-center gap-2 p-6 text-center text-xs text-slate-300">
                  <AlertTriangle className="h-6 w-6 text-amber-400" />
                  <p>当前内置播放器不支持该编码（{item.media?.videoCodec?.toUpperCase()}）</p>
                  <button
                    type="button"
                    onClick={() => openPath(item.path).catch(() => {})}
                    className="inline-flex items-center gap-1.5 rounded-lg bg-blue-600 px-3 py-1.5 text-xs font-medium text-white hover:bg-blue-700"
                  >
                    <ExternalLink className="h-3.5 w-3.5" />
                    用系统播放器打开
                  </button>
                </div>
              ) : (
                <video
                  ref={ref}
                  src={videoUrl(item.id)}
                  muted={mute}
                  playsInline
                  preload="metadata"
                  onError={() =>
                    setCodecErr((prev) => ({ ...prev, [item.id]: true }))
                  }
                  onLoadedMetadata={(e) => {
                    if (!mute && e.currentTarget.duration > 0) {
                      setDuration(e.currentTarget.duration);
                    }
                  }}
                  onTimeUpdate={(e) => {
                    if (!mute) setCurrentTime(e.currentTarget.currentTime);
                  }}
                  onEnded={() => setPlaying(false)}
                  className="h-full w-full object-contain"
                />
              )}
            </div>
          ))}
        </div>

        {/* Shared transport bar */}
        <div className="flex items-center gap-3 border-t border-[var(--ck-border)] bg-[var(--ck-surface-subtle)] px-5 py-2.5">
          <button
            type="button"
            onClick={togglePlay}
            className="inline-flex h-8 w-8 items-center justify-center rounded-full bg-blue-600 text-white hover:bg-blue-700"
            title={playing ? "暂停" : "同步播放"}
          >
            {playing ? (
              <Pause className="h-4 w-4" />
            ) : (
              <Play className="h-4 w-4 translate-x-[1px]" />
            )}
          </button>
          <button
            type="button"
            onClick={handleRestart}
            className="rounded-md p-1.5 text-[var(--ck-text-muted)] hover:bg-slate-500/10"
            title="回到开头"
          >
            <RotateCcw className="h-4 w-4" />
          </button>
          <span className="w-12 text-right text-xs tabular-nums text-[var(--ck-text-muted)]">
            {formatDuration(currentTime)}
          </span>
          <input
            type="range"
            min={0}
            max={Math.max(0.1, maxDur)}
            step={0.05}
            value={Math.min(currentTime, maxDur || 0)}
            onChange={(e) => handleSeek(Number(e.target.value))}
            className="flex-1 accent-blue-600"
          />
          <span className="w-12 text-xs tabular-nums text-[var(--ck-text-muted)]">
            {formatDuration(maxDur)}
          </span>
        </div>

        {/* Spec comparison */}
        <div className="grid grid-cols-2 gap-4 border-t border-[var(--ck-border)] px-5 py-3 text-xs">
          {[keepItem, otherItem].map((item) => (
            <div key={item.id} className="space-y-1">
              <div className="flex items-center justify-between gap-2">
                <div className="flex min-w-0 items-center gap-1.5 font-semibold">
                  {item.recommendedKeep && (
                    <Star className="h-3.5 w-3.5 shrink-0 fill-emerald-500 text-emerald-500" />
                  )}
                  <span className="truncate">{item.fileName}</span>
                </div>
                <div className="flex shrink-0 items-center gap-1.5">
                  {!item.recommendedKeep && (
                    <button
                      type="button"
                      onClick={() => onSwapKeep(group.groupId, item.id)}
                      className="rounded-md border border-blue-500/30 bg-blue-500/10 px-2 py-0.5 text-[11px] font-medium text-blue-600 hover:bg-blue-500/15 dark:text-blue-400"
                    >
                      改留此视频
                    </button>
                  )}
                  <button
                    type="button"
                    onClick={() => openPath(item.path).catch(() => {})}
                    className="rounded p-1 text-[var(--ck-text-muted)] hover:bg-slate-500/10"
                    title="系统播放器打开"
                  >
                    <ExternalLink className="h-3.5 w-3.5" />
                  </button>
                  <button
                    type="button"
                    onClick={() => api.revealInExplorer(item.path).catch(() => {})}
                    className="rounded p-1 text-[var(--ck-text-muted)] hover:bg-slate-500/10"
                    title="定位文件"
                  >
                    <FolderOpen className="h-3.5 w-3.5" />
                  </button>
                </div>
              </div>
              <div className="flex flex-wrap items-center gap-x-3 text-[11px] text-[var(--ck-text-muted)] tabular-nums">
                <span>
                  {item.media?.width}×{item.media?.height}
                </span>
                <span>{formatBytes(item.size)}</span>
                <span>{formatDuration(item.media?.durationSecs)}</span>
                <span className="uppercase">{item.media?.videoCodec}</span>
                {item.media?.videoBitrate ? (
                  <span>{(item.media.videoBitrate / 1_000_000).toFixed(1)} Mbps</span>
                ) : null}
                {item.media?.fps ? <span>{Math.round(item.media.fps)} fps</span> : null}
                <span>{item.media?.hasAudio ? "含音轨" : "无音轨"}</span>
              </div>
            </div>
          ))}
        </div>
      </div>
    </div>
  );
}
