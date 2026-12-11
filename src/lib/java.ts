import type { GcPreset } from "@/types";

export interface GcPresetInfo {
  key: GcPreset;
  label: string;
  hint: string;
  minimumJava: number;
}

export const gcPresets: GcPresetInfo[] = [
  { key: "g1", label: "G1", hint: "équilibré · recommandé", minimumJava: 8 },
  { key: "zgc", label: "ZGC", hint: "pauses minimales, plus de CPU", minimumJava: 15 },
  { key: "zgc_generational", label: "ZGC générationnel", hint: "défaut à partir de Java 23", minimumJava: 21 },
  { key: "shenandoah", label: "Shenandoah", hint: "pauses courtes · OpenJDK", minimumJava: 15 },
  { key: "shenandoah_generational", label: "Shenandoah générationnel", hint: "jeunes/anciens objets", minimumJava: 25 },
];

export function gcPresetInfo(key: GcPreset): GcPresetInfo {
  return gcPresets.find((preset) => preset.key === key) ?? gcPresets[0];
}

/** Java demandé par Minecraft quand l’instance est en mode Automatique. */
export function requiredJava(versionId: string): number {
  const release = /^1\.(\d+)(?:\.(\d+))?/.exec(versionId.trim());
  if (!release) return 21;
  const minor = Number(release[1]);
  const patch = Number(release[2] ?? 0);
  if (minor >= 21) return 21;
  if (minor === 20) return patch >= 5 ? 21 : 17;
  if (minor >= 18) return 17;
  if (minor === 17) return 16;
  return 8;
}

export function effectiveJava(instance: { javaMajor?: number; versionId: string }): number {
  return instance.javaMajor ?? requiredJava(instance.versionId);
}
