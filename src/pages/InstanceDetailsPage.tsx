import { useEffect, useState } from "react";
import { useNavigate, useParams, useSearchParams } from "react-router-dom";
import { open } from "@tauri-apps/plugin-dialog";
import { ArrowLeft, Box, CircleStop, Cpu, Download, FolderOpen, Globe2, Image, Layers, Package, Pencil, Play, Puzzle, RotateCcw, Save, Settings2, Sparkles, Terminal, Wrench } from "lucide-react";
import { BackupPanel } from "@/components/BackupPanel";
import { ContentPanel } from "@/components/ContentPanel";
import { ExportInstanceDialog } from "@/components/ExportInstanceDialog";
import { GcAdviceCard } from "@/components/GcAdvisor";
import { GraphicsSummary } from "@/components/GraphicsSummary";
import { PerfBundlePanel } from "@/components/PerfBundlePanel";
import { InstanceArtwork } from "@/components/InstanceArtwork";
import { InstanceForm } from "@/components/InstanceForm";
import { LogPanel } from "@/components/LogPanel";
import { ModulesPanel } from "@/components/ModulesPanel";
import { RepairDialog } from "@/components/RepairDialog";
import { Button, ProgressBar } from "@/components/UI";
import { useI18n, type MessageKey } from "@/i18n";
import { api } from "@/lib/api";
import { confirmAction } from "@/lib/dialog";
import { formatDuration } from "@/lib/format";
import { graphicsBackendLabel, graphicsModeLabel } from "@/lib/graphics";
import { useLauncher } from "@/state/LauncherContext";
import type { GraphicsDecision, Instance } from "@/types";

const tabs: { id: string; label: MessageKey; icon: typeof Box }[] = [
  { id: "overview", label: "details.tabOverview", icon: Box },
  { id: "mod", label: "details.tabMods", icon: Package },
  { id: "native-mod", label: "details.tabNativeMods", icon: Cpu },
  { id: "resourcepack", label: "details.tabResourcepacks", icon: Layers },
  { id: "shader", label: "details.tabShaders", icon: Sparkles },
  { id: "world", label: "details.tabWorlds", icon: Globe2 },
  { id: "screenshot", label: "details.tabScreenshots", icon: Image },
  { id: "modules", label: "details.tabModules", icon: Puzzle },
  { id: "backups", label: "details.tabBackups", icon: Save },
  { id: "logs", label: "details.tabLogs", icon: Terminal },
];

