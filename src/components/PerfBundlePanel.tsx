import { useEffect, useMemo, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { Cpu, Download, FolderOpen, RotateCcw, Search } from "lucide-react";
import { Button, ProgressBar, Toggle } from "@/components/UI";
import { useI18n } from "@/i18n";
import { api } from "@/lib/api";
import { useLauncher } from "@/state/LauncherContext";
import type { ModScanResult, PerfBundleConvertReport, PerfBundleEntry, PerfBundleExcluded, PerfBundleInfo, PerfBundleProfile, PerfBundleRequirements, ProgressEvent } from "@/types";

type Translate = ReturnType<typeof useI18n>["t"];

function Group({ title, entries, t }: { title: string; entries: PerfBundleEntry[]; t: Translate }) {
  if (!entries.length) return null;
  return <div className="perf-group">
    <h4>{title}</h4>
    <ul className="perf-list">
      {entries.map((entry) => <li key={entry.slug}>
        <span className="perf-entry-name">{entry.name}{entry.version ? <small>{entry.version}</small> : null}
          {entry.provider === "curseforge" ? <span className="perf-provider">{t("perf.providerCurseforge")}</span> : null}
          {entry.repo ? <span className="perf-provider">{t("perf.providerGithub", { repo: entry.repo })}</span> : null}
        </span>
        <span className={entry.installed ? "perf-badge ok" : "perf-badge"}>{entry.installed ? t("perf.installed") : t("perf.missing")}</span>
        {entry.note ? <span className="perf-entry-note">{entry.note}</span> : null}
      </li>)}
    </ul>
  </div>;
}

function ExcludedGroup({ title, excluded, t }: { title: string; excluded: PerfBundleExcluded[]; t: Translate }) {
  if (!excluded.length) return null;
  return <div className="perf-group">
    <h4>{title}</h4>
    <ul className="perf-list">
      {excluded.map((item) => <li key={item.id}>
        <span className="perf-entry-name">{item.name}{item.version ? <small>{item.version}</small> : null}</span>
        <span className="perf-badge">{t(item.reason === "gl_only" ? "perf.reasonGlOnly" : "perf.reasonNeedsPatch")}</span>
      </li>)}
    </ul>
  </div>;
}

function RequirementsReport({ requirements, t }: { requirements: PerfBundleRequirements; t: Translate }) {
  const { loaderBefore, loaderAfter, javaBefore, javaAfter, repaired, deduplicated, warnings } = requirements;
  const loaderChanged = Boolean(loaderBefore && loaderAfter && loaderBefore !== loaderAfter);
  const javaRaised = javaBefore != null && javaAfter != null && javaAfter > javaBefore;
  if (!loaderChanged && !javaRaised && !repaired.length && !deduplicated.length && !warnings.length) return null;
  return <>
    {loaderChanged ? <p className="muted">{t("perf.loaderUpgraded", { before: loaderBefore ?? "", after: loaderAfter ?? "" })}</p> : null}
    {javaRaised ? <p className="muted">{t("perf.javaRaised", { before: javaBefore ?? 0, after: javaAfter ?? 0 })}</p> : null}
    {repaired.length ? <p className="muted">{t("perf.repairedReport", { mods: repaired.join(", ") })}</p> : null}
    {deduplicated.length ? <p className="muted">{t("perf.deduplicatedReport", { files: deduplicated.join(", ") })}</p> : null}
    {warnings.length ? <p className="module-warning">{t("perf.requirementsWarning", { warnings: warnings.join(" · ") })}</p> : null}
  </>;
}

export function PerfBundlePanel({ instanceId }: { instanceId: string }) {
  const { t } = useI18n();
  const { perform, refreshInstances } = useLauncher();
  const [info, setInfo] = useState<PerfBundleInfo | null>(null);
  const [profile, setProfile] = useState("");
  const [optional, setOptional] = useState<string[]>([]);
  const [experimental, setExperimental] = useState(false);
  const [duplicate, setDuplicate] = useState(false);
  const [backup, setBackup] = useState(false);
  const [busy, setBusy] = useState(false);
  const [packProgress, setPackProgress] = useState<{ label: string; current: number; total: number }>();
  const [convertReport, setConvertReport] = useState<PerfBundleConvertReport | null>(null);
  const [scanResults, setScanResults] = useState<ModScanResult[] | null>(null);
  const [restoredFiles, setRestoredFiles] = useState<string[] | null>(null);

  const current: PerfBundleProfile | undefined = useMemo(
    () => info?.profiles.find((item) => item.key === profile),
    [info, profile],
  );

  function firstEnabledProfile(profiles: PerfBundleProfile[], preferred?: string | null) {
    return profiles.find((item) => item.key === preferred && !item.disabled)?.key
      ?? profiles.find((item) => !item.disabled)?.key
      ?? profiles[0]?.key
      ?? "";
  }

  function applyInfo(value: PerfBundleInfo) {
    setInfo(value);
    setProfile((currentProfile) => {
      const currentEntry = value.profiles.find((item) => item.key === currentProfile);
      if (currentEntry && !currentEntry.disabled) return currentProfile;
      return firstEnabledProfile(value.profiles, value.selectedProfile);
    });
    setOptional(value.selectedOptional ?? []);
    setExperimental(Boolean(value.selectedExperimental));
  }

  async function loadInfo() {
    try {
      applyInfo(await api.perfBundleInfo(instanceId));
    } catch {
      setInfo(null);
    }
  }

  useEffect(() => {
    let active = true;
    void api.perfBundleInfo(instanceId)
      .then((value) => {
        if (!active) return;
        applyInfo(value);
      })
      .catch(() => { if (active) setInfo(null); });
    return () => { active = false; };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [instanceId]);

  useEffect(() => {
    let active = true;
    let stop: (() => void) | undefined;
    void listen<ProgressEvent>("download-progress", (event) => {
      if (!active || event.payload.operation !== "perf") return;
      setPackProgress({ label: event.payload.label, current: event.payload.current, total: event.payload.total });
    }).then((unlisten) => { if (active) stop = unlisten; else unlisten(); });
    return () => { active = false; stop?.(); };
  }, []);

  function saveSelection(nextOptional: string[], nextExperimental: boolean) {
    setOptional(nextOptional);
    setExperimental(nextExperimental);
    void api.setPerfSelection(instanceId, nextOptional, nextExperimental).catch(() => undefined);
  }

  /** Slugs incompatibles d'une entrée (déclarés dans les deux sens). */
  function conflictSlugs(entry: PerfBundleEntry): string[] {
    const related = new Set(entry.conflicts);
    for (const item of current?.entries ?? []) {
      if (item.conflicts.includes(entry.slug)) related.add(item.slug);
    }
    return [...related];
  }

  function conflictNames(entry: PerfBundleEntry): string[] {
    return conflictSlugs(entry).map((slug) => current?.entries.find((item) => item.slug === slug)?.name ?? slug);
  }

  function toggleOptional(entry: PerfBundleEntry, value: boolean) {
    const blocked = conflictSlugs(entry);
    const next = value
      ? [...optional.filter((slug) => slug !== entry.slug && !blocked.includes(slug)), entry.slug]
      : optional.filter((slug) => slug !== entry.slug);
    saveSelection(next, experimental);
  }

  async function convert() {
    setBusy(true);
    setConvertReport(null);
    setPackProgress(undefined);
    const result = await perform(
      () => api.convertInstanceToPerf(instanceId, profile, optional, experimental, duplicate, backup),
      t("perf.converted"),
    );
    setBusy(false);
    setPackProgress(undefined);
    if (result) {
      setConvertReport(result);
      void refreshInstances();
      void loadInfo();
    }
  }

  async function scanMods() {
    setBusy(true);
    const result = await perform(() => api.scanPerfMods(instanceId));
    setBusy(false);
    if (result) setScanResults(result);
  }

  async function restoreMods() {
    setBusy(true);
    const result = await perform(() => api.restoreCompatibleMods(instanceId));
    setBusy(false);
    if (result) {
      setRestoredFiles(result);
      if (result.length) {
        setScanResults(null);
        void refreshInstances();
        void loadInfo();
      }
    }
  }

  function verdictLabel(verdict: ModScanResult["verdict"]) {
    switch (verdict) {
      case "warning":
        return t("perf.verdict.warning");
      case "incompatible":
        return t("perf.verdict.incompatible");
      case "blocked":
        return t("perf.verdict.blocked");
      case "exception":
        return t("perf.verdict.exception");
      default:
        return t("perf.verdict.compatible");
    }
  }

  if (!info) return null;
  const groups = {
    required: current?.entries.filter((entry) => entry.group === "required") ?? [],
    optional: current?.entries.filter((entry) => entry.group === "optional") ?? [],
    experimental: current?.entries.filter((entry) => entry.group === "experimental") ?? [],
  };
  const needsCurseforge = !info.curseforgeReady && (current?.entries.some((entry) => entry.provider === "curseforge") ?? false);
  const scanIssues = scanResults?.filter((item) => item.verdict !== "compatible") ?? [];

  return <section className="module-card enabled perf-panel">
    <header>
      <Cpu />
      <div>
        <h3>{t("perf.title")}</h3>
        <p>{t("perf.description", { version: info.minecraft })}</p>
      </div>
    </header>
    {!info.supported ? <p className="muted">{t("perf.unsupported")}</p> : <>
      <div className="perf-profiles">
        {info.profiles.map((item) => {
          const button = <Button
            variant={item.key === profile ? "primary" : "secondary"}
            disabled={busy || item.disabled}
            onClick={() => setProfile(item.key)}
          >{item.label}</Button>;
          return item.disabled
            ? <span key={item.key} className="perf-profile-disabled" title={item.disabledReason || t("perf.comingSoon")}>{button}</span>
            : <span key={item.key}>{button}</span>;
        })}
      </div>
      {current ? <p className="muted">{current.description}</p> : null}
      {current?.warning ? <p className="module-warning">{current.warning}</p> : null}
      {!info.loaderOk && info.minLoader ? <p className="module-warning">{t("perf.loaderRequired", { required: info.minLoader, current: info.loaderVersion ?? "—" })}</p> : null}
      {!info.javaOk ? <p className="module-warning">{t("perf.javaRequired", { required: info.requiredJava })}</p> : null}
      {needsCurseforge ? <p className="module-warning">{t("perf.needCurseforgeKey")}</p> : null}
      <Group title={t("perf.required")} entries={groups.required} t={t} />
      {groups.optional.length ? <div className="perf-group">
        <h4>{t("perf.optional")}</h4>
        {groups.optional.map((entry) => <Toggle
          key={entry.slug}
          checked={optional.includes(entry.slug)}
          disabled={busy}
          onChange={(value) => toggleOptional(entry, value)}
          label={`${entry.name}${entry.version ? ` ${entry.version}` : ""}`}
          hint={entry.installed
            ? t("perf.installed")
            : entry.conflicts.length ? t("perf.conflictHint", { names: conflictNames(entry).join(", ") }) : undefined}
        />)}
      </div> : null}
      {groups.experimental.length ? <div className="perf-group">
        <h4>{t("perf.experimental")}</h4>
        <Toggle checked={experimental} disabled={busy} onChange={(value) => saveSelection(optional, value)} label={groups.experimental.map((entry) => entry.name).join(", ")} />
      </div> : null}
      <Group title={t("perf.local")} entries={info.local} t={t} />
      <div className="perf-local">
        <p className="muted">{t("perf.localDir", { path: info.localDir })}</p>
        <Button variant="secondary" disabled={busy} onClick={() => void api.openPerfLocalDir(instanceId)}>
          <FolderOpen size={15} />{t("perf.localOpen")}
        </Button>
      </div>
      {info.manual.length ? <Group
        title={t("perf.manual")}
        entries={info.manual.map((item) => ({ slug: item.slug, name: item.name, version: "", note: item.note, group: "local" as const, installed: false, provider: item.source, repo: "", conflicts: [] }))}
        t={t}
      /> : null}
      <ExcludedGroup title={t("perf.excluded")} excluded={info.excluded} t={t} />
      <div className="perf-group">
        <h4>{t("perf.scanTitle")}</h4>
        <p className="muted">{t("perf.scanHint")}</p>
        <div className="perf-actions">
          <Button variant="secondary" disabled={busy} onClick={() => void scanMods()}><Search size={15} />{t("perf.scanAction")}</Button>
          <Button variant="secondary" disabled={busy} onClick={() => void restoreMods()}><RotateCcw size={15} />{t("perf.restoreAction")}</Button>
        </div>
        {scanResults ? (scanIssues.length ? <ul className="perf-list">
          {scanIssues.map((item) => <li key={item.fileName}>
            <span className="perf-entry-name">{item.modId}{item.version ? <small>{item.version}</small> : null}</span>
            <span className={`perf-badge${item.verdict === "warning" ? " warn" : item.verdict === "exception" ? " ok" : " bad"}`}>{verdictLabel(item.verdict)}</span>
            <span className="perf-entry-note">{item.reason}{item.evidence.length ? ` — ${item.evidence.slice(0, 2).join(" · ")}` : ""}</span>
          </li>)}
        </ul> : <p className="muted">{t("perf.scanAllOk")}</p>) : null}
        {restoredFiles ? <p className="muted">{restoredFiles.length ? t("perf.restoredReport", { files: restoredFiles.join(", ") }) : t("perf.restoreNone")}</p> : null}
      </div>
      <div className="perf-group">
        <h4>{t("perf.convert")}</h4>
        <Toggle checked={duplicate} disabled={busy} onChange={setDuplicate} label={t("perf.convertDuplicate")} hint={duplicate ? t("perf.convertDuplicateHint") : undefined} />
        {!duplicate ? <Toggle checked={backup} disabled={busy} onChange={setBackup} label={t("perf.convertBackup")} /> : null}
        <p className="muted">{t("perf.quarantineHint")}</p>
      </div>
      <div className="perf-actions">
        <Button loading={busy} disabled={busy || Boolean(current?.disabled)} onClick={() => void convert()}><Download size={16} />{t("perf.convertAction")}</Button>
      </div>
      {busy && packProgress ? <ProgressBar
        value={packProgress.total ? (packProgress.current / packProgress.total) * 100 : 0}
        label={`${packProgress.label} · ${packProgress.current}/${packProgress.total}`}
      /> : null}
      {convertReport ? <>
        {convertReport.requirements ? <RequirementsReport requirements={convertReport.requirements} t={t} /> : null}
        <p className="muted">{t("perf.report", { installed: convertReport.installed.length, skipped: convertReport.skipped.length, failed: convertReport.failed.length })}</p>
        <p className="muted">{t("perf.localReport", { copied: convertReport.localCopied.join(", ") || "—", missing: convertReport.localMissing.join(", ") || "—" })}</p>
        {convertReport.excluded.length ? <p className="muted">{t("perf.excludedReport", { mods: convertReport.excluded.map((item) => item.name).join(", ") })}</p> : null}
        {convertReport.conflicts.length ? <p className="muted">{t("perf.conflictsReport", { mods: convertReport.conflicts.join(", ") })}</p> : null}
        {convertReport.warnings.length ? <p className="module-warning">{t("perf.warningReport", { warnings: convertReport.warnings.join(" · ") })}</p> : null}
        {convertReport.disabledFiles.length ? <p className="muted">{t("perf.disabledReport", { files: convertReport.disabledFiles.join(", ") })}</p> : null}
        {convertReport.backup ? <p className="muted">{t("perf.backupReport", { name: convertReport.backup })}</p> : null}
        {convertReport.failed.length ? <p className="muted">{convertReport.failed.join(" · ")}</p> : null}
      </> : null}
    </>}
  </section>;
}
