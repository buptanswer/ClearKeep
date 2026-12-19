import { useEffect, useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import {
  AlertTriangle,
  CheckCircle2,
  FileStack,
  Film,
  FolderPlus,
  History,
  Image as ImageIcon,
  Info,
  Search,
  Settings,
  Sparkles,
  X,
} from "lucide-react";
import type { FfmpegStatus, ScanConfig, Sensitivity } from "../types";

interface HomeDropZoneProps {
  config: ScanConfig;
  ffmpeg: FfmpegStatus;
  onChangeConfig: (next: ScanConfig) => void;
  onStartScan: () => void;
  onOpenSettings: () => void;
  onOpenHistory: () => void;
  lastError?: string | null;
}

const SENSITIVITY_OPTIONS: { value: Sensitivity; label: string; desc: string }[] = [
  { value: "strict", label: "严格", desc: "几乎零误判，仅识别轻度压缩/转码" },
  { value: "balanced", label: "推荐", desc: "精准识别微信压缩、缩放与格式转换" },
  { value: "relaxed", label: "宽松", desc: "同时检出疑似连拍（需人工核对）" },
];

export function HomeDropZone({
  config,
  ffmpeg,
  onChangeConfig,
  onStartScan,
  onOpenSettings,
  onOpenHistory,
  lastError,
}: HomeDropZoneProps) {
  const [dragging, setDragging] = useState(false);
  const [showFfmpegTip, setShowFfmpegTip] = useState(false);

  useEffect(() => {
    let unlisten: (() => void) | undefined;
    getCurrentWebview()
      .onDragDropEvent((event) => {
        const type = event.payload.type;
        if (type === "over" || type === "enter") {
          setDragging(true);
        } else if (type === "leave") {
          setDragging(false);
        } else if (type === "drop") {
          setDragging(false);
          const dropped = event.payload.paths ?? [];
          if (dropped.length > 0) {
            const merged = Array.from(new Set([...config.roots, ...dropped]));
            onChangeConfig({ ...config, roots: merged });
          }
        }
      })
      .then((fn) => {
        unlisten = fn;
      })
      .catch(() => {
        /* ignore outside Tauri webview */
      });
    return () => {
      if (unlisten) unlisten();
    };
  }, [config, onChangeConfig]);

  const handleAddFolder = async () => {
    try {
      const selected = await open({
        directory: true,
        multiple: true,
        title: "选择要扫描的文件夹",
      });
      if (!selected) return;
      const list = Array.isArray(selected) ? selected : [selected];
      const merged = Array.from(new Set([...config.roots, ...list]));
      onChangeConfig({ ...config, roots: merged });
    } catch {
      /* canceled */
    }
  };

  const removeRoot = (root: string) => {
    onChangeConfig({
      ...config,
      roots: config.roots.filter((r) => r !== root),
    });
  };

  const anyScope = config.scanPhotos || config.scanVideos || config.scanOtherFiles;

  return (
    <div className="flex flex-1 flex-col items-center justify-center overflow-y-auto px-8 py-10">
      <div className="w-full max-w-3xl space-y-6">
        {/* Hero */}
        <div className="flex items-start justify-between gap-4">
          <div className="space-y-1.5">
            <div className="inline-flex items-center gap-2 rounded-full border border-blue-500/20 bg-blue-500/8 px-3 py-1 text-xs font-medium text-blue-600 dark:text-blue-400">
              <Sparkles className="h-3.5 w-3.5" />
              <span>Windows 11 本地智能去重 · 隐私数据绝不上传</span>
            </div>
            <h1 className="text-3xl font-semibold tracking-tight">
              只保留最清晰的那一份
            </h1>
            <p className="text-sm text-[var(--ck-text-muted)]">
              自动识别微信压缩、缩放、格式转换及完全相同的照片和视频；同时帮你找出重复的 Office 文档与其他文件，由你决定保留或清理。
            </p>
          </div>
          <div className="flex shrink-0 items-center gap-1.5">
            <button
              type="button"
              onClick={onOpenHistory}
              className="ck-card inline-flex items-center gap-1.5 rounded-lg px-3 py-1.5 text-xs font-medium text-[var(--ck-text-muted)] transition hover:border-blue-500/40 hover:text-[var(--ck-text)]"
            >
              <History className="h-3.5 w-3.5" />
              清理历史
            </button>
            <button
              type="button"
              onClick={onOpenSettings}
              className="ck-card inline-flex items-center gap-1.5 rounded-lg px-3 py-1.5 text-xs font-medium text-[var(--ck-text-muted)] transition hover:border-blue-500/40 hover:text-[var(--ck-text)]"
            >
              <Settings className="h-3.5 w-3.5" />
              设置
            </button>
          </div>
        </div>

        {/* Drop Zone */}
        <div
          className={`ck-card relative rounded-2xl p-7 transition-all ${
            dragging
              ? "border-2 border-dashed border-blue-500 bg-blue-500/5 shadow-lg shadow-blue-500/10"
              : "border-dashed border-2 hover:border-blue-500/40"
          }`}
        >
          <div className="flex flex-col items-center gap-3 text-center">
            <div className="flex h-12 w-12 items-center justify-center rounded-2xl bg-gradient-to-br from-sky-500 via-blue-600 to-emerald-500 text-white shadow-md shadow-blue-500/20">
              <FolderPlus className="h-6 w-6" />
            </div>
            <div className="space-y-1">
              <p className="text-base font-medium">
                {dragging ? "松开以添加文件夹" : "拖入一个或多个文件夹到此处"}
              </p>
              <p className="text-xs text-[var(--ck-text-muted)]">
                支持跨目录合并对比（例如同时拖入「手机备份」和「微信接收文件」），默认递归子文件夹
              </p>
            </div>
            <button
              type="button"
              onClick={handleAddFolder}
              className="mt-1 inline-flex items-center gap-2 rounded-lg border border-blue-500/30 bg-blue-500/10 px-4 py-2 text-xs font-medium text-blue-600 transition hover:bg-blue-500/15 dark:text-blue-400"
            >
              <FolderPlus className="h-4 w-4" />
              选择文件夹…
            </button>
          </div>

          {config.roots.length > 0 && (
            <div className="mt-5 border-t border-[var(--ck-border)] pt-4">
              <div className="mb-2 flex items-center justify-between text-xs text-[var(--ck-text-muted)]">
                <span>已选目录（{config.roots.length}）</span>
                <label className="inline-flex cursor-pointer items-center gap-1.5 select-none">
                  <input
                    type="checkbox"
                    checked={config.includeSubfolders}
                    onChange={(e) =>
                      onChangeConfig({ ...config, includeSubfolders: e.target.checked })
                    }
                    className="h-3.5 w-3.5 rounded accent-blue-600"
                  />
                  <span>包含子文件夹</span>
                </label>
              </div>
              <div className="flex flex-wrap gap-2">
                {config.roots.map((root) => (
                  <span
                    key={root}
                    className="ck-surface-subtle inline-flex max-w-full items-center gap-2 rounded-lg px-2.5 py-1.5 text-xs"
                    title={root}
                  >
                    <span className="truncate max-w-[440px]">{root}</span>
                    <button
                      type="button"
                      onClick={() => removeRoot(root)}
                      className="rounded p-0.5 text-[var(--ck-text-muted)] hover:bg-rose-500/10 hover:text-rose-500"
                      title="移除"
                    >
                      <X className="h-3.5 w-3.5" />
                    </button>
                  </span>
                ))}
              </div>
            </div>
          )}
        </div>

        {/* Scope & Sensitivity controls */}
        <div className="grid grid-cols-1 gap-4 md:grid-cols-2">
          <div className="ck-card rounded-xl p-4">
            <div className="mb-2.5 text-xs font-medium text-[var(--ck-text-muted)]">
              扫描范围
            </div>
            <div className="grid grid-cols-3 gap-2">
              <ScopeToggle
                active={config.scanPhotos}
                icon={<ImageIcon className="h-4 w-4" />}
                label="照片去重"
                onClick={() =>
                  onChangeConfig({ ...config, scanPhotos: !config.scanPhotos })
                }
              />
              <ScopeToggle
                active={config.scanVideos}
                icon={<Film className="h-4 w-4" />}
                label="视频去重"
                onClick={() =>
                  onChangeConfig({ ...config, scanVideos: !config.scanVideos })
                }
              />
              <ScopeToggle
                active={config.scanOtherFiles}
                icon={<FileStack className="h-4 w-4" />}
                label="其他文件"
                onClick={() =>
                  onChangeConfig({
                    ...config,
                    scanOtherFiles: !config.scanOtherFiles,
                  })
                }
              />
            </div>
          </div>

          <div className="ck-card rounded-xl p-4">
            <div className="mb-2.5 flex items-center justify-between text-xs font-medium text-[var(--ck-text-muted)]">
              <span>媒体相似度灵敏度</span>
              <span className="font-normal">
                {SENSITIVITY_OPTIONS.find((o) => o.value === config.sensitivity)?.desc}
              </span>
            </div>
            <div className="grid grid-cols-3 gap-1 rounded-lg bg-slate-200/60 p-1 dark:bg-slate-800/70">
              {SENSITIVITY_OPTIONS.map((opt) => {
                const active = config.sensitivity === opt.value;
                return (
                  <button
                    key={opt.value}
                    type="button"
                    onClick={() =>
                      onChangeConfig({ ...config, sensitivity: opt.value })
                    }
                    className={`rounded-md py-1.5 text-xs font-medium transition ${
                      active
                        ? "bg-white text-blue-600 shadow-sm dark:bg-slate-700 dark:text-blue-300"
                        : "text-[var(--ck-text-muted)] hover:text-[var(--ck-text)]"
                    }`}
                  >
                    {opt.label}
                  </button>
                );
              })}
            </div>
          </div>
        </div>

        {/* Error banner */}
        {lastError && (
          <div className="flex items-center gap-2 rounded-xl border border-rose-500/30 bg-rose-500/10 px-4 py-2.5 text-xs text-rose-700 dark:text-rose-300">
            <AlertTriangle className="h-4 w-4 shrink-0" />
            <span>{lastError}</span>
          </div>
        )}

        {/* Footer CTA + FFmpeg status */}
        <div className="flex flex-wrap items-center justify-between gap-4 pt-1">
          <div className="relative">
            <button
              type="button"
              onClick={() => setShowFfmpegTip((v) => !v)}
              className={`inline-flex items-center gap-1.5 rounded-lg border px-2.5 py-1.5 text-xs transition ${
                ffmpeg.available
                  ? "border-emerald-500/25 bg-emerald-500/10 text-emerald-700 dark:text-emerald-300"
                  : "border-amber-500/30 bg-amber-500/10 text-amber-700 dark:text-amber-300"
              }`}
            >
              {ffmpeg.available ? (
                <CheckCircle2 className="h-3.5 w-3.5" />
              ) : (
                <AlertTriangle className="h-3.5 w-3.5" />
              )}
              <span>
                {ffmpeg.available
                  ? "FFmpeg 就绪 · 已启用视频画质与 HEIC"
                  : "未检测到 FFmpeg · 视频仅精确哈希"}
              </span>
              <Info className="h-3.5 w-3.5 opacity-70" />
            </button>
            {showFfmpegTip && (
              <div className="ck-card absolute bottom-full left-0 z-20 mb-2 w-80 rounded-xl p-3 text-xs shadow-xl">
                {ffmpeg.available ? (
                  <div className="space-y-1">
                    <p className="font-medium text-emerald-600 dark:text-emerald-400">
                      视频感知指纹与 HEIC/AVIF 解码已就绪
                    </p>
                    <p className="break-all text-[var(--ck-text-muted)]">
                      {ffmpeg.ffmpegPath}
                    </p>
                  </div>
                ) : (
                  <div className="space-y-1.5">
                    <p className="font-medium">如何解锁视频压缩/转码去重？</p>
                    <p className="text-[var(--ck-text-muted)]">
                      在终端执行以下命令安装 FFmpeg，或在右上角「设置」中手动指定 ffmpeg.exe 路径：
                    </p>
                    <code className="block rounded bg-slate-900/90 px-2 py-1 text-[11px] text-emerald-300">
                      winget install Gyan.FFmpeg
                    </code>
                  </div>
                )}
              </div>
            )}
          </div>

          <button
            type="button"
            disabled={config.roots.length === 0 || !anyScope}
            onClick={onStartScan}
            className="inline-flex items-center gap-2 rounded-xl bg-blue-600 px-6 py-2.5 text-sm font-medium text-white shadow-md shadow-blue-600/20 transition hover:bg-blue-700 disabled:cursor-not-allowed disabled:opacity-45"
          >
            <Search className="h-4 w-4" />
            开始智能扫描
          </button>
        </div>
      </div>
    </div>
  );
}

function ScopeToggle({
  active,
  icon,
  label,
  onClick,
}: {
  active: boolean;
  icon: React.ReactNode;
  label: string;
  onClick: () => void;
}) {
  return (
    <button
      type="button"
      onClick={onClick}
      className={`flex flex-col items-center justify-center gap-1.5 rounded-lg border py-2.5 text-xs font-medium transition ${
        active
          ? "border-blue-500/40 bg-blue-500/10 text-blue-600 dark:text-blue-400"
          : "border-[var(--ck-border)] text-[var(--ck-text-muted)] hover:bg-slate-500/5"
      }`}
    >
      {icon}
      <span>{label}</span>
    </button>
  );
}
