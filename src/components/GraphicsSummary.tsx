import { graphicsClassLabel, graphicsReason } from "@/lib/graphics";
import type { GraphicsDecision } from "@/types";

/** Détail du choix de moteur graphique : raisons et mods détectés. */
export function GraphicsSummary({ decision }: { decision?: GraphicsDecision }) {
  if (!decision) return null;
  const lines = decision.reasons.map((code) => graphicsReason(decision, code));
  return <div className="muted">
    {lines.map((line) => <p key={line}>{line}</p>)}
    {decision.detected.length ? (
      <p>{decision.detected.map((item) => `${item.name} ${item.version} — ${graphicsClassLabel(item.class)}`).join(" · ")}</p>
    ) : null}
  </div>;
}
