export type Loader = "vanilla" | "fabric" | "quilt" | "forge" | "neoforge" | "horizon";
export type LoginMode = "device" | "browser" | "xbox";
export type ContentKind = "mod" | "native-mod" | "resourcepack" | "shader" | "world" | "screenshot";
export type Theme = "dark" | "light" | "space";
export type SearchIndex = "relevance" | "downloads" | "follows" | "newest" | "updated";
export type ContentProvider = "modrinth" | "horizon" | "curseforge";

export type GcPreset = "auto" | "g1" | "zgc" | "zgc_generational" | "shenandoah" | "shenandoah_generational";

export interface GcResolution {
  key: GcPreset;
  resolved: GcPreset;
  auto: boolean;
  javaMajor: number;
  reasons: string[];
}

export type GraphicsMode = "auto" | "vulkan" | "opengl";
export type GraphicsBackend = "vulkan" | "opengl";
export type GraphicsModClass = "vulkanReady" | "needsPatch" | "glOnly";

export interface DetectedGraphicsMod {
  id: string;
  name: string;
  version: string;
  class: GraphicsModClass;
}

export interface GraphicsDecision {
  mode: GraphicsMode;
  backend: GraphicsBackend;
  optionsValue?: string | null;
  supportsVulkan: boolean;
  reasons: string[];
  warnings: string[];
  detected: DetectedGraphicsMod[];
}

export interface ModuleState {
  performance: boolean;
  performanceAuto: boolean;
  performanceJvm: boolean;
  performancePriority: boolean;
  performanceEcoqos: boolean;
  performanceAffinity: boolean;
  performanceGc: GcPreset;
  performanceGcScan: boolean;
  autoBackup: boolean;
  branding: boolean;
  crashDiagnosis: boolean;
}

export const defaultModules: ModuleState = {
  performance: true,
  performanceAuto: true,
  performanceJvm: false,
  performancePriority: false,
  performanceEcoqos: false,
  performanceAffinity: false,
  performanceGc: "auto",
  performanceGcScan: true,
  autoBackup: false,
  branding: true,
  crashDiagnosis: true,
};

/** Réglages Performance réellement appliqués au lancement (résolus côté Rust). */
export interface PerformanceResolution {
  enabled: boolean;
  auto: boolean;
  javaMajor: number;
  logicalCores: number;
  hybrid: boolean;
  jvm: boolean;
  priority: boolean;
  ecoqos: boolean;
  affinity: boolean;
  affinityCores?: number | null;
  gc: GcPreset;
  gcKey: GcPreset;
  gcScan: boolean;
  shenandoah: boolean;
  reasons: string[];
}

export interface GcScanSummary {
  preset: GcPreset;
  samples: number;
  pauseAvgMs: number;
  pauseMaxMs: number;
  gcTimePercent: number;
  elapsedSeconds: number;
  confidence: "faible" | "moyenne" | "élevée";
  finishedAt: string;
}

export interface GcScanReport {
  instanceId: string;
  preset: GcPreset;
  samples: number;
  pauseAvgMs: number;
  pauseMaxMs: number;
  gcTimePercent: number;
  heapUsedMb: number;
  heapMaxMb: number;
  allocationMbPerMin?: number | null;
  elapsedSeconds: number;
  confidence: "faible" | "moyenne" | "élevée";
  recommendation: GcPreset;
  reasons: string[];
  running: boolean;
  updatedAt: string;
  startedAt?: string;
  history?: GcScanSummary[];
  bestPreset?: GcPreset | null;
}

export interface CrashCause {
  id: string;
  title: string;
  detail: string;
  action: string;
}

export interface CrashReport {
  instanceId: string;
  summary: string;
  severity: "warning" | "error" | "fatal";
  causes: CrashCause[];
  mods: string[];
  crashFile?: string;
  logExcerpt: string;
  generatedAt: string;
}

export interface VerifyIssue {
  file: string;
  reason: string;
}

export interface VerifyReport {
  checked: number;
  missing: number;
  invalid: number;
  repaired: number;
  remaining: VerifyIssue[];
  corruptMods: string[];
}

export interface HardwareInfo {
  cpu: string;
  gpu: string;
  os: string;
  memoryMb: number;
  logicalCores: number;
  recommendedMemoryMb: number;
}

export interface ContentUpdate {
  folder: string;
  fileName: string;
  projectId: string;
  projectTitle: string;
  provider: ContentProvider;
  currentVersion: string;
  latestVersion: string;
  latestNumber: string;
  iconUrl?: string;
}

export interface ContentUpdateRequest {
  fileName: string;
  projectId: string;
  provider: ContentProvider;
  versionId: string;
}

export interface UpdateFailure {
  projectId: string;
  fileName: string;
  message: string;
}

