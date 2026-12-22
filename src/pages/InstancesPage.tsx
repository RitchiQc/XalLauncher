import { useMemo, useState } from "react";
import { useNavigate } from "react-router-dom";
import { Box, Compass, Copy, Cpu, MoreHorizontal, Plus, Search, Trash2, Upload } from "lucide-react";
import { ImportInstanceDialog } from "@/components/ImportInstanceDialog";
import { InstanceArtwork } from "@/components/InstanceArtwork";
import { InstanceForm } from "@/components/InstanceForm";
import { PerfInstanceDialog } from "@/components/PerfInstanceDialog";
import { ProjectBrowser } from "@/components/ProjectBrowser";
import { Button, EmptyState, Modal, PageHeader } from "@/components/UI";
import { useI18n } from "@/i18n";
import { api } from "@/lib/api";
import { useLauncher } from "@/state/LauncherContext";
import type { Instance } from "@/types";

export function InstancesPage() {
  const { t } = useI18n();
  const { instances, refreshInstances, setActiveInstanceId, perform } = useLauncher();
  const [creating, setCreating] = useState(false);
  const [perfCreating, setPerfCreating] = useState(false);
  const [importing, setImporting] = useState(false);
  const [discovering, setDiscovering] = useState(false);
  const [query, setQuery] = useState("");
  const [deleting, setDeleting] = useState<Instance>();
  const [deleteFiles, setDeleteFiles] = useState(true);
  const navigate = useNavigate();
  const filtered = useMemo(() => instances.filter((instance) => `${instance.name} ${instance.versionId} ${instance.loader}`.toLowerCase().includes(query.toLowerCase())), [instances, query]);

  function saved(instance: Instance) {
    void refreshInstances(); setCreating(false); setDiscovering(false); setImporting(false); setActiveInstanceId(instance.id); navigate(`/instances/${instance.id}`);
  }
  async function duplicate(id: string) {
    const result = await perform(() => api.duplicateInstance(id), t("instances.duplicated"));
    if (result) await refreshInstances();
  }
  async function remove() {
    if (!deleting) return;
    const result = await perform(() => api.deleteInstance(deleting.id, deleteFiles), t("instances.deleted"));
    if (result) { await refreshInstances(); setDeleting(undefined); }
  }

  return <div className="page">
    <PageHeader eyebrow={t("instances.eyebrow")} title={t("instances.title")} description={t("instances.description")} actions={<><Button variant="secondary" onClick={() => setPerfCreating(true)}><Cpu size={17} />{t("perf.instanceAction")}</Button><Button variant="secondary" onClick={() => setDiscovering(true)}><Compass size={17} />{t("instances.discover")}</Button><Button variant="secondary" onClick={() => setImporting(true)} title={t("instances.importTitle")}><Upload size={17} />{t("instances.import")}</Button><Button onClick={() => setCreating(true)}><Plus size={18} />{t("instances.new")}</Button></>} />
    <div className="toolbar"><label className="search-field"><Search size={18} /><input value={query} onChange={(event) => setQuery(event.target.value)} placeholder={t("instances.search")} /></label><span className="muted">{t("instances.count", { count: instances.length })}</span></div>
    {filtered.length ? <div className="instance-grid">{filtered.map((instance) => <article className="instance-card" key={instance.id}>
      <button className="instance-card-main" onClick={() => { setActiveInstanceId(instance.id); navigate(`/instances/${instance.id}`); }}><InstanceArtwork instance={instance} compact /></button>
      <footer><span><strong>{instance.name}</strong><small>{instance.totalPlaySeconds ? t("instances.playtime", { hours: Math.floor(instance.totalPlaySeconds / 3600) }) : t("instances.ready")}</small></span><div className="card-actions"><Button variant="ghost" className="icon-button" title={t("instances.duplicate")} onClick={() => void duplicate(instance.id)}><Copy size={17} /></Button><Button variant="ghost" className="icon-button" title={t("instances.delete")} onClick={() => setDeleting(instance)}><Trash2 size={17} /></Button><Button variant="ghost" className="icon-button" title={t("instances.open")} onClick={() => navigate(`/instances/${instance.id}`)}><MoreHorizontal size={18} /></Button></div></footer>
    </article>)}</div> : <EmptyState icon={<Box size={30} />} title={query ? t("instances.noResult") : t("instances.emptyTitle")} description={query ? t("instances.noResultDescription") : t("instances.emptyDescription")} action={!query ? <Button onClick={() => setCreating(true)}><Plus size={17} />{t("instances.create")}</Button> : undefined} />}
    {creating ? <InstanceForm onClose={() => setCreating(false)} onSaved={saved} /> : null}
    {perfCreating ? <PerfInstanceDialog onClose={() => setPerfCreating(false)} onCreated={(instance) => { setPerfCreating(false); saved(instance); }} /> : null}
    {importing ? <ImportInstanceDialog onClose={() => { setImporting(false); void refreshInstances(); }} onImported={(instance) => { setImporting(false); saved(instance); }} /> : null}
    {discovering ? <Modal title={t("instances.discoverTitle")} description={t("instances.discoverDescription")} onClose={() => setDiscovering(false)} size="browser"><ProjectBrowser kind="modpack" onModpackInstalled={saved} /></Modal> : null}
    {deleting ? <Modal title={t("instances.deleteTitle", { name: deleting.name })} description={t("instances.irreversible")} onClose={() => setDeleting(undefined)}>
      <label className="check-row"><input type="checkbox" checked={deleteFiles} onChange={(event) => setDeleteFiles(event.target.checked)} /><span><strong>{t("instances.deleteFiles")}</strong><small>{t("instances.deleteFilesHint")}</small></span></label>
      <footer className="modal-footer"><Button variant="secondary" onClick={() => setDeleting(undefined)}>{t("instances.cancel")}</Button><Button variant="danger" onClick={() => void remove()}><Trash2 size={17} />{t("instances.deleteForever")}</Button></footer>
    </Modal> : null}
  </div>;
}
