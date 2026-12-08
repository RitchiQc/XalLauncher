import { useEffect, useState } from "react";
import { Plus, Search, X } from "lucide-react";
import { api, errorMessage } from "@/lib/api";
import type { ContentProvider, Loader, ProjectHit } from "@/types";

export const MAX_REQUIRED_MODS = 10;

function normalize(value: string): string {
  return value
    .normalize("NFD")
    .replace(/[\u0300-\u036f]/g, "")
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, " ")
    .trim();
}

function isRelevant(query: string, project: ProjectHit): boolean {
  const needle = normalize(query);
  if (!needle) return true;
  const haystack = normalize(`${project.title} ${project.slug} ${project.author} ${project.description}`);
  return haystack.includes(needle);
}

type Props = {
  provider: ContentProvider;
  versionId?: string;
  loader?: Loader;
  selected: ProjectHit[];
  requireAll: boolean;
  onChange: (mods: ProjectHit[]) => void;
  onRequireAllChange: (value: boolean) => void;
  onNotify?: (message: string, kind?: "info" | "error") => void;
};

export function ModPicker({ provider, versionId, loader, selected, requireAll, onChange, onRequireAllChange, onNotify }: Props) {
  const [query, setQuery] = useState("");
  const [results, setResults] = useState<ProjectHit[]>([]);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string>();
  const [emptyNote, setEmptyNote] = useState<string>();

  useEffect(() => {
    const trimmed = query.trim();
    if (trimmed.length < 2) {
      setResults([]);
      setLoading(false);
      setEmptyNote(undefined);
      return;
    }
    let cancelled = false;
    setLoading(true);
    setEmptyNote(undefined);
    const timer = window.setTimeout(() => {
      const request = provider === "curseforge"
        ? api.searchCurseforge(trimmed, "mod", versionId, loader, 0, "relevance")
        : provider === "horizon"
          ? api.searchHorizon(trimmed, "mod", versionId, loader, 0, "relevance")
          : api.search(trimmed, "mod", versionId, loader, 0, "relevance");
      request
        .then(async (hits) => {
          if (cancelled) return;
          if (provider === "curseforge") {
            const relevant = hits.filter((project) => isRelevant(trimmed, project));
            if (relevant.length) {
              setResults(relevant.slice(0, 6));
              setError(undefined);
              return;
            }
            // L'API CurseForge ignore parfois searchFilter : repli sur la recherche exacte par slug.
            const fallback = await api.searchCurseforgeBySlug(trimmed, "mod").catch(() => []);
            if (cancelled) return;
            const filteredFallback = fallback.filter((project) => isRelevant(trimmed, project));
            const resolved = filteredFallback.length ? filteredFallback : fallback;
            if (resolved.length) {
              setResults(resolved.slice(0, 6));
              setError(undefined);
            } else {
              setResults([]);
              setError(undefined);
              setEmptyNote(`CurseForge ne renvoie pas de correspondance pertinente pour « ${trimmed} ». Réessayez plus tard.`);
            }
            return;
          }
          setResults(hits.slice(0, 6));
          setError(undefined);
        })
        .catch((cause) => { if (!cancelled) { setResults([]); setError(errorMessage(cause)); } })
        .finally(() => { if (!cancelled) setLoading(false); });
    }, 350);
    return () => { cancelled = true; window.clearTimeout(timer); };
  }, [query, provider, versionId, loader]);

  const full = selected.length >= MAX_REQUIRED_MODS;

  function add(project: ProjectHit) {
    if (full) {
      onNotify?.(`Maximum ${MAX_REQUIRED_MODS} mods obligatoires`, "info");
      return;
    }
    if (selected.some((item) => item.projectId === project.projectId)) return;
    onChange([...selected, project]);
  }

  return <section className="mod-picker" aria-label="Mods obligatoires">
    <header>
      <span className="chip-label">Mods obligatoires · {selected.length}/{MAX_REQUIRED_MODS}</span>
      <div className="segmented" role="group" aria-label="Mode de correspondance">
        <button type="button" className={requireAll ? "active" : ""} onClick={() => onRequireAllChange(true)}>Tous requis</button>
        <button type="button" className={requireAll ? "" : "active"} onClick={() => onRequireAllChange(false)}>Au moins un</button>
      </div>
    </header>
    {selected.length ? <div className="chip-list">{selected.map((mod) => <span className="chip active" key={mod.projectId}>{mod.iconUrl ? <img src={mod.iconUrl} alt="" /> : null}{mod.title}<button type="button" aria-label={`Retirer ${mod.title}`} onClick={() => onChange(selected.filter((item) => item.projectId !== mod.projectId))}><X size={12} /></button></span>)}</div> : null}
    <label className="search-field mod-search"><Search size={17} /><input value={query} onChange={(event) => setQuery(event.target.value)} placeholder="Rechercher un mod à exiger…" maxLength={80} disabled={full} /></label>
    {full ? <p className="provider-note">Plafond atteint : retirez un mod pour en ajouter un autre.</p> : null}
    {error ? <p className="provider-note">{error}</p> : null}
    {emptyNote ? <p className="provider-note">{emptyNote}</p> : null}
    {results.length ? <div className="mod-results">{results.map((project) => {
      const already = selected.some((item) => item.projectId === project.projectId);
      return <div className="mod-result" key={project.projectId}>
        <span>{project.title}<small>{project.author}</small></span>
        <button type="button" className={`chip-add ${already ? "active" : ""}`} disabled={already || full} onClick={() => add(project)} aria-label={`Ajouter ${project.title}`}>{already ? "Ajouté" : <><Plus size={12} />Ajouter</>}</button>
      </div>;
    })}</div> : loading ? <p className="provider-note">Recherche…</p> : null}
  </section>;
}
