import { useEffect } from "react";
import { ChevronLeft, ChevronRight, Image } from "lucide-react";
import { Button, Modal } from "@/components/UI";
import { formatDate } from "@/lib/format";
import type { ContentEntry } from "@/types";

export function ScreenshotViewer({ items, fileName, paths, onChange, onClose }: {
  items: ContentEntry[];
  fileName: string;
  paths: Record<string, string>;
  onChange: (fileName: string) => void;
  onClose: () => void;
}) {
  const index = items.findIndex((item) => item.fileName === fileName);
  const item = index >= 0 ? items[index] : undefined;

  useEffect(() => { if (!item) onClose(); }, [item, onClose]);

  useEffect(() => {
    function onKey(event: KeyboardEvent) {
      if (event.key === "Escape") { event.preventDefault(); onClose(); return; }
      if (event.key === "ArrowLeft" && index > 0) { event.preventDefault(); onChange(items[index - 1].fileName); return; }
      if (event.key === "ArrowRight" && index < items.length - 1) { event.preventDefault(); onChange(items[index + 1].fileName); }
    }
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [index, items, onChange, onClose]);

  if (!item) return null;
  const source = paths[item.fileName];

  return <Modal title={item.fileName} description={formatDate(item.modifiedAt)} size="viewer" onClose={onClose}>
    <figure className="screenshot-viewer">
      {source ? <img src={source} alt={item.fileName} /> : <div className="screenshot-fallback"><Image size={28} /><span>Chargement de l’image…</span></div>}
    </figure>
    <div className="viewer-nav">
      <Button variant="secondary" onClick={() => onChange(items[index - 1].fileName)} disabled={index <= 0}><ChevronLeft size={16} />Précédente</Button>
      <span className="viewer-count">{index + 1} / {items.length}</span>
      <Button variant="secondary" onClick={() => onChange(items[index + 1].fileName)} disabled={index >= items.length - 1}>Suivante<ChevronRight size={16} /></Button>
    </div>
  </Modal>;
}