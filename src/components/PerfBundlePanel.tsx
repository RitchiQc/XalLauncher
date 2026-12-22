import { useEffect, useMemo, useState } from "react";
import { Cpu, Download } from "lucide-react";
import { Button, Toggle } from "@/components/UI";
import { useI18n } from "@/i18n";
import { api } from "@/lib/api";
import { useLauncher } from "@/state/LauncherContext";
import type { PerfBundleConvertReport, PerfBundleEntry, PerfBundleExcluded, PerfBundleInfo, PerfBundleProfile, PerfBundleReport } from "@/types";

function Group({ title, entries, t }: { title: string; entries: PerfBundleEntry[]; t: ReturnType<typeof useI18n>["t"] }) {
  if (!entries.length) return null;
  return <div className="perf-group">
    <h4>{title}</h4>
    <ul className="perf-list">
      {entries.map((entry) => <li key={entry.slug}>
        <span>{entry.name}{entry.version ? ` ${entry.version}` : ""}</span>
        <span className={entry.installed ? "badge ok" : "badge"}>{entry.installed ? t("perf.installed") : t("perf.missing")}</span>
        {entry.note ? <span className="muted"> — {entry.note}</span> : null}
      </li>)}
    </ul>
  </div>;
}

function ExcludedGroup({ title, excluded, t }: { title: string; excluded: PerfBundleExcluded[]; t: ReturnType<typeof useI18n>["t"] }) {
  if (!excluded.length) return null;
  return <div className="perf-group">
    <h4>{title}</h4>
    <ul className="perf-list">
      {excluded.map((item) => <li key={item.id}>
        <span>{item.name}{item.version ? ` ${item.version}` : ""}</span>
        <span className="badge">{t(item.reason === "gl_only" ? "perf.reasonGlOnly" : "perf.reasonNeedsPatch")}</span>
      </li>)}
    </ul>
  </div>;
}

