import { useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import { ImageUp, RotateCcw } from "lucide-react";
import { Button } from "@/components/UI";
import { useI18n } from "@/i18n";
import { api } from "@/lib/api";
import { confirmAction } from "@/lib/dialog";
import { useLauncher } from "@/state/LauncherContext";
import type { Account } from "@/types";

export function SkinUploader({ account, onUpdated }: { account: Account; onUpdated: () => Promise<void> }) {
  const { t } = useI18n();
  const { perform } = useLauncher();
  const [variant, setVariant] = useState<"classic" | "slim">(account.skinVariant === "slim" ? "slim" : "classic");
  const [busy, setBusy] = useState(false);

  async function choose() {
    const path = await open({ multiple: false, filters: [{ name: "Skin PNG", extensions: ["png"] }] });
    if (!path || Array.isArray(path)) return;
    setBusy(true);
    const result = await perform(() => api.uploadSkin(account.id, path, variant), t("skin.uploaded"));
    setBusy(false);
    if (result) await onUpdated();
  }

  async function reset() {
    if (!(await confirmAction(t("skin.confirmReset"), t("skin.reset"), "warning"))) return;
    setBusy(true);
    const result = await perform(() => api.resetSkin(account.id), t("skin.resetDone"));
    setBusy(false);
    if (result) await onUpdated();
  }

  return <section className="settings-section panel skin-section">
    <header><ImageUp /><div><h2>{t("skin.title")}</h2><p>{t("skin.description")}</p></div></header>
    <div className="settings-body">
      <div className="setting-row"><span><strong>{t("skin.model")}</strong><small>{t("skin.modelHint")}</small></span><div className="segmented"><button className={variant === "classic" ? "active" : ""} onClick={() => setVariant("classic")}>{t("skin.classic")}</button><button className={variant === "slim" ? "active" : ""} onClick={() => setVariant("slim")}>{t("skin.slim")}</button></div></div>
      <div className="setting-row"><span><small>{t("skin.hint")}</small></span><div className="storage-actions"><Button variant="secondary" onClick={() => void reset()} disabled={busy}><RotateCcw size={16} />{t("skin.reset")}</Button><Button onClick={() => void choose()} loading={busy}><ImageUp size={16} />{t("skin.upload")}</Button></div></div>
    </div>
  </section>;
}
