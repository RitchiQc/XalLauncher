import { useEffect, useState, type ReactNode } from "react";
import { Activity, Gauge, Save, ShieldAlert, SlidersHorizontal, Sparkles, Wand2 } from "lucide-react";
import { Button, Toggle } from "@/components/UI";
import { useI18n } from "@/i18n";
import { api } from "@/lib/api";
import { formatGcPercent, formatMilliseconds } from "@/lib/format";
import { inputFrom } from "@/lib/instanceInput";
import { effectiveJava, gcPresetInfo, gcPresets, nextJavaFor } from "@/lib/java";
import { useLauncher } from "@/state/LauncherContext";
import { defaultModules } from "@/types";
import type { GcScanReport, Instance, ModuleState } from "@/types";

const performanceOptions: { key: keyof ModuleState; label: string }[] = [
  { key: "performanceJvm", label: "Arguments JVM optimisés (GC + Aikar)" },
  { key: "performancePriority", label: "Priorité Windows élevée" },
  { key: "performanceEcoqos", label: "Désactiver EcoQoS / throttling" },
  { key: "performanceAffinity", label: "Affinité P-cores (CPU hybrides)" },
];

function ModuleCard({ icon, title, description, enabled, onToggle, children }: {
  icon: ReactNode; title: string; description: string; enabled: boolean;
  onToggle: (value: boolean) => void; children?: ReactNode;
}) {
  return <section className={enabled ? "module-card enabled" : "module-card"}>
    <header>{icon}<div><h3>{title}</h3><p>{description}</p></div><Toggle checked={enabled} onChange={onToggle} label="Activer" /></header>
    {children}
  </section>;
}

