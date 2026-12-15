import { useState } from "react";
import { useNavigate } from "react-router-dom";
import { ArrowRight, ChevronDown, CircleStop, Clock3, CloudDownload, Library, Play, Plus, ShieldCheck, Sparkles, UserRound } from "lucide-react";
import { InstanceArtwork } from "@/components/InstanceArtwork";
import { Button, EmptyState, ProgressBar } from "@/components/UI";
import { useI18n } from "@/i18n";
import { avatarFallback, avatarUrl, formatDuration, handleAvatarError, loaderLabels } from "@/lib/format";
import { useLauncher } from "@/state/LauncherContext";

export function HomePage() {
  const { t } = useI18n();
  const { instances, activeInstance, activeAccount, activeInstanceId, setActiveInstanceId, running, startGame, stopGame, progress } = useLauncher();
  const [launching, setLaunching] = useState(false);
  const navigate = useNavigate();
  const isRunning = activeInstance ? running.has(activeInstance.id) : false;

  async function launch() {
    if (!activeInstance) return;
    setLaunching(true); await startGame(activeInstance.id); setLaunching(false);
  }

  if (!activeInstance) return <div className="page"><EmptyState icon={<Sparkles size={32} />} title={t("home.emptyTitle")} description={t("home.emptyDescription")} action={<Button onClick={() => navigate("/instances")}><Plus size={18} />{t("home.createFirst")}</Button>} /></div>;

  return <div className="page home-page">
    <section className="hero">
      <InstanceArtwork instance={activeInstance} />
      <div className="hero-play">
        <div className="instance-select-wrap"><select aria-label={t("home.activeInstance")} value={activeInstanceId} onChange={(event) => setActiveInstanceId(event.target.value)}>{instances.map((instance) => <option key={instance.id} value={instance.id}>{instance.name}</option>)}</select><ChevronDown size={16} /></div>
        {isRunning ? <Button variant="danger" className="play-button" onClick={() => void stopGame(activeInstance.id)}><CircleStop size={22} />{t("home.stop")}</Button> : <Button className="play-button" onClick={() => void launch()} loading={launching} disabled={!activeAccount}><Play size={22} fill="currentColor" />{t("home.play")}</Button>}
        {progress?.operation === "launch" ? <ProgressBar value={progress.total ? progress.current / progress.total * 100 : 0} label={progress.label} /> : null}
        {!activeAccount ? <button className="account-warning" onClick={() => navigate("/accounts")}><UserRound size={16} />{t("home.loginWarning")}<ArrowRight size={15} /></button> : <span className="playing-as"><img src={avatarUrl(activeAccount.id, 32)} data-fallback={avatarFallback(activeAccount.id, 32)} onError={handleAvatarError} alt="" />{t("home.playingAs", { name: activeAccount.name })}<ShieldCheck size={15} /></span>}
      </div>
    </section>

    <div className="home-grid">
      <section className="panel recent-panel"><header className="section-heading"><div><span className="eyebrow">{t("home.libraryEyebrow")}</span><h2>{t("home.resumeTitle")}</h2></div><Button variant="ghost" onClick={() => navigate("/instances")}>{t("home.showAll")}<ArrowRight size={16} /></Button></header>
        <div className="recent-list">{instances.slice(0, 3).map((instance) => <button key={instance.id} className={instance.id === activeInstance.id ? "recent-item active" : "recent-item"} onClick={() => setActiveInstanceId(instance.id)}>
          <span className="recent-color" style={{ background: instance.color }} /><span><strong>{instance.name}</strong><small>{loaderLabels[instance.loader]} · {instance.versionId}</small></span><span className="recent-time"><Clock3 size={14} />{formatDuration(instance.totalPlaySeconds)}</span><Play size={17} />
        </button>)}</div>
      </section>
      <aside className="panel quick-panel"><span className="eyebrow">{t("home.shortcutsEyebrow")}</span><h2>{t("home.shortcutsTitle")}</h2>
        <button onClick={() => navigate("/explore")}><CloudDownload /><span><strong>{t("home.discoverTitle")}</strong><small>{t("home.discoverHint")}</small></span><ArrowRight /></button>
        <button onClick={() => navigate("/instances")}><Library /><span><strong>{t("home.manageTitle")}</strong><small>{t("home.manageHint")}</small></span><ArrowRight /></button>
      </aside>
    </div>
  </div>;
}
