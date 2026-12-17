import { invoke } from "@tauri-apps/api/core";
import { translateError } from "@/i18n/translate";
import type { Account, AppSettings, BackupEntry, ContentEntry, ContentProvider, CrashReport, CrossProviderMatch, CurseforgeKeyStatus, CurseforgePackPreflight, ExportOptions, ExportReport, GcScanReport, ImportReport, ImportSummary, Instance, InstanceInput, LaunchResult, Loader, LoaderVersion, LoginMode, MinecraftVersion, ModpackInstallReport, ModrinthVersion, PackContents, ProjectCategory, ProjectHit, SearchFilters, SearchIndex, ServerEntry, ServerStatus, StorageInfo, VerifyReport, HardwareInfo, ContentUpdateReport, ContentUpdateRequest, UpdateReport } from "@/types";

export const api = {
  settings: () => invoke<AppSettings>("get_settings"),
  saveSettings: (settings: AppSettings) => invoke<AppSettings>("update_settings", { settings }),
  discordAvailable: () => invoke<boolean>("discord_available"),
  hardwareInfo: () => invoke<HardwareInfo>("hardware_info"),
  storageInfo: () => invoke<StorageInfo>("storage_info"),
  changeStorageDirectory: (path: string, migrate: boolean) => invoke<StorageInfo>("change_storage_directory", { path, migrate }),
  openStorageFolder: () => invoke<void>("open_storage_folder"),
  restartApp: () => invoke<void>("restart_app"),
  accounts: () => invoke<Account[]>("list_accounts"),
  login: (mode: LoginMode = "device") => invoke<Account>("begin_microsoft_login", { mode }),
  cancelLogin: () => invoke<void>("cancel_microsoft_login"),
  openPrivate: (url: string) => invoke<boolean>("open_url_private", { url }),
  removeAccount: (accountId: string) => invoke<Account[]>("remove_account", { accountId }),
  refreshAccount: (accountId: string) => invoke<Account>("refresh_account", { accountId }),
  setCape: (accountId: string, capeId: string | null) => invoke<Account>("set_active_cape", { accountId, capeId }),
  versions: () => invoke<MinecraftVersion[]>("list_versions"),
  loaderVersions: (loader: Loader, versionId: string) => invoke<LoaderVersion[]>("list_loader_versions", { loader, versionId }),
  instances: () => invoke<Instance[]>("list_instances"),
  createInstance: (input: InstanceInput) => invoke<Instance>("create_instance", { input }),
  updateInstance: (id: string, input: InstanceInput) => invoke<Instance>("update_instance", { id, input }),
  duplicateInstance: (id: string) => invoke<Instance>("duplicate_instance", { id }),
  deleteInstance: (id: string, deleteFiles: boolean) => invoke<Instance[]>("delete_instance", { id, deleteFiles }),
  openFolder: (id: string) => invoke<void>("open_instance_folder", { id }),
  setInstanceIcon: (id: string, sourcePath: string | null) => invoke<Instance>("set_instance_icon", { id, sourcePath }),
  instanceIconPath: (id: string) => invoke<string | null>("instance_icon_path", { id }),
  launch: (id: string, accountId: string, serverOverride?: string) => invoke<LaunchResult>("launch_instance", { id, accountId, serverOverride }),
  stop: (id: string) => invoke<void>("stop_game", { id }),
  forceKill: (id: string) => invoke<void>("force_kill_game", { id }),
  captureHangDump: (id: string) => invoke<string>("capture_hang_dump", { id }),
  running: () => invoke<string[]>("running_games"),
  log: (id: string) => invoke<string>("read_instance_log", { id }),
  readGcScan: (instanceId: string) => invoke<GcScanReport | null>("read_gc_scan", { instanceId }),
  search: (query: string, projectType: string, versionId?: string, loader?: Loader, offset = 0, index: SearchIndex = "relevance", filters?: SearchFilters) => invoke<ProjectHit[]>("search_modrinth", { query, projectType, versionId, loader, offset, index, filters }),
  searchCurseforge: (query: string, projectType: string, versionId?: string, loader?: Loader, offset = 0, index: SearchIndex = "relevance", filters?: SearchFilters) => invoke<ProjectHit[]>("search_curseforge", { query, projectType, versionId, loader, offset, index, filters }),
  searchCurseforgeBySlug: (slug: string, projectType: string) => invoke<ProjectHit[]>("search_curseforge_by_slug", { slug, projectType }),
  curseforgeKeyStatus: () => invoke<CurseforgeKeyStatus>("curseforge_key_status"),
  setCurseforgeKey: (key: string) => invoke<CurseforgeKeyStatus>("set_curseforge_api_key", { key }),
  clearCurseforgeKey: () => invoke<CurseforgeKeyStatus>("clear_curseforge_api_key"),
  testCurseforgeKey: () => invoke<void>("test_curseforge_api_key"),
  searchHorizon: (query: string, projectType: string, versionId?: string, loader?: Loader, offset = 0, index: SearchIndex = "relevance", filters?: SearchFilters) => invoke<ProjectHit[]>("search_horizon", { query, projectType, versionId, loader, offset, index, filters }),
  categories: (provider: ContentProvider, projectType: string) => invoke<ProjectCategory[]>("list_categories", { provider, projectType }),
  providerProjects: (provider: ContentProvider, ids: string[]) => invoke<ProjectHit[]>("provider_projects", { provider, ids }),
  modpackContents: (provider: ContentProvider, projectIds: string[]) => invoke<PackContents[]>("modpack_contents", { provider, projectIds }),
  listPackContents: (provider: ContentProvider) => invoke<PackContents[]>("list_pack_contents", { provider }),
  diagnoseCrash: (instanceId: string) => invoke<CrashReport>("diagnose_crash", { instanceId }),
  verifyInstance: (id: string) => invoke<VerifyReport>("verify_instance", { id }),
  repairInstance: (id: string) => invoke<VerifyReport>("repair_instance", { id }),
  uploadSkin: (accountId: string, path: string, variant: "classic" | "slim") => invoke<Account>("upload_skin", { accountId, path, variant }),
  resetSkin: (accountId: string) => invoke<Account>("reset_skin", { accountId }),
  checkContentUpdates: (instanceId: string, kind?: string) => invoke<ContentUpdateReport>("check_content_updates", { instanceId, kind: kind ?? null }),
  applyContentUpdates: (instanceId: string, updates: ContentUpdateRequest[]) => invoke<UpdateReport>("apply_content_updates", { instanceId, updates }),
  projectVersions: (projectId: string, instanceId: string) => invoke<ModrinthVersion[]>("list_modrinth_versions", { projectId, instanceId }),
  curseforgeVersions: (projectId: string, instanceId: string) => invoke<ModrinthVersion[]>("list_curseforge_versions", { projectId, instanceId }),
  installProject: (projectId: string, instanceId: string, versionId: string) => invoke<ContentEntry>("install_modrinth_project", { projectId, instanceId, versionId }),
  installCurseforgeProject: (projectId: string, instanceId: string, versionId: string) => invoke<ContentEntry>("install_curseforge_project", { projectId, instanceId, versionId }),
  horizonVersions: (projectId: string, instanceId: string) => invoke<ModrinthVersion[]>("list_horizon_versions", { projectId, instanceId }),
  installHorizonProject: (projectId: string, instanceId: string, versionId: string) => invoke<ContentEntry>("install_horizon_project", { projectId, instanceId, versionId }),
  installHorizonModpack: (projectId: string) => invoke<Instance>("install_horizon_modpack", { projectId }),
  installModpack: (projectId: string) => invoke<Instance>("install_modrinth_modpack", { projectId }),
  installCurseforgeModpack: (projectId: string, skipBlocked = false) => invoke<ModpackInstallReport>("install_curseforge_modpack", { projectId, skipBlocked }),
  inspectCurseforgeModpack: (projectId: string) => invoke<CurseforgePackPreflight>("inspect_curseforge_modpack", { projectId }),
  importModpack: (path: string, name?: string) => invoke<Instance>("import_modrinth_pack", { path, name }),
  importInstance: (path: string, name?: string) => invoke<ImportReport>("import_instance", { path, name }),
  importInstanceFolder: (path: string, name?: string) => invoke<ImportReport>("import_instance_folder", { path, name }),
  exportInstance: (id: string, destination: string, options: ExportOptions) => invoke<ExportReport>("export_instance", { id, destination, options }),
  content: (instanceId: string, kind: string) => invoke<ContentEntry[]>("list_content", { instanceId, kind }),
  crossProviderMatches: (instanceId: string, kind: string, provider: ContentProvider) => invoke<CrossProviderMatch[]>("cross_provider_matches", { instanceId, kind, provider }),
  toggleContent: (instanceId: string, kind: string, fileName: string) => invoke<ContentEntry>("toggle_content", { instanceId, kind, fileName }),
  deleteContent: (instanceId: string, kind: string, fileName: string) => invoke<void>("delete_content", { instanceId, kind, fileName }),
  importContent: (instanceId: string, kind: string, sourcePath: string) => invoke<ContentEntry>("import_content", { instanceId, kind, sourcePath }),
  importContents: (instanceId: string, kind: string, sourcePaths: string[]) => invoke<ImportSummary>("import_contents", { instanceId, kind, sourcePaths }),
  contentPath: (instanceId: string, kind: string, fileName: string) => invoke<string>("content_file_path", { instanceId, kind, fileName }),
  servers: () => invoke<ServerEntry[]>("list_servers"),
  saveServer: (server: ServerEntry) => invoke<ServerEntry>("upsert_server", { server }),
  deleteServer: (id: string) => invoke<ServerEntry[]>("delete_server", { id }),
  queryServer: (server: ServerEntry) => invoke<ServerStatus>("query_server", { server }),
  backups: (instanceId: string) => invoke<BackupEntry[]>("list_backups", { instanceId }),
  createBackup: (instanceId: string, name?: string) => invoke<BackupEntry>("create_backup", { instanceId, name }),
  restoreBackup: (backupId: string) => invoke<void>("restore_backup", { backupId }),
  deleteBackup: (backupId: string) => invoke<void>("delete_backup", { backupId }),
};

export function errorMessage(error: unknown): string {
  if (typeof error === "string") return error;
  if (error && typeof error === "object" && "message" in error) {
    const payload = error as { code?: unknown; message: unknown };
    if (typeof payload.message === "string") {
      if (typeof payload.code === "string" && payload.code) return translateError(payload.code, payload.message);
      return payload.message;
    }
  }
  if (error instanceof Error) return error.message;
  return translateError("unexpected", "Une erreur inattendue est survenue");
}
