import { useCallback, useEffect, useRef, useState } from "react";
import { useNavigate } from "react-router-dom";
import { openUrl } from "@tauri-apps/plugin-opener";
import { ArrowUp, ArrowUpDown, Check, Download, ExternalLink, Heart, KeyRound, PackageSearch, RefreshCw, Search, SlidersHorizontal } from "lucide-react";
import { ModPicker, MAX_REQUIRED_MODS } from "@/components/ModPicker";
import { ModpackFilters, activeFilterCount } from "@/components/ModpackFilters";
import { Button, EmptyState, Modal } from "@/components/UI";
import { api, errorMessage } from "@/lib/api";
import { formatDate, formatNumber } from "@/lib/format";
import { confirmCodeExecution, confirmHorizonModpack, confirmHorizonNative } from "@/lib/security";
import { useLauncher } from "@/state/LauncherContext";
import type { ContentEntry, ContentProvider, CrossProviderMatch, Instance, ModrinthVersion, PackContents, ProjectHit, SearchFilters, SearchIndex } from "@/types";

export type BrowserKind = "mod" | "native-mod" | "modpack" | "resourcepack" | "shader";

const PAGE_SIZE = 24;
const FILTERS_KEY = "xal-pack-filters";
const MODS_KEY = "xal-required-mods";

// Cache mémoire au niveau module : survit au démontage/remontage du composant.
// Évite de relancer l'analyse quand on ferme/rouvre le dialogue ou change d'onglet.
const PACK_CONTENTS_CACHE = new Map<string, PackContents>();
const PACK_INFLIGHT_PACKS = new Set<string>();
const PACK_CACHE_MAX = 4000;

export function resetPackContentsCache() {
  PACK_CONTENTS_CACHE.clear();
  PACK_INFLIGHT_PACKS.clear();
}

function prunePackCache() {
  let overflow = PACK_CONTENTS_CACHE.size - PACK_CACHE_MAX;
  if (overflow <= 0) return;
  for (const key of PACK_CONTENTS_CACHE.keys()) {
    if (overflow <= 0) break;
    PACK_CONTENTS_CACHE.delete(key);
    overflow -= 1;
  }
}

function readFilters(provider: ContentProvider): SearchFilters {
  try {
    const stored = localStorage.getItem(`${FILTERS_KEY}-${provider}`);
    if (!stored) return { categories: [] };
    const parsed = JSON.parse(stored) as SearchFilters;
    return {
      categories: Array.isArray(parsed.categories) ? parsed.categories.slice(0, 6) : [],
      environment: typeof parsed.environment === "string" ? parsed.environment : undefined,
      openSource: parsed.openSource === true ? true : undefined,
      minDownloads: typeof parsed.minDownloads === "number" && parsed.minDownloads > 0 ? parsed.minDownloads : undefined,
    };
  } catch {
    return { categories: [] };
  }
}

function readRequiredMods(): Record<string, ProjectHit[]> {
  try {
    const stored = localStorage.getItem(MODS_KEY);
    if (!stored) return {};
    const parsed = JSON.parse(stored) as Record<string, ProjectHit[]>;
    const result: Record<string, ProjectHit[]> = {};
    for (const [provider, mods] of Object.entries(parsed)) {
      if (Array.isArray(mods)) result[provider] = mods.slice(0, MAX_REQUIRED_MODS);
    }
    return result;
  } catch {
    return {};
  }
}
const sortOptions: { value: SearchIndex; label: string }[] = [
  { value: "relevance", label: "Pertinence" },
  { value: "downloads", label: "Téléchargements" },
  { value: "follows", label: "Suivis" },
  { value: "newest", label: "Nouveautés" },
  { value: "updated", label: "Dernière mise à jour" },
];

