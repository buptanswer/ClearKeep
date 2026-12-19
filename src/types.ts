export type Sensitivity = "strict" | "balanced" | "relaxed";
export type FileCategory = "photo" | "video" | "document" | "archive" | "other";
export type MatchKind =
  | "exact"
  | "qualityDiff"
  | "formatDiff"
  | "nearSimilar"
  | "officeContentMatch";
export type GroupDecision = "autoClean" | "pendingDecision" | "keepAllIgnored";
export type CleanupMode = "recycleBin" | "quarantine";
export type ThemeMode = "system" | "light" | "dark";
export type ResultTab = "photo" | "video" | "other";

export interface MediaMetadata {
  width: number;
  height: number;
  format: string;
  sharpnessScore: number;
  detailEnergy: number;
  hasCameraExif: boolean;
  cameraModel?: string | null;
  dateTaken?: string | null;
  durationSecs?: number | null;
  fps?: number | null;
  videoCodec?: string | null;
  videoBitrate?: number | null;
  hasAudio?: boolean | null;
  filmstripReady: boolean;
}

export interface FileItem {
  id: number;
  path: string;
  relativePath: string;
  folderPath: string;
  fileName: string;
  extension: string;
  size: number;
  modifiedMs: number;
  category: FileCategory;
  qualityScore: number;
  recommendedKeep: boolean;
  selectedForDelete: boolean;
  reasons: string[];
  similarityToBest: number;
  media?: MediaMetadata | null;
  exactHash?: string | null;
}

export interface DuplicateGroup {
  groupId: string;
  signature: string;
  category: FileCategory;
  matchKind: MatchKind;
  decision: GroupDecision;
  similarity: number;
  reclaimableBytes: number;
  summaryReason: string;
  items: FileItem[];
}

export interface ScanConfig {
  roots: string[];
  includeSubfolders: boolean;
  scanPhotos: boolean;
  scanVideos: boolean;
  scanOtherFiles: boolean;
  sensitivity: Sensitivity;
  enableOfficeContentMatch: boolean;
  minFileSizeBytes: number;
  excludedDirs: string[];
  ffmpegPath?: string | null;
}

export interface ScanProgressEvent {
  stageIndex: number;
  totalStages: number;
  stageLabel: string;
  current: number;
  total: number;
  currentFile: string;
  elapsedMs: number;
}

export interface ScanSummary {
  totalFilesScanned: number;
  photoCount: number;
  videoCount: number;
  otherCount: number;
  photoGroups: number;
  videoGroups: number;
  otherGroups: number;
  ignoredGroups: number;
  skippedFiles: number;
  potentialReclaimBytes: number;
  autoSelectedReclaimBytes: number;
  durationMs: number;
  videoPerceptualEnabled: boolean;
  heicFallbackEnabled: boolean;
  warnings: string[];
}

export interface ScanResult {
  scanId: string;
  roots: string[];
  groups: DuplicateGroup[];
  summary: ScanSummary;
}

export interface CleanupTarget {
  path: string;
  relativePath: string;
  size: number;
  category: FileCategory;
}

export interface CleanupRequest {
  mode: CleanupMode;
  quarantineDir?: string | null;
  targets: CleanupTarget[];
}

export interface CleanupEntry {
  originalPath: string;
  storedPath?: string | null;
  size: number;
  category: FileCategory;
  status: string;
  error?: string | null;
}

export interface CleanupBatchRecord {
  batchId: string;
  createdAt: string;
  mode: CleanupMode;
  quarantineDir?: string | null;
  itemCount: number;
  failedCount: number;
  freedBytes: number;
  restored: boolean;
  entries: CleanupEntry[];
}

export interface RestoreResult {
  batchId: string;
  restoredCount: number;
  skippedCount: number;
  failedCount: number;
  messages: string[];
}

export interface FfmpegStatus {
  available: boolean;
  ffmpegPath?: string | null;
  ffprobePath?: string | null;
  version?: string | null;
}

export interface CacheStats {
  dbPath: string;
  dbSizeBytes: number;
  thumbCount: number;
  thumbSizeBytes: number;
  hashEntries: number;
  photoEntries: number;
  videoEntries: number;
  ignoredGroupCount: number;
}
