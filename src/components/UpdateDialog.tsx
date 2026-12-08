import { Download, ExternalLink } from "lucide-react";
import { openUrl } from "@tauri-apps/plugin-opener";
import { Button, Modal, ProgressBar } from "@/components/UI";
import { formatDate } from "@/lib/format";
import { releaseNotes } from "@/lib/updates";
import { useLauncher } from "@/state/LauncherContext";

export function UpdateDialog() {
  const { availableUpdate, updatePrompt, updatePhase, updateProgress, running, updateStatus, installUpdate, dismissUpdatePrompt, skipAvailableUpdate } = useLauncher();
  if (!updatePrompt || !availableUpdate) return null;
  const busy = updatePhase !== "idle";
  const gameRunning = running.size > 0;
  const notes = releaseNotes(availableUpdate.body);
  const hint = updatePhase === "downloading"
    ? "Téléchargement en cours… XalLauncher va se fermer pour installer la mise à jour."
    : updatePhase === "installing"
      ? "Installation en cours… XalLauncher va redémarrer."
      : "Le paquet est vérifié par signature avant toute installation.";
  return <Modal
    title="Mise à jour disponible"
    description={`XalLauncher ${availableUpdate.currentVersion} → ${availableUpdate.version}${availableUpdate.date ? ` · ${formatDate(availableUpdate.date)}` : ""}`}
    onClose={() => { if (!busy) dismissUpdatePrompt(); }}
  >
    <div className="update-prompt">
      {notes ? <div className="update-notes" aria-label="Notes de version">{notes}</div> : <p className="muted">{updateStatus || "Une nouvelle version de XalLauncher est prête à être installée."}</p>}
      {gameRunning ? <p className="update-callout">Minecraft est en cours d’exécution. Fermez le jeu avant d’installer la mise à jour.</p> : null}
      {updateProgress !== undefined ? <ProgressBar value={updateProgress} label={updatePhase === "installing" ? "Installation" : "Téléchargement"} /> : null}
      <p className="update-meta">{hint}</p>
    </div>
    <footer className="modal-footer update-footer">
      <div className="update-footer-links">
        <Button variant="ghost" disabled={busy} onClick={() => void openUrl("https://github.com/RitchiQc/XalLauncher/releases/latest")}><ExternalLink size={15} />Notes de version</Button>
        <Button variant="ghost" disabled={busy} onClick={skipAvailableUpdate}>Ignorer cette version</Button>
      </div>
      <div className="update-footer-actions">
        <Button variant="secondary" disabled={busy} onClick={dismissUpdatePrompt}>Plus tard</Button>
        <Button loading={busy} disabled={gameRunning} onClick={() => void installUpdate()}><Download size={16} />{updatePhase === "idle" ? "Mettre à jour" : "Installation…"}</Button>
      </div>
    </footer>
  </Modal>;
}