export function InstanceDetailsPage() {
  const { id = "" } = useParams();
  const navigate = useNavigate();
  const [searchParams] = useSearchParams();
  const { t } = useI18n();
  const { instances, running, gcScans, startGame, stopGame, progress, refreshInstances, setActiveInstanceId, perform } = useLauncher();
  const [tab, setTab] = useState("overview");
  const [editing, setEditing] = useState(false);
  const [exporting, setExporting] = useState(false);
  const [repairing, setRepairing] = useState(false);
  const [launching, setLaunching] = useState(false);
  const requestedTab = searchParams.get("tab");
  useEffect(() => {
    if (requestedTab && tabs.some((item) => item.id === requestedTab)) setTab(requestedTab);
  }, [requestedTab]);
  useEffect(() => {
    if (tab === "modules") document.getElementById("gc-scan-card")?.scrollIntoView({ behavior: "smooth", block: "start" });
  }, [tab]);
  useEffect(() => {
    const current = instances.find((item) => item.id === id);
    if (current?.loader === "horizon" && tab === "modules") setTab("overview");
    if (current && current.loader !== "horizon" && tab === "native-mod") setTab("overview");
  }, [id, instances, tab]);
  const [graphics, setGraphics] = useState<GraphicsDecision>();
  useEffect(() => {
    let active = true;
    if (!id) return;
    void api.graphicsDecision(id).then((value) => { if (active) setGraphics(value); }).catch(() => undefined);
    return () => { active = false; };
  }, [id, instances]);
  const instance = instances.find((item) => item.id === id);
  if (!instance) return <div className="page"><h1>{t("details.notFound")}</h1><Button onClick={() => navigate("/instances")}>{t("details.backToList")}</Button></div>;
  const isRunning = running.has(instance.id);
  const horizon = instance.loader === "horizon";
  const visibleTabs = tabs.filter((item) => item.id === "native-mod" ? horizon : item.id === "modules" ? !horizon : true);

  async function launch() {
    if (!instance) return;
    setLaunching(true); await startGame(instance.id); setLaunching(false);
  }
  async function changeIcon() {
    if (!instance) return;
    const selection = await open({ multiple: false, filters: [{ name: t("details.images"), extensions: ["png", "jpg", "jpeg", "webp"] }] });
    if (!selection || Array.isArray(selection)) return;
    const result = await perform(() => api.setInstanceIcon(instance.id, selection), t("details.imageUpdated"));
    if (result) await refreshInstances();
  }
  async function resetIcon() {
    if (!instance) return;
    if (!(await confirmAction(t("details.imageConfirm"), t("details.imageTitle"), "info"))) return;
    const result = await perform(() => api.setInstanceIcon(instance.id, null), t("details.imageReset"));
    if (result) await refreshInstances();
  }
  function saved(updated: Instance) {
    void refreshInstances(); setEditing(false); setActiveInstanceId(updated.id);
  }

  return <div className="page instance-details">
    <button className="back-link" onClick={() => navigate("/instances")}><ArrowLeft size={16} />{t("details.back")}</button>
    <section className="instance-detail-hero"><InstanceArtwork instance={instance} compact /><div className="detail-actions">
      <Button variant="secondary" onClick={() => setEditing(true)}><Pencil size={17} />{t("details.edit")}</Button>
      <Button variant="secondary" onClick={() => setExporting(true)}><Download size={17} />{t("details.export")}</Button>
      <Button variant="secondary" onClick={() => setRepairing(true)}><Wrench size={17} />{t("repair.button")}</Button>
      <Button variant="secondary" className="icon-button" title={t("details.openFolder")} onClick={() => void perform(() => api.openFolder(instance.id))}><FolderOpen size={19} /></Button>
      <Button variant="secondary" className="icon-button" title={t("details.changeImage")} onClick={() => void changeIcon()}><Image size={19} /></Button>
      {instance.iconFile || instance.iconUrl ? <Button variant="secondary" className="icon-button" title={t("details.resetImage")} onClick={() => void resetIcon()}><RotateCcw size={18} /></Button> : null}
      {isRunning ? <Button variant="danger" onClick={() => void stopGame(instance.id)}><CircleStop size={19} />{t("details.stop")}</Button> : <Button onClick={() => void launch()} loading={launching}><Play size={19} fill="currentColor" />{t("details.play")}</Button>}
    </div></section>
    {progress?.operation === "launch" ? <ProgressBar label={progress.label} value={progress.total ? progress.current / progress.total * 100 : 0} /> : null}
    <GcAdviceCard instance={instance} scan={gcScans[instance.id]} />
    <nav className="detail-tabs" aria-label={t("details.tabsAria")}>{visibleTabs.map((item) => <button key={item.id} className={tab === item.id ? "active" : ""} onClick={() => setTab(item.id)}><item.icon size={16} />{t(item.label)}</button>)}</nav>
    {tab === "overview" ? <div className="overview-grid"><section className="panel"><span className="eyebrow">{t("details.configEyebrow")}</span><h2>{t("details.configTitle")}</h2><dl className="instance-specs"><div><dt>{t("details.minecraft")}</dt><dd>{instance.versionId}</dd></div><div><dt>{horizon ? t("details.engine") : t("details.modloader")}</dt><dd>{horizon ? `Horizon${instance.loaderVersion ? ` · ${instance.loaderVersion}` : ""}` : `${instance.loader}${instance.loaderVersion ? ` · ${instance.loaderVersion}` : ""}`}</dd></div>{horizon ? <div><dt>{t("details.preparation")}</dt><dd>JDK 25 Temurin · 26.3</dd></div> : <><div><dt>{t("details.memory")}</dt><dd>{instance.memoryMin} Mo — {instance.memoryMax} Mo</dd></div><div><dt>{t("details.java")}</dt><dd>{instance.javaMajor ? `Java ${instance.javaMajor}` : t("details.auto")}</dd></div></>}<div><dt>{t("details.resolution")}</dt><dd>{instance.fullscreen ? t("details.fullscreen") : `${instance.resolutionWidth} × ${instance.resolutionHeight}`}</dd></div><div><dt>{t("details.playtime")}</dt><dd>{formatDuration(instance.totalPlaySeconds)}</dd></div><div><dt>{t("details.favoriteServer")}</dt><dd>{instance.serverAddress ?? t("details.none")}</dd></div>{!horizon ? <div><dt>{t("details.graphics")}</dt><dd>{graphics ? `${graphicsBackendLabel(graphics)} · ${graphicsModeLabel(graphics.mode)}` : t("details.auto")}</dd></div> : null}</dl>{!horizon ? <GraphicsSummary decision={graphics} versionId={instance.versionId} /> : null}</section><aside className="panel"><Settings2 /><h3>{t("details.isolatedTitle")}</h3><p>{horizon ? t("details.isolatedHorizon") : t("details.isolated")}</p>{horizon ? <p className="muted">{t("details.nativeBundles")}</p> : null}<Button variant="secondary" onClick={() => setTab("backups")}>{t("details.protectWorlds")}</Button></aside></div> : null}
    {["mod", "native-mod", "resourcepack", "shader", "world", "screenshot"].includes(tab) ? <ContentPanel instance={instance} kind={tab as "mod" | "native-mod" | "resourcepack" | "shader" | "world" | "screenshot"} /> : null}
    {tab === "modules" && !horizon ? <><PerfBundlePanel instanceId={instance.id} /><ModulesPanel instance={instance} onSaved={() => void refreshInstances()} /></> : null}
    {tab === "backups" ? <BackupPanel instanceId={instance.id} /> : null}
    {tab === "logs" ? <LogPanel instanceId={instance.id} /> : null}
    {editing ? <InstanceForm existing={instance} onClose={() => setEditing(false)} onSaved={saved} /> : null}
    {exporting ? <ExportInstanceDialog instance={instance} onClose={() => setExporting(false)} /> : null}
    {repairing ? <RepairDialog instanceId={instance.id} horizon={horizon} onClose={() => setRepairing(false)} /> : null}
  </div>;
}