export function ModulesPanel({ instance, onSaved }: { instance: Instance; onSaved: () => void }) {
  const { perform, gcScans, gcResolutions, performanceResolutions, applyGcPreset } = useLauncher();
  const { t } = useI18n();
  const [modules, setModules] = useState<ModuleState>(instance.modules ?? defaultModules);
  const [storedScan, setStoredScan] = useState<GcScanReport | null>(null);

  useEffect(() => { setModules(instance.modules ?? defaultModules); }, [instance.modules]);
  useEffect(() => {
    let active = true;
    void api.readGcScan(instance.id)
      .then((scan) => { if (active) setStoredScan(scan); })
      .catch(() => { if (active) setStoredScan(null); });
    return () => { active = false; };
  }, [instance.id]);

  async function update(patch: Partial<ModuleState>) {
    const previous = modules;
    const next = { ...modules, ...patch };
    setModules(next);
    const result = await perform(() => api.updateInstance(instance.id, inputFrom(instance, next)), "Modules mis à jour");
    if (result) onSaved(); else setModules(previous);
  }

  const java = effectiveJava(instance);
  const scan = gcScans?.[instance.id] ?? storedScan;
  const resolution = gcResolutions?.[instance.id];
  const detected = performanceResolutions?.[instance.id];
  const autoMode = modules.performanceAuto;
  const showAuto = modules.performance && autoMode;
  const showOptions = modules.performance && !autoMode;
  function personalize() {
    void update({
      performanceAuto: false,
      performanceJvm: detected ? detected.jvm : true,
      performancePriority: detected ? detected.priority : false,
      performanceEcoqos: detected ? detected.ecoqos : false,
      performanceAffinity: detected ? detected.affinity : false,
      performanceGcScan: detected ? detected.gcScan : modules.performanceGcScan,
    });
  }
  function restoreAuto() {
    void update({ performanceAuto: true, performanceGc: "auto", performanceGcScan: true });
  }
  const effectiveGc = modules.performanceGc === "auto" ? (resolution?.resolved ?? "auto") : modules.performanceGc;
  const recommended = scan ? gcPresetInfo(scan.recommendation) : undefined;
  const canApplyRecommendation = Boolean(recommended && recommended.key !== effectiveGc && java >= recommended.minimumJava);
  const history = scan?.history ?? [];
  const bestRun = history.find((run) => run.samples >= 5 && run.confidence !== "faible");
  const bestPreset = scan?.bestPreset ?? bestRun?.preset;

  return <section className="content-section">
    <div className="section-toolbar"><div><h3>Modules de l’instance</h3><span className="muted">Appliqués au prochain lancement, aucun mod n’est installé automatiquement.</span></div><Save size={17} /></div>
    <div className="modules-grid">
      <ModuleCard icon={<Gauge />} title="Performance" description="Optimise Java et les réglages du jeu sans modifier les fichiers du modloader." enabled={modules.performance} onToggle={(value) => void update({ performance: value })}>
        {showAuto ? <div className="module-auto">
          <header><Wand2 size={15} /><strong>Réglages détectés automatiquement</strong>{detected ? <small>{detected.hybrid ? "CPU hybride" : "CPU homogène"}</small> : null}</header>
          {detected ? <ul className="module-auto-list">
            <li><span>Garbage Collector</span><strong>{gcPresetInfo(detected.gc).label}{detected.gcKey === "auto" ? " · automatique" : " · manuel"}</strong></li>
            <li><span>Arguments JVM (Aikar)</span><strong>{detected.jvm ? `activés · Java ${detected.javaMajor}` : "désactivés"}</strong></li>
            <li><span>Priorité Windows élevée</span><strong>{detected.priority ? "activée" : "désactivée"}</strong></li>
            <li><span>EcoQoS</span><strong>{detected.ecoqos ? "désactivé" : "inchangé"}</strong></li>
            <li><span>Affinité P-cores</span><strong>{detected.affinity ? `activée · ${detected.affinityCores ?? detected.logicalCores} P-cores / ${detected.logicalCores} threads` : detected.hybrid ? "désactivée · CPU hybride" : "désactivée · CPU homogène"}</strong></li>
            <li><span>Analyse GC</span><strong>{detected.gcScan ? "activée" : "désactivée"}</strong></li>
          </ul> : <p className="module-note">Analyse du PC en cours…</p>}
          {detected?.reasons.length ? <p className="module-note">{detected.reasons.join(" · ")}</p> : null}
          <Button variant="secondary" onClick={personalize}><SlidersHorizontal size={15} />Personnaliser</Button>
        </div> : null}
        {showOptions ? <div className="module-options">
          <div className="gc-options">
            {gcPresets.map((preset) => {
              const blocked = java < preset.minimumJava;
              return <Toggle
                key={preset.key}
                checked={modules.performanceGc === preset.key}
                onChange={() => { if (!blocked) void update({ performanceGc: preset.key }); }}
                label={preset.label}
                disabled={blocked}
                hint={blocked
                  ? `Java ${preset.minimumJava}+ requis`
                  : preset.key === "auto" && resolution
                    ? t("gc.autoResolved", { preset: gcPresetInfo(resolution.resolved).label })
                    : preset.hint}
              />;
            })}
          </div>
          {performanceOptions.map((option) => <Toggle key={option.key} checked={Boolean(modules[option.key])} onChange={(value) => void update({ [option.key]: value })} label={option.label} />)}
          <Toggle checked={modules.performanceGcScan} onChange={(value) => void update({ performanceGcScan: value })} label="Analyse GC en direct (journal JVM)" />
          {gcPresets.filter((preset) => java < preset.minimumJava).map((preset) => {
            const target = nextJavaFor(preset.key, java, instance.versionId);
            return target ? <button type="button" key={preset.key} className="gc-upgrade" onClick={() => void applyGcPreset(instance.id, preset.key, { javaMajor: target })}>{t("gc.module.upgrade", { preset: preset.label, java: target })}</button> : null;
          })}
          <Button variant="ghost" onClick={restoreAuto}><Wand2 size={15} />Revenir en automatique</Button>
        </div> : null}
        <span className="module-note">Le launcher ne modifie pas options.txt : vos réglages graphiques restent les vôtres. Seuls les arguments JVM, la priorité et l’affinité sont appliqués. Par défaut, tout est détecté d’après le PC : GC (ZGC générationnel avec Java 21+, 12 cœurs, 8 Go de heap et assez de RAM ; sinon Shenandoah si la JVM l’embarque ; sinon G1), priorité et EcoQoS sous Windows, affinité sur les seuls CPU hybrides (P-cores) ; un GC explicite dans vos arguments personnalisés reste prioritaire.</span>

        {modules.performance ? (scan && scan.samples > 0 ? <div id="gc-scan-card" className={scan.running ? "gc-scan running" : "gc-scan"}>
          <header><Activity size={15} /><strong>{scan.running ? "Analyse GC en direct" : "Dernière analyse GC"}</strong><small>{gcPresetInfo(scan.preset).label} · {scan.confidence}</small></header>
          <dl className="gc-metrics">
            <div><dt>Pauses</dt><dd>{formatMilliseconds(scan.pauseAvgMs)} moy. · {formatMilliseconds(scan.pauseMaxMs)} max</dd></div>
            <div><dt>Temps GC</dt><dd>{formatGcPercent(scan.gcTimePercent)}</dd></div>
            <div><dt>Heap</dt><dd>{Math.round(scan.heapUsedMb)} / {Math.round(scan.heapMaxMb || instance.memoryMax)} Mo</dd></div>
            <div><dt>Pauses mesurées</dt><dd>{scan.samples} · {Math.round(scan.elapsedSeconds)} s</dd></div>
          </dl>
          <p className="module-note">Recommandé : <strong>{recommended?.label}</strong> — {scan.reasons.join(" · ")}</p>
          {canApplyRecommendation && recommended ? <Button variant="secondary" onClick={() => void update({ performanceGc: recommended.key, performanceJvm: true })}>Appliquer {recommended.label}</Button> : null}
          {history.length > 1 ? <div className="gc-history">
            <span className="muted">Comparaison des sessions</span>
            {history.map((run) => {
              const info = gcPresetInfo(run.preset);
              const current = run.preset === effectiveGc;
              const best = run.preset === bestPreset;
              return <div key={`${run.preset}-${run.finishedAt}`} className={best ? "gc-history-row best" : "gc-history-row"}>
                <span>{info.label}{current ? " · actuel" : ""}</span>
                <small>{formatMilliseconds(run.pauseMaxMs)} max · {formatGcPercent(run.gcTimePercent)} · {new Date(run.finishedAt).toLocaleDateString()}</small>
                {current || run.samples < 5 || java < info.minimumJava ? null : <Button variant="ghost" className="gc-history-apply" onClick={() => void update({ performanceGc: run.preset, performanceJvm: true })}>Revenir à {info.label}</Button>}
              </div>;
            })}
          </div> : null}
        </div> : scan && scan.running ? <div className="gc-scan running"><header><Activity size={15} /><strong>Analyse GC en direct</strong></header><p className="module-note">Aucune pause GC mesurée pour l’instant en {gcPresetInfo(scan.preset).label}. Si cela persiste, vérifiez que <code>logs/xal-gc.log</code> se remplit puis relancez le jeu.</p></div> : <div className="gc-scan"><header><Activity size={15} /><strong>Analyse GC</strong></header><p className="module-note">Lancez le jeu : XalLauncher écrit un journal GC local (<code>xal-gc.log</code>) pour tous les collecteurs (G1, ZGC, Shenandoah), mesure les pauses et recommande un preset après quelques minutes. L’historique des sessions permet de comparer un changement de GC.</p></div>) : null}
      </ModuleCard>

      <ModuleCard icon={<Sparkles />} title="Branding XalLauncher" description="Panorama nébuleuse HD pré-calculé, splashs, icône de pack et titre de fenêtre XalLauncher." enabled={modules.branding} onToggle={(value) => void update({ branding: value })}>
        <span className="module-note">Activé par défaut. Désactivable à tout moment ; le pack est retiré des options du jeu.</span>
      </ModuleCard>

      <ModuleCard icon={<ShieldAlert />} title="Diagnostic de crash" description="Analyse automatiquement le journal après un arrêt anormal et propose des pistes." enabled={modules.crashDiagnosis} onToggle={(value) => void update({ crashDiagnosis: value })}>
        <span className="module-note">Passif : ne modifie aucun fichier du jeu.</span>
      </ModuleCard>

      <ModuleCard icon={<Save />} title="Sauvegarde automatique" description="Crée une sauvegarde ZIP des mondes avant chaque lancement." enabled={modules.autoBackup} onToggle={(value) => void update({ autoBackup: value })}>
        <span className="module-note">Les sauvegardes restent disponibles dans l’onglet Sauvegardes.</span>
      </ModuleCard>
    </div>
  </section>;
}
