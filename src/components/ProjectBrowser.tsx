import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { useNavigate } from "react-router-dom";
import { openUrl } from "@tauri-apps/plugin-opener";
import { AlertTriangle, ArrowUp, ArrowUpDown, Check, Download, ExternalLink, Heart, KeyRound, Lock, PackageSearch, RefreshCw, Search, SlidersHorizontal, X } from "lucide-react";
import { ModPicker, MAX_REQUIRED_MODS } from "@/components/ModPicker";
import { ModpackFilters, activeFilterCount } from "@/components/ModpackFilters";
import { Button, EmptyState, Modal } from "@/components/UI";
import { api, errorMessage } from "@/lib/api";
import { formatDate, formatNumber } from "@/lib/format";
import { confirmCodeExecution, confirmHorizonModpack, confirmHorizonNative } from "@/lib/security";
import { useLauncher } from "@/state/LauncherContext";
import type { BlockedMod, ContentEntry, ContentProvider, CrossProviderMatch, CurseforgePackPreflight, Instance, ModrinthVersion, PackContents, ProjectHit, SearchFilters, SearchIndex } from "@/types";

export type BrowserKind = "mod" | "native-mod" | "modpack" | "resourcepack" | "shader";

const PAGE_SIZE = 24;
// Budget de la recherche automatique des correspondants (nombre de pages).
// CurseForge est limité par son quota et analysé en série.
const AUTO_SCAN_PAGES: Record<ContentProvider, number> = { modrinth: 20, curseforge: 10, horizon: 20 };
const SCAN_CHUNK = 24;
const FILTERS_KEY = "xal-pack-filters";
const MODS_KEY = "xal-required-mods";
const SEARCH_CACHE_MAX = 8;

// Cache mémoire au niveau module : survit au démontage/remontage du composant.
// Évite de relancer l'analyse quand on ferme/rouvre le dialogue ou change d'onglet.
const PACK_CONTENTS_CACHE = new Map<string, PackContents>();
const PACK_INFLIGHT_PACKS = new Set<string>();
const PACK_CACHE_MAX = 4000;

// Liste de résultats mémorisée par signature de recherche : revenir sur un tri,
// une catégorie ou un fournisseur déjà consulté restaure toutes les pages déjà
// chargées au lieu de retomber sur les 24 premiers packs.
type SearchSnapshot = { results: ProjectHit[]; pages: number; hasMore: boolean };
const SEARCH_CACHE = new Map<string, SearchSnapshot>();

export function resetPackContentsCache() {
  PACK_CONTENTS_CACHE.clear();
  PACK_INFLIGHT_PACKS.clear();
  SEARCH_CACHE.clear();
}