export interface UpdateReport {
  updated: string[];
  failed: UpdateFailure[];
}

export interface SkippedContent {
  fileName: string;
  reason: string;
  message?: string;
}

export interface ContentUpdateReport {
  updates: ContentUpdate[];
  skipped: SkippedContent[];
}

export interface MinecraftVersion {
  id: string;
  kind: string;
  releaseTime: string;
}

export interface LoaderVersion {
  version: string;
  stable: boolean;
}

export interface Instance {
  id: string;
  name: string;
  versionId: string;
  loader: Loader;
  loaderVersion?: string;
  color: string;
  memoryMin: number;
  memoryMax: number;
  resolutionWidth: number;
  resolutionHeight: number;
  fullscreen: boolean;
  closeOnLaunch: boolean;
  javaPath?: string;
  javaMajor?: number;
  jvmArguments: string;
  serverAddress?: string;
  iconUrl?: string;
  iconFile?: string;
  modules?: ModuleState;
  graphicsMode?: GraphicsMode;
  createdAt: string;
  lastPlayedAt?: string;
  totalPlaySeconds: number;
  perfProfile?: string | null;
  perfOptional?: string[];
  perfExperimental?: boolean;
}

export interface InstanceInput {
  name: string;
  versionId: string;
  loader: Loader;
  loaderVersion?: string;
  color: string;
  memoryMin: number;
  memoryMax: number;
  resolutionWidth: number;
  resolutionHeight: number;
  fullscreen: boolean;
  closeOnLaunch: boolean;
  javaPath?: string;
  javaMajor?: number;
  jvmArguments: string;
  serverAddress?: string;
  modules?: ModuleState;
  graphicsMode?: GraphicsMode;
}

export interface Cape {
  id: string;
  state: "ACTIVE" | "INACTIVE";
  url: string;
  alias: string;
}

export interface Account {
  id: string;
  name: string;
  skinUrl?: string;
  skinVariant?: string;
  capes: Cape[];
  expiresAt: string;
}

export interface AppSettings {
  language: "fr" | "en";
  theme: Theme;
  accent: string;
  reducedMotion: boolean;
  downloadConcurrency: number;
  discordEnabled: boolean;
  discordShowServer: boolean;
  discordHoldSession: boolean;
  discordIdlePresence: boolean;
  discordDetectGame: boolean;
  autoUpdate: boolean;
  showHorizonOfficialServer: boolean;
}

export interface DiscordStatus {
  available: boolean;
  enabled: boolean;
  connected: boolean;
  playing: boolean;
  gameDetected: boolean;
  pidMode: "game" | "launcher";
  lastError?: string | null;
}

export interface DiscordCompetitor {
  name: string;
  process: string;
}

export interface StorageInfo {
  dataDirectory: string;
  installDirectory: string;
  installDataDirectory: string;
  defaultDirectory: string;
  configured: boolean;
  hasExistingData: boolean;
  instanceCount: number;
}

export interface CurseforgeKeyStatus {
  configured: boolean;
  source?: "vault" | "environment" | "builtin";
}

export interface ContentEntry {
  fileName: string;
  kind: ContentKind;
  enabled: boolean;
  size: number;
  modifiedAt: string;
  projectId?: string;
  projectTitle?: string;
  versionId?: string;
  iconUrl?: string;
  provider?: ContentProvider;
  legacy?: boolean;
}

export interface ImportFailure {
  fileName: string;
  message: string;
}

export interface ImportSummary {
  imported: ContentEntry[];
  skipped: string[];
  failed: ImportFailure[];
}

export interface ImportReport {
  instance: Instance;
  format: string;
  importedFiles: number;
  warnings: string[];
}

export interface ExportOptions {
  includeWorlds: boolean;
  includeScreenshots: boolean;
}

export interface ExportReport {
  path: string;
  files: number;
  bytes: number;
}

export interface ProjectHit {
  projectId: string;
  slug: string;
  title: string;
  description: string;
  author: string;
  iconUrl?: string;
  downloads: number;
  follows: number;
  projectType: string;
  versions: string[];
  provider?: ContentProvider;
  /** L’auteur interdit le téléchargement via l’API CurseForge. */
  distributionBlocked?: boolean;
}

export interface BlockedSubstitute {
  provider: string;
  projectId: string;
  versionId: string;
  fileName: string;
}

export interface BlockedMod {
  projectId: string;
  name: string;
  url?: string;
  /** Fichier identique récupérable chez un autre fournisseur (Modrinth). */
  substitute?: BlockedSubstitute;
}

export interface CurseforgePackPreflight {
  installable: boolean;
  packBlocked: boolean;
  fileCount: number;
  blocked: BlockedMod[];
  reason?: string;
}

