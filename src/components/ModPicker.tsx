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

function tokensOf(value: string): string[] {
  const normalized = normalize(value);
  return normalized ? normalized.split(" ").filter(Boolean) : [];
}

function wordMatch(query: string, project: ProjectHit): boolean {
  const queryTokens = tokensOf(query);
  if (!queryTokens.length) return true;
  const haystack = new Set(tokensOf(`${project.title} ${project.slug} ${project.author}`));
  return queryTokens.every((token) => haystack.has(token));
}

function relevanceRank(query: string, project: ProjectHit): number {
  const target = normalize(query);
  if (!target) return 0;
  const title = normalize(project.title);
  const slug = normalize(project.slug);
  let score = 0;
  if (slug === target) score += 100;
  if (title === target) score += 80;
  if (title.startsWith(target)) score += 40;
  if (normalize(project.author) === target) score += 20;
  if (title.includes(target)) score += 10;
  return score;
}

function dedupe(list: ProjectHit[]): ProjectHit[] {
  const seen = new Set<string>();
  const merged: ProjectHit[] = [];
  for (const item of list) {
    if (seen.has(item.projectId)) continue;
    seen.add(item.projectId);
    merged.push(item);
  }
  return merged;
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
    const timer = window.setTimeout(async () => {
      try {
        if (provider === "curseforge") {
          const [hits, bySlug] = await Promise.all([
            api.searchCurseforge(trimmed, "mod", versionId, loader, 0, "relevance").catch(() => [] as ProjectHit[]),
            api.searchCurseforgeBySlug(trimmed, "mod").catch(() => [] as ProjectHit[]),
          ]);
          if (cancelled) return;
          const relevant = dedupe([...bySlug, ...hits])
            .filter((project) => wordMatch(trimmed, project))
            .sort((left, right) => relevanceRank(trimmed, right) - relevanceRank(trimmed, left))
            .slice(0, 6);
          setResults(relevant);
          setError(undefined);
          setEmptyNote(relevant.length ? undefined : `CurseForge ne renvoie pas de correspondance pertinente pour « ${trimmed} ». Réessayez plus tard.`);
          return;
        }
        const hits = provider === "horizon"
          ? await api.searchHorizon(trimmed, "mod", versionId, loader, 0, "relevance")
          : await api.search(trimmed, "mod", versionId, loader, 0, "relevance");
        if (cancelled) return;
        setResults(hits.slice(0, 6));
        setError(undefined);
      } catch (cause) {
        if (!cancelled) { setResults([]); setError(errorMessage(cause)); }
      } finally {
        if (!cancelled) setLoading(false);
      }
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
