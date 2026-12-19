import { useCallback, useEffect, useMemo, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { save } from "@tauri-apps/plugin-dialog";
import {
  AlertTriangle,
  ArrowLeft,
  Download,
  FileStack,
  Film,
  History,
  Image as ImageIcon,
  Moon,
  RefreshCw,
  Search,
  Settings,
  Sun,
  Trash2,
} from "lucide-react";
import { CleanupConfirmModal } from "./components/CleanupConfirmModal";
import { FileGroupList } from "./components/FileGroupList";
import { HistoryDrawer } from "./components/HistoryDrawer";
import { HomeDropZone } from "./components/HomeDropZone";
import { MediaGroupCard } from "./components/MediaGroupCard";
import { PhotoCompareModal } from "./components/PhotoCompareModal";
import { ScanProgress } from "./components/ScanProgress";
import { SettingsModal } from "./components/SettingsModal";
import { VideoCompareModal } from "./components/VideoCompareModal";
import { api, formatBytes } from "./lib";
import type {
  CleanupMode,
  DuplicateGroup,
  FfmpegStatus,
  MatchKind,
  ResultTab,
  ScanConfig,
  ScanProgressEvent,
  ScanResult,
  ThemeMode,
} from "./types";

const DEFAULT_CONFIG: ScanConfig = {
  roots: [],
  includeSubfolders: true,
  scanPhotos: true,
  scanVideos: true,
  scanOtherFiles: true,
  sensitivity: "balanced",
  enableOfficeContentMatch: true,
  minFileSizeBytes: 4096,
  excludedDirs: [
    ".git",
    "node_modules",
    "$RECYCLE.BIN",
    "System Volume Information",
    "_ClearKeep_Quarantine",
  ],
  ffmpegPath: null,
};

type SortKey = "reclaim" | "similarity" | "count";

export default function App() {
  const [config, setConfig] = useState<ScanConfig>(() => {
    try {
      const saved = localStorage.getItem("clearkeep.config");
      return saved ? { ...DEFAULT_CONFIG, ...JSON.parse(saved) } : DEFAULT_CONFIG;
    } catch {
      return DEFAULT_CONFIG;
    }
  });
  const [theme, setTheme] = useState<ThemeMode>(() => {
    return (localStorage.getItem("clearkeep.theme") as ThemeMode) || "system";
  });
  const [ffmpeg, setFfmpeg] = useState<FfmpegStatus>({ available: false });
  const [view, setView] = useState<"home" | "scanning" | "results">("home");
  const [progress, setProgress] = useState<ScanProgressEvent | null>(null);
  const [scanResult, setScanResult] = useState<ScanResult | null>(null);
  const [lastError, setLastError] = useState<string | null>(null);
  const [tab, setTab] = useState<ResultTab>("photo");
  const [matchFilter, setMatchFilter] = useState<"all" | MatchKind>("all");
  const [searchQuery, setSearchQuery] = useState("");
  const [sortBy, setSortBy] = useState<SortKey>("reclaim");

  const [compareGroup, setCompareGroup] = useState<DuplicateGroup | null>(null);
  const [showCleanup, setShowCleanup] = useState(false);
  const [showHistory, setShowHistory] = useState(false);
  const [showSettings, setShowSettings] = useState(false);
  const [toast, setToast] = useState<string | null>(null);

  const notify = useCallback((msg: string) => {
    setToast(msg);
  }, []);

  useEffect(() => {
    if (!toast) return;
    const t = setTimeout(() => setToast(null), 3600);
    return () => clearTimeout(t);
  }, [toast]);

  // Persist config & theme
  useEffect(() => {
    try {
      localStorage.setItem("clearkeep.config", JSON.stringify(config));
    } catch {
      /* ignore */
    }
  }, [config]);

  useEffect(() => {
    localStorage.setItem("clearkeep.theme", theme);
    const root = document.documentElement;
    const media = window.matchMedia("(prefers-color-scheme: dark)");
    const apply = () => {
      const dark = theme === "dark" || (theme === "system" && media.matches);
      root.classList.toggle("dark", dark);
    };
    apply();
    media.addEventListener("change", apply);
    return () => media.removeEventListener("change", apply);
  }, [theme]);

  // Discover FFmpeg
  useEffect(() => {
    api
      .getFfmpegStatus(config.ffmpegPath)
      .then(setFfmpeg)
      .catch(() => setFfmpeg({ available: false }));
  }, [config.ffmpegPath]);

  // Subscribe to scan progress
  useEffect(() => {
    let unlisten: (() => void) | undefined;
    listen<ScanProgressEvent>("scan-progress", (ev) => {
      setProgress(ev.payload);
    })
      .then((fn) => {
        unlisten = fn;
      })
      .catch(() => {});
    return () => {
      if (unlisten) unlisten();
    };
  }, []);

  const handleStartScan = async () => {
    setLastError(null);
    setProgress(null);
    setView("scanning");
    try {
      const result = await api.startScan(config);
      setScanResult(result);
      // Select first non-empty tab automatically
      if (result.summary.photoGroups > 0) setTab("photo");
      else if (result.summary.videoGroups > 0) setTab("video");
      else if (result.summary.otherGroups > 0) setTab("other");
      else setTab("photo");
      setMatchFilter("all");
      setSearchQuery("");
      setView("results");
    } catch (e) {
      const msg = String(e);
      if (!msg.includes("取消")) {
        setLastError(msg);
      }
      setView("home");
    }
  };

  const handleCancelScan = () => {
    api.cancelScan().catch(() => {});
  };

  const mutateGroups = (fn: (groups: DuplicateGroup[]) => DuplicateGroup[]) => {
    setScanResult((prev) =>
      prev ? { ...prev, groups: fn(prev.groups) } : prev,
    );
  };

  const handleToggleDelete = (groupId: string, itemId: number) => {
    mutateGroups((groups) =>
      groups.map((g) => {
        if (g.groupId !== groupId) return g;
        return {
          ...g,
          items: g.items.map((it) =>
            it.id === itemId
              ? { ...it, selectedForDelete: !it.selectedForDelete }
              : it,
          ),
        };
      }),
    );
  };

  const handleSwapKeep = (groupId: string, itemId: number) => {
    mutateGroups((groups) =>
      groups.map((g) => {
        if (g.groupId !== groupId) return g;
        const updatedItems = g.items.map((it) => ({
          ...it,
          recommendedKeep: it.id === itemId,
          selectedForDelete: it.id !== itemId,
        }));
        const nextGroup = { ...g, items: updatedItems };
        if (compareGroup?.groupId === groupId) setCompareGroup(nextGroup);
        return nextGroup;
      }),
    );
  };

  const handleIgnoreGroup = async (groupId: string, remember: boolean) => {
    const target = scanResult?.groups.find((g) => g.groupId === groupId);
    if (!target) return;
    if (remember) {
      await api
        .setGroupIgnored(
          target.signature,
          target.items[0]?.fileName ?? "ignored",
          true,
        )
        .catch(() => {});
      notify("已记住忽略：后续扫描将不再提示此组");
    }
    mutateGroups((groups) =>
      groups.map((g) =>
        g.groupId === groupId
          ? {
              ...g,
              decision: "keepAllIgnored",
              items: g.items.map((it) => ({ ...it, selectedForDelete: false })),
            }
          : g,
      ),
    );
  };

  const handleRestoreIgnored = async (groupId: string) => {
    const target = scanResult?.groups.find((g) => g.groupId === groupId);
    if (!target) return;
    await api
      .setGroupIgnored(target.signature, target.items[0]?.fileName ?? "", false)
      .catch(() => {});
    mutateGroups((groups) =>
      groups.map((g) =>
        g.groupId === groupId
          ? {
              ...g,
              decision: g.category === "photo" || g.category === "video"
                ? g.matchKind === "nearSimilar"
                  ? "pendingDecision"
                  : "autoClean"
                : "pendingDecision",
            }
          : g,
      ),
    );
  };

  const handleOtherKeepStrategy = (
    groupId: string,
    strategy: "newest" | "oldest" | "shortest" | "all",
    rememberIgnore?: boolean,
  ) => {
    if (strategy === "all") {
      handleIgnoreGroup(groupId, Boolean(rememberIgnore));
      return;
    }
    mutateGroups((groups) =>
      groups.map((g) => {
        if (g.groupId !== groupId || g.items.length === 0) return g;
        let keepId = g.items[0].id;
        if (strategy === "newest") {
          keepId = [...g.items].sort((a, b) => b.modifiedMs - a.modifiedMs)[0].id;
        } else if (strategy === "oldest") {
          keepId = [...g.items].sort((a, b) => a.modifiedMs - b.modifiedMs)[0].id;
        } else if (strategy === "shortest") {
          keepId = [...g.items].sort(
            (a, b) => a.relativePath.length - b.relativePath.length,
          )[0].id;
        }
        return {
          ...g,
          items: g.items.map((it) => ({
            ...it,
            recommendedKeep: it.id === keepId,
            selectedForDelete: it.id !== keepId,
          })),
        };
      }),
    );
  };

  const handleExecuteCleanup = async (
    mode: CleanupMode,
    quarantineDir?: string,
  ) => {
    if (!scanResult) return;
    const selected = scanResult.groups.flatMap((g) =>
      g.items.filter((i) => i.selectedForDelete),
    );
    const req = {
      mode,
      quarantineDir: quarantineDir ?? null,
      targets: selected.map((it) => ({
        path: it.path,
        relativePath: it.relativePath,
        size: it.size,
        category: it.category,
      })),
    };
    try {
      const record = await api.executeCleanup(req);
      const removedPaths = new Set(
        record.entries
          .filter((e) => e.status === "recycled" || e.status === "quarantined")
          .map((e) => e.originalPath),
      );
      mutateGroups((groups) =>
        groups
          .map((g) => ({
            ...g,
            items: g.items.filter((it) => !removedPaths.has(it.path)),
          }))
          .filter((g) => g.items.length >= 2),
      );
      setShowCleanup(false);
      notify(
        `清理完成：已${mode === "quarantine" ? "移至隔离区" : "移至回收站"} ${record.itemCount} 个文件，释放 ${formatBytes(record.freedBytes)}${record.failedCount > 0 ? `（失败 ${record.failedCount} 项）` : ""}`,
      );
    } catch (e) {
      notify(`清理失败：${String(e)}`);
    }
  };

  const handleExport = async (format: "md" | "csv") => {
    try {
      const path = await save({
        title: format === "csv" ? "导出 CSV 报告" : "导出 Markdown 报告",
        defaultPath: `ClearKeep_报告.${format}`,
        filters: [
          {
            name: format === "csv" ? "CSV 表格" : "Markdown 文档",
            extensions: [format],
          },
        ],
      });
      if (!path) return;
      await api.exportReport(format, path);
      notify(`报告已导出至 ${path}`);
    } catch (e) {
      notify(`导出失败：${String(e)}`);
    }
  };

  const tabGroups = useMemo(() => {
    if (!scanResult) return { photo: [], video: [], other: [] };
    return {
      photo: scanResult.groups.filter((g) => g.category === "photo"),
      video: scanResult.groups.filter((g) => g.category === "video"),
      other: scanResult.groups.filter(
        (g) => g.category !== "photo" && g.category !== "video",
      ),
    };
  }, [scanResult]);

  const visibleGroups = useMemo(() => {
    let list = tabGroups[tab];
    if (matchFilter !== "all") {
      list = list.filter((g) => g.matchKind === matchFilter);
    }
    const q = searchQuery.trim().toLowerCase();
    if (q) {
      list = list.filter((g) =>
        g.items.some(
          (i) =>
            i.fileName.toLowerCase().includes(q) ||
            i.relativePath.toLowerCase().includes(q),
        ),
      );
    }
    const sorted = [...list];
    if (sortBy === "reclaim") {
      sorted.sort((a, b) => b.reclaimableBytes - a.reclaimableBytes);
    } else if (sortBy === "similarity") {
      sorted.sort((a, b) => b.similarity - a.similarity);
    } else {
      sorted.sort((a, b) => b.items.length - a.items.length);
    }
    return sorted;
  }, [tabGroups, tab, matchFilter, searchQuery, sortBy]);

  const selectedTargets = useMemo(() => {
    if (!scanResult) return [];
    return scanResult.groups.flatMap((g) =>
      g.items.filter((i) => i.selectedForDelete),
    );
  }, [scanResult]);

  const selectedBytes = useMemo(
    () => selectedTargets.reduce((acc, i) => acc + i.size, 0),
    [selectedTargets],
  );

  const cycleTheme = () => {
    setTheme((prev) =>
      prev === "dark" ? "light" : prev === "light" ? "system" : "dark",
    );
  };

  return (
    <div className="flex h-full flex-col bg-[var(--ck-bg)] text-[var(--ck-text)]">
      {/* Slim app header */}
      <header className="flex h-12 shrink-0 items-center justify-between border-b border-[var(--ck-border)] bg-[var(--ck-surface)] px-4">
        <div className="flex items-center gap-2.5">
          {view === "results" && (
            <button
              type="button"
              onClick={() => setView("home")}
              className="rounded-md p-1 text-[var(--ck-text-muted)] hover:bg-slate-500/10 hover:text-[var(--ck-text)]"
              title="返回首页"
            >
              <ArrowLeft className="h-4 w-4" />
            </button>
          )}
          <div className="flex h-6 w-6 items-center justify-center rounded-md bg-gradient-to-br from-sky-500 via-blue-600 to-emerald-500 text-xs font-bold text-white shadow-sm">
            C
          </div>
          <span className="text-sm font-semibold tracking-tight">ClearKeep</span>
          {view === "results" && scanResult && (
            <span className="hidden text-xs text-[var(--ck-text-muted)] md:inline">
              · 已扫描 {scanResult.summary.totalFilesScanned} 个文件（
              {(scanResult.summary.durationMs / 1000).toFixed(1)}s）
            </span>
          )}
        </div>

        <div className="flex items-center gap-1.5">
          {view === "results" && (
            <>
              <button
                type="button"
                onClick={handleStartScan}
                className="ck-surface-subtle inline-flex items-center gap-1 rounded-md px-2.5 py-1 text-xs text-[var(--ck-text-muted)] hover:text-[var(--ck-text)]"
                title="重新扫描"
              >
                <RefreshCw className="h-3.5 w-3.5" />
                重扫
              </button>
              <button
                type="button"
                onClick={() => handleExport("csv")}
                className="ck-surface-subtle inline-flex items-center gap-1 rounded-md px-2.5 py-1 text-xs text-[var(--ck-text-muted)] hover:text-[var(--ck-text)]"
                title="导出 CSV 报告（Excel 友好）"
              >
                <Download className="h-3.5 w-3.5" />
                CSV
              </button>
              <button
                type="button"
                onClick={() => handleExport("md")}
                className="ck-surface-subtle inline-flex items-center gap-1 rounded-md px-2.5 py-1 text-xs text-[var(--ck-text-muted)] hover:text-[var(--ck-text)]"
                title="导出 Markdown 报告"
              >
                <Download className="h-3.5 w-3.5" />
                MD
              </button>
              <button
                type="button"
                onClick={() => setShowHistory(true)}
                className="rounded-md p-1.5 text-[var(--ck-text-muted)] hover:bg-slate-500/10 hover:text-[var(--ck-text)]"
                title="清理历史与还原"
              >
                <History className="h-4 w-4" />
              </button>
              <button
                type="button"
                onClick={() => setShowSettings(true)}
                className="rounded-md p-1.5 text-[var(--ck-text-muted)] hover:bg-slate-500/10 hover:text-[var(--ck-text)]"
                title="设置"
              >
                <Settings className="h-4 w-4" />
              </button>
            </>
          )}
          <button
            type="button"
            onClick={cycleTheme}
            className="rounded-md p-1.5 text-[var(--ck-text-muted)] hover:bg-slate-500/10 hover:text-[var(--ck-text)]"
            title={`切换主题（当前：${theme === "system" ? "跟随系统" : theme === "dark" ? "深色" : "浅色"}）`}
          >
            {theme === "dark" ? (
              <Moon className="h-4 w-4" />
            ) : (
              <Sun className="h-4 w-4" />
            )}
          </button>
        </div>
      </header>

      {/* Main Content */}
      {view === "home" && (
        <HomeDropZone
          config={config}
          ffmpeg={ffmpeg}
          onChangeConfig={setConfig}
          onStartScan={handleStartScan}
          onOpenSettings={() => setShowSettings(true)}
          onOpenHistory={() => setShowHistory(true)}
          lastError={lastError}
        />
      )}

      {view === "scanning" && (
        <ScanProgress progress={progress} onCancel={handleCancelScan} />
      )}

      {view === "results" && scanResult && (
        <div className="flex flex-1 flex-col overflow-hidden">
          {/* Warnings */}
          {scanResult.summary.warnings.length > 0 && (
            <div className="flex items-center gap-2 border-b border-amber-500/25 bg-amber-500/10 px-5 py-2 text-xs text-amber-800 dark:text-amber-300">
              <AlertTriangle className="h-4 w-4 shrink-0" />
              <span>{scanResult.summary.warnings[0]}</span>
            </div>
          )}

          {/* Summary & Tab Strip */}
          <div className="flex flex-wrap items-center justify-between gap-3 border-b border-[var(--ck-border)] bg-[var(--ck-surface)] px-5 py-2.5">
            <div className="flex items-center gap-1.5">
              {(
                [
                  ["photo", "照片重复", ImageIcon, tabGroups.photo.length],
                  ["video", "视频重复", Film, tabGroups.video.length],
                  ["other", "其他文件", FileStack, tabGroups.other.length],
                ] as const
              ).map(([key, label, Icon, count]) => {
                const active = tab === key;
                return (
                  <button
                    key={key}
                    type="button"
                    onClick={() => {
                      setTab(key);
                      setMatchFilter("all");
                    }}
                    className={`inline-flex items-center gap-1.5 rounded-lg px-3 py-1.5 text-xs font-medium transition ${
                      active
                        ? "bg-blue-600 text-white shadow-sm"
                        : "text-[var(--ck-text-muted)] hover:bg-slate-500/10 hover:text-[var(--ck-text)]"
                    }`}
                  >
                    <Icon className="h-3.5 w-3.5" />
                    <span>{label}</span>
                    <span
                      className={`rounded-full px-1.5 py-0.2 text-[10px] tabular-nums ${
                        active
                          ? "bg-white/20 text-white"
                          : "bg-slate-500/12 text-[var(--ck-text-muted)]"
                      }`}
                    >
                      {count}
                    </span>
                  </button>
                );
              })}
            </div>

            <div className="flex flex-wrap items-center gap-2">
              <div className="relative">
                <Search className="pointer-events-none absolute top-1/2 left-2.5 h-3.5 w-3.5 -translate-y-1/2 text-[var(--ck-text-muted)]" />
                <input
                  type="text"
                  value={searchQuery}
                  onChange={(e) => setSearchQuery(e.target.value)}
                  placeholder="搜索文件名或目录…"
                  className="ck-surface-subtle w-44 rounded-lg py-1.5 pr-2.5 pl-8 text-xs outline-none focus:border-blue-500/50"
                />
              </div>

              {tab !== "other" && (
                <select
                  value={matchFilter}
                  onChange={(e) =>
                    setMatchFilter(e.target.value as "all" | MatchKind)
                  }
                  className="ck-surface-subtle rounded-lg px-2.5 py-1.5 text-xs outline-none"
                >
                  <option value="all">全部类型</option>
                  <option value="qualityDiff">画质差异</option>
                  <option value="formatDiff">格式不同</option>
                  <option value="exact">完全相同</option>
                  <option value="nearSimilar">疑似相似</option>
                </select>
              )}

              <select
                value={sortBy}
                onChange={(e) => setSortBy(e.target.value as SortKey)}
                className="ck-surface-subtle rounded-lg px-2.5 py-1.5 text-xs outline-none"
              >
                <option value="reclaim">按可释放空间</option>
                <option value="similarity">按相似度</option>
                <option value="count">按副本数量</option>
              </select>

              <button
                type="button"
                disabled={selectedTargets.length === 0}
                onClick={() => setShowCleanup(true)}
                className="inline-flex items-center gap-1.5 rounded-lg bg-rose-600 px-3.5 py-1.5 text-xs font-medium text-white shadow-sm transition hover:bg-rose-700 disabled:cursor-not-allowed disabled:opacity-40"
              >
                <Trash2 className="h-3.5 w-3.5" />
                <span className="tabular-nums">
                  清理已勾选 ({selectedTargets.length} 项 · {formatBytes(selectedBytes)})
                </span>
              </button>
            </div>
          </div>

          {/* Scrollable result list */}
          <div className="flex-1 overflow-y-auto px-5 py-4">
            <div className="mx-auto max-w-6xl space-y-4">
              {tab === "other" ? (
                <FileGroupList
                  groups={visibleGroups}
                  onKeepStrategy={handleOtherKeepStrategy}
                  onSelectKeepItem={(gid, iid) => handleSwapKeep(gid, iid)}
                  onToggleDelete={handleToggleDelete}
                  onRestoreIgnored={handleRestoreIgnored}
                />
              ) : visibleGroups.length === 0 ? (
                <div className="flex flex-col items-center justify-center py-24 text-sm text-[var(--ck-text-muted)]">
                  {tab === "photo" ? (
                    <ImageIcon className="mb-2 h-8 w-8 opacity-35" />
                  ) : (
                    <Film className="mb-2 h-8 w-8 opacity-35" />
                  )}
                  <p>
                    {tab === "photo"
                      ? "没有发现重复的照片，很整洁！"
                      : "没有发现重复的视频，很整洁！"}
                  </p>
                </div>
              ) : (
                visibleGroups.map((group) => (
                  <MediaGroupCard
                    key={group.groupId}
                    group={group}
                    onToggleDelete={handleToggleDelete}
                    onSwapKeep={handleSwapKeep}
                    onIgnoreGroup={handleIgnoreGroup}
                    onRestoreIgnored={handleRestoreIgnored}
                    onCompare={setCompareGroup}
                  />
                ))
              )}
            </div>
          </div>
        </div>
      )}

      {/* Modals */}
      {compareGroup && compareGroup.category === "photo" && (
        <PhotoCompareModal
          group={compareGroup}
          onClose={() => setCompareGroup(null)}
          onSwapKeep={handleSwapKeep}
        />
      )}
      {compareGroup && compareGroup.category === "video" && (
        <VideoCompareModal
          group={compareGroup}
          onClose={() => setCompareGroup(null)}
          onSwapKeep={handleSwapKeep}
        />
      )}
      {showCleanup && (
        <CleanupConfirmModal
          targets={selectedTargets}
          onClose={() => setShowCleanup(false)}
          onConfirm={handleExecuteCleanup}
        />
      )}
      {showHistory && (
        <HistoryDrawer
          onClose={() => setShowHistory(false)}
          onNotify={notify}
        />
      )}
      {showSettings && (
        <SettingsModal
          config={config}
          theme={theme}
          onChangeConfig={setConfig}
          onChangeTheme={setTheme}
          onClose={() => setShowSettings(false)}
          onNotify={notify}
        />
      )}

      {/* Toast */}
      {toast && (
        <div className="fixed bottom-5 left-1/2 z-[60] -translate-x-1/2 rounded-xl bg-slate-900 px-4 py-2 text-xs font-medium text-white shadow-xl dark:bg-slate-100 dark:text-slate-900">
          {toast}
        </div>
      )}
    </div>
  );
}