export interface ModpackInstallReport {
  instance: Instance;
  skipped: BlockedMod[];
  /** Mods bloqués récupérés automatiquement depuis Modrinth. */
  substituted?: BlockedMod[];
}

export interface SearchFilters {
  categories: string[];
  environment?: string;
  openSource?: boolean;
  minDownloads?: number;
  maxDownloads?: number;
}

export interface ProjectCategory {
  id: string;
  name: string;
  iconUrl?: string;
}

export interface PackContents {
  provider: ContentProvider;
  projectId: string;
  versionId: string;
  projectIds: string[];
  fileNames: string[];
  unavailable?: string;
  /** `restricted`, `quota`, `too_large` ou `error`. */
  unavailableKind?: string;
  blockedMods?: BlockedMod[];
  /** `true` si `blockedMods` a réellement été calculé (pré-vol d'installation). */
  blockedComplete?: boolean;
  resolvedAt: string;
}

export interface ModrinthVersion {
  id: string;
  name: string;
  versionNumber: string;
  versionType: "release" | "beta" | "alpha";
  datePublished: string;
  gameVersions: string[];
  loaders: string[];
  fileName?: string;
}

export interface CrossProviderMatch {
  projectId: string;
  fileName: string;
  installedProvider?: ContentProvider;
}

export interface ServerEntry {
  id: string;
  name: string;
  address: string;
  port: number;
  instanceId?: string;
}

export interface ServerStatus extends ServerEntry {
  online: boolean;
  latency?: number;
  onlinePlayers?: number;
  maxPlayers?: number;
  motd?: string;
  version?: string;
  icon?: string;
  error?: string;
}

export interface BackupEntry {
  id: string;
  instanceId: string;
  name: string;
  createdAt: string;
  size: number;
  path: string;
}

export interface LaunchResult {
  pid: number;
  startedAt: string;
}

export interface GameLog {
  instanceId: string;
  line: string;
  stream: "stdout" | "stderr";
}

export interface GameHang {
  instanceId: string;
  pid: number;
  dump: string;
}

export interface ProgressEvent {
  operation: string;
  label: string;
  current: number;
  total: number;
}

export interface DeviceCodeEvent {
  userCode: string;
  verificationUri: string;
  expiresIn: number;
  message: string;
}

export interface PerfBundleEntry {
  slug: string;
  name: string;
  version: string;
  note: string;
  group: "required" | "optional" | "experimental" | "local";
  installed: boolean;
  provider: string;
  repo: string;
  conflicts: string[];
}

export interface PerfBundleProfile {
  key: string;
  label: string;
  description: string;
  compose: boolean;
  nativeVulkan: boolean;
  disabled: boolean;
  disabledReason: string;
  warning: string;
  entries: PerfBundleEntry[];
}

export interface PerfBundleManual {
  slug: string;
  name: string;
  source: string;
  note: string;
}

export interface PerfBundleExcluded {
  id: string;
  name: string;
  version: string;
  reason: "gl_only" | "needs_patch";
}

export interface PerfBundleCatalog {
  minecraft: string;
  profiles: PerfBundleProfile[];
  localDir: string;
  curseforgeReady: boolean;
}

export interface PerfBundleInfo {
  supported: boolean;
  minecraft: string;
  profiles: PerfBundleProfile[];
  local: PerfBundleEntry[];
  manual: PerfBundleManual[];
  localDir: string;
  excluded: PerfBundleExcluded[];
  curseforgeReady: boolean;
  selectedProfile: string | null;
  selectedOptional: string[];
  selectedExperimental: boolean;
  loaderVersion: string | null;
  minLoader: string | null;
  loaderOk: boolean;
  requiredJava: number;
  javaOk: boolean;
}

export interface PerfBundleRequirements {
  loaderBefore: string | null;
  loaderAfter: string | null;
  loaderRequired: string | null;
  javaBefore: number | null;
  javaAfter: number | null;
  javaRequired: number | null;
  repaired: string[];
  deduplicated: string[];
  warnings: string[];
}

export interface PerfBundleReport {
  installed: string[];
  skipped: string[];
  failed: string[];
  localCopied: string[];
  localMissing: string[];
  conflicts: string[];
  warnings: string[];
  requirements: PerfBundleRequirements | null;
}

export interface PerfBundleConvertReport extends PerfBundleReport {
  instance: Instance;
  excluded: PerfBundleExcluded[];
  disabledFiles: string[];
  backup: string | null;
}

export interface ModScanResult {
  fileName: string;
  modId: string;
  version: string;
  verdict: "compatible" | "warning" | "incompatible" | "blocked" | "exception";
  reason: string;
  evidence: string[];
}
