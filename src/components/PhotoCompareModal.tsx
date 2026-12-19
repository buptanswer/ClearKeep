import { useEffect, useState } from "react";
import {
  Columns2,
  FolderOpen,
  SplitSquareHorizontal,
  Star,
  X,
  ZoomIn,
  ZoomOut,
} from "lucide-react";
import { api, formatBytes, formatDateTime, imageUrl } from "../lib";
import type { DuplicateGroup } from "../types";

interface PhotoCompareModalProps {
  group: DuplicateGroup;
  onClose: () => void;
  onSwapKeep: (groupId: string, itemId: number) => void;
}

export function PhotoCompareModal({
  group,
  onClose,
  onSwapKeep,
}: PhotoCompareModalProps) {
  const [mode, setMode] = useState<"curtain" | "side">("curtain");
  const [split, setSplit] = useState(50);
  const [zoom, setZoom] = useState<1 | 2 | 4>(1);
  const [pan, setPan] = useState({ x: 0, y: 0 });
  const [draggingPan, setDraggingPan] = useState(false);
  const [panStart, setPanStart] = useState({ x: 0, y: 0 });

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
      if (e.key === "ArrowLeft") setSplit((s) => Math.max(0, s - 5));
      if (e.key === "ArrowRight") setSplit((s) => Math.min(100, s + 5));
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onClose]);

  const handleMouseDown = (e: React.MouseEvent) => {
    if (zoom <= 1) return;
    setDraggingPan(true);
    setPanStart({ x: e.clientX - pan.x, y: e.clientY - pan.y });
  };
  const handleMouseMove = (e: React.MouseEvent) => {
    if (!draggingPan || zoom <= 1) return;
    setPan({ x: e.clientX - panStart.x, y: e.clientY - panStart.y });
  };
  const handleMouseUp = () => setDraggingPan(false);

  const cycleZoom = (next: 1 | 2 | 4) => {
    setZoom(next);
    if (next === 1) setPan({ x: 0, y: 0 });
  };

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/75 p-4 backdrop-blur-sm">
      <div className="ck-card flex h-[90vh] w-full max-w-6xl flex-col overflow-hidden rounded-2xl shadow-2xl">
        {/* Top bar */}
        <div className="flex flex-wrap items-center justify-between gap-3 border-b border-[var(--ck-border)] px-5 py-3">
          <div className="flex items-center gap-3">
            <h3 className="text-sm font-semibold">画质对比检视</h3>
            <div className="inline-flex rounded-lg bg-slate-200/70 p-0.5 text-xs dark:bg-slate-800">
              <button
                type="button"
                onClick={() => setMode("curtain")}
                className={`inline-flex items-center gap-1 rounded-md px-2.5 py-1 font-medium transition ${
                  mode === "curtain"
                    ? "bg-white text-blue-600 shadow-sm dark:bg-slate-700 dark:text-blue-300"
                    : "text-[var(--ck-text-muted)]"
                }`}
              >
                <SplitSquareHorizontal className="h-3.5 w-3.5" />
                卷帘对比
              </button>
              <button
                type="button"
                onClick={() => setMode("side")}
                className={`inline-flex items-center gap-1 rounded-md px-2.5 py-1 font-medium transition ${
                  mode === "side"
                    ? "bg-white text-blue-600 shadow-sm dark:bg-slate-700 dark:text-blue-300"
                    : "text-[var(--ck-text-muted)]"
                }`}
              >
                <Columns2 className="h-3.5 w-3.5" />
                并排同步放大
              </button>
            </div>

            {mode === "side" && (
              <div className="inline-flex items-center gap-1 text-xs">
                {([1, 2, 4] as const).map((z) => (
                  <button
                    key={z}
                    type="button"
                    onClick={() => cycleZoom(z)}
                    className={`rounded-md border px-2 py-0.5 font-medium tabular-nums ${
                      zoom === z
                        ? "border-blue-500/40 bg-blue-500/15 text-blue-600 dark:text-blue-300"
                        : "border-[var(--ck-border)] text-[var(--ck-text-muted)]"
                    }`}
                  >
                    {z}×
                  </button>
                ))}
                <button
                  type="button"
                  onClick={() => cycleZoom(zoom === 4 ? 1 : zoom === 2 ? 4 : 2)}
                  className="ml-1 rounded p-1 text-[var(--ck-text-muted)] hover:text-[var(--ck-text)]"
                  title="切换放大倍率"
                >
                  {zoom === 4 ? (
                    <ZoomOut className="h-4 w-4" />
                  ) : (
                    <ZoomIn className="h-4 w-4" />
                  )}
                </button>
              </div>
            )}
          </div>

          <div className="flex items-center gap-2">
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
            <button
              type="button"
              onClick={onClose}
              className="rounded-lg p-1.5 text-[var(--ck-text-muted)] hover:bg-slate-500/10 hover:text-[var(--ck-text)]"
            >
              <X className="h-4 w-4" />
            </button>
          </div>
        </div>

        {/* Viewer canvas */}
        <div
          className="relative flex-1 overflow-hidden bg-slate-950 select-none"
          onMouseDown={handleMouseDown}
          onMouseMove={handleMouseMove}
          onMouseUp={handleMouseUp}
          onMouseLeave={handleMouseUp}
        >
          {mode === "curtain" ? (
            <div className="relative h-full w-full">
              {/* Right / under layer: duplicate */}
              <img
                src={imageUrl(otherItem.id)}
                alt={otherItem.fileName}
                draggable={false}
                className="absolute inset-0 h-full w-full object-contain"
              />
              {/* Left / clipped layer: winner */}
              <div
                className="absolute inset-0 overflow-hidden"
                style={{ clipPath: `inset(0 ${100 - split}% 0 0)` }}
              >
                <img
                  src={imageUrl(keepItem.id)}
                  alt={keepItem.fileName}
                  draggable={false}
                  className="absolute inset-0 h-full w-full object-contain"
                />
              </div>

              {/* Curtain divider line */}
              <div
                className="pointer-events-none absolute top-0 bottom-0 w-0.5 bg-white shadow-[0_0_8px_rgba(0,0,0,0.8)]"
                style={{ left: `${split}%` }}
              >
                <div className="absolute top-1/2 left-1/2 flex h-9 w-9 -translate-x-1/2 -translate-y-1/2 items-center justify-center rounded-full border-2 border-white bg-blue-600 text-xs font-bold text-white shadow-lg">
                  ⇄
                </div>
              </div>

              {/* Invisible smooth range handle */}
              <input
                type="range"
                min={0}
                max={100}
                value={split}
                onChange={(e) => setSplit(Number(e.target.value))}
                className="absolute inset-0 h-full w-full cursor-ew-resize opacity-0"
                aria-label="拖动卷帘对比"
              />

              {/* Corner labels */}
              <div className="pointer-events-none absolute top-3 left-3 rounded-lg bg-emerald-600/90 px-2.5 py-1 text-[11px] font-medium text-white shadow">
                ★ 保留：{keepItem.fileName} ({keepItem.media?.width}×
                {keepItem.media?.height})
              </div>
              <div className="pointer-events-none absolute top-3 right-3 rounded-lg bg-slate-800/90 px-2.5 py-1 text-[11px] font-medium text-white shadow">
                对比：{otherItem.fileName} ({otherItem.media?.width}×
                {otherItem.media?.height})
              </div>
            </div>
          ) : (
            <div className="grid h-full grid-cols-2 gap-1 bg-slate-900 p-1">
              {[keepItem, otherItem].map((item, idx) => (
                <div
                  key={item.id}
                  className={`relative overflow-hidden bg-slate-950 ${
                    zoom > 1 ? "cursor-grab active:cursor-grabbing" : ""
                  }`}
                >
                  <img
                    src={imageUrl(item.id)}
                    alt={item.fileName}
                    draggable={false}
                    style={{
                      transform: `translate(${pan.x}px, ${pan.y}px) scale(${zoom})`,
                      transformOrigin: "center center",
                    }}
                    className="h-full w-full object-contain transition-transform duration-75"
                  />
                  <div
                    className={`pointer-events-none absolute top-3 left-3 rounded-lg px-2.5 py-1 text-[11px] font-medium text-white shadow ${
                      idx === 0 ? "bg-emerald-600/90" : "bg-slate-800/90"
                    }`}
                  >
                    {idx === 0 ? "★ 保留：" : "对比："}
                    {item.fileName}
                  </div>
                </div>
              ))}
            </div>
          )}
        </div>

        {/* Side-by-side spec table */}
        <div className="grid grid-cols-2 gap-4 border-t border-[var(--ck-border)] bg-[var(--ck-surface)] px-5 py-3 text-xs">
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
                      改留此图
                    </button>
                  )}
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
              <div className="flex flex-wrap items-center gap-x-3 gap-y-0.5 text-[11px] text-[var(--ck-text-muted)] tabular-nums">
                <span>
                  {item.media?.width}×{item.media?.height}
                </span>
                <span>{formatBytes(item.size)}</span>
                <span className="uppercase">{item.extension}</span>
                {item.media?.detailEnergy ? (
                  <span>细节能量 {item.media.detailEnergy.toFixed(1)}</span>
                ) : null}
                {item.media?.cameraModel && <span>{item.media.cameraModel}</span>}
                <span>修改 {formatDateTime(item.modifiedMs)}</span>
              </div>
              <p className="truncate text-[11px] text-[var(--ck-text-muted)]" title={item.path}>
                {item.path}
              </p>
            </div>
          ))}
        </div>
      </div>
    </div>
  );
}