function pruneSearchCache() {
  while (SEARCH_CACHE.size > SEARCH_CACHE_MAX) {
    const oldest = SEARCH_CACHE.keys().next();
    if (oldest.done) return;
    SEARCH_CACHE.delete(oldest.value);
  }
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

type PackState = "pending" | "matched" | "unmatched" | "blocked" | "unavailable";
type PackRow = { project: ProjectHit; state: PackState; hits: number; reason?: string; reasonKind?: string; blockedMods: BlockedMod[] };

function reasonLabel(kind?: string): string {
  switch (kind) {
    case "too_large":
      return "Archive trop volumineuse";
    case "quota":
      return "Limite de débit CurseForge";
    case "restricted":
      return "Bloqué par l’auteur";
    default:
      return "Erreur d’analyse";
  }
}

function packStatusLabel(row: PackRow, required: number, requireAll: boolean): string {
  if (row.state === "pending") return "Analyse du manifeste…";
  if (row.state === "matched") return `${row.hits}/${required} mods requis`;
  if (row.state === "blocked") return "Bloqué par l’auteur";
  if (row.state === "unavailable") return reasonLabel(row.reasonKind);
  return requireAll ? "Il manque des mods requis" : "Ne contient aucun mod requis";
}

function summarizeFailures(rows: PackRow[]): { label: string; count: number }[] {
  const counts = new Map<string, number>();
  for (const row of rows) {
    if (row.state !== "unavailable" && row.state !== "blocked") continue;
    const label = reasonLabel(row.reasonKind);
    counts.set(label, (counts.get(label) ?? 0) + 1);
  }
  return [...counts.entries()]
    .map(([label, count]) => ({ label, count }))
    .sort((left, right) => right.count - left.count);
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
  const [pages, setPages] = useState(0);
  const [loading, setLoading] = useState(true);
  const [loadingMore, setLoadingMore] = useState(false);
  const [hasMore, setHasMore] = useState(false);
  const [retryToken, setRetryToken] = useState(0);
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
  const resultsRef = useRef<ProjectHit[]>([]);
  const pagesRef = useRef(0);
  const loadPageRef = useRef<(offset: number, replace: boolean) => Promise<void>>(async () => undefined);
  const curseforgeReadyRef = useRef<boolean | undefined>(undefined);
  const signatureRef = useRef("");
  const scanId = useRef(0);
  const provider: ContentProvider = instance?.loader === "horizon" ? "horizon" : selectedProvider;
  const [advancedOpen, setAdvancedOpen] = useState(false);
  const [filters, setFilters] = useState<SearchFilters>(() => readFilters(provider));
  const [filterVersion, setFilterVersion] = useState("");
  const [requiredMods, setRequiredMods] = useState<Record<string, ProjectHit[]>>(readRequiredMods);
  const [requireAll, setRequireAll] = useState(true);
  const [onlyMatches, setOnlyMatches] = useState(() => localStorage.getItem("xal-only-matches") === "1");
  const [manualOnly, setManualOnly] = useState(() => localStorage.getItem("xal-only-matches-manual") === "1");
  const [autoStopped, setAutoStopped] = useState(false);
  const [autoExtraPages, setAutoExtraPages] = useState(0);
  const [contents, setContents] = useState<Record<string, PackContents>>(() => {
    const initial: Record<string, PackContents> = {};
    for (const [key, value] of PACK_CONTENTS_CACHE) initial[key] = value;
    return initial;
  });
  const [scanning, setScanning] = useState<{ done: number; total: number }>();
  const [preflight, setPreflight] = useState<{ project: ProjectHit; data: CurseforgePackPreflight }>();
  const [skipped, setSkipped] = useState<{ project: ProjectHit; instance: Instance; mods: BlockedMod[]; recovered: BlockedMod[] }>();
  const [hydrated, setHydrated] = useState(false);
  const previousProvider = useRef(provider);
  const effectiveVersion = filterVersion || instance?.versionId;
  const filtersKey = JSON.stringify(filters);
  // Identité stable tant que le contenu des filtres est identique : évite de
  // relancer la première page à chaque rendu du composant.
  const activeFilters = useMemo(() => (activeFilterCount(filters) ? { ...filters } : undefined), [filtersKey]);
  const signature = useMemo(
    () => [provider, kind, effectiveVersion ?? "", sort, query.trim(), JSON.stringify(activeFilters ?? null)].join("|"),
    [provider, kind, effectiveVersion, sort, query, activeFilters],
  );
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
  // Toutes les cartes restent affichées : un pack non encore analysé ou non
  // analysable n'est plus confondu avec un pack qui ne correspond pas.
  const rows: PackRow[] = results.map((project) => {
    const entry = contents[`${provider}:${project.projectId}`];
    const hits = matchCount(project.projectId);
    const state: PackState = !packFilterActive
      ? "matched"
      : !entry
        ? "pending"
        : entry.unavailable
          ? (entry.unavailableKind === "restricted" ? "blocked" : "unavailable")
          : (requireAll ? hits === required.length : hits > 0) ? "matched" : "unmatched";
    return {
      project,
      state,
      hits,
      reason: entry?.unavailable,
      reasonKind: entry?.unavailableKind,
      blockedMods: entry?.blockedMods ?? [],
    };
  });
  const matchedRows = rows.filter((row) => row.state === "matched");
  const otherRows = rows.filter((row) => row.state !== "matched");
  const matchedCount = matchedRows.length;
  const pendingCount = rows.filter((row) => row.state === "pending").length;
  const unavailableCount = rows.filter((row) => row.state === "unavailable" || row.state === "blocked").length;
  const analysedCount = rows.length - pendingCount - unavailableCount;
  const failureSummary = summarizeFailures(rows);
  const filtersActive = activeFilterCount(filters);
  const autoBudget = (AUTO_SCAN_PAGES[provider] ?? 20) + autoExtraPages;
  const autoActive = packFilterActive && onlyMatches && !autoStopped;
  const autoRunning = autoActive && hasMore && pages < autoBudget;
  const autoBudgetReached = packFilterActive && onlyMatches && hasMore && pages >= autoBudget;
  const extendAutoSearch = () => {
    if (autoBudgetReached) setAutoExtraPages((value) => value + (AUTO_SCAN_PAGES[provider] ?? 20));
    setAutoStopped(false);
  };

  useEffect(() => { signatureRef.current = signature; }, [signature]);

  useEffect(() => {
    if (provider !== "curseforge") {
      curseforgeReadyRef.current = undefined;
      setCurseforgeReady(undefined);
      setCurseforgeChecking(false);
      return;
    }
    let cancelled = false;
    setCurseforgeChecking(true);
    api.curseforgeKeyStatus()
      .then((status) => {
        if (cancelled) return;
        curseforgeReadyRef.current = status.configured;
        setCurseforgeReady(status.configured);
        setCurseforgeChecking(false);
        // La première page a été court-circuitée tant que la clé était inconnue :
        // on la charge dès que la clé est confirmée.
        if (status.configured && !SEARCH_CACHE.has(signatureRef.current)) void loadPageRef.current(0, true);
      })
      .catch(() => {
        if (cancelled) return;
        curseforgeReadyRef.current = false;
        setCurseforgeReady(false);
        setCurseforgeChecking(false);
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
    resultsRef.current = [];
    pagesRef.current = 0;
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

  const fetchPage = useCallback((offset: number) => (provider === "horizon"
    ? api.searchHorizon(query, kind, effectiveVersion ?? "26.3", instance?.loader ?? "horizon", offset, sort, activeFilters)
    : provider === "curseforge"
      ? api.searchCurseforge(query, kind, effectiveVersion, instance?.loader, offset, sort, activeFilters)
      : api.search(query, kind, effectiveVersion, instance?.loader, offset, sort, activeFilters)),
  [provider, query, kind, effectiveVersion, instance?.loader, sort, activeFilters]);

  const commitResults = useCallback((next: ProjectHit[], nextPages: number, nextHasMore: boolean, sig: string) => {
    resultsRef.current = next;
    pagesRef.current = nextPages;
    setResults(next);
    setPages(nextPages);
    setHasMore(nextHasMore);
    SEARCH_CACHE.set(sig, { results: next, pages: nextPages, hasMore: nextHasMore });
    pruneSearchCache();
  }, []);

  const loadPage = useCallback(async (offset: number, replace: boolean) => {
    const ticket = ++request.current;
    if (provider === "curseforge" && curseforgeReadyRef.current !== true) {
      if (replace) setLoading(false);
      return;
    }
    if (replace) setLoading(true); else setLoadingMore(true);
    try {
      const page = await fetchPage(offset);
      if (ticket !== request.current) return;
      const base = replace ? [] : resultsRef.current;
      const seen = new Set(base.map((item) => `${item.provider ?? provider}:${item.projectId}`));
      const merged = [...base, ...page.filter((item) => !seen.has(`${item.provider ?? provider}:${item.projectId}`))];
      commitResults(merged, replace ? 1 : pagesRef.current + 1, page.length >= PAGE_SIZE, signature);
    } catch (error) {
      if (ticket === request.current) notify(errorMessage(error), "error");
    } finally {
      if (ticket === request.current) { setLoading(false); setLoadingMore(false); }
    }
  }, [fetchPage, provider, notify, signature, commitResults]);

  useEffect(() => { loadPageRef.current = loadPage; }, [loadPage]);

  // Une nouvelle signature (recherche, tri, version, catégories, fournisseur) ne
  // détruit plus la pagination : si la liste a déjà été chargée, on la restaure
  // telle quelle au lieu de retomber sur les 24 premiers packs.
  useEffect(() => {
    const snapshot = SEARCH_CACHE.get(signature);
    request.current += 1;
    if (snapshot) {
      resultsRef.current = snapshot.results;
      pagesRef.current = snapshot.pages;
      setResults(snapshot.results);
      setPages(snapshot.pages);
      setHasMore(snapshot.hasMore);
      setLoading(false);
      setLoadingMore(false);
      return;
    }
    resultsRef.current = [];
    pagesRef.current = 0;
    setResults([]);
    setPages(0);
    setHasMore(false);
    setLoading(true);
    const timer = window.setTimeout(() => { void loadPageRef.current(0, true); }, query ? 350 : 0);
    return () => window.clearTimeout(timer);
  }, [signature, query]);

  useEffect(() => { localStorage.setItem("xal-sort", sort); }, [sort]);
  useEffect(() => { localStorage.setItem("xal-only-matches", onlyMatches ? "1" : "0"); }, [onlyMatches]);
  useEffect(() => {
    localStorage.setItem("xal-only-matches-manual", manualOnly ? "1" : "0");
  }, [manualOnly]);

  // Le filtre « correspondants seulement » n'a de sens qu'avec des mods choisis :
  // il s'active donc automatiquement au premier mod, sauf choix explicite inverse.
  useEffect(() => {
    if (!packFilterActive) {
      if (manualOnly) setManualOnly(false);
      return;
    }
    if (!manualOnly) setOnlyMatches(true);
  }, [packFilterActive, manualOnly]);

  useEffect(() => { setAutoStopped(false); setAutoExtraPages(0); }, [signature, onlyMatches]);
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

  // Analyse des modpacks déjà chargés (par paquets, reprise sur erreur).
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
    const total = targets.length;
    const myScan = ++scanId.current;
    setScanning({ done: 0, total });
    void (async () => {
      const collected: PackContents[] = [];
      let done = 0;
      // Analyse par paquets : la commande backend plafonne à 48 packs par appel
      // et ignorait silencieusement le surplus auparavant.
      for (let index = 0; index < targets.length; index += SCAN_CHUNK) {
        const chunk = targets.slice(index, index + SCAN_CHUNK);
        let scanned: PackContents[] | undefined;
        try {
          scanned = await api.modpackContents(provider, chunk);
        } catch (cause) {
          try {
            await new Promise((resolve) => window.setTimeout(resolve, 900));
            scanned = await api.modpackContents(provider, chunk);
          } catch (retryCause) {
            if (!cancelled) notify(errorMessage(retryCause ?? cause), "error");
          }
        }
        for (const item of scanned ?? []) {
          const key = `${item.provider}:${item.projectId}`;
          PACK_CONTENTS_CACHE.set(key, item);
          collected.push(item);
        }
        done += chunk.length;
        if (scanId.current === myScan) setScanning({ done, total });
        if (collected.length) {
          const batch = collected.splice(0);
          prunePackCache();
          setContents((current) => {
            const next = { ...current };
            for (const item of batch) next[`${item.provider}:${item.projectId}`] = item;
            return next;
          });
        }
      }
      for (const key of pendingKeys) PACK_INFLIGHT_PACKS.delete(key);
      prunePackCache();
      if (scanId.current === myScan) setScanning(undefined);
    })();
    return () => { cancelled = true; };
  }, [packFilterActive, results, provider, notify, hydrated, retryToken]);

  // Recherche automatique : tant que « Correspondants seulement » est actif, on
  // charge les pages suivantes et on analyse les nouveaux packs, dans la limite
  // du budget, pour ne pas « sauter » les correspondants situés plus loin dans
  // le tri choisi (pertinence, téléchargements…).
  useEffect(() => {
    if (!packFilterActive || !onlyMatches || autoStopped) return;
    if (loading || loadingMore || scanning) return;
    if (!hasMore || pages >= autoBudget) return;
    const timer = window.setTimeout(() => {
      void loadPageRef.current(resultsRef.current.length, false);
    }, 250);
    return () => window.clearTimeout(timer);
  }, [packFilterActive, onlyMatches, autoStopped, loading, loadingMore, scanning, hasMore, pages, autoBudget, results.length]);

  useEffect(() => {
    const node = sentinel.current;
    if (!node || packFilterActive || loading || loadingMore || !hasMore) return;
    const observer = new IntersectionObserver((entries) => {
      if (entries[0]?.isIntersecting) void loadPage(resultsRef.current.length, false);
    }, { rootMargin: "320px" });
    observer.observe(node);
    return () => observer.disconnect();
  }, [hasMore, loading, loadingMore, results.length, loadPage, packFilterActive]);

  function retryPack(project: ProjectHit) {
    const key = `${provider}:${project.projectId}`;
    PACK_CONTENTS_CACHE.delete(key);
    setContents((current) => {
      if (!(key in current)) return current;
      const next = { ...current };
      delete next[key];
      return next;
    });
    setRetryToken((value) => value + 1);
  }

  function retryFailed() {
    for (const row of rows) {
      if (row.state !== "unavailable" && row.state !== "blocked") continue;
      PACK_CONTENTS_CACHE.delete(`${provider}:${row.project.projectId}`);
    }
    setContents((current) => {
      const next = { ...current };
      for (const [key, entry] of Object.entries(current)) {
        if (entry.unavailable) delete next[key];
      }
      return next;
    });
    setRetryToken((value) => value + 1);
  }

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
      if (provider !== "curseforge") {
        setInstalling(project.projectId);
        const created = await perform(() => api.installModpack(project.projectId), `« ${project.title} » installé`);
        setInstalling(undefined);
        if (created) onModpackInstalled?.(created);
        return;
      }
      // CurseForge : vérification préalable des fichiers bloqués par les auteurs.
      setInstalling(project.projectId);
      const info = await perform(() => api.inspectCurseforgeModpack(project.projectId));
      setInstalling(undefined);
      if (!info) return;
      // Les mods bloqués mais publiés à l'identique sur Modrinth sont récupérés
      // pendant l'installation : seuls les mods restants justifient le dialogue.
      if (!info.installable || info.blocked.some((mod) => !mod.substitute)) {
        setPreflight({ project, data: info });
        return;
      }
      await installCurseforgeModpack(project, info.blocked.length > 0);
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

  async function installCurseforgeModpack(project: ProjectHit, skipBlocked: boolean) {
    setInstalling(project.projectId);
    const report = await perform(() => api.installCurseforgeModpack(project.projectId, skipBlocked), `« ${project.title} » installé`);
    setInstalling(undefined);
    if (!report) return;
    if (report.skipped.length) {
      setSkipped({ project, instance: report.instance, mods: report.skipped, recovered: report.substituted ?? [] });
      return;
    }
    if (report.substituted?.length) notify(`${report.substituted.length} mod(s) bloqué(s) récupérés depuis Modrinth`, "success");
    onModpackInstalled?.(report.instance);
  }

  function finishPartialInstall() {
    const report = skipped;
    setSkipped(undefined);
    if (report) onModpackInstalled?.(report.instance);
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
    void loadPage(resultsRef.current.length, false);
  }

  const showSkeletons = loading && results.length === 0;
  // Mods bloqués récupérables (fichier identique sur Modrinth) et mods restants.
  const preflightRecoverable = preflight?.data.blocked.filter((mod) => Boolean(mod.substitute)) ?? [];
  const preflightManual = preflight?.data.blocked.filter((mod) => !mod.substitute) ?? [];
  const preflightInstallLabel = preflightRecoverable.length
    ? `Installer sans les ${preflightManual.length} mod${preflightManual.length > 1 ? "s" : ""} restant${preflightManual.length > 1 ? "s" : ""}`
    : "Installer sans ces mods";

  function renderCard(row: PackRow) {
    const project = row.project;
    const installed = projectInstalled(project);
    const blockedDownload = project.distributionBlocked === true;
    return <article className={`project-card ${row.state}`} key={`${project.provider ?? provider}-${project.projectId}`}>
      <button className="project-icon" onClick={() => void openUrl(projectUrl(project))} title={`Ouvrir sur ${providerLabelFor(project, provider)}`}>{project.iconUrl ? <img src={project.iconUrl} alt="" onError={(event) => { event.currentTarget.style.visibility = "hidden"; }} /> : <PackageSearch />}</button>
      <div className="project-info"><div className="project-title"><h3>{project.title}</h3>{installed ? <span className="provider-badge"><Check size={12} />Installé</span> : <span className="provider-badge">{providerLabelFor(project, provider)}</span>}<span>par {project.author}</span></div><p>{project.description}</p>
        {packFilterActive ? <div className={`pack-match ${row.state}`} title={row.reason ?? undefined}>
          {row.state === "pending" ? <RefreshCw size={12} className="spin" /> : row.state === "blocked" ? <Lock size={12} /> : row.state === "unavailable" ? <AlertTriangle size={12} /> : <PackageSearch size={12} />}
          <span>{packStatusLabel(row, required.length, requireAll)}</span>
          {row.state === "unavailable" || row.state === "blocked" ? <button type="button" className="pack-retry" onClick={() => retryPack(project)}>Réessayer</button> : null}
        </div> : null}
        {row.blockedMods.length ? <div className="pack-match blocked" title={row.blockedMods.map((mod) => mod.name).join(", ")}><Lock size={12} /><span>{row.blockedMods.length} mod{row.blockedMods.length > 1 ? "s" : ""} non téléchargeable{row.blockedMods.length > 1 ? "s" : ""}</span></div> : null}
        {blockedDownload ? <div className="pack-match blocked" title="L’auteur interdit le téléchargement via l’API CurseForge"><Lock size={12} /><span>Téléchargement API indisponible</span></div> : null}
        <div className="project-stats"><span><Download size={14} />{formatNumber(project.downloads)}</span><span><Heart size={14} />{formatNumber(project.follows)}</span><button onClick={() => void openUrl(projectUrl(project))}>Détails<ExternalLink size={13} /></button></div></div>
      {blockedDownload
        ? <Button className="project-install" variant="secondary" title="Ouvrir la page CurseForge pour télécharger manuellement" onClick={() => void openUrl(projectUrl(project))}><ExternalLink size={16} />Ouvrir sur CurseForge</Button>
        : <Button className="project-install" variant={installed ? "secondary" : "primary"} loading={installing === project.projectId && !selectedProject} disabled={kind !== "modpack" && !instance} onClick={() => void openVersions(project)}>{installed ? <Check size={16} /> : <Download size={16} />}{installed ? "Versions" : "Installer"}</Button>}
    </article>;
  }

  return <div className="project-browser" ref={root}>
    <div className="browser-toolbar">
      <label className="search-field explorer-search"><Search size={20} /><input value={query} onChange={(event) => setQuery(event.target.value)} placeholder={`Rechercher ${kind === "mod" ? "des mods" : kind === "native-mod" ? "des mods natifs" : kind === "modpack" ? "des modpacks" : kind === "shader" ? "des shaders" : "des resource packs"}…`} /><kbd>{providerLabel}</kbd></label>
      <label className="sort-field" title="Trier les résultats"><ArrowUpDown size={16} /><select aria-label="Trier les résultats" value={sort} onChange={(event) => setSort(event.target.value as SearchIndex)}>{sortOptions.map((option) => <option value={option.value} key={option.value}>{provider === "curseforge" && option.value === "follows" ? "Popularité" : option.label}</option>)}</select></label>
    </div>
    {kind === "modpack" ? <div className="browser-advanced">
      <button type="button" className={`chip-toggle ${advancedOpen ? "active" : ""}`} aria-expanded={advancedOpen} onClick={() => setAdvancedOpen((value) => !value)}><SlidersHorizontal size={15} />Recherche avancée{filtersActive ? ` · ${filtersActive}` : ""}</button>
      <label className={`check-row compact-check pack-only-matches ${packFilterActive ? "" : "is-disabled"}`} title={packFilterActive ? "N'afficher que les modpacks contenant vos mods obligatoires" : "Ajoutez au moins un mod obligatoire pour activer ce filtre"}>
        <input type="checkbox" checked={packFilterActive && onlyMatches} disabled={!packFilterActive} onChange={(event) => { setManualOnly(true); setOnlyMatches(event.target.checked); }} />
        <span><strong>Correspondants seulement</strong></span>
      </label>
      {required.length ? <span className="provider-note">{required.length}/{MAX_REQUIRED_MODS} mods obligatoires · {requireAll ? "tous requis" : "au moins un"}</span> : null}
    </div> : null}
    {kind === "modpack" && advancedOpen ? <ModpackFilters provider={provider} version={filterVersion} onVersionChange={setFilterVersion} filters={filters} onChange={setFilters} /> : null}
    {kind === "modpack" && advancedOpen ? <ModPicker provider={provider} versionId={effectiveVersion} loader={instance?.loader} selected={required} requireAll={requireAll} onChange={(mods) => setRequiredMods((current) => ({ ...current, [provider]: mods }))} onRequireAllChange={setRequireAll} onNotify={notify} /> : null}
    {instance?.loader !== "horizon" ? <div className="browser-providers"><div className="segmented"><button className={provider === "modrinth" ? "active" : ""} onClick={() => chooseProvider("modrinth")}>Modrinth</button><button className={provider === "curseforge" ? "active" : ""} onClick={() => chooseProvider("curseforge")}>CurseForge</button>{kind === "modpack" ? <button className={provider === "horizon" ? "active" : ""} onClick={() => chooseProvider("horizon")}>Horizon</button> : null}</div>{provider === "curseforge" ? <span className="provider-note">Données et téléchargements fournis par l’API CurseForge</span> : provider === "horizon" ? <span className="provider-note">Registre Horizon · modpacks (.hpack)</span> : null}</div> : null}
    <div className="browser-compatibility">{kind === "modpack" ? "Chaque modpack créera une nouvelle instance isolée." : provider === "horizon" ? `Contenus Horizon compatibles avec Minecraft ${instance?.versionId ?? "26.3"}` : `Contenus compatibles avec Minecraft ${instance?.versionId} · ${instance?.loader}`}</div>
    {provider === "curseforge" && curseforgeChecking ? <div className="panel-loading"><RefreshCw className="spin" />Vérification de la clé CurseForge…</div> : provider === "curseforge" && curseforgeReady === false ? <EmptyState icon={<KeyRound size={32} />} title="Clé API CurseForge requise" description="Ajoutez votre clé personnelle dans les paramètres. Elle reste dans le Coffre d’identification Windows et n’est jamais partagée." action={<Button onClick={() => navigate("/settings")}>Configurer CurseForge</Button>} /> : showSkeletons ? <div className="project-grid">{Array.from({ length: 6 }, (_, index) => <div className="project-card skeleton" key={index} />)}</div> : results.length ? <>
      {packFilterActive ? <>
        <div className="result-section">
          <div className="result-section-head"><h4><Check size={13} />Contiennent vos mods</h4><span className="provider-note">{matchedCount}</span></div>
          {matchedRows.length
            ? <div className="project-grid">{matchedRows.map(renderCard)}</div>
            : <p className="provider-note">{scanning ? "Analyse des manifestes en cours…" : "Aucun modpack analysé ne contient encore ces mods."}</p>}
        </div>
        {otherRows.length && !onlyMatches ? <div className="result-section muted">
          <div className="result-section-head"><h4>Autres résultats</h4><span className="provider-note">{otherRows.length}</span></div>
          {failureSummary.length ? <p className="provider-note failure-summary">{failureSummary.map((item) => `${item.count} ${item.label}`).join(" · ")}</p> : null}
          <div className="project-grid">{otherRows.map(renderCard)}</div>
        </div> : null}
      </> : <div className="project-grid">{rows.map(renderCard)}</div>}
      <div ref={sentinel} className="browser-sentinel" aria-hidden="true" />
      {loadingMore ? <div className="panel-loading"><RefreshCw className="spin" />Chargement de la suite…</div> : null}
      {!loadingMore && hasMore && !packFilterActive ? <div className="browser-more"><Button variant="secondary" onClick={() => void loadPage(resultsRef.current.length, false)}>Charger plus</Button></div> : null}
      {packFilterActive ? <div className="pack-scan"><span className="provider-note">{scanning
        ? `Analyse de ${scanning.total} pack${scanning.total > 1 ? "s" : ""} · ${scanning.done}/${scanning.total}`
        : `${analysedCount} pack${analysedCount > 1 ? "s" : ""} analysé${analysedCount > 1 ? "s" : ""} · ${matchedCount} correspondant${matchedCount > 1 ? "s" : ""}${pendingCount ? ` · ${pendingCount} en attente` : ""}${unavailableCount ? ` · ${unavailableCount} non analysable${unavailableCount > 1 ? "s" : ""}` : ""}`}
        {autoRunning ? ` · recherche auto ${pages}/${autoBudget} pages` : ""}
        {autoBudgetReached ? ` · limite de ${autoBudget} pages atteinte` : ""}</span>
        <div className="pack-scan-actions">
          {autoRunning ? <Button variant="ghost" onClick={() => setAutoStopped(true)}><X size={15} />Arrêter</Button> : null}
          {onlyMatches && (autoStopped || autoBudgetReached) && hasMore ? <Button variant="secondary" onClick={extendAutoSearch} disabled={loadingMore}><RefreshCw size={15} />{autoStopped ? "Reprendre" : "Poursuivre"}</Button> : null}
          {unavailableCount && !scanning ? <Button variant="ghost" onClick={retryFailed}><RefreshCw size={15} />Réessayer les échecs</Button> : null}
          {hasMore ? <Button variant="secondary" onClick={analyseMore} disabled={Boolean(scanning) || loadingMore || autoRunning}>Analyser {PAGE_SIZE} packs de plus</Button> : null}
        </div>
      </div> : null}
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
    {preflight ? <Modal title="Téléchargement partiel" description={`${preflight.project.title} ne peut pas être installé en entier via l’API CurseForge.`} onClose={() => setPreflight(undefined)}>
      {preflight.data.reason ? <p className="provider-note">{preflight.data.reason}</p> : null}
      {preflightRecoverable.length ? <>
        <p className="provider-note"><strong>{preflightRecoverable.length} mod(s)</strong> sont récupérables automatiquement depuis Modrinth : l’auteur y publie exactement le même fichier (empreinte SHA-1 vérifiée).</p>
        <ul className="blocked-list">{preflightRecoverable.map((mod) => <li key={mod.projectId}><span>{mod.name}</span><em className="blocked-hint">Modrinth · {mod.substitute?.fileName}</em></li>)}</ul>
      </> : null}
      {preflightManual.length ? <>
        <p className="provider-note">{preflightManual.length} mod(s) sur {preflight.data.fileCount} ne peuvent pas être téléchargés : leurs auteurs interdisent la distribution via l’API CurseForge et le fichier est introuvable sur Modrinth.</p>
        <ul className="blocked-list">{preflightManual.map((mod) => <li key={mod.projectId}><span>{mod.name}</span>{mod.url ? <a href={mod.url} onClick={(event) => { event.preventDefault(); void openUrl(mod.url as string); }}>Voir sur CurseForge</a> : null}</li>)}</ul>
        <p className="provider-note">Après l’installation, téléchargez ces mods sur curseforge.com puis ajoutez-les avec « Importer » dans l’onglet Mods de l’instance.</p>
      </> : null}
      <footer className="modal-footer">
        <Button variant="secondary" disabled={Boolean(installing)} onClick={() => setPreflight(undefined)}>Annuler</Button>
        <Button variant="secondary" onClick={() => void openUrl(projectUrl(preflight.project))}><ExternalLink size={16} />Page CurseForge</Button>
        {preflight.data.installable ? <Button loading={installing === preflight.project.projectId} onClick={() => { const target = preflight.project; setPreflight(undefined); void installCurseforgeModpack(target, true); }}><Download size={16} />{preflightInstallLabel}</Button> : null}
      </footer>
    </Modal> : null}
    {skipped ? <Modal title="Modpack installé partiellement" description={`« ${skipped.project.title} » a été installé sans ${skipped.mods.length} mod(s).`} onClose={finishPartialInstall}>
      {skipped.recovered.length ? <p className="provider-note"><strong>{skipped.recovered.length} mod(s)</strong> bloqué(s) sur CurseForge ont été récupérés depuis Modrinth (fichier identique).</p> : null}
      <ul className="blocked-list">{skipped.mods.map((mod) => <li key={mod.projectId}><span>{mod.name}</span>{mod.url ? <a href={mod.url} onClick={(event) => { event.preventDefault(); void openUrl(mod.url as string); }}>Télécharger</a> : null}</li>)}</ul>
      <p className="provider-note">Ces mods sont introuvables via l’API : téléchargez-les sur curseforge.com, puis utilisez « Importer » dans l’onglet Mods de l’instance.</p>
      <footer className="modal-footer"><Button onClick={finishPartialInstall}>Ouvrir l’instance</Button></footer>
    </Modal> : null}
  </div>;
}

