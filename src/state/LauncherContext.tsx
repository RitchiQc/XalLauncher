import { createContext, useCallback, useContext, useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { listen } from "@tauri-apps/api/event";
import { t } from "@/i18n/translate";
import { api, errorMessage } from "@/lib/api";
import { confirmAction } from "@/lib/dialog";
import { graphicsWarningMessage } from "@/lib/graphics";
import { inputFrom } from "@/lib/instanceInput";
import { gcPresetInfo, javaUpgradeWarning } from "@/lib/java";
import { findUpdate, skipUpdateVersion, skippedUpdateVersion, updateInfo, type UpdateInfo } from "@/lib/updates";
import { defaultModules } from "@/types";
import type { Account, AppSettings, CrashReport, DeviceCodeEvent, GameHang, GameLog, GcPreset, GcResolution, GcScanReport, Instance, ModuleState, PerformanceResolution, ProgressEvent, ServerEntry } from "@/types";

const defaultSettings: AppSettings = {
  language: "fr", theme: "dark", accent: "#8b5cf6", reducedMotion: false,
  downloadConcurrency: 8, discordEnabled: true, discordShowServer: false, discordHoldSession: true, discordIdlePresence: false, discordDetectGame: true, autoUpdate: true, showHorizonOfficialServer: false,
};

// Le client a dépassé le chargement des ressources : une sortie code 0 est alors normale.
const STARTUP_MARKERS = [/Sound engine started/i, /Stopping!/, /Horizon:/];

type Toast = { id: number; message: string; kind: "success" | "error" | "info" };
type LauncherContextValue = {
  ready: boolean;
  settings: AppSettings;
  accounts: Account[];
  instances: Instance[];
  servers: ServerEntry[];
  activeAccount?: Account;
  activeInstance?: Instance;
  activeAccountId: string;
  activeInstanceId: string;
  running: Set<string>;
  progress?: ProgressEvent;
  deviceCode?: DeviceCodeEvent;
  logs: GameLog[];
  toasts: Toast[];
  crashReports: Record<string, CrashReport>;
  gcScans: Record<string, GcScanReport>;
  gcResolutions: Record<string, GcResolution>;
  performanceResolutions: Record<string, PerformanceResolution>;
  availableUpdate?: UpdateInfo;
  updatePrompt: boolean;
  updatePhase: "idle" | "downloading" | "installing";
  updateProgress?: number;
  updateStatus: string;
  checkUpdates: (manual?: boolean) => Promise<UpdateInfo | undefined>;
  installUpdate: () => Promise<void>;
  openUpdatePrompt: () => void;
  dismissUpdatePrompt: () => void;
  skipAvailableUpdate: () => void;
  diagnoseCrash: (instanceId: string) => Promise<void>;
  applyGcPreset: (instanceId: string, preset: GcPreset, options?: { javaMajor?: number }) => Promise<void>;
  setActiveAccountId: (id: string) => void;
  setActiveInstanceId: (id: string) => void;
  setSettings: (settings: AppSettings) => void;
  refreshAccounts: () => Promise<void>;
  refreshInstances: () => Promise<void>;
  refreshServers: () => Promise<void>;
  startGame: (instanceId: string, serverAddress?: string) => Promise<boolean>;
  stopGame: (instanceId: string) => Promise<void>;
  perform: <T>(action: () => Promise<T>, success?: string) => Promise<T | undefined>;
  notify: (message: string, kind?: Toast["kind"]) => void;
  dismissToast: (id: number) => void;
  clearDeviceCode: () => void;
};

const LauncherContext = createContext<LauncherContextValue | null>(null);

export function LauncherProvider({ children }: { children: ReactNode }) {
  const [ready, setReady] = useState(false);
  const [settings, setSettings] = useState(defaultSettings);
  const [accounts, setAccounts] = useState<Account[]>([]);
  const [instances, setInstances] = useState<Instance[]>([]);
  const [servers, setServers] = useState<ServerEntry[]>([]);
  const [activeAccountId, setActiveAccount] = useState(() => localStorage.getItem("xal-account") ?? "");
  const [activeInstanceId, setActiveInstance] = useState(() => localStorage.getItem("xal-instance") ?? "");
  const [running, setRunning] = useState(new Set<string>());
  const [progress, setProgress] = useState<ProgressEvent>();
  const [deviceCode, setDeviceCode] = useState<DeviceCodeEvent>();
  const [logs, setLogs] = useState<GameLog[]>([]);
  const [toasts, setToasts] = useState<Toast[]>([]);
  const [crashReports, setCrashReports] = useState<Record<string, CrashReport>>({});
  const [gcScans, setGcScans] = useState<Record<string, GcScanReport>>({});
  const [gcResolutions, setGcResolutions] = useState<Record<string, GcResolution>>({});
  const [performanceResolutions, setPerformanceResolutions] = useState<Record<string, PerformanceResolution>>({});
  const [availableUpdate, setAvailableUpdate] = useState<UpdateInfo>();
  const [updatePrompt, setUpdatePrompt] = useState(false);
  const [updatePhase, setUpdatePhase] = useState<"idle" | "downloading" | "installing">("idle");
  const [updateProgress, setUpdateProgress] = useState<number>();
  const [updateStatus, setUpdateStatus] = useState("");
  const updateChecked = useRef(false);
  const updateRef = useRef<Awaited<ReturnType<typeof findUpdate>> | null>(null);
  const instancesRef = useRef<Instance[]>([]);
  const stoppingRef = useRef(new Set<string>());
  const reachedGameRef = useRef(new Map<string, boolean>());

  const dismissToast = useCallback((id: number) => setToasts((items) => items.filter((item) => item.id !== id)), []);
  const notify = useCallback((message: string, kind: Toast["kind"] = "info") => {
    const id = Date.now() + Math.random();
    setToasts((items) => [...items.slice(-3), { id, message, kind }]);
    window.setTimeout(() => dismissToast(id), kind === "error" ? 9000 : 4500);
  }, [dismissToast]);

  const checkUpdates = useCallback(async (manual = false): Promise<UpdateInfo | undefined> => {
    if (manual) setUpdateStatus(t("update.status.searching"));
    let update: Awaited<ReturnType<typeof findUpdate>> = null;
    try {
      update = await findUpdate();
    } catch (error) {
      const message = errorMessage(error);
      setUpdateStatus(t("update.status.failed", { message }));
      if (manual) notify(message, "error");
      return undefined;
    }
    if (!update) {
      setAvailableUpdate(undefined);
      setUpdateStatus(t("update.status.latest"));
      return undefined;
    }
    const info = updateInfo(update);
    if (!manual && info.version === skippedUpdateVersion()) {
      setUpdateStatus(t("update.status.skipped", { version: info.version }));
      void update.close().catch(() => undefined);
      return undefined;
    }
    const previous = updateRef.current;
    if (previous && previous.version !== info.version) void previous.close().catch(() => undefined);
    updateRef.current = update;
    setAvailableUpdate(info);
    setUpdatePhase("idle");
    setUpdateProgress(undefined);
    setUpdatePrompt(true);
    setUpdateStatus(t("update.status.available", { version: info.version }));
    return info;
  }, [notify]);

  const installUpdate = useCallback(async () => {
    const update = updateRef.current;
    if (!update) return;
    setUpdatePhase("downloading");
    setUpdateProgress(0);
    let downloaded = 0;
    let total = 0;
    try {
      await update.downloadAndInstall((event) => {
        if (event.event === "Started") {
          total = event.data.contentLength ?? 0;
          setUpdateProgress(0);
          return;
        }
        if (event.event === "Progress") {
          downloaded += event.data.chunkLength;
          if (total > 0) setUpdateProgress(Math.min(100, downloaded / total * 100));
          return;
        }
        setUpdatePhase("installing");
        setUpdateProgress(100);
      });
      notify(t("update.toast.installed"), "success");
    } catch (error) {
      notify(errorMessage(error), "error");
    }
    setUpdatePhase("idle");
  }, [notify]);

  const openUpdatePrompt = useCallback(() => { if (updateRef.current) setUpdatePrompt(true); }, []);
  const dismissUpdatePrompt = useCallback(() => { setUpdatePrompt(false); setUpdatePhase("idle"); setUpdateProgress(undefined); }, []);
  const skipAvailableUpdate = useCallback(() => {
    const info = availableUpdate;
    if (info) skipUpdateVersion(info.version);
    setUpdatePrompt(false);
    setAvailableUpdate(undefined);
    setUpdatePhase("idle");
    setUpdateProgress(undefined);
    const update = updateRef.current;
    updateRef.current = null;
    void update?.close().catch(() => undefined);
    if (info) notify(t("update.toast.skipped", { version: info.version }), "info");
  }, [availableUpdate, notify]);

  const refreshAccounts = useCallback(async () => setAccounts(await api.accounts()), []);
  const refreshInstances = useCallback(async () => setInstances(await api.instances()), []);
  const refreshServers = useCallback(async () => setServers(await api.servers()), []);
  const diagnoseCrash = useCallback(async (instanceId: string) => {
    try {
      const report = await api.diagnoseCrash(instanceId);
      setCrashReports((items) => ({ ...items, [instanceId]: report }));
    } catch (error) {
      notify(errorMessage(error), "error");
    }
  }, [notify]);

  useEffect(() => {
    Promise.all([api.settings(), api.accounts(), api.instances(), api.servers(), api.running()])
      .then(([loadedSettings, loadedAccounts, loadedInstances, loadedServers, runningIds]) => {
        setSettings(loadedSettings); setAccounts(loadedAccounts); setInstances(loadedInstances);
        setServers(loadedServers); setRunning(new Set(runningIds));
        if (loadedAccounts[0]) setActiveAccount((current) => loadedAccounts.some((account) => account.id === current) ? current : loadedAccounts[0].id);
        if (loadedInstances[0]) setActiveInstance((current) => loadedInstances.some((instance) => instance.id === current) ? current : loadedInstances[0].id);
      })
      .catch((error) => notify(errorMessage(error), "error"))
      .finally(() => setReady(true));
  }, [notify]);

  useEffect(() => {
    const listeners = [
      listen<ProgressEvent>("download-progress", (event) => {
        setProgress(event.payload);
        if (event.payload.total > 0 && event.payload.current >= event.payload.total) {
          window.setTimeout(() => setProgress(undefined), 1400);
        }
      }),
      listen<DeviceCodeEvent>("auth-device-code", (event) => setDeviceCode(event.payload)),
      listen<GameLog>("game-log", (event) => {
        setLogs((items) => [...items.slice(-1499), event.payload]);
        if (STARTUP_MARKERS.some((pattern) => pattern.test(event.payload.line))) {
          reachedGameRef.current.set(event.payload.instanceId, true);
        }
      }),
      listen<GcScanReport>("gc-scan", (event) => setGcScans((items) => ({ ...items, [event.payload.instanceId]: event.payload }))),
      listen<GameHang>("game-hang", (event) => {
        const dump = event.payload.dump || "—";
        notify(t("hang.toast", { dump }), "error");
      }),
      listen<{ instanceId: string; code?: number | null }>("game-exit", (event) => {
        const { instanceId, code } = event.payload;
        setRunning((items) => { const next = new Set(items); next.delete(instanceId); return next; });
        void refreshInstances();
        const stoppedByUser = stoppingRef.current.delete(instanceId);
        const reachedGame = reachedGameRef.current.get(instanceId) === true;
        reachedGameRef.current.delete(instanceId);
        const target = instancesRef.current.find((instance) => instance.id === instanceId);
        const crashed = typeof code === "number" && code !== 0;
        // Code 0 sans écran-titre atteint : le thread de rendu a été coupé pendant le
        // démarrage (mod, mixin, moteur graphique) — même traitement qu’un crash.
        const abortedStartup = typeof code === "number" && !crashed && !reachedGame;
        if (!stoppedByUser && target?.modules?.crashDiagnosis !== false && (crashed || abortedStartup)) {
          void diagnoseCrash(instanceId).then(() => {
            notify(t(crashed ? "crash.toast" : "startup.toast"), "error");
          });
        }
      }),
    ];
    return () => { listeners.forEach((listener) => void listener.then((unlisten) => unlisten())); };
  }, [refreshInstances, diagnoseCrash, notify]);

  useEffect(() => {
    document.documentElement.dataset.theme = settings.theme;
    document.documentElement.style.setProperty("--accent", settings.accent);
    document.documentElement.classList.toggle("reduce-motion", settings.reducedMotion);
  }, [settings]);

  useEffect(() => {
    document.documentElement.classList.toggle("game-running", running.size > 0);
  }, [running]);

  useEffect(() => { instancesRef.current = instances; }, [instances]);

  useEffect(() => {
    if (!instances.length) return;
    let active = true;
    Promise.all(instances.map((instance) => api.readGcScan(instance.id).catch(() => null)))
      .then((reports) => {
        if (!active) return;
        setGcScans((items) => {
          const merged: Record<string, GcScanReport> = { ...items };
          for (const report of reports) if (report && !merged[report.instanceId]) merged[report.instanceId] = report;
          return merged;
        });
      });
    return () => { active = false; };
  }, [instances.length]);

  useEffect(() => {
    if (!instances.length) {
      setGcResolutions({});
      return;
    }
    let active = true;
    Promise.all(
      instances.map((instance) =>
        api.gcResolution(instance.id)
          .catch(() => null)
          .then((resolution) => ({ id: instance.id, resolution })),
      ),
    ).then((entries) => {
      if (!active) return;
      const merged: Record<string, GcResolution> = {};
      for (const entry of entries) if (entry.resolution) merged[entry.id] = entry.resolution;
      setGcResolutions(merged);
    });
    return () => { active = false; };
  }, [instances]);

  useEffect(() => {
    if (!instances.length) {
      setPerformanceResolutions({});
      return;
    }
    let active = true;
    Promise.all(
      instances.map((instance) =>
        api.performanceResolution(instance.id)
          .catch(() => null)
          .then((resolution) => ({ id: instance.id, resolution })),
      ),
    ).then((entries) => {
      if (!active) return;
      const merged: Record<string, PerformanceResolution> = {};
      for (const entry of entries) if (entry.resolution) merged[entry.id] = entry.resolution;
      setPerformanceResolutions(merged);
    });
    return () => { active = false; };
  }, [instances]);

  useEffect(() => {
    if (!ready || !settings.autoUpdate || updateChecked.current) return;
    updateChecked.current = true;
    void checkUpdates();
    const timer = window.setInterval(() => { void checkUpdates(); }, 4 * 60 * 60 * 1000);
    return () => window.clearInterval(timer);
  }, [ready, settings.autoUpdate, checkUpdates]);

  const setActiveAccountId = useCallback((id: string) => { localStorage.setItem("xal-account", id); setActiveAccount(id); }, []);
  const setActiveInstanceId = useCallback((id: string) => { localStorage.setItem("xal-instance", id); setActiveInstance(id); }, []);
  const perform = useCallback(async <T,>(action: () => Promise<T>, success?: string): Promise<T | undefined> => {
    try {
      const result = await action();
      if (success) notify(success, "success");
      return result;
    } catch (error) { notify(errorMessage(error), "error"); return undefined; }
  }, [notify]);

  const applyGcPreset = useCallback(async (instanceId: string, preset: GcPreset, options?: { javaMajor?: number }) => {
    const instance = instancesRef.current.find((item) => item.id === instanceId);
    if (!instance) return;
    const javaMajor = options?.javaMajor ?? instance.javaMajor;
    if (options?.javaMajor) {
      const warning = javaUpgradeWarning(instance.versionId, options.javaMajor);
      if (warning) {
        const key = warning === "java25" ? "gc.confirm.java25" : "gc.confirm.oldMinecraft";
        const confirmed = await confirmAction(t(key, { java: options.javaMajor }), t("gc.confirm.title"), "warning");
        if (!confirmed) return;
      }
    }
    const modules: ModuleState = { ...(instance.modules ?? defaultModules), performance: true, performanceJvm: true, performanceGc: preset };
    const updated = await perform(
      () => api.updateInstance(instanceId, inputFrom(instance, modules, { javaMajor })),
      t("gc.toast.applied", { preset: gcPresetInfo(preset).label }),
    );
    if (updated) setInstances((items) => items.map((item) => item.id === instanceId ? updated : item));
  }, [perform]);

  const startGame = useCallback(async (instanceId: string, serverAddress?: string): Promise<boolean> => {
    if (!activeAccountId) { notify(t("launch.noAccount"), "error"); return false; }
    try {
      const decision = await api.graphicsDecision(instanceId).catch(() => undefined);
      const instance = instances.find((item) => item.id === instanceId);
      if (decision && decision.warnings.length && instance) {
        const confirmed = await confirmAction(graphicsWarningMessage(decision, instance.versionId), t("graphics.warning.title"), "warning");
        if (!confirmed) return false;
      }
      await api.launch(instanceId, activeAccountId, serverAddress);
      setRunning((items) => new Set(items).add(instanceId));
      reachedGameRef.current.delete(instanceId);
      return true;
    } catch (error) { notify(errorMessage(error), "error"); return false; }
  }, [activeAccountId, instances, notify]);
  const stopGame = useCallback(async (instanceId: string) => {
    stoppingRef.current.add(instanceId);
    try { await api.stop(instanceId); }
    catch (error) {
      // Un jeu figé peut refuser le kill normal : on force la fermeture (taskkill /T).
      try { await api.forceKill(instanceId); }
      catch {
        stoppingRef.current.delete(instanceId);
        notify(errorMessage(error), "error");
      }
    }
  }, [notify]);

  const value = useMemo<LauncherContextValue>(() => ({
    ready, settings, accounts, instances, servers,
    activeAccount: accounts.find((account) => account.id === activeAccountId),
    activeInstance: instances.find((instance) => instance.id === activeInstanceId),
    activeAccountId, activeInstanceId, running, progress, deviceCode, logs, toasts, crashReports, gcScans, gcResolutions, performanceResolutions, diagnoseCrash, applyGcPreset,
    setActiveAccountId, setActiveInstanceId, setSettings, refreshAccounts, refreshInstances, refreshServers, startGame, stopGame,
    perform, notify, dismissToast, clearDeviceCode: () => setDeviceCode(undefined),
    availableUpdate, updatePrompt, updatePhase, updateProgress, updateStatus,
    checkUpdates, installUpdate, openUpdatePrompt, dismissUpdatePrompt, skipAvailableUpdate,
  }), [ready, settings, accounts, instances, servers, activeAccountId, activeInstanceId, running, progress, deviceCode, logs, toasts, crashReports, gcScans, gcResolutions, performanceResolutions, diagnoseCrash, applyGcPreset,
    setActiveAccountId, setActiveInstanceId, refreshAccounts, refreshInstances, refreshServers, startGame, stopGame, perform, notify, dismissToast,
    availableUpdate, updatePrompt, updatePhase, updateProgress, updateStatus, checkUpdates, installUpdate, openUpdatePrompt, dismissUpdatePrompt, skipAvailableUpdate]);

  return <LauncherContext.Provider value={value}>{children}</LauncherContext.Provider>;
}

export function useLauncher(): LauncherContextValue {
  const context = useContext(LauncherContext);
  if (!context) throw new Error("useLauncher doit être utilisé dans LauncherProvider");
  return context;
}