function projectUrl(project: ProjectHit): string {
  const source = project.provider ?? "modrinth";
  if (source === "curseforge") {
    const segment = project.projectType === "mod"
      ? "mc-mods"
      : project.projectType === "resourcepack"
        ? "texture-packs"
        : project.projectType === "shader"
          ? "shaders"
          : "modpacks";
    return `https://www.curseforge.com/minecraft/${segment}/${project.slug}`;
  }
  if (source === "horizon") return `https://playhorizon.dev/mods/${project.slug}`;
  return `https://modrinth.com/${project.projectType}/${project.slug}`;
}

function providerLabelFor(project: ProjectHit, fallback: ContentProvider): string {
  const source = project.provider ?? fallback;
  return source === "curseforge" ? "CurseForge" : source === "horizon" ? "Horizon" : "Modrinth";
}

function matchesProject(item: ContentEntry, project: ProjectHit, fallback: ContentProvider): boolean {
  const itemProvider = item.provider ?? "modrinth";
  const projectProvider = project.provider ?? fallback;
  return item.projectId === project.projectId && itemProvider === projectProvider;
}

function normalizeFileName(name: string): string {
  return name.replace(/\.disabled$/i, "").toLowerCase();
}

function installedProviderLabel(provider?: ContentProvider): string {
  return provider === "curseforge" ? "CurseForge" : provider === "modrinth" ? "Modrinth" : "un fichier local";
}

function prefersReducedMotion(): boolean {
  if (document.documentElement.classList.contains("reduce-motion")) return true;
  if (typeof window.matchMedia !== "function") return false;
  return window.matchMedia("(prefers-reduced-motion: reduce)").matches;
}

type Props = {
  kind: BrowserKind;
  instance?: Instance;
  installedContent?: ContentEntry[];
  onContentInstalled?: () => Promise<void>;
  onModpackInstalled?: (instance: Instance) => void;
};

const EMPTY_CONTENT: ContentEntry[] = [];
const EMPTY_MODS: ProjectHit[] = [];

