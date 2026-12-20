import { useEffect, useState } from "react";
import { openUrl } from "@tauri-apps/plugin-opener";
import { ArrowLeft, Check, Copy, ExternalLink, Eye, Feather, LogIn, Plus, RefreshCw, ShieldCheck, Shirt, Trash2, UserRound } from "lucide-react";
import { CapeThumbnail } from "@/components/CapeThumbnail";
import { PlayerHead } from "@/components/PlayerHead";
import { SkinPreview, type SkinBackEquipment } from "@/components/SkinPreview";
import { SkinUploader } from "@/components/SkinUploader";
import { Button, EmptyState, Modal, PageHeader } from "@/components/UI";
import { useI18n } from "@/i18n";
import { api } from "@/lib/api";
import { confirmAction } from "@/lib/dialog";
import { useLauncher } from "@/state/LauncherContext";
import type { LoginMode } from "@/types";

export function AccountsPage() {
  const { t } = useI18n();
  const { accounts, activeAccount, activeAccountId, setActiveAccountId, refreshAccounts, perform, deviceCode, clearDeviceCode } = useLauncher();
  const [adding, setAdding] = useState(false);
  const [mode, setMode] = useState<LoginMode>("xbox");
  const [busy, setBusy] = useState(false);
  const [capeBusy, setCapeBusy] = useState(false);
  const [equipment, setEquipment] = useState<SkinBackEquipment>("cape");
  const [previewCapeId, setPreviewCapeId] = useState<string>();
  useEffect(() => { setEquipment("cape"); setPreviewCapeId(undefined); }, [activeAccountId]);

  function openLogin() {
    setMode("xbox");
    clearDeviceCode();
    setAdding(true);
  }
  function changeMode(next: LoginMode) {
    clearDeviceCode();
    setMode(next);
  }
  async function login() {
    setBusy(true);
    const account = await perform(() => api.login(mode), t("accounts.connected"));
    clearDeviceCode(); setBusy(false);
    if (account) { await refreshAccounts(); setActiveAccountId(account.id); setAdding(false); }
  }
  async function cancelLogin() {
    clearDeviceCode();
    setBusy(false);
    await api.cancelLogin().catch(() => undefined);
  }
  async function remove(id: string) {
    if (!(await confirmAction(t("accounts.disconnectConfirm"), t("accounts.disconnectTitle")))) return;
    const result = await perform(() => api.removeAccount(id), t("accounts.disconnected"));
    if (result) await refreshAccounts();
  }
  async function refresh(id: string) {
    const result = await perform(() => api.refreshAccount(id), t("accounts.refreshed"));
    if (result) await refreshAccounts();
  }
  async function selectCape(capeId: string | null) {
    if (!activeAccount) return;
    setCapeBusy(true); const result = await perform(() => api.setCape(activeAccount.id, capeId), t("accounts.capeUpdated")); setCapeBusy(false);
    if (result) await refreshAccounts();
  }
  const activeCape = activeAccount?.capes.find((cape) => cape.state === "ACTIVE");
  const previewCape = activeAccount?.capes.find((cape) => cape.id === previewCapeId);

  return <div className="page"><PageHeader eyebrow={t("accounts.eyebrow")} title={t("accounts.title")} description={t("accounts.description")} actions={<Button onClick={openLogin}><Plus size={18} />{t("accounts.add")}</Button>} />
    {accounts.length ? <><div className="account-grid">{accounts.map((account) => <div key={account.id} role="button" tabIndex={0} className={account.id === activeAccountId ? "account-card selected" : "account-card"} onClick={() => setActiveAccountId(account.id)}><PlayerHead skinUrl={account.skinUrl} uuid={account.id} name={account.name} /><span><strong>{account.name}</strong><small><ShieldCheck size={13} />{t("accounts.verified")}</small></span>{account.id === activeAccountId ? <Check className="account-check" size={18} /> : null}<span className="account-card-actions"><Button variant="ghost" className="icon-button" onClick={(event) => { event.stopPropagation(); void refresh(account.id); }}><RefreshCw size={16} /></Button><Button variant="ghost" className="icon-button danger-icon" onClick={(event) => { event.stopPropagation(); void remove(account.id); }}><Trash2 size={16} /></Button></span></div>)}</div>
      {activeAccount ? <section className="cape-section panel"><div className="cape-preview"><SkinPreview skinUrl={activeAccount.skinUrl} capeUrl={(previewCape ?? activeCape)?.url} model={activeAccount.skinVariant === "slim" ? "slim" : undefined} backEquipment={equipment} /><div className="cape-preview-info"><span className="eyebrow">{t("accounts.wardrobe")}</span><h2>{activeAccount.name}</h2><div className="segmented cape-preview-toolbar" role="group" aria-label={t("accounts.backPreview")}><button className={equipment === "cape" ? "active" : ""} aria-pressed={equipment === "cape"} onClick={() => setEquipment("cape")}><Shirt size={15} />{t("accounts.cape")}</button><button className={equipment === "elytra" ? "active" : ""} aria-pressed={equipment === "elytra"} onClick={() => setEquipment("elytra")}><Feather size={15} />{t("accounts.elytra")}</button></div>{previewCape && previewCape.id !== activeCape?.id ? <p className="cape-preview-badge"><Eye size={14} />{t("accounts.previewBadge", { name: previewCape.alias || t("accounts.capeName") })}</p> : null}<p>{t("accounts.capeParagraph")}</p><Button variant="secondary" disabled={capeBusy || !activeCape} onClick={() => void selectCape(null)}>{t("accounts.hideCape")}</Button></div></div><div className="cape-list">{activeAccount.capes.length ? activeAccount.capes.map((cape) => <button className={`cape-card${cape.state === "ACTIVE" ? " active" : ""}${cape.id === previewCapeId ? " previewed" : ""}`} key={cape.id} disabled={capeBusy} onMouseEnter={() => setPreviewCapeId(cape.id)} onMouseLeave={() => setPreviewCapeId(undefined)} onFocus={() => setPreviewCapeId(cape.id)} onBlur={() => setPreviewCapeId(undefined)} onClick={() => void selectCape(cape.id)}><div><CapeThumbnail url={cape.url} alias={cape.alias} /></div><span><strong>{cape.alias || t("accounts.capeName")}</strong><small>{cape.state === "ACTIVE" ? t("accounts.capeActive") : t("accounts.capeOwned")}</small></span>{cape.state === "ACTIVE" ? <Check size={18} /> : null}</button>) : <EmptyState icon={<UserRound />} title={t("accounts.noCapesTitle")} description={t("accounts.noCapesDescription")} />}</div></section> : null}
      {activeAccount ? <SkinUploader key={activeAccount.id} account={activeAccount} onUpdated={refreshAccounts} /> : null}
    </> : <EmptyState icon={<UserRound size={32} />} title={t("accounts.emptyTitle")} description={t("accounts.emptyDescription")} action={<Button onClick={openLogin}><Plus size={17} />{t("accounts.loginMicrosoft")}</Button>} />}
    {adding ? <Modal
      title={t("accounts.loginTitle")}
      description={mode === "xbox" ? t("accounts.xboxDescription") : mode === "browser" ? t("accounts.browserDescription") : t("accounts.deviceDescription")}
      onClose={() => { if (!busy) { setAdding(false); setMode("xbox"); clearDeviceCode(); } }}
    >
      <small className="auth-integrated">{t("accounts.integrated")}</small>
      {mode === "xbox" ? <div className="auth-alternative auth-browser">
        <p>{t("accounts.xboxParagraph")}</p>
        <small>{t("accounts.xboxNote")}</small>
        <Button variant="ghost" disabled={busy} onClick={() => changeMode("device")}><ArrowLeft size={16} />{t("accounts.useDeviceCode")}</Button>
      </div> : mode === "device" ? <>
        {deviceCode ? <div className="device-code">
          <span>{t("accounts.deviceInstructions")}</span>
          <strong>{deviceCode.userCode}</strong>
          <div>
            <Button variant="secondary" onClick={() => void navigator.clipboard.writeText(deviceCode.userCode)}><Copy size={16} />{t("accounts.copyCode")}</Button>
            <Button onClick={() => void openUrl(deviceCode.verificationUri)}><ExternalLink size={16} />{t("accounts.openMicrosoft")}</Button>
            <Button variant="secondary" onClick={() => void api.openPrivate(deviceCode.verificationUri).catch(() => undefined)}><ExternalLink size={16} />{t("accounts.privateBrowsing")}</Button>
          </div>
          <small>{t("accounts.waiting")}</small>
        </div> : null}
        <div className="auth-alternative">
          <span>{t("accounts.otherAccount")}</span>
          <Button variant="secondary" disabled={busy} onClick={() => changeMode("browser")}><UserRound size={16} />{t("accounts.useOther")}</Button>
          <Button variant="secondary" disabled={busy} onClick={() => changeMode("xbox")}><LogIn size={16} />{t("accounts.useXboxWindow")}</Button>
        </div>
      </> : <div className="auth-alternative auth-browser">
        <p>{t("accounts.browserParagraph")}</p>
        <small>{t("accounts.browserNote")}</small>
        <Button variant="ghost" disabled={busy} onClick={() => changeMode("xbox")}><ArrowLeft size={16} />{t("accounts.useXboxWindow")}</Button>
      </div>}
      <footer className="modal-footer">
        {busy ? <Button variant="secondary" onClick={() => void cancelLogin()}>{t("accounts.cancel")}</Button> : <Button variant="secondary" onClick={() => { setAdding(false); setMode("xbox"); clearDeviceCode(); }}>{t("accounts.close")}</Button>}
        {mode === "browser"
          ? <Button onClick={() => void login()} loading={busy}>{busy ? t("accounts.waitingBrowser") : t("accounts.openMicrosoftPage")}</Button>
          : mode === "xbox"
            ? <Button onClick={() => void login()} loading={busy}>{busy ? t("accounts.waitingMicrosoft") : t("accounts.openXboxWindow")}</Button>
            : <Button onClick={() => void login()} loading={busy}>{deviceCode ? t("accounts.connecting") : t("accounts.continueMicrosoft")}</Button>}
      </footer>
    </Modal> : null}
  </div>;
}

