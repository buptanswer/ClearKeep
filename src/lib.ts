import { invoke } from "@tauri-apps/api/core";
import type {
  CacheStats,
  CleanupBatchRecord,
  CleanupRequest,
  FfmpegStatus,
  MatchKind,
  RestoreResult,
  ScanConfig,
  ScanResult,
} from "./types";

const PROTOCOL_ORIGIN = "http://clearkeep.localhost";

export const thumbUrl = (id: number) => `${PROTOCOL_ORIGIN}/thumb?id=${id}`;
export const imageUrl = (id: number) => `${PROTOCOL_ORIGIN}/image?id=${id}`;
export const videoUrl = (id: number) => `${PROTOCOL_ORIGIN}/video?id=${id}`;

export const api = {
  getFfmpegStatus: (customPath?: string | null) =>
    invoke<FfmpegStatus>("get_ffmpeg_status", { customPath: customPath || null }),
  getDefaultQuarantineDir: () => invoke<string>("get_default_quarantine_dir"),
  startScan: (config: ScanConfig) => invoke<ScanResult>("start_scan", { config }),
  cancelScan: () => invoke<void>("cancel_scan"),
  executeCleanup: (request: CleanupRequest) =>
    invoke<CleanupBatchRecord>("execute_cleanup", { request }),
  restoreCleanupBatch: (batchId: string) =>
    invoke<RestoreResult>("restore_cleanup_batch", { batchId }),
  listCleanupHistory: () => invoke<CleanupBatchRecord[]>("list_cleanup_history"),
  setGroupIgnored: (signature: string, label: string, ignored: boolean) =>
    invoke<void>("set_group_ignored", { signature, label, ignored }),
  clearIgnoredGroups: () => invoke<number>("clear_ignored_groups"),
  getCacheStats: () => invoke<CacheStats>("get_cache_stats"),
  clearCache: () => invoke<void>("clear_cache"),
  revealInExplorer: (path: string) => invoke<void>("reveal_in_explorer", { path }),
  exportReport: (format: "md" | "csv", savePath: string) =>
    invoke<void>("export_report", { format, savePath }),
};

export function formatBytes(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) return "0 B";
  const units = ["B", "KB", "MB", "GB", "TB"];
  let val = bytes;
  let idx = 0;
  while (val >= 1024 && idx < units.length - 1) {
    val /= 1024;
    idx++;
  }
  return idx === 0 ? `${val.toFixed(0)} B` : `${val.toFixed(val >= 100 ? 1 : 2)} ${units[idx]}`;
}

export function formatDuration(secs?: number | null): string {
  if (!secs || secs <= 0) return "0:00";
  const total = Math.round(secs);
  const h = Math.floor(total / 3600);
  const m = Math.floor((total % 3600) / 60);
  const s = total % 60;
  if (h > 0) {
    return `${h}:${m.toString().padStart(2, "0")}:${s.toString().padStart(2, "0")}`;
  }
  return `${m}:${s.toString().padStart(2, "0")}`;
}

export function formatDateTime(ms: number): string {
  if (!ms || ms <= 0) return "未知";
  const d = new Date(ms);
  const pad = (n: number) => n.toString().padStart(2, "0");
  return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())} ${pad(d.getHours())}:${pad(d.getMinutes())}`;
}

export function resolutionBadge(w: number, h: number): string {
  const longEdge = Math.max(w, h);
  if (longEdge >= 3800) return "4K";
  if (longEdge >= 2500) return "2K";
  if (longEdge >= 1800) return "1080p";
  if (longEdge >= 1200) return "720p";
  if (longEdge >= 800) return "480p";
  return `${w}×${h}`;
}

export function matchKindLabel(kind: MatchKind): { label: string; color: string } {
  switch (kind) {
    case "qualityDiff":
      return {
        label: "画质差异",
        color:
          "bg-amber-500/12 text-amber-700 dark:text-amber-300 border-amber-500/25",
      };
    case "formatDiff":
      return {
        label: "格式不同",
        color:
          "bg-sky-500/12 text-sky-700 dark:text-sky-300 border-sky-500/25",
      };
    case "exact":
      return {
        label: "完全相同",
        color:
          "bg-emerald-500/12 text-emerald-700 dark:text-emerald-300 border-emerald-500/25",
      };
    case "nearSimilar":
      return {
        label: "疑似相似 · 待核对",
        color:
          "bg-purple-500/12 text-purple-700 dark:text-purple-300 border-purple-500/25",
      };
    case "officeContentMatch":
      return {
        label: "文档内容一致",
        color:
          "bg-indigo-500/12 text-indigo-700 dark:text-indigo-300 border-indigo-500/25",
      };
  }
}

export function parentFolderLabel(relativePath: string, fileName: string): string {
  const norm = relativePath.replace(/\//g, "\\");
  if (norm === fileName) return "根目录";
  const idx = norm.lastIndexOf("\\");
  return idx > 0 ? norm.slice(0, idx) : "根目录";
}
