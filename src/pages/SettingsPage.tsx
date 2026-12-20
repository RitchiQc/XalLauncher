import { useEffect, useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import { openUrl } from "@tauri-apps/plugin-opener";
import { Check, Cpu, Download, ExternalLink, FolderOpen, Gamepad2, Globe2, HardDrive, KeyRound, Languages, MonitorCog, Moon, Palette, RefreshCw, Save, Sparkles, Sun } from "lucide-react";
import { Button, PageHeader, ProgressBar, Toggle } from "@/components/UI";
import { useI18n } from "@/i18n";
import { api } from "@/lib/api";
import { confirmAction } from "@/lib/dialog";
import { clearSkippedUpdate, skippedUpdateVersion } from "@/lib/updates";
import { useLauncher } from "@/state/LauncherContext";
import type { CurseforgeKeyStatus, DiscordCompetitor, DiscordStatus, HardwareInfo, StorageInfo } from "@/types";

const accents = ["#8b5cf6", "#6366f1", "#06b6d4", "#10b981", "#f59e0b", "#ef4444", "#ec4899"];

export function SettingsPage() {
  const { t } = useI18n();
  const { settings, setSettings, perform, notify, availableUpdate, updatePhase, updateProgress, updateStatus, checkUpdates } = useLauncher();
  const [form, setForm] = useState(settings);
  const [saving, setSaving] = useState(false);
  const [storage, setStorage] = useState<StorageInfo>();
  const [storageBusy, setStorageBusy] = useState(false);
  const [curseforge, setCurseforge] = useState<CurseforgeKeyStatus>();
  const [curseforgeKey, setCurseforgeKey] = useState("");
  const [curseforgeBusy, setCurseforgeBusy] = useState(false);
  const [discordAvailable, setDiscordAvailable] = useState<boolean>();
  const [discord, setDiscord] = useState<DiscordStatus>();
  const [competitors, setCompetitors] = useState<DiscordCompetitor[]>([]);
  const [system, setSystem] = useState<HardwareInfo>();
  useEffect(() => { void api.storageInfo().then(setStorage).catch(() => undefined); }, []);
  useEffect(() => { void api.curseforgeKeyStatus().then(setCurseforge).catch(() => undefined); }, []);
  useEffect(() => { void api.discordAvailable().then(setDiscordAvailable).catch(() => setDiscordAvailable(false)); }, []);
  useEffect(() => {
    void api.discordStatus().then(setDiscord).catch(() => undefined);
    void api.discordCompetitors().then(setCompetitors).catch(() => undefined);
  }, []);
  useEffect(() => { void api.hardwareInfo().then(setSystem).catch(() => undefined); }, []);
  const dirty = JSON.stringify(form) !== JSON.stringify(settings);
  function patch<K extends keyof typeof form>(key: K, value: (typeof form)[K]) { setForm((current) => ({ ...current, [key]: value })); }
  async function save() {
    setSaving(true); const result = await perform(() => api.saveSettings(form), t("toast.settingsSaved")); setSaving(false);
    if (result) { setSettings(result); refreshDiscord(); }
  }
  function refreshDiscord() {
    void api.discordStatus().then(setDiscord).catch(() => undefined);
    void api.discordCompetitors().then(setCompetitors).catch(() => undefined);
  }
  function discordStatusText(): string {
    if (discordAvailable === false) return t("settings.discord.unavailable");
    if (!discord) return t("common.loading");
    if (!discord.enabled) return t("settings.discord.statusDisabled");
    if (!discord.connected) return t("settings.discord.statusWaiting");
    if (discord.playing) {
      if (discord.pidMode !== "game") return t("settings.discord.statusLauncher");
      return discord.gameDetected ? t("settings.discord.statusGameDetected") : t("settings.discord.statusGame");
    }
    return t("settings.discord.statusReady");
  }
  async function openRegisteredGames() {
    const sent = await perform(() => api.openDiscordRegisteredGames());
    if (!sent) notify(t("settings.discord.openRegisteredManual"), "info");
  }
  async function saveCurseforgeKey() {
    if (!curseforgeKey.trim()) return;
    setCurseforgeBusy(true);
    const result = await perform(() => api.setCurseforgeKey(curseforgeKey.trim()), t("toast.curseforgeSaved"));
    setCurseforgeBusy(false);
    if (result) { setCurseforge(result); setCurseforgeKey(""); }
  }
  async function clearCurseforgeKey() {
    setCurseforgeBusy(true);
    const result = await perform(() => api.clearCurseforgeKey(), t("toast.curseforgeRemoved"));
    setCurseforgeBusy(false);
    if (result) setCurseforge(result);
  }
  async function testCurseforgeKey() {
    setCurseforgeBusy(true);
    await perform(() => api.testCurseforgeKey(), t("toast.curseforgeTested"));
    setCurseforgeBusy(false);
  }
  async function openStorage() {
    await perform(() => api.openStorageFolder());
  }
  async function changeStorage(target?: string) {
    const path = target ?? await open({ directory: true, multiple: false });
    if (!path || Array.isArray(path)) return;
    if (path === storage?.dataDirectory) return;
    const migrate = await confirmAction(t("settings.storage.confirmMigrate"), t("settings.storage.confirmMigrateTitle"), "info");
    if (!migrate && !(await confirmAction(t("settings.storage.confirmEmpty"), t("settings.storage.confirmEmptyTitle"), "warning"))) return;
    setStorageBusy(true);
    const result = await perform(() => api.changeStorageDirectory(path, migrate), t("settings.storage.updated"));
    if (result) { setStorage(result); await api.restartApp(); }
    setStorageBusy(false);
  }
  function curseforgeStatus(): string {
    if (!curseforge) return t("common.loading");
    if (curseforge.source === "builtin") return t("settings.curseforge.builtin");
    if (curseforge.configured) return t("settings.curseforge.configured", {
      source: curseforge.source === "environment" ? t("settings.curseforge.configuredEnv") : t("settings.curseforge.configuredVault"),
    });
    return t("settings.curseforge.missing");
  }

  return <div className="page settings-page"><PageHeader eyebrow={t("settings.eyebrow")} title={t("settings.title")} description={t("settings.description")} actions={<Button onClick={() => void save()} loading={saving} disabled={!dirty}><Save size={17} />{t("settings.save")}</Button>} />
    <section className="settings-section panel"><header><Palette /><div><h2>{t("settings.appearance.title")}</h2><p>{t("settings.appearance.description")}</p></div></header><div className="settings-body">
      <div className="setting-row"><span><strong>{t("settings.appearance.theme")}</strong><small>{t("settings.appearance.themeHint")}</small></span><div className="segmented"><button className={form.theme === "dark" ? "active" : ""} onClick={() => patch("theme", "dark")}><Moon size={15} />{t("settings.appearance.themeDark")}</button><button className={form.theme === "light" ? "active" : ""} onClick={() => patch("theme", "light")}><Sun size={15} />{t("settings.appearance.themeLight")}</button><button className={form.theme === "space" ? "active" : ""} onClick={() => patch("theme", "space")}><Sparkles size={15} />{t("settings.appearance.themeSpace")}</button></div></div>
      <div className="setting-row"><span><strong>{t("settings.appearance.accent")}</strong><small>{t("settings.appearance.accentHint")}</small></span><div className="color-picker">{accents.map((color) => <button key={color} className={form.accent === color ? "selected" : ""} style={{ background: color }} onClick={() => patch("accent", color)}>{form.accent === color ? <Check size={15} /> : null}</button>)}</div></div>
      <Toggle checked={form.reducedMotion} onChange={(value) => patch("reducedMotion", value)} label={t("settings.appearance.reducedMotion")} />
      <div className="setting-row"><span><strong>{t("settings.appearance.language")}</strong><small>{t("settings.appearance.languageHint")}</small></span><div className="segmented"><button className={form.language === "fr" ? "active" : ""} onClick={() => patch("language", "fr")}><Languages size={15} />{t("settings.appearance.languageFr")}</button><button className={form.language === "en" ? "active" : ""} onClick={() => patch("language", "en")}><Languages size={15} />{t("settings.appearance.languageEn")}</button></div></div>
    </div></section>
    <section className="settings-section panel"><header><Download /><div><h2>{t("settings.downloads.title")}</h2><p>{t("settings.downloads.description")}</p></div></header><div className="settings-body"><label className="setting-row"><span><strong>{t("settings.downloads.concurrency")}</strong><small>{t("settings.downloads.concurrencyHint")}</small></span><div className="number-control"><input type="range" min={1} max={32} value={form.downloadConcurrency} onChange={(event) => patch("downloadConcurrency", Number(event.target.value))} /><strong>{form.downloadConcurrency}</strong></div></label></div></section>
    <section className="settings-section panel"><header><Globe2 /><div><h2>{t("settings.horizon.title")}</h2><p>{t("settings.horizon.description")}</p></div></header><div className="settings-body">
      <Toggle checked={form.showHorizonOfficialServer} onChange={(value) => patch("showHorizonOfficialServer", value)} label={t("settings.horizon.show")} />
      <div className="setting-row"><span><small>{t("settings.horizon.hint")}</small></span></div>
    </div></section>
    <section className="settings-section panel"><header><Gamepad2 /><div><h2>{t("settings.discord.title")}</h2><p>{t("settings.discord.description")}</p></div></header><div className="settings-body">
      <Toggle checked={form.discordEnabled} onChange={(value) => patch("discordEnabled", value)} label={t("settings.discord.enable")} disabled={discordAvailable === false} hint={discordAvailable === false ? t("settings.discord.unavailable") : t("settings.discord.enableHint")} />
      <Toggle checked={form.discordShowServer} onChange={(value) => patch("discordShowServer", value)} label={t("settings.discord.showServer")} disabled={!form.discordEnabled} hint={t("settings.discord.showServerHint")} />
      <Toggle checked={form.discordHoldSession} onChange={(value) => patch("discordHoldSession", value)} label={t("settings.discord.holdSession")} disabled={!form.discordEnabled || discordAvailable === false} hint={t("settings.discord.holdSessionHint")} />
      <Toggle checked={form.discordDetectGame} onChange={(value) => patch("discordDetectGame", value)} label={t("settings.discord.detectGame")} disabled={!form.discordEnabled} hint={t("settings.discord.detectGameHint")} />
      <Toggle checked={form.discordIdlePresence} onChange={(value) => patch("discordIdlePresence", value)} label={t("settings.discord.idlePresence")} disabled={!form.discordEnabled || discordAvailable === false} hint={t("settings.discord.idlePresenceHint")} />
      <div className="setting-row"><span><strong>{t("settings.discord.status")}</strong><small>{discordStatusText()}</small>{discord?.lastError ? <small>{t("settings.discord.statusError", { code: discord.lastError })}</small> : null}</span><span className="info-pill">{discord?.connected ? <><Check size={14} />{t("settings.discord.statusConnected")}</> : t("settings.discord.statusIdle")}</span></div>
      {competitors.length ? <div className="setting-row"><span><strong>{t("settings.discord.conflict")}</strong><small>{t("settings.discord.conflictHint", { apps: competitors.map((item) => item.name).join(", ") })}</small><small>{t("settings.discord.conflictSteps")}</small></span><Button variant="secondary" onClick={() => void openRegisteredGames()}><ExternalLink size={15} />{t("settings.discord.openRegistered")}</Button></div> : null}
      <div className="setting-row"><span><small>{t("settings.discord.priorityHint")} <button type="button" className="link-button" onClick={() => void openUrl("https://github.com/RitchiQc/XalLauncher#configuration-discord")}>{t("settings.discord.priorityLink")} <ExternalLink size={11} /></button></small></span></div>
    </div></section>
    <section className="settings-section panel"><header><KeyRound /><div><h2>{t("settings.curseforge.title")}</h2><p>{t("settings.curseforge.description")}</p></div></header><div className="settings-body">
      <div className="setting-row"><span><strong>{t("settings.curseforge.key")}</strong><small>{curseforgeStatus()}</small><small>{curseforge?.source === "builtin" ? t("settings.curseforge.builtinNote") : t("settings.curseforge.securityNote")}</small></span><span className="info-pill">{curseforge?.configured ? <><Check size={14} />{curseforge.source === "builtin" ? t("settings.curseforge.pillBuiltin") : t("settings.curseforge.pillReady")}</> : t("settings.curseforge.pillMissing")}</span></div>
      {curseforge === undefined ? <div className="panel-loading"><RefreshCw className="spin" />{t("settings.curseforge.checking")}</div> : curseforge.source === "builtin" ? null : <>
        <label className="field"><span>{t("settings.curseforge.field")}</span><input type="password" autoComplete="off" value={curseforgeKey} onChange={(event) => setCurseforgeKey(event.target.value)} placeholder={curseforge?.configured ? t("settings.curseforge.placeholderReplace") : t("settings.curseforge.placeholder")} /><small>{t("settings.curseforge.hintBefore")} <button type="button" className="link-button" onClick={() => void openUrl("https://console.curseforge.com/?#/api-keys")}>{t("settings.curseforge.console")} <ExternalLink size={11} /></button>{t("settings.curseforge.hintAfter")}</small></label>
        <div className="storage-actions curseforge-actions"><Button onClick={() => void saveCurseforgeKey()} loading={curseforgeBusy} disabled={!curseforgeKey.trim()}>{t("settings.curseforge.save")}</Button><Button variant="secondary" onClick={() => void testCurseforgeKey()} disabled={!curseforge?.configured || curseforgeBusy}>{t("settings.curseforge.test")}</Button>{curseforge?.configured && curseforge.source !== "environment" ? <Button variant="ghost" onClick={() => void clearCurseforgeKey()} disabled={curseforgeBusy}>{t("settings.curseforge.delete")}</Button> : null}</div>
      </>}
    </div></section>
    <section className="settings-section panel"><header><HardDrive /><div><h2>{t("settings.storage.title")}</h2><p>{t("settings.storage.description")}</p></div></header><div className="settings-body">
      <div className="setting-row"><span><strong>{t("settings.storage.dataFolder")}</strong><small className="storage-path">{storage?.dataDirectory ?? t("common.loading")}</small><small>{t("settings.storage.installerNote")}</small></span><div className="storage-actions"><Button variant="secondary" onClick={() => void openStorage()} disabled={!storage}><FolderOpen size={16} />{t("settings.storage.open")}</Button><Button onClick={() => void changeStorage()} loading={storageBusy} disabled={!storage}>{t("settings.storage.change")}</Button></div></div>
      {storage && storage.installDataDirectory !== storage.dataDirectory ? <div className="setting-row"><span><strong>{t("settings.storage.installFolder")}</strong><small className="storage-path">{storage.installDataDirectory}</small></span><Button variant="secondary" onClick={() => void changeStorage(storage.installDataDirectory)} disabled={storageBusy}>{t("settings.storage.use")}</Button></div> : null}
    </div></section>
    <section className="settings-section panel"><header><RefreshCw /><div><h2>{t("settings.updates.title")}</h2><p>{t("settings.updates.description")}</p></div></header><div className="settings-body">
      <Toggle checked={form.autoUpdate} onChange={(value) => patch("autoUpdate", value)} label={t("settings.updates.auto")} />
      <div className="setting-row"><span><strong>{t("settings.updates.channel")}</strong><small>{updateStatus || t("settings.updates.idle")}</small></span><Button variant="secondary" onClick={() => void checkUpdates(true)} loading={updatePhase !== "idle"} disabled={updatePhase !== "idle"}><RefreshCw size={16} />{t("settings.updates.check")}</Button></div>
      {availableUpdate ? <div className="setting-row"><span><small>{t("settings.updates.available", { version: availableUpdate.version })}</small></span><span className="info-pill"><Check size={14} />{t("settings.updates.availablePill")}</span></div> : null}
      {skippedUpdateVersion() ? <div className="setting-row"><span><small>{t("settings.updates.skipped", { version: skippedUpdateVersion() ?? "" })}</small></span><Button variant="ghost" onClick={() => { clearSkippedUpdate(); void checkUpdates(true); }}>{t("settings.updates.restore")}</Button></div> : null}
      {updateProgress !== undefined ? <ProgressBar value={updateProgress} label={updatePhase === "installing" ? t("settings.updates.installing") : t("settings.updates.downloading")} /> : null}
    </div></section>
    <section className="settings-section panel"><header><Cpu /><div><h2>{t("settings.system.title")}</h2><p>{t("settings.system.description")}</p></div></header><div className="settings-body">
      {system ? <>
        <div className="setting-row"><span><strong>{t("settings.system.cpu")}</strong><small>{system.cpu}</small></span></div>
        <div className="setting-row"><span><strong>{t("settings.system.gpu")}</strong><small>{system.gpu}</small></span></div>
        <div className="setting-row"><span><strong>{t("settings.system.memory")}</strong><small>{t("settings.system.memoryValue", { total: Math.round(system.memoryMb / 1024), cores: system.logicalCores })}</small></span><span className="info-pill">{t("settings.system.recommendedValue", { memory: Math.round(system.recommendedMemoryMb / 1024) })}</span></div>
        <div className="setting-row"><span><strong>{t("settings.system.os")}</strong><small>{system.os}</small></span></div>
      </> : <div className="panel-loading"><RefreshCw className="spin" />{t("common.loading")}</div>}
    </div></section>
    <section className="settings-section panel about-section"><header><MonitorCog /><div><h2>{t("settings.about.title")}</h2><p>{t("settings.about.description", { version: __APP_VERSION__ })}</p></div></header><div className="settings-body"><p>{t("settings.about.bodyBefore")} <strong>Xaltar Studio</strong> {t("settings.about.bodyAfter")}</p></div></section>
  </div>;
}
