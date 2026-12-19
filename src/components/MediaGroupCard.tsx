import {
  Check,
  EyeOff,
  Film,
  FolderOpen,
  Image as ImageIcon,
  Play,
  SlidersHorizontal,
  Star,
  Trash2,
} from "lucide-react";
import {
  api,
  formatBytes,
  formatDuration,
  matchKindLabel,
  parentFolderLabel,
  resolutionBadge,
  thumbUrl,
} from "../lib";
import type { DuplicateGroup, FileItem } from "../types";

interface MediaGroupCardProps {
  group: DuplicateGroup;
  onToggleDelete: (groupId: string, itemId: number) => void;
  onSwapKeep: (groupId: string, itemId: number) => void;
  onIgnoreGroup: (groupId: string, remember: boolean) => void;
  onRestoreIgnored: (groupId: string) => void;
  onCompare: (group: DuplicateGroup) => void;
}

export function MediaGroupCard({
  group,
  onToggleDelete,
  onSwapKeep,
  onIgnoreGroup,
  onRestoreIgnored,
  onCompare,
}: MediaGroupCardProps) {
  const badge = matchKindLabel(group.matchKind);
  const isVideo = group.category === "video";
  const isIgnored = group.decision === "keepAllIgnored";
  const selectedBytes = group.items
    .filter((i) => i.selectedForDelete)
    .reduce((acc, i) => acc + i.size, 0);

  return (
    <div
      className={`ck-card rounded-2xl p-4 transition ${
        isIgnored ? "opacity-55" : ""
      }`}
    >
      {/* Header */}
      <div className="mb-3 flex flex-wrap items-center justify-between gap-2">
        <div className="flex flex-wrap items-center gap-2 text-xs">
          <span
            className={`inline-flex items-center gap-1 rounded-full border px-2.5 py-0.5 font-medium ${badge.color}`}
          >
            {badge.label}
          </span>
          <span className="tabular-nums text-[var(--ck-text-muted)]">
            相似度 {(group.similarity * 100).toFixed(1)}%
          </span>
          <span className="text-[var(--ck-text-muted)]">·</span>
          <span className="text-[var(--ck-text-muted)]">{group.items.length} 份</span>
          {selectedBytes > 0 && !isIgnored && (
            <>
              <span className="text-[var(--ck-text-muted)]">·</span>
              <span className="tabular-nums font-medium text-emerald-600 dark:text-emerald-400">
                可释放 {formatBytes(selectedBytes)}
              </span>
            </>
          )}
          <span className="hidden text-[var(--ck-text-muted)] sm:inline">
            — {group.summaryReason}
          </span>
        </div>

        <div className="flex items-center gap-1.5">
          {!isIgnored ? (
            <>
              <button
                type="button"
                onClick={() => onCompare(group)}
                className="inline-flex items-center gap-1.5 rounded-lg border border-blue-500/30 bg-blue-500/10 px-2.5 py-1 text-xs font-medium text-blue-600 transition hover:bg-blue-500/15 dark:text-blue-400"
              >
                {isVideo ? (
                  <>
                    <Play className="h-3.5 w-3.5" />
                    播放对比
                  </>
                ) : (
                  <>
                    <SlidersHorizontal className="h-3.5 w-3.5" />
                    对比画质
                  </>
                )}
              </button>
              <button
                type="button"
                onClick={() => onIgnoreGroup(group.groupId, false)}
                title="此组全部保留（不删除任何副本）"
                className="ck-surface-subtle inline-flex items-center gap-1 rounded-lg px-2 py-1 text-xs text-[var(--ck-text-muted)] transition hover:text-[var(--ck-text)]"
              >
                <EyeOff className="h-3.5 w-3.5" />
                全部保留
              </button>
            </>
          ) : (
            <button
              type="button"
              onClick={() => onRestoreIgnored(group.groupId)}
              className="ck-surface-subtle rounded-lg px-2.5 py-1 text-xs font-medium text-[var(--ck-text)] hover:border-blue-500/40"
            >
              取消忽略
            </button>
          )}
        </div>
      </div>

      {/* Items grid */}
      <div
        className={`grid gap-3 ${
          group.items.length === 2
            ? "grid-cols-1 md:grid-cols-2"
            : "grid-cols-1 md:grid-cols-2 xl:grid-cols-3"
        }`}
      >
        {group.items.map((item) => (
          <MediaItemTile
            key={item.id}
            item={item}
            isVideo={isVideo}
            disabled={isIgnored}
            onToggleDelete={() => onToggleDelete(group.groupId, item.id)}
            onSwapKeep={() => onSwapKeep(group.groupId, item.id)}
          />
        ))}
      </div>
    </div>
  );
}

