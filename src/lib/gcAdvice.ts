import { effectiveJava, gcPresetInfo, javaUpgradeWarning, nextJavaFor, type JavaUpgradeWarning } from "@/lib/java";
import { defaultModules } from "@/types";
import type { GcPreset, GcResolution, GcScanReport, Instance } from "@/types";

export type GcAdvice = {
  key: string;
  current: GcPreset;
  recommended: GcPreset;
  java: number;
  javaUpgrade?: { target: number; warning: JavaUpgradeWarning | null };
  pauseMaxMs: number;
  gcTimePercent: number;
  reasons: string[];
  gain?: { pauseMaxMs: number; gcTimePercent: number };
};

const DISMISS_TTL = 7 * 24 * 60 * 60 * 1000;
const storageKey = (instanceId: string) => `xal-gc-dismiss:${instanceId}`;

export function dismissGcAdvice(instanceId: string, adviceKey: string): void {
  try {
    localStorage.setItem(storageKey(instanceId), JSON.stringify({ key: adviceKey, at: Date.now() }));
  } catch {
    // stockage local indisponible : le conseil réapparaîtra simplement
  }
}

export function isGcAdviceDismissed(instanceId: string, adviceKey: string): boolean {
  try {
    const raw = localStorage.getItem(storageKey(instanceId));
    if (!raw) return false;
    const parsed = JSON.parse(raw) as { key?: string; at?: number };
    if (parsed.key !== adviceKey || !parsed.at) return false;
    return Date.now() - parsed.at < DISMISS_TTL;
  } catch {
    return false;
  }
}

/**
 * Conseil GC actionnable : seulement après assez de collectes, avec une confiance
 * suffisante et une recommandation différente du preset courant. Si la version de
 * Java bloque le preset, `javaUpgrade` indique la LTS à installer.
 */
export function gcAdvice(instance: Instance, scan?: GcScanReport | null, resolution?: GcResolution | null): GcAdvice | null {
  if (!scan || scan.running || instance.loader === "horizon") return null;
  if (scan.samples < 5 || scan.confidence === "faible") return null;
  const modules = instance.modules ?? defaultModules;
  const configured = modules.performanceGc;
  const current: GcPreset = configured === "auto" ? (resolution?.resolved ?? configured) : configured;
  if (scan.recommendation === current) return null;
  const recommended = gcPresetInfo(scan.recommendation);
  const java = effectiveJava(instance);
  const target = java < recommended.minimumJava ? nextJavaFor(recommended.key, java, instance.versionId) : null;
  if (java < recommended.minimumJava && !target) return null;
  const key = `${configured}>${recommended.key}:${scan.updatedAt}`;
  if (isGcAdviceDismissed(instance.id, key)) return null;
  const gainRun = scan.history?.find((run) => run.preset === recommended.key && run.samples >= 5);
  return {
    key,
    current,
    recommended: recommended.key,
    java,
    javaUpgrade: target ? { target, warning: javaUpgradeWarning(instance.versionId, target) } : undefined,
    pauseMaxMs: scan.pauseMaxMs,
    gcTimePercent: scan.gcTimePercent,
    reasons: scan.reasons.slice(0, 3),
    gain: gainRun ? { pauseMaxMs: gainRun.pauseMaxMs, gcTimePercent: gainRun.gcTimePercent } : undefined,
  };
}
