import { useEffect, useState } from "react";
import {
  CheckCircle2,
  FolderOpen,
  History,
  Loader2,
  RotateCcw,
  X,
} from "lucide-react";
import { api, formatBytes } from "../lib";
import type { CleanupBatchRecord } from "../types";

interface HistoryDrawerProps {
  onClose: () => void;
  onNotify: (msg: string) => void;
}

export function HistoryDrawer({ onClose, onNotify }: HistoryDrawerProps) {
  const [records, setRecords] = useState<CleanupBatchRecord[]>([]);
  const [loading, setLoading] = useState(true);
  const [restoringId, setRestoringId] = useState<string | null>(null);

  const load = async () => {
    setLoading(true);
    try {
      const list = await api.listCleanupHistory();
      setRecords(list);
    } catch {
      setRecords([]);
    } finally {
      setLoading(false);
    }
  };

  useEffect(() => {
    load();
  }, []);

  const handleRestore = async (batchId: string) => {
    setRestoringId(batchId);
    try {
      const res = await api.restoreCleanupBatch(batchId);
      onNotify(
        `已恢复 ${res.restoredCount} 个文件${res.failedCount > 0 ? `，失败 ${res.failedCount} 个` : ""}`,
      );
      await load();
    } catch (e) {
      onNotify(`还原失败：${String(e)}`);
    } finally {
      setRestoringId(null);
    }
  };

  return (
    <div className="fixed inset-0 z-50 flex justify-end bg-black/50 backdrop-blur-[2px]">
      <div className="ck-card flex h-full w-full max-w-md flex-col shadow-2xl">
        <div className="flex items-center justify-between border-b border-[var(--ck-border)] px-5 py-3.5">
          <div className="flex items-center gap-2">
            <History className="h-4 w-4 text-blue-500" />
            <h3 className="text-sm font-semibold">清理历史与还原</h3>
          </div>
          <button
            type="button"
            onClick={onClose}
            className="rounded-lg p-1 text-[var(--ck-text-muted)] hover:bg-slate-500/10"
          >
            <X className="h-4 w-4" />
          </button>
        </div>

        <div className="flex-1 overflow-y-auto p-4">
          {loading ? (
            <div className="flex items-center justify-center py-12 text-xs text-[var(--ck-text-muted)]">
              <Loader2 className="mr-2 h-4 w-4 animate-spin" />
              正在加载历史记录…
            </div>
          ) : records.length === 0 ? (
            <div className="py-16 text-center text-xs text-[var(--ck-text-muted)]">
              暂无清理记录
            </div>
          ) : (
            <div className="space-y-3">
              {records.map((rec) => {
                const when = new Date(rec.createdAt).toLocaleString("zh-CN");
                return (
                  <div key={rec.batchId} className="ck-surface-subtle rounded-xl p-3 text-xs">
                    <div className="flex items-center justify-between gap-2">
                      <span className="font-semibold">
                        {rec.mode === "quarantine" ? "隔离区归档" : "移至回收站"}
                      </span>
                      <span className="tabular-nums font-medium text-emerald-600 dark:text-emerald-400">
                        {formatBytes(rec.freedBytes)}
                      </span>
                    </div>
                    <p className="mt-1 text-[11px] text-[var(--ck-text-muted)]">
                      {when} · 成功 {rec.itemCount} 项
                      {rec.failedCount > 0 ? ` · 失败 ${rec.failedCount} 项` : ""}
                    </p>
                    <div className="mt-2.5 flex items-center justify-between gap-2">
                      {rec.mode === "quarantine" ? (
                        rec.restored ? (
                          <span className="inline-flex items-center gap-1 text-[11px] text-emerald-600 dark:text-emerald-400">
                            <CheckCircle2 className="h-3.5 w-3.5" />
                            已全部还原
                          </span>
                        ) : (
                          <button
                            type="button"
                            disabled={restoringId === rec.batchId}
                            onClick={() => handleRestore(rec.batchId)}
                            className="inline-flex items-center gap-1 rounded-md border border-blue-500/30 bg-blue-500/10 px-2.5 py-1 text-[11px] font-medium text-blue-600 hover:bg-blue-500/15 dark:text-blue-300"
                          >
                            {restoringId === rec.batchId ? (
                              <Loader2 className="h-3 w-3 animate-spin" />
                            ) : (
                              <RotateCcw className="h-3 w-3" />
                            )}
                            一键还原
                          </button>
                        )
                      ) : (
                        <span className="text-[11px] text-[var(--ck-text-muted)]">
                          请在 Windows 回收站中还原
                        </span>
                      )}
                      {rec.quarantineDir && !rec.restored && (
                        <button
                          type="button"
                          onClick={() =>
                            api.revealInExplorer(rec.quarantineDir!).catch(() => {})
                          }
                          className="rounded p-1 text-[var(--ck-text-muted)] hover:bg-slate-500/10"
                          title="打开隔离目录"
                        >
                          <FolderOpen className="h-3.5 w-3.5" />
                        </button>
                      )}
                    </div>
                  </div>
                );
              })}
            </div>
          )}
        </div>
      </div>
    </div>
  );
}
