import { useCallback, useEffect, useState } from "react";
import { ArrowRight, Check, Package, RefreshCw } from "lucide-react";
import { Button, Modal } from "@/components/UI";
import { useI18n } from "@/i18n";
import { api, errorMessage } from "@/lib/api";
import { useLauncher } from "@/state/LauncherContext";
import type { ContentUpdate, UpdateReport } from "@/types";

export function UpdatesDialog({ instanceId, onClose }: { instanceId: string; onClose: () => void }) {
  const { t } = useI18n();
  const { perform } = useLauncher();
  const [updates, setUpdates] = useState<ContentUpdate[]>();
  const [selected, setSelected] = useState<Set<string>>(new Set());
  const [busy, setBusy] = useState<"check" | "apply">();
  const [error, setError] = useState<string>();
  const [report, setReport] = useState<UpdateReport>();

  const keyOf = (item: ContentUpdate) => `${item.provider}:${item.projectId}`;

  const check = useCallback(async () => {
    setBusy("check");
    setError(undefined);
    try {
      const found = await api.checkContentUpdates(instanceId);
      setUpdates(found);
      setSelected(new Set(found.map((item) => `${item.provider}:${item.projectId}`)));
    } catch (failure) {
      setUpdates(undefined);
      setError(errorMessage(failure));
    } finally {
      setBusy(undefined);
    }
  }, [instanceId]);

  useEffect(() => { void check(); }, [check]);

  function toggle(key: string) {
    setSelected((current) => {
      const next = new Set(current);
      if (next.has(key)) next.delete(key); else next.add(key);
      return next;
    });
  }

  async function apply() {
    const targets = (updates ?? []).filter((item) => selected.has(keyOf(item)));
    if (!targets.length) return;
    setBusy("apply");
    const result = await perform(
      () => api.applyContentUpdates(instanceId, targets.map((item) => ({ fileName: item.fileName, projectId: item.projectId, provider: item.provider, versionId: item.latestVersion }))),
      t("updates.applied"),
    );
    setBusy(undefined);
    if (result) { setReport(result); await check(); }
  }

  const count = (updates ?? []).filter((item) => selected.has(keyOf(item))).length;

  return <Modal title={t("updates.title")} description={t("updates.description")} onClose={onClose}>
    {error ? <div className="form-error field-full" role="alert"><span>{t("updates.failedCheck", { message: error })}</span></div> : updates === undefined ? <div className="panel-loading"><RefreshCw className="spin" />{t("updates.checking")}</div> : <>
      {updates.length ? <>
        <p className="updates-summary">{t("updates.summary", { count: updates.length })}</p>
        <ul className="updates-list">{updates.map((item) => <li key={keyOf(item)}>
          <label className="updates-row">
            <input type="checkbox" checked={selected.has(keyOf(item))} onChange={() => toggle(keyOf(item))} />
            <span className="updates-icon">{item.iconUrl ? <img src={item.iconUrl} alt="" /> : <Package size={16} />}</span>
            <span className="updates-main"><strong>{item.projectTitle}</strong><small>{item.currentVersion.slice(0, 8)} <ArrowRight size={11} /> {item.latestNumber}</small></span>
          </label>
        </li>)}</ul>
      </> : <p className="repair-ok"><Check size={16} />{t("updates.none")}</p>}
      {report ? <div className="updates-report">
        <p className="repair-ok"><Check size={16} />{t("updates.done", { count: report.updated.length })}</p>
        {report.failed.map((failure) => <p key={`${failure.projectId}-${failure.fileName}`} className="repair-corrupt">{t("updates.failure", { name: failure.fileName, message: failure.message })}</p>)}
      </div> : null}
      <p className="muted repair-note">{t("updates.note")}</p>
    </>}
    <footer className="modal-footer"><Button variant="secondary" onClick={onClose}>{t("updates.close")}</Button><Button variant="secondary" onClick={() => void check()} loading={busy === "check"} disabled={busy === "apply"}><RefreshCw size={16} />{t("updates.recheck")}</Button><Button onClick={() => void apply()} loading={busy === "apply"} disabled={busy === "check" || !count}>{t("updates.apply", { count })}</Button></footer>
  </Modal>;
}