export function ProjectBrowser({ kind, instance, installedContent = EMPTY_CONTENT, onContentInstalled, onModpackInstalled }: Props) {
  const { perform, notify } = useLauncher();
  const navigate = useNavigate();
  const [query, setQuery] = useState("");
  const [sort, setSort] = useState<SearchIndex>(() => {
    const stored = localStorage.getItem("xal-sort");
    return sortOptions.some((option) => option.value === stored) ? stored as SearchIndex : "relevance";
  });
  const [selectedProvider, setSelectedProvider] = useState<"modrinth" | "curseforge" | "horizon">(() => {
    const stored = localStorage.getItem("xal-provider");
    if (stored === "curseforge") return "curseforge";
    if (stored === "horizon" && kind === "modpack") return "horizon";
    return "modrinth";
  });
  const [curseforgeReady, setCurseforgeReady] = useState<boolean>();
  const [curseforgeChecking, setCurseforgeChecking] = useState(false);
  const [results, setResults] = useState<ProjectHit[]>([]);
  const [loading, setLoading] = useState(true);
  const [loadingMore, setLoadingMore] = useState(false);
  const [hasMore, setHasMore] = useState(false);
  const [installing, setInstalling] = useState<string>();
  const [selectedProject, setSelectedProject] = useState<ProjectHit>();
  const [versions, setVersions] = useState<ModrinthVersion[]>([]);
  const [crossMatches, setCrossMatches] = useState<CrossProviderMatch[]>([]);
  const [selectedVersionId, setSelectedVersionId] = useState("");
  const [versionsLoading, setVersionsLoading] = useState(false);
  const [showTop, setShowTop] = useState(false);
  const root = useRef<HTMLDivElement>(null);
  const scrollTopRef = useRef(0);
  const sentinel = useRef<HTMLDivElement>(null);
  const request = useRef(0);
  const provider: ContentProvider = instance?.loader === "horizon" ? "horizon" : selectedProvider;
  const [advancedOpen, setAdvancedOpen] = useState(false);
  const [filters, setFilters] = useState<SearchFilters>(() => readFilters(provider));
  const [filterVersion, setFilterVersion] = useState("");
  const [requiredMods, setRequiredMods] = useState<Record<string, ProjectHit[]>>(readRequiredMods);
  const [requireAll, setRequireAll] = useState(true);
  const [contents, setContents] = useState<Record<string, PackContents>>(() => {
    const initial: Record<string, PackContents> = {};
    for (const [key, value] of PACK_CONTENTS_CACHE) initial[key] = value;
    return initial;
  });
  const [scanning, setScanning] = useState<{ done: number; total: number }>();
  const [hydrated, setHydrated] = useState(false);
  const previousProvider = useRef(provider);
  const effectiveVersion = filterVersion || instance?.versionId;
  const activeFilters = activeFilterCount(filters) ? filters : undefined;
  const required = requiredMods[provider] ?? EMPTY_MODS;
  const packFilterActive = kind === "modpack" && required.length > 0;
  const providerLabel = provider === "horizon" ? "Horizon" : provider === "curseforge" ? "CurseForge" : "Modrinth";
  const installedEntries = installedContent.filter((item) => !item.legacy);
  const selectedVersion = versions.find((version) => version.id === selectedVersionId);
  const crossFor = (project: ProjectHit) => crossMatches.find((match) => match.projectId === project.projectId);
  const projectInstalled = (project: ProjectHit) => installedEntries.some((item) => matchesProject(item, project, provider)) || Boolean(crossFor(project));
  const crossVersionInstalled = (project: ProjectHit, version?: ModrinthVersion) => {
    const cross = crossFor(project);
    return Boolean(cross && version?.fileName && normalizeFileName(version.fileName) === normalizeFileName(cross.fileName));
  };
  const selectedCross = selectedProject ? crossFor(selectedProject) : undefined;
  const selectedVersionInstalled = Boolean(selectedProject && (installedEntries.some((item) => matchesProject(item, selectedProject, provider) && item.versionId === selectedVersionId) || crossVersionInstalled(selectedProject, selectedVersion)));
  const requiredIds = required.map((mod) => mod.projectId.toLowerCase());
  const matchCount = (projectId: string) => {
    const entry = contents[`${provider}:${projectId}`];
    if (!entry || entry.unavailable) return 0;
    const included = new Set(entry.projectIds.map((id) => id.toLowerCase()));
    return requiredIds.filter((id) => included.has(id)).length;
  };
  const visible = packFilterActive
    ? results.filter((project) => {
      const hits = matchCount(project.projectId);
      return requireAll ? hits === required.length : hits > 0;
    })
    : results;
  const analysedCount = results.filter((project) => contents[`${provider}:${project.projectId}`]).length;
  const unavailableCount = results.filter((project) => contents[`${provider}:${project.projectId}`]?.unavailable).length;
  const filtersActive = activeFilterCount(filters);

  useEffect(() => {
    if (provider !== "curseforge") {
      setCurseforgeReady(undefined);
      setCurseforgeChecking(false);
      return;
    }
    let cancelled = false;
    setCurseforgeChecking(true);
    api.curseforgeKeyStatus()
      .then((status) => {
        if (!cancelled) {
          setCurseforgeReady(status.configured);
          setCurseforgeChecking(false);
        }
      })
      .catch(() => {
        if (!cancelled) {
          setCurseforgeReady(false);
          setCurseforgeChecking(false);
        }
      });
    return () => { cancelled = true; };
  }, [provider]);

  useEffect(() => {
    if (!instance || kind === "modpack" || provider === "horizon") {
      setCrossMatches([]);
      return;
    }
    let cancelled = false;
    api.crossProviderMatches(instance.id, kind, provider)
      .then((matches) => { if (!cancelled) setCrossMatches(matches); })
      .catch(() => { if (!cancelled) setCrossMatches([]); });
    return () => { cancelled = true; };
  }, [instance, kind, provider, installedContent]);

  function chooseProvider(next: "modrinth" | "curseforge" | "horizon") {
    if (next === selectedProvider) return;
    localStorage.setItem("xal-provider", next);
    setSelectedProvider(next);
    setResults([]);
    setHasMore(false);
    setSelectedProject(undefined);
    setLoading(true);
  }

  const scroller = useCallback(() => (root.current?.closest(".content, .modal") as HTMLElement | null), []);
  const restoreScroll = useCallback(() => {
    const top = scrollTopRef.current;
    requestAnimationFrame(() => requestAnimationFrame(() => {
      const node = scroller();
      if (node && Math.abs(node.scrollTop - top) > 4) node.scrollTop = top;
    }));
  }, [scroller]);

  useEffect(() => {
    const node = scroller();
    if (!node) return;
    let frame = 0;
    const update = () => setShowTop(node.scrollTop > 320);
    const onScroll = () => {
      cancelAnimationFrame(frame);
      frame = requestAnimationFrame(() => {
        scrollTopRef.current = node.scrollTop;
        update();
      });
    };
    scrollTopRef.current = node.scrollTop;
    update();
    node.addEventListener("scroll", onScroll, { passive: true });
    return () => { node.removeEventListener("scroll", onScroll); cancelAnimationFrame(frame); };
  }, [scroller]);

  const loadPage = useCallback(async (offset: number, replace: boolean) => {
    const ticket = ++request.current;
    if (provider === "curseforge" && curseforgeReady !== true) {
      if (replace) setLoading(false);
      return;
    }
    if (replace) setLoading(true); else setLoadingMore(true);
    try {
      const page = provider === "horizon"
        ? await api.searchHorizon(query, kind, effectiveVersion ?? "26.3", instance?.loader ?? "horizon", offset, sort, activeFilters)
        : provider === "curseforge"
          ? await api.searchCurseforge(query, kind, effectiveVersion, instance?.loader, offset, sort, activeFilters)
          : await api.search(query, kind, effectiveVersion, instance?.loader, offset, sort, activeFilters);
      if (ticket !== request.current) return;
      setResults((items) => {
        if (replace) return page;
        const seen = new Set(items.map((item) => `${item.provider ?? provider}:${item.projectId}`));
        return [...items, ...page.filter((item) => !seen.has(`${item.provider ?? provider}:${item.projectId}`))];
      });
      setHasMore(page.length >= PAGE_SIZE);
    } catch (error) {
      if (ticket === request.current) notify(errorMessage(error), "error");
    } finally {
      if (ticket === request.current) { setLoading(false); setLoadingMore(false); }
    }
  }, [query, kind, effectiveVersion, instance?.loader, provider, sort, notify, curseforgeReady, activeFilters]);

  useEffect(() => {
    const timer = window.setTimeout(() => { void loadPage(0, true); }, query ? 350 : 0);
    return () => window.clearTimeout(timer);
  }, [loadPage, query]);

  useEffect(() => { localStorage.setItem("xal-sort", sort); }, [sort]);
  useEffect(() => { localStorage.setItem(`${FILTERS_KEY}-${provider}`, JSON.stringify(filters)); }, [filters, provider]);
  useEffect(() => { localStorage.setItem(MODS_KEY, JSON.stringify(requiredMods)); }, [requiredMods]);

  useEffect(() => {
    if (previousProvider.current === provider) return;
    previousProvider.current = provider;
    setFilters(readFilters(provider));
  }, [provider]);

  // Hydratation depuis le cache disque (backend) : réaffiche instantanément les
  // modpacks déjà analysés, y compris après un redémarrage complet de l'app.
  useEffect(() => {
    if (!packFilterActive) { setHydrated(true); return; }
    let cancelled = false;
    setHydrated(false);
    api.listPackContents(provider)
      .then((list) => {
        if (cancelled || !list.length) return;
        setContents((current) => {
          const next = { ...current };
          for (const item of list) {
            const key = `${item.provider}:${item.projectId}`;
            if (!PACK_CONTENTS_CACHE.has(key)) PACK_CONTENTS_CACHE.set(key, item);
            next[key] = item;
          }
          prunePackCache();
          return next;
        });
      })
      .catch(() => { /* cache absent : le scan prendra le relais */ })
      .finally(() => { if (!cancelled) setHydrated(true); });
    return () => { cancelled = true; };
  }, [packFilterActive, provider]);

  useEffect(() => {
    if (!packFilterActive) { setScanning(undefined); return; }
    if (!hydrated) return;
    const targets: string[] = [];
    const pendingKeys: string[] = [];
    for (const project of results) {
      const key = `${provider}:${project.projectId}`;
      if (PACK_CONTENTS_CACHE.has(key) || PACK_INFLIGHT_PACKS.has(key)) continue;
      PACK_INFLIGHT_PACKS.add(key);
      pendingKeys.push(key);
      targets.push(project.projectId);
    }
    if (!targets.length) {
      if (PACK_INFLIGHT_PACKS.size === 0) setScanning(undefined);
      return;
    }
    let cancelled = false;
    setScanning({ done: 0, total: targets.length });
    api.modpackContents(provider, targets)
      .then((list) => {
        for (const key of pendingKeys) PACK_INFLIGHT_PACKS.delete(key);
        for (const item of list) {
          const key = `${item.provider}:${item.projectId}`;
          PACK_CONTENTS_CACHE.set(key, item);
        }
        prunePackCache();
        setContents((current) => {
          const next = { ...current };
          for (const item of list) next[`${item.provider}:${item.projectId}`] = item;
          return next;
        });
      })
      .catch((cause) => {
        for (const key of pendingKeys) PACK_INFLIGHT_PACKS.delete(key);
        if (!cancelled) notify(errorMessage(cause), "error");
      })
      .finally(() => {
        if (PACK_INFLIGHT_PACKS.size === 0) setScanning(undefined);
      });
    return () => { cancelled = true; };
  }, [packFilterActive, results, provider, notify, hydrated]);

  useEffect(() => {
    const node = sentinel.current;
    if (!node || packFilterActive || loading || loadingMore || !hasMore) return;
    const observer = new IntersectionObserver((entries) => {
      if (entries[0]?.isIntersecting) void loadPage(results.length, false);
    }, { rootMargin: "320px" });
    observer.observe(node);
    return () => observer.disconnect();
  }, [hasMore, loading, loadingMore, results.length, loadPage, packFilterActive]);

  async function openVersions(project: ProjectHit) {
    if (kind === "modpack") {
      if (provider === "horizon") {
        if (!(await confirmHorizonModpack(`« ${project.title} »`))) return;
        setInstalling(project.projectId);
        const created = await perform(() => api.installHorizonModpack(project.projectId), `« ${project.title} » installé`);
        setInstalling(undefined);
        if (created) onModpackInstalled?.(created);
        return;
      }
      if (!(await confirmCodeExecution("Ce modpack"))) return;
      setInstalling(project.projectId);
      const created = await perform(() => provider === "curseforge" ? api.installCurseforgeModpack(project.projectId) : api.installModpack(project.projectId), `« ${project.title} » installé`);
      setInstalling(undefined);
      if (created) onModpackInstalled?.(created);
      return;
    }
    if (!instance) return;
    setSelectedProject(project);
    setVersions([]);
    setSelectedVersionId("");
    setVersionsLoading(true);
    try {
      const available = provider === "horizon"
        ? await api.horizonVersions(project.projectId, instance.id)
        : provider === "curseforge"
          ? await api.curseforgeVersions(project.projectId, instance.id)
          : await api.projectVersions(project.projectId, instance.id);
      setVersions(available);
      setSelectedVersionId(available[0]?.id ?? "");
    } catch (error) {
      notify(errorMessage(error), "error");
      setSelectedProject(undefined);
    } finally {
      setVersionsLoading(false);
    }
  }

  async function installSelected() {
    if (!instance || !selectedProject || !selectedVersionId) return;
    if (provider === "horizon" && kind === "native-mod" && !(await confirmHorizonNative(`« ${selectedProject.title} »`))) return;
    setInstalling(selectedProject.projectId);
    const result = await perform(
      () => provider === "horizon"
        ? api.installHorizonProject(selectedProject.projectId, instance.id, selectedVersionId)
        : provider === "curseforge"
          ? api.installCurseforgeProject(selectedProject.projectId, instance.id, selectedVersionId)
          : api.installProject(selectedProject.projectId, instance.id, selectedVersionId),
      `« ${selectedProject.title} » installé`,
    );
    setInstalling(undefined);
    if (result) {
      setSelectedProject(undefined);
      await onContentInstalled?.();
      restoreScroll();
    }
  }

  function closeVersions() {
    if (installing) return;
    setSelectedProject(undefined);
    restoreScroll();
  }

  function analyseMore() {
    if (loading || loadingMore || scanning || !hasMore) return;
    void loadPage(results.length, false);
  }

  const showSkeletons = loading && results.length === 0;

  return <div className="project-browser" ref={root}>
    <div className="browser-toolbar">
      <label className="search-field explorer-search"><Search size={20} /><input value={query} onChange={(event) => setQuery(event.target.value)} placeholder={`Rechercher ${kind === "mod" ? "des mods" : kind === "native-mod" ? "des mods natifs" : kind === "modpack" ? "des modpacks" : kind === "shader" ? "des shaders" : "des resource packs"}…`} /><kbd>{providerLabel}</kbd></label>
      <label className="sort-field" title="Trier les résultats"><ArrowUpDown size={16} /><select aria-label="Trier les résultats" value={sort} onChange={(event) => setSort(event.target.value as SearchIndex)}>{sortOptions.map((option) => <option value={option.value} key={option.value}>{provider === "curseforge" && option.value === "follows" ? "Popularité" : option.label}</option>)}</select></label>
    </div>
    {kind === "modpack" ? <div className="browser-advanced">
      <button type="button" className={`chip-toggle ${advancedOpen ? "active" : ""}`} aria-expanded={advancedOpen} onClick={() => setAdvancedOpen((value) => !value)}><SlidersHorizontal size={15} />Recherche avancée{filtersActive ? ` · ${filtersActive}` : ""}</button>
      {required.length ? <span className="provider-note">{required.length}/{MAX_REQUIRED_MODS} mods obligatoires · {requireAll ? "tous requis" : "au moins un"}</span> : null}
    </div> : null}
    {kind === "modpack" && advancedOpen ? <ModpackFilters provider={provider} version={filterVersion} onVersionChange={setFilterVersion} filters={filters} onChange={setFilters} /> : null}
    {kind === "modpack" && advancedOpen ? <ModPicker provider={provider} versionId={effectiveVersion} loader={instance?.loader} selected={required} requireAll={requireAll} onChange={(mods) => setRequiredMods((current) => ({ ...current, [provider]: mods }))} onRequireAllChange={setRequireAll} onNotify={notify} /> : null}
    {instance?.loader !== "horizon" ? <div className="browser-providers"><div className="segmented"><button className={provider === "modrinth" ? "active" : ""} onClick={() => chooseProvider("modrinth")}>Modrinth</button><button className={provider === "curseforge" ? "active" : ""} onClick={() => chooseProvider("curseforge")}>CurseForge</button>{kind === "modpack" ? <button className={provider === "horizon" ? "active" : ""} onClick={() => chooseProvider("horizon")}>Horizon</button> : null}</div>{provider === "curseforge" ? <span className="provider-note">Données et téléchargements fournis par l’API CurseForge</span> : provider === "horizon" ? <span className="provider-note">Registre Horizon · modpacks (.hpack)</span> : null}</div> : null}
    <div className="browser-compatibility">{kind === "modpack" ? "Chaque modpack créera une nouvelle instance isolée." : provider === "horizon" ? `Contenus Horizon compatibles avec Minecraft ${instance?.versionId ?? "26.3"}` : `Contenus compatibles avec Minecraft ${instance?.versionId} · ${instance?.loader}`}</div>
    {provider === "curseforge" && curseforgeChecking ? <div className="panel-loading"><RefreshCw className="spin" />Vérification de la clé CurseForge…</div> : provider === "curseforge" && curseforgeReady === false ? <EmptyState icon={<KeyRound size={32} />} title="Clé API CurseForge requise" description="Ajoutez votre clé personnelle dans les paramètres. Elle reste dans le Coffre d’identification Windows et n’est jamais partagée." action={<Button onClick={() => navigate("/settings")}>Configurer CurseForge</Button>} /> : showSkeletons ? <div className="project-grid">{Array.from({ length: 6 }, (_, index) => <div className="project-card skeleton" key={index} />)}</div> : results.length ? <>
      <div className="project-grid">{visible.map((project) => {
        const installed = projectInstalled(project);
        return <article className="project-card" key={`${project.provider ?? provider}-${project.projectId}`}>
          <button className="project-icon" onClick={() => void openUrl(projectUrl(project))} title={`Ouvrir sur ${providerLabelFor(project, provider)}`}>{project.iconUrl ? <img src={project.iconUrl} alt="" onError={(event) => { event.currentTarget.style.visibility = "hidden"; }} /> : <PackageSearch />}</button>
          <div className="project-info"><div className="project-title"><h3>{project.title}</h3>{installed ? <span className="provider-badge"><Check size={12} />Installé</span> : <span className="provider-badge">{providerLabelFor(project, provider)}</span>}<span>par {project.author}</span></div><p>{project.description}</p>{packFilterActive ? <div className="pack-match"><PackageSearch size={12} />{matchCount(project.projectId)}/{required.length} mods requis</div> : null}<div className="project-stats"><span><Download size={14} />{formatNumber(project.downloads)}</span><span><Heart size={14} />{formatNumber(project.follows)}</span><button onClick={() => void openUrl(projectUrl(project))}>Détails<ExternalLink size={13} /></button></div></div>
          <Button className="project-install" variant={installed ? "secondary" : "primary"} loading={installing === project.projectId && !selectedProject} disabled={kind !== "modpack" && !instance} onClick={() => void openVersions(project)}>{installed ? <Check size={16} /> : <Download size={16} />}{installed ? "Versions" : "Installer"}</Button>
        </article>;
      })}</div>
      {packFilterActive && !visible.length ? <div className="empty-filtered"><PackageSearch size={22} /><strong>Aucun modpack analysé ne correspond</strong><span>Analysez davantage de packs ou retirez un mod obligatoire.</span></div> : null}
      <div ref={sentinel} className="browser-sentinel" aria-hidden="true" />
      {loadingMore ? <div className="panel-loading"><RefreshCw className="spin" />Chargement de la suite…</div> : null}
      {!loadingMore && hasMore && !packFilterActive ? <div className="browser-more"><Button variant="secondary" onClick={() => void loadPage(results.length, false)}>Charger plus</Button></div> : null}
      {packFilterActive ? <div className="pack-scan"><span className="provider-note">{scanning ? `Analyse de ${scanning.total} pack${scanning.total > 1 ? "s" : ""}…` : `${analysedCount} pack${analysedCount > 1 ? "s" : ""} analysé${analysedCount > 1 ? "s" : ""} · ${visible.length} correspondant${visible.length > 1 ? "s" : ""}${unavailableCount ? ` · ${unavailableCount} non analysable${unavailableCount > 1 ? "s" : ""}` : ""}`}</span>{hasMore ? <Button variant="secondary" onClick={analyseMore} disabled={Boolean(scanning) || loadingMore}>Analyser {PAGE_SIZE} packs de plus</Button> : null}</div> : null}
      {showTop ? <div className="browser-top-slot"><button type="button" className="browser-top" title="Remonter en haut" aria-label="Remonter en haut" onClick={() => scroller()?.scrollTo({ top: 0, behavior: prefersReducedMotion() ? "auto" : "smooth" })}><ArrowUp size={17} />Remonter en haut</button></div> : null}
    </> : <EmptyState icon={<PackageSearch size={32} />} title="Aucun contenu compatible" description={provider === "horizon" ? (kind === "shader" ? "Aucun shader Horizon compatible avec les lignes d’API servies par ce build. Modifiez votre recherche." : kind === "native-mod" ? "Aucun mod natif Horizon compatible avec ce build. Les versions marquées cassées sont masquées." : "Aucun projet Horizon compatible avec Minecraft 26.3. Modifiez votre recherche.") : "Modifiez votre recherche ou utilisez une instance avec une autre version de Minecraft."} />}
    {selectedProject ? <Modal title={`Installer ${selectedProject.title}`} description="Choisissez la publication compatible avec cette instance." onClose={closeVersions}>
      {versionsLoading ? <div className="panel-loading">Chargement des versions…</div> : versions.length ? <>
        <label className="field field-full"><span>Version du contenu</span><select autoFocus value={selectedVersionId} onChange={(event) => setSelectedVersionId(event.target.value)} disabled={Boolean(installing)}>{versions.map((version) => <option key={version.id} value={version.id}>{version.versionNumber} · {version.versionType}{(installedContent.some((item) => matchesProject(item, selectedProject, provider) && item.versionId === version.id) || crossVersionInstalled(selectedProject, version)) ? " · installée" : ""}</option>)}</select></label>
        {selectedVersion ? <dl className="version-details"><div><dt>Nom</dt><dd>{selectedVersion.name}</dd></div><div><dt>Canal</dt><dd><span className={`version-channel ${selectedVersion.versionType}`}>{selectedVersion.versionType}</span></dd></div><div><dt>Publication</dt><dd>{formatDate(selectedVersion.datePublished)}</dd></div><div><dt>Minecraft</dt><dd>{selectedVersion.gameVersions.join(", ")}</dd></div><div><dt>Loaders</dt><dd>{selectedVersion.loaders.join(", ") || "Tous"}</dd></div></dl> : null}
        {selectedCross ? <p className="provider-note">Déjà installé depuis {installedProviderLabel(selectedCross.installedProvider)} ({selectedCross.fileName}). Une nouvelle installation remplacera ce fichier.</p> : null}

        {provider === "horizon" && kind === "native-mod" ? <p className="provider-note">Ce paquet natif .hmod sera installé dans horizon-native-mods. Il devra être compilé par un build natif Horizon avant de se charger.</p> : null}
      </> : <EmptyState icon={<PackageSearch />} title="Aucune version compatible" description="Ce projet ne propose aucune publication pour cette instance." />}
      <footer className="modal-footer"><Button variant="secondary" disabled={Boolean(installing)} onClick={closeVersions}>Annuler</Button><Button loading={installing === selectedProject.projectId} disabled={!selectedVersionId || versionsLoading || selectedVersionInstalled} onClick={() => void installSelected()}>{selectedVersionInstalled ? <Check size={16} /> : <Download size={16} />}{selectedVersionInstalled ? "Version installée" : projectInstalled(selectedProject) ? "Remplacer par cette version" : "Installer cette version"}</Button></footer>
    </Modal> : null}
  </div>;
}

