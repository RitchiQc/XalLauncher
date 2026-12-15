import { useEffect, useState } from "react";
import { Check, ShieldCheck, Wrench } from "lucide-react";
import { Button, Modal } from "@/components/UI";
import { useI18n } from "@/i18n";
import { api, errorMessage } from "@/lib/api";
import { useLauncher } from "@/state/LauncherContext";
import type { VerifyReport } from "@/types";

export function RepairDialog({ instanceId, horizon, onClose }: { instanceId: string; horizon: boolean; onClose: () => void }) {
  const { t } = useI18n();
  const { perform } = useLauncher();
  const [report, setReport] = useState<VerifyReport>();
  const [error, setError] = useState<string>();
  const [busy, setBusy] = useState<"verify" | "repair">();

  useEffect(() => {
    if (horizon) return;
    let active = true;
    setBusy("verify");
    setError(undefined);
    void api.verifyInstance(instanceId)
      .then((value) => { if (active) setReport(value); })
      .catch((failure) => { if (active) setError(errorMessage(failure)); })
      .finally(() => { if (active) setBusy(undefined); });
    return () => { active = false; };
  }, [instanceId, horizon]);

  async function repair() {
    setBusy("repair");
    const result = await perform(() => api.repairInstance(instanceId));
    setBusy(undefined);
    if (result) setReport(result);
  }

  return <Modal title={t("repair.title")} description={t("repair.description")} onClose={onClose}>
    {horizon ? <p className="muted">{t("repair.horizon")}</p> : <>
      {busy === "verify" ? <div className="panel-loading"><ShieldCheck className="spin" />{t("repair.verifying")}</div> : null}
      {error ? <div className="form-error field-full" role="alert"><span>{t("repair.failed", { message: error })}</span></div> : null}
      {report ? <div className="repair-report">
        {report.missing === 0 && report.invalid === 0
          ? <p className="repair-ok"><Check size={16} />{t("repair.summaryOk", { checked: report.checked })}</p>
          : <p>{t("repair.summaryIssues", { missing: report.missing, invalid: report.invalid, checked: report.checked })}</p>}
        {report.repaired > 0 ? <p className="repair-ok"><Check size={16} />{t("repair.repaired", { count: report.repaired })}</p> : null}
        {report.remaining.length ? <ul className="repair-issues">{report.remaining.slice(0, 8).map((issue) => <li key={issue.file}><strong>{issue.reason}</strong><small>{issue.file}</small></li>)}</ul> : null}
        {report.corruptMods.length ? <p className="repair-corrupt">{t("repair.corruptMods", { mods: report.corruptMods.join(", ") })}</p> : null}
      </div> : null}
      <p className="muted repair-note">{t("repair.note")}</p>
      <footer className="modal-footer"><Button variant="secondary" onClick={onClose}>{t("repair.close")}</Button><Button onClick={() => void repair()} loading={busy === "repair"} disabled={busy === "verify"}><Wrench size={16} />{t("repair.repair")}</Button></footer>
    </>}
  </Modal>;
}
