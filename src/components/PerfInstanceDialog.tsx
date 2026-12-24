import { useEffect, useMemo, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { Cpu } from "lucide-react";
import { Button, Modal, ProgressBar, Toggle } from "@/components/UI";
import { useI18n } from "@/i18n";
import { api } from "@/lib/api";
import { useLauncher } from "@/state/LauncherContext";
import type { Instance, PerfBundleCatalog, PerfBundleProfile, ProgressEvent } from "@/types";

export function PerfInstanceDialog({ onClose, onCreated }: { onClose: () => void; onCreated: (instance: Instance) => void }) {
  const { t } = useI18n();
  const { perform } = useLauncher();
  const [catalog, setCatalog] = useState<PerfBundleCatalog | null>(null);
  const [name, setName] = useState("XalPackPerf");
  const [profile, setProfile] = useState("");
  const [optional, setOptional] = useState<string[]>([]);
  const [experimental, setExperimental] = useState(false);
  const [busy, setBusy] = useState(false);
  const [packProgress, setPackProgress] = useState<{ label: string; current: number; total: number }>();

  function firstEnabledProfile(profiles: PerfBundleProfile[]) {
    return profiles.find((item) => !item.disabled)?.key ?? profiles[0]?.key ?? "";
  }

  useEffect(() => {
    let active = true;
    void api.perfBundleCatalog()
      .then((value) => {
        if (!active) return;
        setCatalog(value);
        setProfile((current) => {
          const entry = value.profiles.find((item) => item.key === current);
          if (entry && !entry.disabled) return current;
          return firstEnabledProfile(value.profiles);
        });
      })
      .catch(() => { if (active) setCatalog(null); });
    return () => { active = false; };
  }, []);

  useEffect(() => {
    let active = true;
    let stop: (() => void) | undefined;
    void listen<ProgressEvent>("download-progress", (event) => {
      if (!active || event.payload.operation !== "perf") return;
      setPackProgress({ label: event.payload.label, current: event.payload.current, total: event.payload.total });
    }).then((unlisten) => { if (active) stop = unlisten; else unlisten(); });
    return () => { active = false; stop?.(); };
  }, []);

  const current: PerfBundleProfile | undefined = useMemo(
    () => catalog?.profiles.find((item) => item.key === profile),
    [catalog, profile],
  );
  const optionalEntries = current?.entries.filter((entry) => entry.group === "optional") ?? [];
  const experimentalEntries = current?.entries.filter((entry) => entry.group === "experimental") ?? [];
  const needsCurseforge = Boolean(catalog && !catalog.curseforgeReady && current?.entries.some((entry) => entry.provider === "curseforge"));

  async function submit() {
    setBusy(true);
    setPackProgress(undefined);
    const result = await perform(
      () => api.createPerfInstance(name.trim() || undefined, profile, optional, experimental),
      t("perf.created"),
    );
    setBusy(false);
    setPackProgress(undefined);
    if (result) onCreated(result.instance);
  }

  return <Modal
    title={t("perf.createTitle")}
    description={catalog ? t("perf.createDescription", { version: catalog.minecraft }) : undefined}
    onClose={() => { if (!busy) onClose(); }}
  >
    <div className="perf-dialog">
      <label className="field"><span>{t("perf.createName")}</span>
        <input value={name} disabled={busy} onChange={(event) => setName(event.target.value)} maxLength={48} />
      </label>
      {catalog ? <>
        <div className="perf-profiles">
          {catalog.profiles.map((item) => {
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
        {needsCurseforge ? <p className="module-warning">{t("perf.needCurseforgeKey")}</p> : null}
        {optionalEntries.length ? <div className="perf-group">
          <h4>{t("perf.optional")}</h4>
          {optionalEntries.map((entry) => <Toggle
            key={entry.slug}
            checked={optional.includes(entry.slug)}
            disabled={busy}
            onChange={(value) => setOptional((list) => value ? [...list, entry.slug] : list.filter((slug) => slug !== entry.slug))}
            label={`${entry.name}${entry.version ? ` ${entry.version}` : ""}`}
          />)}
        </div> : null}
        {experimentalEntries.length ? <div className="perf-group">
          <h4>{t("perf.experimental")}</h4>
          <Toggle checked={experimental} disabled={busy} onChange={setExperimental} label={experimentalEntries.map((entry) => entry.name).join(", ")} />
        </div> : null}
      </> : <p className="muted">{t("app.loading")}</p>}
      {busy && packProgress ? <ProgressBar
        value={packProgress.total ? (packProgress.current / packProgress.total) * 100 : 0}
        label={`${packProgress.label} · ${packProgress.current}/${packProgress.total}`}
      /> : null}
    </div>
    <footer className="modal-footer">
      <Button variant="secondary" disabled={busy} onClick={onClose}>{t("form.cancel")}</Button>
      <Button loading={busy} disabled={busy || !catalog || !profile} onClick={() => void submit()}><Cpu size={16} />{t("perf.createSubmit")}</Button>
    </footer>
  </Modal>;
}
