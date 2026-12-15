import { useEffect, useState } from "react";
import { useNavigate, useParams, useSearchParams } from "react-router-dom";
import { open } from "@tauri-apps/plugin-dialog";
import { ArrowLeft, Box, CircleStop, Cpu, Download, FolderOpen, Globe2, Image, Layers, Package, Pencil, Play, Puzzle, RotateCcw, Save, Settings2, Sparkles, Terminal, Wrench } from "lucide-react";
import { BackupPanel } from "@/components/BackupPanel";
import { ContentPanel } from "@/components/ContentPanel";
import { ExportInstanceDialog } from "@/components/ExportInstanceDialog";
import { GcAdviceCard } from "@/components/GcAdvisor";
import { InstanceArtwork } from "@/components/InstanceArtwork";
import { InstanceForm } from "@/components/InstanceForm";
import { LogPanel } from "@/components/LogPanel";
import { ModulesPanel } from "@/components/ModulesPanel";
import { RepairDialog } from "@/components/RepairDialog";
import { Button, ProgressBar } from "@/components/UI";
import { useI18n } from "@/i18n";
import { api } from "@/lib/api";
import { confirmAction } from "@/lib/dialog";
import { formatDuration } from "@/lib/format";
import { useLauncher } from "@/state/LauncherContext";
import type { Instance } from "@/types";

