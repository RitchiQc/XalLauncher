import { graphicsClassLabel, graphicsReason, graphicsWarning } from "@/lib/graphics";
import type { GraphicsDecision } from "@/types";

/** Détail du choix de moteur graphique : raisons, avertissements et mods détectés. */
export function GraphicsSummary({ decision, versionId = "" }: { decision?: GraphicsDecision; versionId?: string }) {
  if (!decision) return null;
  const lines = decision.reasons.map((code) => graphicsReason(decision, code));
  const warnings = decision.warnings.map((code) => graphicsWarning(decision, code, versionId));
  return <div className="muted">
    {lines.map((line) => <p key={line}>{line}</p>)}
    {warnings.map((line) => <p key={line} className="warning">{line}</p>)}
    {decision.detected.length ? (
      <p>{decision.detected.map((item) => `${item.name} ${item.version} — ${graphicsClassLabel(item.class)}`).join(" · ")}</p>
    ) : null}
  </div>;
}
