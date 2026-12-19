import { useEffect, useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import { Database, FolderSearch, Trash2, X } from "lucide-react";
import { api, formatBytes } from "../lib";
import type { CacheStats, ScanConfig, ThemeMode } from "../types";

interface SettingsModalProps {
  config: ScanConfig;
  theme: ThemeMode;
  onChangeConfig: (next: ScanConfig) => void;
  onChangeTheme: (theme: ThemeMode) => void;
  onClose: () => void;
  onNotify: (msg: string) => void;
}

export function SettingsModal({
  config,
  theme,
  onChangeConfig,
  onChangeTheme,
  onClose,
  onNotify,
}: SettingsModalProps) {
  const [stats, setStats] = useState<CacheStats | null>(null);
  const [excludedText, setExcludedText] = useState(config.excludedDirs.join(", "));
  const [minKb, setMinKb] = useState(Math.round(config.minFileSizeBytes / 1024));
  const [ffmpegPath, setFfmpegPath] = useState(config.ffmpegPath ?? "");

  const loadStats = () => {
    api
      .getCacheStats()
      .then(setStats)
      .catch(() => {});
  };

  useEffect(() => {
    loadStats();
  }, []);

  const handleSave = () => {
    const excludedDirs = excludedText
      .split(/[,，;；]/)
      .map((s) => s.trim())
      .filter(Boolean);
    onChangeConfig({
      ...config,
      excludedDirs,
      minFileSizeBytes: Math.max(0, minKb) * 1024,
      ffmpegPath: ffmpegPath.trim() || null,
    });
    onNotify("设置已保存");
    onClose();
  };

  const pickFfmpeg = async () => {
    const file = await open({
      multiple: false,
      title: "选择 ffmpeg.exe 或所在目录",
      filters: [{ name: "FFmpeg", extensions: ["exe"] }],
    });
    if (typeof file === "string") {
      setFfmpegPath(file);
    }
  };

  const handleClearCache = async () => {
    await api.clearCache();
    loadStats();
    onNotify("本地指纹与缩略图缓存已清空");
  };

  const handleClearIgnored = async () => {
    const n = await api.clearIgnoredGroups();
    loadStats();
    onNotify(`已重置 ${n} 组忽略记录`);
  };

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/60 p-4 backdrop-blur-sm">
      <div className="ck-card flex max-h-[86vh] w-full max-w-lg flex-col overflow-hidden rounded-2xl shadow-2xl">
        <div className="flex items-center justify-between border-b border-[var(--ck-border)] px-5 py-3.5">
          <h3 className="text-sm font-semibold">偏好设置</h3>
          <button
            type="button"
            onClick={onClose}
            className="rounded-lg p-1 text-[var(--ck-text-muted)] hover:bg-slate-500/10"
          >
            <X className="h-4 w-4" />
          </button>
        </div>

        <div className="space-y-4 overflow-y-auto px-5 py-4 text-xs">
          {/* Theme */}
          <div className="space-y-1.5">
            <label className="font-medium">外观主题</label>
            <div className="grid grid-cols-3 gap-1 rounded-lg bg-slate-200/60 p-1 dark:bg-slate-800/70">
              {(
                [
                  ["system", "跟随系统"],
                  ["light", "浅色"],
                  ["dark", "深色"],
                ] as const
              ).map(([val, label]) => (
                <button
                  key={val}
                  type="button"
                  onClick={() => onChangeTheme(val)}
                  className={`rounded-md py-1.5 text-xs font-medium transition ${
                    theme === val
                      ? "bg-white text-blue-600 shadow-sm dark:bg-slate-700 dark:text-blue-300"
                      : "text-[var(--ck-text-muted)]"
                  }`}
                >
                  {label}
                </button>
              ))}
            </div>
          </div>

          {/* Office normalized match */}
          <label className="flex cursor-pointer items-start justify-between gap-3 rounded-xl border border-[var(--ck-border)] p-3">
            <div className="space-y-0.5">
              <div className="font-medium">Office 文档内容级比对</div>
              <p className="text-[11px] text-[var(--ck-text-muted)]">
                对 .docx / .pptx / .xlsx 自动忽略保存时间等属性差异，识别正文和插图完全相同的副本
              </p>
            </div>
            <input
              type="checkbox"
              checked={config.enableOfficeContentMatch}
              onChange={(e) =>
                onChangeConfig({
                  ...config,
                  enableOfficeContentMatch: e.target.checked,
                })
              }
              className="mt-1 h-4 w-4 accent-blue-600"
            />
          </label>

          {/* Min file size */}
          <div className="space-y-1.5">
            <label className="font-medium">忽略小于此大小的文件（KB）</label>
            <input
              type="number"
              min={0}
              value={minKb}
              onChange={(e) => setMinKb(Number(e.target.value))}
              className="ck-surface-subtle w-32 rounded-lg px-2.5 py-1.5 outline-none tabular-nums"
            />
            <p className="text-[11px] text-[var(--ck-text-muted)]">
              默认 4 KB，可跳过空文件和极小的占位图标。设为 0 则扫描全部文件。
            </p>
          </div>

          {/* Excluded dirs */}
          <div className="space-y-1.5">
            <label className="font-medium">跳过目录名（逗号分隔）</label>
            <input
              type="text"
              value={excludedText}
              onChange={(e) => setExcludedText(e.target.value)}
              className="ck-surface-subtle w-full rounded-lg px-2.5 py-1.5 outline-none"
            />
          </div>

          {/* Custom FFmpeg */}
          <div className="space-y-1.5">
            <label className="font-medium">自定义 FFmpeg 路径（可选）</label>
            <div className="flex items-center gap-2">
              <input
                type="text"
                placeholder="留空则自动在 PATH 与常见目录查找"
                value={ffmpegPath}
                onChange={(e) => setFfmpegPath(e.target.value)}
                className="ck-surface-subtle min-w-0 flex-1 rounded-lg px-2.5 py-1.5 outline-none"
              />
              <button
                type="button"
                onClick={pickFfmpeg}
                className="ck-surface-subtle rounded-lg p-2 hover:border-blue-500/40"
                title="选择 ffmpeg.exe"
              >
                <FolderSearch className="h-3.5 w-3.5" />
              </button>
            </div>
          </div>

          {/* Cache stats */}
          {stats && (
            <div className="ck-surface-subtle space-y-2.5 rounded-xl p-3">
              <div className="flex items-center gap-1.5 font-medium">
                <Database className="h-3.5 w-3.5 text-blue-500" />
                <span>本地缓存</span>
              </div>
              <div className="grid grid-cols-2 gap-1 text-[11px] text-[var(--ck-text-muted)] tabular-nums">
                <span>数据库：{formatBytes(stats.dbSizeBytes)}</span>
                <span>
                  缩略图：{stats.thumbCount} 张 ({formatBytes(stats.thumbSizeBytes)})
                </span>
                <span>照片指纹：{stats.photoEntries} 条</span>
                <span>视频指纹：{stats.videoEntries} 条</span>
              </div>
              <div className="flex flex-wrap gap-2 pt-1">
                <button
                  type="button"
                  onClick={handleClearCache}
                  className="inline-flex items-center gap-1 rounded-md border border-[var(--ck-border)] px-2.5 py-1 text-[11px] hover:border-rose-500/40 hover:text-rose-500"
                >
                  <Trash2 className="h-3 w-3" />
                  清空指纹缓存
                </button>
                {stats.ignoredGroupCount > 0 && (
                  <button
                    type="button"
                    onClick={handleClearIgnored}
                    className="rounded-md border border-[var(--ck-border)] px-2.5 py-1 text-[11px] hover:border-blue-500/40"
                  >
                    重置已忽略组（{stats.ignoredGroupCount}）
                  </button>
                )}
              </div>
            </div>
          )}
        </div>

        <div className="flex justify-end gap-2 border-t border-[var(--ck-border)] px-5 py-3">
          <button
            type="button"
            onClick={onClose}
            className="ck-surface-subtle rounded-lg px-4 py-1.5 text-xs font-medium"
          >
            取消
          </button>
          <button
            type="button"
            onClick={handleSave}
            className="rounded-lg bg-blue-600 px-4 py-1.5 text-xs font-medium text-white hover:bg-blue-700"
          >
            保存
          </button>
        </div>
      </div>
    </div>
  );
}