const tabs = [
  { id: "overview", label: "Vue d’ensemble", icon: Box },
  { id: "mod", label: "Mods", icon: Package },
  { id: "native-mod", label: "Mods natifs", icon: Cpu },
  { id: "resourcepack", label: "Resource packs", icon: Layers },
  { id: "shader", label: "Shaders", icon: Sparkles },
  { id: "world", label: "Mondes", icon: Globe2 },
  { id: "screenshot", label: "Captures", icon: Image },
  { id: "modules", label: "Modules", icon: Puzzle },
  { id: "backups", label: "Sauvegardes", icon: Save },
  { id: "logs", label: "Journaux", icon: Terminal },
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
  const instance = instances.find((item) => item.id === id);
  if (!instance) return <div className="page"><h1>Instance introuvable</h1><Button onClick={() => navigate("/instances")}>Retour à la bibliothèque</Button></div>;
  const isRunning = running.has(instance.id);
  const horizon = instance.loader === "horizon";
  const visibleTabs = tabs.filter((item) => item.id === "native-mod" ? horizon : item.id === "modules" ? !horizon : true);

  async function launch() {
    if (!instance) return;
    setLaunching(true); await startGame(instance.id); setLaunching(false);
  }
  async function changeIcon() {
    if (!instance) return;
    const selection = await open({ multiple: false, filters: [{ name: "Images", extensions: ["png", "jpg", "jpeg", "webp"] }] });
    if (!selection || Array.isArray(selection)) return;
    const result = await perform(() => api.setInstanceIcon(instance.id, selection), "Image de l'instance mise à jour");
    if (result) await refreshInstances();
  }
  async function resetIcon() {
    if (!instance) return;
    if (!(await confirmAction("Réinitialiser l'image de cette instance ?", "Image de l'instance", "info"))) return;
    const result = await perform(() => api.setInstanceIcon(instance.id, null), "Image réinitialisée");
    if (result) await refreshInstances();
  }
  function saved(updated: Instance) {
    void refreshInstances(); setEditing(false); setActiveInstanceId(updated.id);
  }

  return <div className="page instance-details">
    <button className="back-link" onClick={() => navigate("/instances")}><ArrowLeft size={16} />Bibliothèque</button>
    <section className="instance-detail-hero"><InstanceArtwork instance={instance} compact /><div className="detail-actions">
      <Button variant="secondary" onClick={() => setEditing(true)}><Pencil size={17} />Modifier</Button>
      <Button variant="secondary" onClick={() => setExporting(true)}><Download size={17} />Exporter</Button>
      <Button variant="secondary" onClick={() => setRepairing(true)}><Wrench size={17} />{t("repair.button")}</Button>
      <Button variant="secondary" className="icon-button" title="Ouvrir le dossier" onClick={() => void perform(() => api.openFolder(instance.id))}><FolderOpen size={19} /></Button>
      <Button variant="secondary" className="icon-button" title="Changer l'image de l'instance" onClick={() => void changeIcon()}><Image size={19} /></Button>
      {instance.iconFile || instance.iconUrl ? <Button variant="secondary" className="icon-button" title="Réinitialiser l'image" onClick={() => void resetIcon()}><RotateCcw size={18} /></Button> : null}
      {isRunning ? <Button variant="danger" onClick={() => void stopGame(instance.id)}><CircleStop size={19} />Arrêter</Button> : <Button onClick={() => void launch()} loading={launching}><Play size={19} fill="currentColor" />Jouer</Button>}
    </div></section>
    {progress?.operation === "launch" ? <ProgressBar label={progress.label} value={progress.total ? progress.current / progress.total * 100 : 0} /> : null}
    <GcAdviceCard instance={instance} scan={gcScans[instance.id]} />
    <nav className="detail-tabs" aria-label="Contenu de l’instance">{visibleTabs.map((item) => <button key={item.id} className={tab === item.id ? "active" : ""} onClick={() => setTab(item.id)}><item.icon size={16} />{item.label}</button>)}</nav>
    {tab === "overview" ? <div className="overview-grid"><section className="panel"><span className="eyebrow">Configuration</span><h2>Prête pour l’aventure</h2><dl className="instance-specs"><div><dt>Minecraft</dt><dd>{instance.versionId}</dd></div><div><dt>{horizon ? "Moteur" : "Modloader"}</dt><dd>{horizon ? `Horizon${instance.loaderVersion ? ` · ${instance.loaderVersion}` : ""}` : `${instance.loader}${instance.loaderVersion ? ` · ${instance.loaderVersion}` : ""}`}</dd></div>{horizon ? <div><dt>Préparation</dt><dd>JDK 25 Temurin · ressources 26.3</dd></div> : <><div><dt>Mémoire</dt><dd>{instance.memoryMin} Mo — {instance.memoryMax} Mo</dd></div><div><dt>Java</dt><dd>{instance.javaMajor ? `Java ${instance.javaMajor}` : "Automatique"}</dd></div></>}<div><dt>Résolution</dt><dd>{instance.fullscreen ? "Plein écran" : `${instance.resolutionWidth} × ${instance.resolutionHeight}`}</dd></div><div><dt>Temps de jeu</dt><dd>{formatDuration(instance.totalPlaySeconds)}</dd></div><div><dt>Serveur favori</dt><dd>{instance.serverAddress ?? "Aucun"}</dd></div></dl></section><aside className="panel"><Settings2 /><h3>Environnement isolé</h3><p>{horizon ? "Les mods Horizon (.hmod), mondes, packs et captures de cette instance sont isolés des autres installations." : "Les mods, mondes, captures et réglages de cette instance sont stockés séparément des autres installations."}</p>{horizon ? <p className="muted">Les mods natifs Horizon sont installés en bundles ; un build natif Horizon est requis pour les charger.</p> : null}<Button variant="secondary" onClick={() => setTab("backups")}>Protéger mes mondes</Button></aside></div> : null}
    {["mod", "native-mod", "resourcepack", "shader", "world", "screenshot"].includes(tab) ? <ContentPanel instance={instance} kind={tab as "mod" | "native-mod" | "resourcepack" | "shader" | "world" | "screenshot"} /> : null}
    {tab === "modules" && !horizon ? <ModulesPanel instance={instance} onSaved={() => void refreshInstances()} /> : null}
    {tab === "backups" ? <BackupPanel instanceId={instance.id} /> : null}
    {tab === "logs" ? <LogPanel instanceId={instance.id} /> : null}
    {editing ? <InstanceForm existing={instance} onClose={() => setEditing(false)} onSaved={saved} /> : null}
    {exporting ? <ExportInstanceDialog instance={instance} onClose={() => setExporting(false)} /> : null}
    {repairing ? <RepairDialog instanceId={instance.id} horizon={horizon} onClose={() => setRepairing(false)} /> : null}
  </div>;
}
