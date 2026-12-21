import { t, type MessageKey } from "@/i18n";
import type { DetectedGraphicsMod, GraphicsDecision, GraphicsMode } from "@/types";

function translateOr(key: string, params?: Record<string, string>): string | undefined {
  const typed = key as MessageKey;
  const value = t(typed, params);
  return value === typed ? undefined : value;
}

export function graphicsModeLabel(mode: GraphicsMode): string {
  return translateOr(`details.graphics.${mode}`) ?? mode;
}

export function graphicsBackendLabel(decision: GraphicsDecision): string {
  return decision.backend === "vulkan" ? "Vulkan" : "OpenGL";
}

function modsFor(decision: GraphicsDecision, modClass: DetectedGraphicsMod["class"]): string {
  return decision.detected
    .filter((item) => item.class === modClass)
    .map((item) => item.name)
    .join(", ");
}

function modsParam(decision: GraphicsDecision, code: string): string {
  if (code.includes("gl_only")) return modsFor(decision, "glOnly");
  if (code.includes("needs_patch")) return modsFor(decision, "needsPatch");
  return "";
}

/** Traduit un code de raison renvoyé par le backend (`auto.gl_only_mods`, …). */
export function graphicsReason(decision: GraphicsDecision, code: string): string {
  return translateOr(`graphics.reason.${code}`, { mods: modsParam(decision, code) }) ?? code;
}

/** Traduit un avertissement pré-lancement renvoyé par le backend. */
export function graphicsWarning(decision: GraphicsDecision, code: string, versionId: string): string {
  return translateOr(`graphics.warning.${code}`, {
    mods: modsParam(decision, code),
    version: versionId,
  }) ?? code;
}

/** Message complet affiché avant le lancement lorsque la décision comporte des avertissements. */
export function graphicsWarningMessage(decision: GraphicsDecision, versionId: string): string {
  return decision.warnings.map((code) => graphicsWarning(decision, code, versionId)).join("\n");
}

export function graphicsClassLabel(modClass: DetectedGraphicsMod["class"]): string {
  return translateOr(`graphics.class.${modClass}`) ?? modClass;
}
