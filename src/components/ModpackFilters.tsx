import { useEffect, useState } from "react";
import { Check, LoaderCircle, RotateCcw } from "lucide-react";
import { api } from "@/lib/api";
import type { ContentProvider, MinecraftVersion, ProjectCategory, SearchFilters } from "@/types";

export function emptyFilters(): SearchFilters {
  return { categories: [] };
}

export function activeFilterCount(filters: SearchFilters): number {
  return filters.categories.length
    + (filters.environment ? 1 : 0)
    + (filters.openSource ? 1 : 0)
    + (filters.minDownloads ? 1 : 0);
}

const environments = [
  { value: "", label: "Tous les environnements" },
  { value: "client_and_server", label: "Client et serveur" },
  { value: "client_only", label: "Client uniquement" },
  { value: "server_only", label: "Serveur uniquement" },
];

type Props = {
  provider: ContentProvider;
  version: string;
  onVersionChange: (version: string) => void;
  filters: SearchFilters;
  onChange: (filters: SearchFilters) => void;
};

export function ModpackFilters({ provider, version, onVersionChange, filters, onChange }: Props) {
  const [categories, setCategories] = useState<ProjectCategory[]>([]);
  const [versions, setVersions] = useState<MinecraftVersion[]>([]);
  const [loading, setLoading] = useState(false);
  const modrinth = provider === "modrinth";

  useEffect(() => {
    let cancelled = false;
    setLoading(true);
    api.categories(provider, "modpack")
      .then((list) => { if (!cancelled) setCategories(list.slice(0, 32)); })
      .catch(() => { if (!cancelled) setCategories([]); })
      .finally(() => { if (!cancelled) setLoading(false); });
    return () => { cancelled = true; };
  }, [provider]);

  useEffect(() => {
    let cancelled = false;
    api.versions()
      .then((list) => { if (!cancelled) setVersions(list.filter((item) => item.kind === "release").slice(0, 40)); })
      .catch(() => undefined);
    return () => { cancelled = true; };
  }, []);

  function toggleCategory(id: string) {
    const categories = filters.categories.includes(id)
      ? filters.categories.filter((value) => value !== id)
      : [...filters.categories, id].slice(0, 6);
    onChange({ ...filters, categories });
  }

  return <section className="advanced-panel" aria-label="Recherche avancée">
    <div className="advanced-row">
      <label className="field compact-field"><span>Version Minecraft</span><select value={version} onChange={(event) => onVersionChange(event.target.value)}><option value="">Toutes les versions</option>{versions.map((item) => <option key={item.id} value={item.id}>{item.id}</option>)}</select></label>
      {modrinth ? <>
        <label className="field compact-field"><span>Environnement</span><select value={filters.environment ?? ""} onChange={(event) => onChange({ ...filters, environment: event.target.value || undefined })}>{environments.map((option) => <option key={option.value} value={option.value}>{option.label}</option>)}</select></label>
        <label className="field compact-field"><span>Téléchargements min.</span><input type="number" min={0} step={1000} value={filters.minDownloads ?? ""} placeholder="0" onChange={(event) => onChange({ ...filters, minDownloads: event.target.value ? Math.max(0, Number(event.target.value)) : undefined })} /></label>
        <label className="check-row compact-check"><input type="checkbox" checked={Boolean(filters.openSource)} onChange={(event) => onChange({ ...filters, openSource: event.target.checked || undefined })} /><span><strong>Open source</strong><small>Projets dont le code est publié</small></span></label>
      </> : null}
    </div>
    <div className="chip-block">
      <span className="chip-label">Catégories{loading ? " · chargement…" : ""}</span>
      {loading ? <LoaderCircle className="spin" size={14} /> : <div className="chip-list">{categories.map((category) => {
        const active = filters.categories.includes(category.id);
        return <button type="button" key={category.id} className={`chip ${active ? "active" : ""}`} onClick={() => toggleCategory(category.id)}>{active ? <Check size={12} /> : null}{category.name}</button>;
      })}{!categories.length && !loading ? <span className="provider-note">Aucune catégorie disponible pour ce fournisseur.</span> : null}</div>}
    </div>
    <footer className="advanced-footer">
      <span className="provider-note">{modrinth ? "Catégories, environnement, licence et téléchargements filtrés par Modrinth." : "Les catégories sont filtrées par le fournisseur ; l’environnement et l’open source ne concernent que Modrinth."}</span>
      <button type="button" className="chip-reset" onClick={() => onChange(emptyFilters())}><RotateCcw size={13} />Réinitialiser</button>
    </footer>
  </section>;
}
