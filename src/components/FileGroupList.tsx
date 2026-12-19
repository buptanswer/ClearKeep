import { useMemo, useState } from "react";
import { openPath } from "@tauri-apps/plugin-opener";
import {
  Archive,
  Check,
  ExternalLink,
  EyeOff,
  File,
  FileText,
  FolderOpen,
  ShieldCheck,
} from "lucide-react";
import {
  api,
  formatBytes,
  formatDateTime,
  matchKindLabel,
  parentFolderLabel,
} from "../lib";
import type { DuplicateGroup, FileCategory } from "../types";

interface FileGroupListProps {
  groups: DuplicateGroup[];
  onKeepStrategy: (
    groupId: string,
    strategy: "newest" | "oldest" | "shortest" | "all",
    rememberIgnore?: boolean,
  ) => void;
  onSelectKeepItem: (groupId: string, itemId: number) => void;
  onToggleDelete: (groupId: string, itemId: number) => void;
  onRestoreIgnored: (groupId: string) => void;
}

type OtherFilter = "all" | "document" | "archive" | "other";

export function FileGroupList({
  groups,
  onKeepStrategy,
  onSelectKeepItem,
  onToggleDelete,
  onRestoreIgnored,
}: FileGroupListProps) {
  const [catFilter, setCatFilter] = useState<OtherFilter>("all");

  const filtered = useMemo(() => {
    if (catFilter === "all") return groups;
    return groups.filter((g) => g.category === catFilter);
  }, [groups, catFilter]);

  const counts = useMemo(
    () => ({
      all: groups.length,
      document: groups.filter((g) => g.category === "document").length,
      archive: groups.filter((g) => g.category === "archive").length,
      other: groups.filter((g) => g.category === "other").length,
    }),
    [groups],
  );

  if (groups.length === 0) {
    return (
      <div className="flex flex-1 flex-col items-center justify-center py-20 text-sm text-[var(--ck-text-muted)]">
        <ShieldCheck className="mb-2 h-8 w-8 opacity-40" />
        <p>没有发现重复的文档或其他文件</p>
      </div>
    );
  }

  return (
    <div className="space-y-4">
      {/* Safety notice + sub-filter */}
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div className="flex flex-wrap items-center gap-1.5">
          {(
            [
              ["all", "全部", counts.all],
              ["document", "Office / PDF / 文本", counts.document],
              ["archive", "压缩包", counts.archive],
              ["other", "其他", counts.other],
            ] as const
          ).map(([key, label, count]) => (
            <button
              key={key}
              type="button"
              onClick={() => setCatFilter(key)}
              className={`rounded-lg border px-2.5 py-1 text-xs font-medium transition ${
                catFilter === key
                  ? "border-blue-500/40 bg-blue-500/10 text-blue-600 dark:text-blue-400"
                  : "border-[var(--ck-border)] text-[var(--ck-text-muted)] hover:text-[var(--ck-text)]"
              }`}
            >
              {label} <span className="tabular-nums opacity-70">{count}</span>
            </button>
          ))}
        </div>

        <div className="inline-flex items-center gap-1.5 rounded-lg border border-emerald-500/25 bg-emerald-500/10 px-2.5 py-1 text-[11px] text-emerald-700 dark:text-emerald-300">
          <ShieldCheck className="h-3.5 w-3.5 shrink-0" />
          <span>文档与其他文件默认「暂不删除」，避免误删你刻意多处存放的副本</span>
        </div>
      </div>

      {/* Group cards */}
      <div className="space-y-3">
        {filtered.map((group) => {
          const badge = matchKindLabel(group.matchKind);
          const isIgnored = group.decision === "keepAllIgnored";
          const selectedBytes = group.items
            .filter((i) => i.selectedForDelete)
            .reduce((acc, i) => acc + i.size, 0);

          return (
            <div
              key={group.groupId}
              className={`ck-card rounded-2xl p-4 transition ${
                isIgnored ? "opacity-55" : ""
              }`}
            >
              <div className="mb-3 flex flex-wrap items-center justify-between gap-2">
                <div className="flex flex-wrap items-center gap-2 text-xs">
                  <CategoryIcon category={group.category} />
                  <span className="font-semibold">
                    {group.items[0]?.fileName}
                  </span>
                  <span
                    className={`rounded-full border px-2 py-0.5 text-[11px] font-medium ${badge.color}`}
                  >
                    {badge.label}
                  </span>
                  <span className="tabular-nums text-[var(--ck-text-muted)]">
                    {group.items.length} 份 · 单份 {formatBytes(group.items[0]?.size ?? 0)}
                  </span>
                  {selectedBytes > 0 && !isIgnored && (
                    <span className="tabular-nums font-medium text-rose-600 dark:text-rose-400">
                      已勾选清理 {formatBytes(selectedBytes)}
                    </span>
                  )}
                </div>

                <div className="flex flex-wrap items-center gap-1.5">
                  {!isIgnored ? (
                    <>
                      <button
                        type="button"
                        onClick={() => onKeepStrategy(group.groupId, "newest")}
                        className="ck-surface-subtle rounded-md px-2 py-1 text-[11px] font-medium hover:border-blue-500/40"
                      >
                        保留最新
                      </button>
                      <button
                        type="button"
                        onClick={() => onKeepStrategy(group.groupId, "oldest")}
                        className="ck-surface-subtle rounded-md px-2 py-1 text-[11px] font-medium hover:border-blue-500/40"
                      >
                        保留最早
                      </button>
                      <button
                        type="button"
                        onClick={() => onKeepStrategy(group.groupId, "shortest")}
                        className="ck-surface-subtle rounded-md px-2 py-1 text-[11px] font-medium hover:border-blue-500/40"
                      >
                        保留最短路径
                      </button>
                      <button
                        type="button"
                        onClick={() => onKeepStrategy(group.groupId, "all", false)}
                        className="ck-surface-subtle inline-flex items-center gap-1 rounded-md px-2 py-1 text-[11px] text-[var(--ck-text-muted)] hover:text-[var(--ck-text)]"
                      >
                        <EyeOff className="h-3 w-3" />
                        全部保留
                      </button>
                      <button
                        type="button"
                        onClick={() => onKeepStrategy(group.groupId, "all", true)}
                        title="以后扫描时不再提示此组"
                        className="ck-surface-subtle rounded-md px-2 py-1 text-[11px] text-[var(--ck-text-muted)] hover:border-emerald-500/40 hover:text-emerald-600 dark:hover:text-emerald-400"
                      >
                        记住忽略
                      </button>
                    </>
                  ) : (
                    <button
                      type="button"
                      onClick={() => onRestoreIgnored(group.groupId)}
                      className="ck-surface-subtle rounded-md px-2.5 py-1 text-[11px] font-medium hover:border-blue-500/40"
                    >
                      取消忽略
                    </button>
                  )}
                </div>
              </div>

              {/* Rows highlighting folder path prominently */}
              <div className="divide-y divide-[var(--ck-border)] overflow-hidden rounded-xl border border-[var(--ck-border)]">
                {group.items.map((item) => {
                  const folder = parentFolderLabel(item.relativePath, item.fileName);
                  return (
                    <div
                      key={item.id}
                      className={`flex flex-wrap items-center justify-between gap-3 px-3 py-2.5 text-xs transition ${
                        item.selectedForDelete && !isIgnored
                          ? "bg-rose-500/[0.05]"
                          : item.recommendedKeep && group.items.some((x) => x.selectedForDelete)
                            ? "bg-emerald-500/[0.05]"
                            : "bg-[var(--ck-surface-subtle)]"
                      }`}
                    >
                      <div className="flex min-w-0 flex-1 items-center gap-3">
                        <input
                          type="checkbox"
                          disabled={isIgnored}
                          checked={item.selectedForDelete}
                          onChange={() => onToggleDelete(group.groupId, item.id)}
                          title="勾选清理此副本"
                          className="h-4 w-4 shrink-0 rounded accent-rose-600"
                        />
                        <div className="min-w-0 flex-1">
                          <div className="flex items-center gap-2">
                            <span
                              className="truncate font-medium text-blue-600 dark:text-blue-400"
                              title={item.folderPath}
                            >
                              {folder}
                            </span>
                            <span className="text-[var(--ck-text-muted)]">\</span>
                            <span className="truncate font-semibold" title={item.fileName}>
                              {item.fileName}
                            </span>
                            {item.selectedForDelete && !isIgnored && (
                              <span className="shrink-0 rounded bg-rose-500/15 px-1.5 py-0.5 text-[10px] font-medium text-rose-600 dark:text-rose-300">
                                待清理
                              </span>
                            )}
                          </div>
                          <div className="mt-0.5 flex flex-wrap items-center gap-x-3 text-[11px] text-[var(--ck-text-muted)] tabular-nums">
                            <span>修改时间：{formatDateTime(item.modifiedMs)}</span>
                            <span>{formatBytes(item.size)}</span>
                          </div>
                        </div>
                      </div>

                      <div className="flex shrink-0 items-center gap-1.5">
                        {!isIgnored && (
                          <button
                            type="button"
                            onClick={() => onSelectKeepItem(group.groupId, item.id)}
                            className="inline-flex items-center gap-1 rounded-md border border-emerald-500/30 bg-emerald-500/10 px-2 py-1 text-[11px] font-medium text-emerald-700 hover:bg-emerald-500/15 dark:text-emerald-300"
                          >
                            <Check className="h-3 w-3" />
                            只留此份
                          </button>
                        )}
                        <button
                          type="button"
                          onClick={() => openPath(item.path).catch(() => {})}
                          title="打开文件"
                          className="rounded-md p-1.5 text-[var(--ck-text-muted)] hover:bg-slate-500/10 hover:text-[var(--ck-text)]"
                        >
                          <ExternalLink className="h-3.5 w-3.5" />
                        </button>
                        <button
                          type="button"
                          onClick={() => api.revealInExplorer(item.path).catch(() => {})}
                          title="定位文件夹"
                          className="rounded-md p-1.5 text-[var(--ck-text-muted)] hover:bg-slate-500/10 hover:text-[var(--ck-text)]"
                        >
                          <FolderOpen className="h-3.5 w-3.5" />
                        </button>
                      </div>
                    </div>
                  );
                })}
              </div>
            </div>
          );
        })}
      </div>
    </div>
  );
}

function CategoryIcon({ category }: { category: FileCategory }) {
  if (category === "document") {
    return <FileText className="h-4 w-4 text-blue-500" />;
  }
  if (category === "archive") {
    return <Archive className="h-4 w-4 text-amber-500" />;
  }
  return <File className="h-4 w-4 text-slate-400" />;
}
