import { useCallback, useEffect, useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { convertFileSrc } from "@tauri-apps/api/core";
import { AlertCircle, ArrowUpCircle, Check, Download, FileBox, Image, Power, RefreshCw, Search, Trash2, Upload } from "lucide-react";
import { api, errorMessage } from "@/lib/api";
import { confirmAction } from "@/lib/dialog";
import { formatBytes, formatDate, formatImportSummary } from "@/lib/format";
import { confirmCodeExecution, confirmHorizonContent } from "@/lib/security";
import { useI18n } from "@/i18n";
import { useLauncher } from "@/state/LauncherContext";
import type { ContentEntry, ContentUpdate, ContentUpdateReport, Instance, SkippedContent } from "@/types";
import { ProjectBrowser } from "./ProjectBrowser";
import { ScreenshotViewer } from "./ScreenshotViewer";
import { Button, EmptyState } from "./UI";

const labels: Record<string, string> = { mod: "mod", "native-mod": "mod natif", resourcepack: "resource pack", shader: "shader", world: "monde", screenshot: "capture" };
const UPDATE_KINDS = ["mod", "resourcepack", "shader"];
const UPDATE_CACHE_TTL = 10 * 60 * 1000;
const EMPTY_REPORT: ContentUpdateReport = { updates: [], skipped: [] };
const updateCache = new Map<string, { at: number; report: ContentUpdateReport }>();
const inflightChecks = new Map<string, Promise<ContentUpdateReport>>();

function cachedReport(key: string): ContentUpdateReport {
  const cached = updateCache.get(key);
  return cached && Date.now() - cached.at < UPDATE_CACHE_TTL ? cached.report : EMPTY_REPORT;
}

function cachedAt(key: string): number | undefined {
  const cached = updateCache.get(key);
  return cached && Date.now() - cached.at < UPDATE_CACHE_TTL ? cached.at : undefined;
}

export function ContentPanel({ instance, kind }: { instance: Instance; kind: "mod" | "native-mod" | "resourcepack" | "shader" | "world" | "screenshot" }) {
  const instanceId = instance.id;
  const { t } = useI18n();
  const { perform, notify } = useLauncher();
  const [view, setView] = useState<"installed" | "browse">("installed");
  const downloadable = kind === "mod" || kind === "native-mod" || kind === "resourcepack" || kind === "shader";
  const horizon = instance.loader === "horizon";
  const checkable = !horizon && UPDATE_KINDS.includes(kind);
  const cacheKey = `${instanceId}:${kind}`;
  const extensions = kind === "native-mod" ? [] : kind === "mod"
    ? (horizon ? ["hmod"] : ["jar"])
    : kind === "shader" && horizon ? ["zip", "hshader"] : ["zip"];
  const extensionKey = extensions.join(",");
  const [items, setItems] = useState<ContentEntry[]>([]);
  const [loading, setLoading] = useState(true);
  const [dragging, setDragging] = useState(false);
  const [viewing, setViewing] = useState<string>();
  const [paths, setPaths] = useState<Record<string, string>>({});
  const [updates, setUpdates] = useState<ContentUpdate[]>(() => cachedReport(cacheKey).updates);
  const [skipped, setSkipped] = useState<SkippedContent[]>(() => cachedReport(cacheKey).skipped);
  const [checkedAt, setCheckedAt] = useState<number | undefined>(() => cachedAt(cacheKey));
  const [checking, setChecking] = useState(false);
  const [checkError, setCheckError] = useState<string>();
  const [applying, setApplying] = useState<Set<string>>(new Set());
  const refresh = useCallback(async () => {
    setLoading(true);
    try { setItems(await api.content(instanceId, kind)); } finally { setLoading(false); }
  }, [instanceId, kind]);
  useEffect(() => { void refresh(); }, [refresh]);

  const checkUpdates = useCallback(async (force = false) => {
    if (!checkable) return;
    if (!force) {
      const cached = updateCache.get(cacheKey);
      if (cached && Date.now() - cached.at < UPDATE_CACHE_TTL) {
        setUpdates(cached.report.updates);
        setSkipped(cached.report.skipped);
        setCheckedAt(cached.at);
        return;
      }
    }
    setChecking(true);
    setCheckError(undefined);
    try {
      let request = inflightChecks.get(cacheKey);
      if (!request) {
        request = api.checkContentUpdates(instanceId, kind);
        inflightChecks.set(cacheKey, request);
        void request.then(() => inflightChecks.delete(cacheKey), () => inflightChecks.delete(cacheKey));
      }
      const found = await request;
      updateCache.set(cacheKey, { at: Date.now(), report: found });
      setUpdates(found.updates);
      setSkipped(found.skipped);
      setCheckedAt(Date.now());
    } catch (failure) {
      setCheckError(errorMessage(failure));
    } finally {
      setChecking(false);
    }
  }, [cacheKey, checkable, instanceId, kind]);

  const reload = useCallback(async () => {
    updateCache.delete(cacheKey);
    setUpdates([]);
    setSkipped([]);
    setCheckedAt(undefined);
    await refresh();
    if (checkable) void checkUpdates();
  }, [cacheKey, checkable, checkUpdates, refresh]);

  useEffect(() => {
    const cached = cachedReport(cacheKey);
    setUpdates(cached.updates);
    setSkipped(cached.skipped);
    setCheckedAt(cachedAt(cacheKey));
    setCheckError(undefined);
    setApplying(new Set());
    if (checkable) void checkUpdates();
  }, [cacheKey, checkable, checkUpdates]);
  useEffect(() => {
    setPaths({});
    if (kind !== "screenshot") return;
    let active = true;
    items.forEach((item) => {
      void api.contentPath(instanceId, kind, item.fileName)
        .then((path) => { if (active) setPaths((current) => ({ ...current, [item.fileName]: convertFileSrc(path) })); })
        .catch(() => undefined);
    });
    return () => { active = false; };
  }, [instanceId, items, kind]);

  const importPaths = useCallback(async (selection: string[]) => {
    if (!selection.length || kind === "native-mod") return;
    if (kind === "mod") {
      const confirmed = horizon
        ? await confirmHorizonContent(selection.length > 1 ? "Ces mods" : "Ce mod")
        : await confirmCodeExecution(selection.length > 1 ? "Ces mods" : "Ce mod");
      if (!confirmed) return;
    }
    const result = await perform(() => api.importContents(instanceId, kind, selection));
    if (!result) return;
    notify(formatImportSummary(result), result.failed.length ? (result.imported.length ? "info" : "error") : "success");
    await reload();
  }, [instanceId, kind, horizon, perform, notify, reload]);

  useEffect(() => {
    if (!downloadable || view !== "installed" || kind === "native-mod") return;
    let active = true;
    let unlisten: (() => void) | undefined;
    const expected = extensions.map((extension) => `.${extension}`);
    void getCurrentWebview().onDragDropEvent((event) => {
      if (!active) return;
      if (event.payload.type === "enter" || event.payload.type === "over") { setDragging(true); return; }
      if (event.payload.type === "leave") { setDragging(false); return; }
      if (event.payload.type !== "drop") return;
      setDragging(false);
      const files = event.payload.paths.filter((path) => expected.some((extension) => path.toLowerCase().endsWith(extension)));
      if (!files.length) { notify(`Déposez uniquement des fichiers ${expected.join(" ou ")}`, "error"); return; }
      void importPaths(files);
    }).then((fn) => { if (active) unlisten = fn; else fn(); }).catch(() => undefined);
    return () => { active = false; if (unlisten) unlisten(); };
  }, [downloadable, view, kind, importPaths, notify, extensionKey]);

  async function importFiles() {
    const selection = await open({ multiple: true, filters: [{ name: labels[kind], extensions }] });
    if (!selection) return;
    await importPaths(Array.isArray(selection) ? selection : [selection]);
  }

  async function toggle(item: ContentEntry) {
    const result = await perform(() => api.toggleContent(instanceId, kind, item.fileName));
    if (result) await reload();
  }
  async function remove(item: ContentEntry) {
    if (!(await confirmAction(`Supprimer « ${item.projectTitle ?? item.fileName} » ?`, "Supprimer un contenu"))) return;
    const result = await perform(() => api.deleteContent(instanceId, kind, item.fileName), "Contenu supprimé");
    if (result !== undefined) {
      setViewing((current) => current === item.fileName ? undefined : current);
      await reload();
    }
  }
  function forgetUpdates(fileNames: string[]) {
    const removed = new Set(fileNames);
    setUpdates((current) => current.filter((update) => !removed.has(update.fileName)));
    setSkipped((current) => current.filter((item) => !removed.has(item.fileName)));
    const cached = updateCache.get(cacheKey);
    if (cached) updateCache.set(cacheKey, {
      at: cached.at,
      report: {
        updates: cached.report.updates.filter((update) => !removed.has(update.fileName)),
        skipped: cached.report.skipped.filter((item) => !removed.has(item.fileName)),
      },
    });
  }
  async function applyUpdate(update: ContentUpdate) {
    setApplying((current) => new Set(current).add(update.fileName));
    const result = await perform(() => api.applyContentUpdates(instanceId, [{ fileName: update.fileName, projectId: update.projectId, provider: update.provider, versionId: update.latestVersion }]));
    setApplying((current) => { const next = new Set(current); next.delete(update.fileName); return next; });
    if (!result) return;
    const failure = result.failed.find((item) => item.fileName === update.fileName);
    if (failure) { notify(t("content.failure", { name: failure.fileName, message: failure.message }), "error"); return; }
    notify(t("content.updated", { name: update.projectTitle }), "success");
    forgetUpdates([update.fileName]);
    await refresh();
  }
  async function applyAll(pending: ContentUpdate[]) {
    if (!pending.length) return;
    const listed = pending.slice(0, 10).map((update) => update.projectTitle || update.fileName).join("\n");
    const names = pending.length > 10 ? `${listed}\n…` : listed;
    if (!(await confirmAction(t("content.updateConfirm", { count: pending.length, names }), t("content.updateConfirmTitle")))) return;
    setApplying(new Set(pending.map((update) => update.fileName)));
    const result = await perform(() => api.applyContentUpdates(instanceId, pending.map((update) => ({ fileName: update.fileName, projectId: update.projectId, provider: update.provider, versionId: update.latestVersion }))));
    setApplying(new Set());
    if (!result) return;
    const failedFiles = new Set(result.failed.map((failure) => failure.fileName));
    result.failed.forEach((failure) => notify(t("content.failure", { name: failure.fileName, message: failure.message }), "error"));
    if (result.updated.length) notify(t("content.updatedAll", { count: result.updated.length }), "success");
    forgetUpdates(pending.filter((update) => !failedFiles.has(update.fileName)).map((update) => update.fileName));
    await refresh();
  }
  function forgetPath(fileName: string) {
    setPaths((current) => {
      if (!(fileName in current)) return current;
      const next = { ...current };
      delete next[fileName];
      return next;
    });
  }

  const existingFiles = new Set(items.map((item) => item.fileName));
  const pendingUpdates = updates.filter((update) => existingFiles.has(update.fileName));
  const updateByFile = new Map(updates.map((update) => [update.fileName, update]));
  const pendingFiles = new Set(pendingUpdates.map((update) => update.fileName));
  const orderedItems = pendingFiles.size
    ? [...items.filter((item) => pendingFiles.has(item.fileName)), ...items.filter((item) => !pendingFiles.has(item.fileName))]
    : items;

  function skipLabel(item: SkippedContent): string {
    const label = item.reason === "unidentified" ? t("content.skip.unidentified")
      : item.reason === "unsupportedProvider" ? t("content.skip.unsupportedProvider")
      : item.reason === "providerError" ? t("content.skip.providerError")
      : item.reason === "noCompatibleVersion" ? t("content.skip.noCompatibleVersion")
      : item.reason === "pinnedByPack" ? t("content.skip.pinnedByPack", { version: item.message ?? "" })
      : item.reason === "limit" ? t("content.skip.limit")
      : item.reason;
    return item.fileName ? `${item.fileName} — ${label}` : label;
  }

  return <section className="content-section">
    {dragging ? <div className="drop-overlay"><Upload size={28} /><strong>Déposez vos fichiers ici</strong><span>{kind === "mod" ? (horizon ? "Fichiers .hmod" : "Fichiers .jar") : kind === "shader" && horizon ? "Fichiers .zip ou .hshader" : "Fichiers .zip"} · plusieurs fichiers acceptés</span></div> : null}
    {downloadable ? <div className="segmented content-view-switch"><button className={view === "installed" ? "active" : ""} onClick={() => setView("installed")}><FileBox size={15} />Installés</button><button className={view === "browse" ? "active" : ""} onClick={() => setView("browse")}><Search size={15} />Ajouter</button></div> : null}
    {kind === "native-mod" ? <div className="browser-compatibility">Les mods natifs sont installés en paquets source .hmod. Un build natif Horizon est requis pour les charger ; les anciens paquets .hnmod ne se chargent plus et peuvent être réinstallés ou supprimés.</div> : null}
    {view === "browse" && downloadable ? <ProjectBrowser kind={kind} instance={instance} installedContent={items} onContentInstalled={reload} /> : <>
    <div className="section-toolbar"><div><h3>{kind === "mod" ? "Mods installés" : kind === "native-mod" ? "Mods natifs installés" : kind === "world" ? "Vos mondes" : kind === "screenshot" ? "Captures d’écran" : kind === "shader" ? "Shader packs" : "Resource packs"}</h3><span className="muted">{items.length} élément{items.length > 1 ? "s" : ""}</span></div><div>{checkable ? <span className={checkError ? "content-updates-state error" : "content-updates-state"}>{checking ? t("content.checking") : checkError ? <><span>{t("content.checkFailed")}</span><button type="button" onClick={() => void checkUpdates(true)}>{t("content.retry")}</button></> : checkedAt && !pendingUpdates.length && !skipped.length ? <><Check size={13} />{t("content.allUpToDate")}</> : null}</span> : null}{checkable && pendingUpdates.length ? <Button variant="secondary" className="content-update-all" onClick={() => void applyAll(pendingUpdates)} loading={applying.size > 0}>{t("content.updateAll", { count: pendingUpdates.length })}</Button> : null}<Button variant="ghost" className="icon-button" onClick={() => void refresh()} title="Actualiser"><RefreshCw size={17} /></Button>{checkable ? <Button variant="ghost" className="icon-button" onClick={() => void checkUpdates(true)} loading={checking} title={checkedAt ? t("content.recheck") : t("content.checkUpdates")} aria-label={t("content.checkUpdates")}><ArrowUpCircle size={17} /></Button> : null}{!['world', 'screenshot', 'native-mod'].includes(kind) ? <Button variant="secondary" onClick={() => void importFiles()}><Upload size={16} />Importer</Button> : null}</div></div>
    {checkable && skipped.length ? <p className="content-updates-skipped" title={skipped.map(skipLabel).join("\n")}><AlertCircle size={13} />{t("content.skipped", { count: skipped.length })}</p> : null}
    {loading ? <div className="panel-loading"><RefreshCw className="spin" />Chargement…</div> : items.length === 0 ? <EmptyState icon={kind === "screenshot" ? <Image /> : <FileBox />} title="Rien ici pour le moment" description={kind === "world" ? "Vos mondes Minecraft apparaîtront après votre première partie." : kind === "screenshot" ? "Vos captures réalisées en jeu apparaîtront ici." : kind === "native-mod" ? "Installez des mods natifs depuis le marché Horizon. Ils nécessitent un build natif Horizon pour se charger." : "Installez du contenu depuis l’explorateur ou importez un ou plusieurs fichiers locaux."} /> : kind === "screenshot" ? <div className="screenshot-grid">{items.map((item) => <figure className="screenshot-card" key={item.fileName}><button type="button" className="screenshot-open" title={`Agrandir ${item.fileName}`} aria-label={`Agrandir ${item.fileName}`} onClick={() => setViewing(item.fileName)}>{paths[item.fileName] ? <img src={paths[item.fileName]} alt={item.fileName} onError={() => forgetPath(item.fileName)} /> : <div className="screenshot-fallback"><Image size={22} /></div>}</button><span>{formatDate(item.modifiedAt)}</span><Button variant="danger" className="icon-button" title="Supprimer" onClick={(event) => { event.stopPropagation(); void remove(item); }}><Trash2 size={15} /></Button></figure>)}</div> : <div className="content-list">{orderedItems.map((item) => {
      const update = updateByFile.get(item.fileName);
      return <article className={`content-row${item.enabled ? "" : " disabled"}${update ? " content-row-update" : ""}`} key={item.fileName}>
      <div className="content-icon">{item.iconUrl ? <img src={item.iconUrl} alt="" /> : kind === "world" ? <Image /> : <FileBox />}</div>
      <div className="content-info"><strong>{item.projectTitle ?? item.fileName}</strong><span>{item.fileName} · {formatBytes(item.size)}</span></div>
      <span className="content-date">{formatDate(item.modifiedAt)}</span>
      {update ? <span className="content-update-badge" title={t("content.updateAvailable", { current: update.currentVersion.slice(0, 8), latest: update.latestNumber })}><ArrowUpCircle size={12} />{update.latestNumber}</span> : null}
      {update ? <Button variant="secondary" className="content-update-action" loading={applying.has(item.fileName)} onClick={() => void applyUpdate(update)} title={t("content.updateOne")}><ArrowUpCircle size={15} /><span>{t("content.updateOne")}</span></Button> : null}
      {item.provider === "horizon" ? <span className="provider-badge"><Download size={12} />Horizon</span> : item.provider === "curseforge" ? <span className="provider-badge"><Download size={12} />CurseForge</span> : item.projectId ? <span className="provider-badge"><Download size={12} />Modrinth</span> : null}
      {kind === "native-mod" ? (item.legacy ? <span className="provider-badge legacy-badge" title="Ancien format .hnmod : Horizon ne le charge plus. Réinstallez le mod depuis le marché pour obtenir son paquet .hmod.">Ancien format — incompatible</span> : <span className="provider-badge">Build requis</span>) : null}
      {!['world', 'screenshot'].includes(kind) ? <Button disabled={item.legacy} variant={item.enabled ? "secondary" : "ghost"} className="icon-button" title={item.legacy ? "Ancien format incompatible" : item.enabled ? "Désactiver" : "Activer"} onClick={() => void toggle(item)}><Power size={17} /></Button> : null}
      <Button variant="ghost" className="icon-button danger-icon" title="Supprimer" onClick={() => void remove(item)}><Trash2 size={17} /></Button>
    </article>;
    })}</div>}</>}
    {kind === "screenshot" && viewing ? <ScreenshotViewer items={items} fileName={viewing} paths={paths} onChange={setViewing} onClose={() => setViewing(undefined)} /> : null}
  </section>;
}
