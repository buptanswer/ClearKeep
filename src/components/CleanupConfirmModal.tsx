import { useEffect, useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import {
  Archive,
  FolderCog,
  Loader2,
  ShieldCheck,
  Trash2,
  X,
} from "lucide-react";
import { api, formatBytes } from "../lib";
import type { CleanupMode, FileItem } from "../types";

interface CleanupConfirmModalProps {
  targets: FileItem[];
  onClose: () => void;
  onConfirm: (mode: CleanupMode, quarantineDir?: string) => Promise<void>;
}

export function CleanupConfirmModal({
  targets,
  onClose,
  onConfirm,
}: CleanupConfirmModalProps) {
  const [mode, setMode] = useState<CleanupMode>("recycleBin");
  const [quarantineDir, setQuarantineDir] = useState("");
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    api
      .getDefaultQuarantineDir()
      .then((d) => setQuarantineDir(d))
      .catch(() => {});
  }, []);

  const photoCount = targets.filter((t) => t.category === "photo").length;
  const videoCount = targets.filter((t) => t.category === "video").length;
  const otherCount = targets.filter(
    (t) => t.category !== "photo" && t.category !== "video",
  ).length;
  const totalBytes = targets.reduce((acc, t) => acc + t.size, 0);

  const pickQuarantine = async () => {
    const dir = await open({
      directory: true,
      multiple: false,
      title: "选择隔离区文件夹",
    });
    if (typeof dir === "string") {
      setQuarantineDir(dir);
    }
  };

  const handleGo = async () => {
    setBusy(true);
    try {
      await onConfirm(mode, mode === "quarantine" ? quarantineDir : undefined);
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/60 p-4 backdrop-blur-sm">
      <div className="ck-card flex max-h-[85vh] w-full max-w-lg flex-col overflow-hidden rounded-2xl shadow-2xl">
        <div className="flex items-center justify-between border-b border-[var(--ck-border)] px-5 py-3.5">
          <div className="flex items-center gap-2">
            <ShieldCheck className="h-5 w-5 text-emerald-500" />
            <h3 className="text-sm font-semibold">确认安全清理</h3>
          </div>
          <button
            type="button"
            disabled={busy}
            onClick={onClose}
            className="rounded-lg p-1 text-[var(--ck-text-muted)] hover:bg-slate-500/10"
          >
            <X className="h-4 w-4" />
          </button>
        </div>

        <div className="space-y-4 overflow-y-auto px-5 py-4 text-xs">
          {/* Summary */}
          <div className="ck-surface-subtle rounded-xl p-3.5">
            <div className="flex items-baseline justify-between">
              <span className="text-[var(--ck-text-muted)]">
                将清理 <strong className="text-[var(--ck-text)]">{targets.length}</strong> 个文件
              </span>
              <span className="text-lg font-semibold text-emerald-600 tabular-nums dark:text-emerald-400">
                释放 {formatBytes(totalBytes)}
              </span>
            </div>
            <div className="mt-2 flex flex-wrap gap-3 text-[11px] text-[var(--ck-text-muted)]">
              {photoCount > 0 && <span>照片 {photoCount} 项</span>}
              {videoCount > 0 && <span>视频 {videoCount} 项</span>}
              {otherCount > 0 && <span>文档/其他 {otherCount} 项</span>}
            </div>
          </div>

          {/* Mode radios */}
          <div className="space-y-2">
            <label
              className={`flex cursor-pointer items-start gap-3 rounded-xl border p-3 transition ${
                mode === "recycleBin"
                  ? "border-blue-500/50 bg-blue-500/5"
                  : "border-[var(--ck-border)]"
              }`}
            >
              <input
                type="radio"
                name="cleanupMode"
                checked={mode === "recycleBin"}
                onChange={() => setMode("recycleBin")}
                className="mt-0.5 accent-blue-600"
              />
              <div className="space-y-0.5">
                <div className="flex items-center gap-1.5 font-medium">
                  <Trash2 className="h-3.5 w-3.5 text-blue-500" />
                  <span>移至 Windows 回收站（推荐）</span>
                </div>
                <p className="text-[11px] text-[var(--ck-text-muted)]">
                  不会立即永久删除，你可以随时在桌面回收站中右键还原。
                </p>
              </div>
            </label>

            <label
              className={`flex cursor-pointer items-start gap-3 rounded-xl border p-3 transition ${
                mode === "quarantine"
                  ? "border-blue-500/50 bg-blue-500/5"
                  : "border-[var(--ck-border)]"
              }`}
            >
              <input
                type="radio"
                name="cleanupMode"
                checked={mode === "quarantine"}
                onChange={() => setMode("quarantine")}
                className="mt-0.5 accent-blue-600"
              />
              <div className="min-w-0 flex-1 space-y-1.5">
                <div className="flex items-center gap-1.5 font-medium">
                  <Archive className="h-3.5 w-3.5 text-emerald-500" />
                  <span>移至隔离文件夹（支持应用内一键还原）</span>
                </div>
                <p className="text-[11px] text-[var(--ck-text-muted)]">
                  按原目录结构集中归档，确认无误后可自行清空隔离文件夹。
                </p>
                {mode === "quarantine" && (
                  <div className="flex items-center gap-1.5 pt-1">
                    <input
                      type="text"
                      value={quarantineDir}
                      onChange={(e) => setQuarantineDir(e.target.value)}
                      className="ck-card min-w-0 flex-1 rounded-md px-2 py-1 text-[11px] outline-none"
                    />
                    <button
                      type="button"
                      onClick={(e) => {
                        e.preventDefault();
                        pickQuarantine();
                      }}
                      className="ck-card shrink-0 rounded-md p-1.5 hover:border-blue-500/40"
                      title="浏览"
                    >
                      <FolderCog className="h-3.5 w-3.5" />
                    </button>
                  </div>
                )}
              </div>
            </label>
          </div>

          {/* Expandable review list */}
          <details className="ck-surface-subtle rounded-xl px-3 py-2">
            <summary className="cursor-pointer font-medium text-[var(--ck-text-muted)]">
              查看待清理文件明细（{targets.length} 项）
            </summary>
            <div className="mt-2 max-h-40 space-y-1 overflow-y-auto pr-1 text-[11px] text-[var(--ck-text-muted)]">
              {targets.map((t) => (
                <div key={t.id} className="flex items-center justify-between gap-2">
                  <span className="truncate" title={t.path}>
                    {t.relativePath}
                  </span>
                  <span className="shrink-0 tabular-nums">{formatBytes(t.size)}</span>
                </div>
              ))}
            </div>
          </details>
        </div>

        <div className="flex items-center justify-end gap-2 border-t border-[var(--ck-border)] px-5 py-3">
          <button
            type="button"
            disabled={busy}
            onClick={onClose}
            className="ck-surface-subtle rounded-lg px-4 py-1.5 text-xs font-medium"
          >
            取消
          </button>
          <button
            type="button"
            disabled={busy || targets.length === 0}
            onClick={handleGo}
            className="inline-flex items-center gap-1.5 rounded-lg bg-rose-600 px-4 py-1.5 text-xs font-medium text-white shadow-sm hover:bg-rose-700 disabled:opacity-50"
          >
            {busy && <Loader2 className="h-3.5 w-3.5 animate-spin" />}
            确认清理
          </button>
        </div>
      </div>
    </div>
  );
}