export function PerfBundlePanel({ instanceId }: { instanceId: string }) {
  const { t } = useI18n();
  const { perform, refreshInstances } = useLauncher();
  const [info, setInfo] = useState<PerfBundleInfo | null>(null);
  const [profile, setProfile] = useState("");
  const [optional, setOptional] = useState<string[]>([]);
  const [experimental, setExperimental] = useState(false);
  const [duplicate, setDuplicate] = useState(true);
  const [backup, setBackup] = useState(false);
  const [strict, setStrict] = useState(false);
  const [applySettings, setApplySettings] = useState(true);
  const [report, setReport] = useState<PerfBundleReport | null>(null);
  const [convertReport, setConvertReport] = useState<PerfBundleConvertReport | null>(null);

  useEffect(() => {
    let active = true;
    void api.perfBundleInfo(instanceId)
      .then((value) => {
        if (!active) return;
        setInfo(value);
        setProfile((current) => current || value.profiles[0]?.key || "");
      })
      .catch(() => { if (active) setInfo(null); });
    return () => { active = false; };
  }, [instanceId]);

  const current: PerfBundleProfile | undefined = useMemo(
    () => info?.profiles.find((item) => item.key === profile),
    [info, profile],
  );

  async function install() {
    const result = await perform(
      () => api.installPerfBundle(instanceId, profile, optional, experimental),
      t("perf.title"),
    );
    if (result) setReport(result);
  }

  async function convert() {
    const result = await perform(
      () => api.convertInstanceToPerf(instanceId, profile, optional, experimental, duplicate, backup, strict, applySettings),
      t("perf.converted"),
    );
    if (result) {
      setConvertReport(result);
      void refreshInstances();
    }
  }

  if (!info) return null;
  const groups = {
    required: current?.entries.filter((entry) => entry.group === "required") ?? [],
    optional: current?.entries.filter((entry) => entry.group === "optional") ?? [],
    experimental: current?.entries.filter((entry) => entry.group === "experimental") ?? [],
  };

  return <section className="module-card enabled">
    <header>
      <Cpu />
      <div>
        <h3>{t("perf.title")}</h3>
        <p>{t("perf.description", { version: info.minecraft })}</p>
      </div>
    </header>
    {!info.supported ? <p className="muted">{t("perf.unsupported")}</p> : <>
      <div className="perf-profiles">
        {info.profiles.map((item) => <Button
          key={item.key}
          variant={item.key === profile ? "primary" : "secondary"}
          onClick={() => setProfile(item.key)}
        >{item.label}</Button>)}
      </div>
      {current ? <p className="muted">{current.description}</p> : null}
      <Group title={t("perf.required")} entries={groups.required} t={t} />
      {groups.optional.length ? <div className="perf-group">
        <h4>{t("perf.optional")}</h4>
        {groups.optional.map((entry) => <Toggle
          key={entry.slug}
          checked={optional.includes(entry.slug)}
          onChange={(value) => setOptional((list) => value ? [...list, entry.slug] : list.filter((slug) => slug !== entry.slug))}
          label={`${entry.name}${entry.version ? ` ${entry.version}` : ""}`}
        />)}
      </div> : null}
      {groups.experimental.length ? <div className="perf-group">
        <h4>{t("perf.experimental")}</h4>
        <Toggle checked={experimental} onChange={setExperimental} label={groups.experimental.map((entry) => entry.name).join(", ")} />
      </div> : null}
      <Group title={t("perf.local")} entries={info.local} t={t} />
      <p className="muted">{t("perf.localDir", { path: info.localDir })}</p>
      <Group title={t("perf.manual")} entries={info.manual.map((item) => ({ ...item, version: "", group: "local", installed: false }))} t={t} />
      <ExcludedGroup title={t("perf.excluded")} excluded={info.excluded} t={t} />
      <div className="perf-group">
        <h4>{t("perf.convert")}</h4>
        <Toggle checked={duplicate} onChange={setDuplicate} label={t("perf.convertDuplicate")} />
        {!duplicate ? <Toggle checked={backup} onChange={setBackup} label={t("perf.convertBackup")} /> : null}
        <Toggle checked={strict} onChange={setStrict} label={t("perf.convertStrict")} />
        <Toggle checked={applySettings} onChange={setApplySettings} label={t("perf.convertSettings")} />
      </div>
      <Button onClick={() => void convert()}><Download /> {t("perf.convertAction")}</Button>
      <Button variant="secondary" onClick={() => void install()}>{t("perf.install")}</Button>
      {convertReport ? <>
        <p className="muted">{t("perf.report", { installed: convertReport.installed.length, skipped: convertReport.skipped.length, failed: convertReport.failed.length })}</p>
        <p className="muted">{t("perf.localReport", { copied: convertReport.localCopied.join(", ") || "—", missing: convertReport.localMissing.join(", ") || "—" })}</p>
        {convertReport.excluded.length ? <p className="muted">{t("perf.excludedReport", { mods: convertReport.excluded.map((item) => item.name).join(", ") })}</p> : null}
        {convertReport.disabledFiles.length ? <p className="muted">{t("perf.disabledReport", { files: convertReport.disabledFiles.join(", ") })}</p> : null}
        {convertReport.backup ? <p className="muted">{t("perf.backupReport", { name: convertReport.backup })}</p> : null}
        {convertReport.failed.length ? <p className="muted">{convertReport.failed.join(" · ")}</p> : null}
      </> : report ? <>
        <p className="muted">{t("perf.report", { installed: report.installed.length, skipped: report.skipped.length, failed: report.failed.length })}</p>
        <p className="muted">{t("perf.localReport", { copied: report.localCopied.join(", ") || "—", missing: report.localMissing.join(", ") || "—" })}</p>
        {report.failed.length ? <p className="muted">{report.failed.join(" · ")}</p> : null}
      </> : null}
    </>}
  </section>;
}