function MediaItemTile({
  item,
  isVideo,
  disabled,
  onToggleDelete,
  onSwapKeep,
}: {
  item: FileItem;
  isVideo: boolean;
  disabled: boolean;
  onToggleDelete: () => void;
  onSwapKeep: () => void;
}) {
  const m = item.media;
  const folder = parentFolderLabel(item.relativePath, item.fileName);

  const borderClass = item.recommendedKeep
    ? "border-emerald-500/60 bg-emerald-500/[0.03] ring-1 ring-emerald-500/20"
    : item.selectedForDelete && !disabled
      ? "border-rose-500/45 bg-rose-500/[0.025]"
      : "border-[var(--ck-border)] bg-[var(--ck-surface-subtle)]";

  return (
    <div
      className={`flex flex-col overflow-hidden rounded-xl border transition ${borderClass}`}
    >
      {/* Thumbnail / Filmstrip */}
      <div
        className={`relative w-full overflow-hidden bg-slate-900/90 ${
          isVideo ? "aspect-[20/5]" : "aspect-[16/10]"
        }`}
      >
        {m?.filmstripReady ? (
          <img
            src={thumbUrl(item.id)}
            alt={item.fileName}
            loading="lazy"
            className="h-full w-full object-contain"
          />
        ) : (
          <div className="flex h-full w-full items-center justify-center text-slate-400">
            {isVideo ? (
              <Film className="h-7 w-7 opacity-60" />
            ) : (
              <ImageIcon className="h-7 w-7 opacity-60" />
            )}
          </div>
        )}

        {/* Top-left keep/clean pill */}
        <div className="absolute top-2 left-2 flex items-center gap-1.5">
          {item.recommendedKeep ? (
            <span className="inline-flex items-center gap-1 rounded-md bg-emerald-600/95 px-2 py-0.5 text-[11px] font-medium text-white shadow">
              <Star className="h-3 w-3 fill-current" />
              保留此份
            </span>
          ) : item.selectedForDelete && !disabled ? (
            <span className="inline-flex items-center gap-1 rounded-md bg-rose-600/95 px-2 py-0.5 text-[11px] font-medium text-white shadow">
              <Trash2 className="h-3 w-3" />
              待清理 · {formatBytes(item.size)}
            </span>
          ) : (
            <span className="inline-flex items-center gap-1 rounded-md bg-slate-700/90 px-2 py-0.5 text-[11px] font-medium text-white shadow">
              暂不删除
            </span>
          )}
        </div>

        {/* Top-right resolution badge */}
        {m && m.width > 0 && (
          <div className="absolute top-2 right-2 flex items-center gap-1">
            <span className="rounded-md bg-black/70 px-1.5 py-0.5 text-[11px] font-semibold text-white tabular-nums backdrop-blur-sm">
              {resolutionBadge(m.width, m.height)}
            </span>
            {isVideo && m.durationSecs ? (
              <span className="rounded-md bg-black/70 px-1.5 py-0.5 text-[11px] text-white tabular-nums backdrop-blur-sm">
                {formatDuration(m.durationSecs)}
              </span>
            ) : null}
          </div>
        )}
      </div>

      {/* Metadata body */}
      <div className="flex flex-1 flex-col gap-2 p-3">
        <div className="flex items-start justify-between gap-2">
          <div className="min-w-0">
            <p className="truncate text-xs font-semibold" title={item.fileName}>
              {item.fileName}
            </p>
            <p
              className="truncate text-[11px] text-[var(--ck-text-muted)]"
              title={item.path}
            >
              {folder}
            </p>
          </div>
          <button
            type="button"
            onClick={() => api.revealInExplorer(item.path).catch(() => {})}
            title="在资源管理器中定位"
            className="shrink-0 rounded-md p-1 text-[var(--ck-text-muted)] transition hover:bg-slate-500/10 hover:text-[var(--ck-text)]"
          >
            <FolderOpen className="h-3.5 w-3.5" />
          </button>
        </div>

        {/* Key numeric specs */}
        <div className="flex flex-wrap items-center gap-x-2.5 gap-y-1 text-[11px] text-[var(--ck-text-muted)] tabular-nums">
          <span className="font-medium text-[var(--ck-text)]">
            {formatBytes(item.size)}
          </span>
          {m && m.width > 0 && (
            <span>
              {m.width}×{m.height}
            </span>
          )}
          <span className="uppercase">{item.extension}</span>
          {isVideo && m?.videoCodec && (
            <span className="uppercase">{m.videoCodec}</span>
          )}
          {isVideo && m?.videoBitrate ? (
            <span>{(m.videoBitrate / 1_000_000).toFixed(1)} Mbps</span>
          ) : null}
          {isVideo && m?.fps ? <span>{Math.round(m.fps)} fps</span> : null}
          {!isVideo && m?.cameraModel && (
            <span className="truncate max-w-[140px]">{m.cameraModel}</span>
          )}
        </div>

        {/* Reason tags */}
        {item.reasons.length > 0 && (
          <div className="flex flex-wrap gap-1">
            {item.reasons.slice(0, 3).map((r) => (
              <span
                key={r}
                className={`rounded px-1.5 py-0.5 text-[10px] font-medium ${
                  item.recommendedKeep
                    ? "bg-emerald-500/12 text-emerald-700 dark:text-emerald-300"
                    : "bg-slate-500/12 text-[var(--ck-text-muted)]"
                }`}
              >
                {r}
              </span>
            ))}
          </div>
        )}

        {/* Footer controls */}
        {!disabled && (
          <div className="mt-auto flex items-center justify-between gap-2 border-t border-[var(--ck-border)] pt-2">
            {item.recommendedKeep ? (
              <span className="inline-flex items-center gap-1 text-[11px] font-medium text-emerald-600 dark:text-emerald-400">
                <Check className="h-3.5 w-3.5" />
                当前保留项
              </span>
            ) : (
              <button
                type="button"
                onClick={onSwapKeep}
                className="text-[11px] font-medium text-blue-600 hover:underline dark:text-blue-400"
              >
                改留此份
              </button>
            )}

            {!item.recommendedKeep && (
              <label className="inline-flex cursor-pointer items-center gap-1.5 text-[11px] select-none">
                <input
                  type="checkbox"
                  checked={item.selectedForDelete}
                  onChange={onToggleDelete}
                  className="h-3.5 w-3.5 rounded accent-rose-600"
                />
                <span>勾选清理</span>
              </label>
            )}
          </div>
        )}
      </div>
    </div>
  );
}
