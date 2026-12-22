import { useState } from "react";
import { Activity, Gauge, X } from "lucide-react";
import { useLocation, useNavigate } from "react-router-dom";
import { Button } from "@/components/UI";
import { useI18n } from "@/i18n";
import { formatGcPercent, formatMilliseconds } from "@/lib/format";
import { dismissGcAdvice, gcAdvice } from "@/lib/gcAdvice";
import { gcPresetInfo } from "@/lib/java";
import { useLauncher } from "@/state/LauncherContext";
import type { GcResolution, GcScanReport, Instance } from "@/types";

function GcAdvice({ instance, scan, resolution, variant }: { instance: Instance; scan?: GcScanReport | null; resolution?: GcResolution | null; variant: "banner" | "card" }) {
  const { t } = useI18n();
  const { applyGcPreset } = useLauncher();
  const navigate = useNavigate();
  const [hidden, setHidden] = useState(false);
  const advice = gcAdvice(instance, scan, resolution);
  if (!advice || hidden) return null;
  const recommended = gcPresetInfo(advice.recommended);
  const current = gcPresetInfo(advice.current);
  const target = advice.javaUpgrade?.target;
  const headline = target
    ? t("gc.javaTitle", { preset: recommended.label, java: target, current: advice.java })
    : t("gc.title", { current: current.label, recommended: recommended.label });
  const body = t("gc.body", {
    pause: formatMilliseconds(advice.pauseMaxMs),
    gcTime: formatGcPercent(advice.gcTimePercent),
    preset: recommended.label,
  });
  const modules = instance.modules;
  function dismiss() {
    dismissGcAdvice(instance.id, advice!.key);
    setHidden(true);
  }
  return <section className={`gc-advice ${variant}`}>
    <header><Gauge size={18} /><div><strong>{headline}</strong><small>{body}</small></div><button type="button" className="icon-button" aria-label={t("common.close")} onClick={dismiss}><X size={16} /></button></header>
    {advice.gain ? <p className="gc-advice-gain">{t("gc.gain", { preset: recommended.label, pause: formatMilliseconds(advice.gain.pauseMaxMs), currentPause: formatMilliseconds(advice.pauseMaxMs) })}</p> : null}
    <ul className="gc-advice-reasons">{advice.reasons.map((reason) => <li key={reason}>{reason}</li>)}</ul>
    <p className="gc-advice-note">{target ? t("gc.noteJava", { java: target }) : t("gc.note")}</p>
    {!modules?.performance || (!modules?.performanceAuto && !modules?.performanceJvm) ? <p className="gc-advice-note">{t("gc.notePerformance")}</p> : null}
    <footer>
      <Button onClick={() => void applyGcPreset(instance.id, advice.recommended, target ? { javaMajor: target } : undefined)}>{target ? t("gc.applyJava", { java: target, preset: recommended.label }) : t("gc.apply", { preset: recommended.label })}</Button>
      <Button variant="secondary" onClick={() => navigate(`/instances/${instance.id}?tab=modules`)}><Activity size={16} />{t("gc.compare")}</Button>
      <Button variant="ghost" onClick={dismiss}>{t("gc.later")}</Button>
    </footer>
  </section>;
}

export function GcAdviceBanner() {
  const { activeInstance, gcScans, gcResolutions } = useLauncher();
  const location = useLocation();
  if (!activeInstance) return null;
  if (location.pathname.startsWith("/instances/")) return null;
  return <GcAdvice instance={activeInstance} scan={gcScans[activeInstance.id]} resolution={gcResolutions?.[activeInstance.id]} variant="banner" />;
}

export function GcAdviceCard({ instance, scan, resolution }: { instance: Instance; scan?: GcScanReport | null; resolution?: GcResolution | null }) {
  return <GcAdvice instance={instance} scan={scan} resolution={resolution} variant="card" />;
}
