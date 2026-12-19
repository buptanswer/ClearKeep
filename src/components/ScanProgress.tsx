import { Check, Loader2, StopCircle } from "lucide-react";
import type { ScanProgressEvent } from "../types";

interface ScanProgressProps {
  progress: ScanProgressEvent | null;
  onCancel: () => void;
}

const STAGES = [
  "扫描目录与文件分类",
  "精确哈希与文档内容查重",
  "照片感知指纹与画质分析",
  "视频抽帧指纹与流信息分析",
  "智能聚类与最佳画质评分",
];

export function ScanProgress({ progress, onCancel }: ScanProgressProps) {
  const stageIndex = progress?.stageIndex ?? 1;
  const total = progress?.total ?? 0;
  const current = progress?.current ?? 0;
  const elapsedSec = ((progress?.elapsedMs ?? 0) / 1000).toFixed(1);
  const pct =
    total > 0 ? Math.min(100, Math.round((current / total) * 100)) : undefined;

  return (
    <div className="flex flex-1 flex-col items-center justify-center px-8">
      <div className="ck-card w-full max-w-xl rounded-2xl p-7 shadow-sm">
        <div className="flex items-center justify-between">
          <div className="flex items-center gap-2.5">
            <Loader2 className="h-5 w-5 animate-spin text-blue-500" />
            <h2 className="text-lg font-semibold">
              {progress?.stageLabel || "正在准备扫描…"}
            </h2>
          </div>
          <span className="tabular-nums text-xs text-[var(--ck-text-muted)]">
            已用时 {elapsedSec}s
          </span>
        </div>

        {/* Progress bar */}
        <div className="mt-5 h-2.5 w-full overflow-hidden rounded-full bg-slate-200 dark:bg-slate-800">
          {pct !== undefined ? (
            <div
              className="h-full rounded-full bg-gradient-to-r from-sky-500 via-blue-600 to-emerald-500 transition-all duration-200"
              style={{ width: `${Math.max(4, pct)}%` }}
            />
          ) : (
            <div className="h-full w-1/3 animate-pulse rounded-full bg-blue-500" />
          )}
        </div>

        <div className="mt-2 flex items-center justify-between gap-4 text-xs text-[var(--ck-text-muted)]">
          <span className="truncate" title={progress?.currentFile}>
            {progress?.currentFile || "正在读取文件索引…"}
          </span>
          <span className="shrink-0 tabular-nums">
            {total > 0 ? `${current} / ${total} (${pct}%)` : current > 0 ? `已发现 ${current} 项` : "处理中"}
          </span>
        </div>

        {/* 5-stage pipeline list */}
        <div className="mt-6 space-y-2 border-t border-[var(--ck-border)] pt-5">
          {STAGES.map((label, idx) => {
            const stepNum = idx + 1;
            const done = stepNum < stageIndex;
            const active = stepNum === stageIndex;
            return (
              <div
                key={label}
                className={`flex items-center gap-3 text-xs ${
                  done
                    ? "text-emerald-600 dark:text-emerald-400"
                    : active
                      ? "font-medium text-[var(--ck-text)]"
                      : "text-[var(--ck-text-muted)] opacity-60"
                }`}
              >
                <span
                  className={`flex h-5 w-5 items-center justify-center rounded-full border text-[10px] ${
                    done
                      ? "border-emerald-500 bg-emerald-500 text-white"
                      : active
                        ? "border-blue-500 bg-blue-500/15 text-blue-600 dark:text-blue-300"
                        : "border-[var(--ck-border)]"
                  }`}
                >
                  {done ? <Check className="h-3 w-3" /> : stepNum}
                </span>
                <span>{label}</span>
              </div>
            );
          })}
        </div>

        <div className="mt-6 flex justify-end">
          <button
            type="button"
            onClick={onCancel}
            className="ck-surface-subtle inline-flex items-center gap-1.5 rounded-lg px-3.5 py-1.5 text-xs font-medium text-[var(--ck-text-muted)] transition hover:border-rose-500/40 hover:text-rose-500"
          >
            <StopCircle className="h-3.5 w-3.5" />
            取消扫描
          </button>
        </div>
      </div>
    </div>
  );
}
