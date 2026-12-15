import { useCallback, useEffect, useState } from "react";
import { Globe2, Pencil, Play, Plus, RefreshCw, Server, Signal, Trash2, Users } from "lucide-react";
import { Button, EmptyState, Modal, PageHeader } from "@/components/UI";
import { useI18n } from "@/i18n";
import { api } from "@/lib/api";
import { confirmAction } from "@/lib/dialog";
import { useLauncher } from "@/state/LauncherContext";
import type { ServerEntry, ServerStatus } from "@/types";

export function ServersPage() {
  const { t } = useI18n();
  const { servers, instances, refreshServers, perform, startGame } = useLauncher();
  const [statuses, setStatuses] = useState<Record<string, ServerStatus>>({});
  const [editing, setEditing] = useState<ServerEntry>();
  const [formOpen, setFormOpen] = useState(false);
  const [refreshing, setRefreshing] = useState(false);
  const [form, setForm] = useState({ name: "", address: "", port: "25565", instanceId: "" });
  const port = Number(form.port);
  const validPort = Number.isInteger(port) && port >= 1 && port <= 65535;
  const target = (server: ServerEntry) => server.address.includes(":") ? server.address : `${server.address}:${server.port}`;

  const refreshStatuses = useCallback(async () => {
    setRefreshing(true);
    await Promise.all(servers.map(async (server) => {
      const status = await api.queryServer(server);
      setStatuses((current) => ({ ...current, [server.id]: status }));
    }));
    setRefreshing(false);
  }, [servers]);
  useEffect(() => { void refreshStatuses(); }, [refreshStatuses]);

  function openForm(server?: ServerEntry) {
    setEditing(server);
    setForm(server ? { name: server.name, address: server.address, port: String(server.port), instanceId: server.instanceId ?? "" } : { name: "", address: "", port: "25565", instanceId: "" });
    setFormOpen(true);
  }
  async function save() {
    if (!validPort) return;
    const server: ServerEntry = { id: editing?.id ?? "", name: form.name, address: form.address, port, instanceId: form.instanceId || undefined };
    const result = await perform(() => api.saveServer(server), t("servers.saved"));
    if (result) { await refreshServers(); setFormOpen(false); }
  }
  async function remove(server: ServerEntry) {
    if (!(await confirmAction(t("servers.confirmRemove", { name: server.name }), t("servers.confirmRemoveTitle")))) return;
    const result = await perform(() => api.deleteServer(server.id), t("servers.removed"));
    if (result) await refreshServers();
  }
  async function play(server: ServerEntry) {
    if (server.instanceId) await startGame(server.instanceId, target(server));
  }

  return <div className="page"><PageHeader eyebrow={t("servers.eyebrow")} title={t("servers.title")} description={t("servers.description")} actions={<><Button variant="secondary" onClick={() => void refreshStatuses()} loading={refreshing}><RefreshCw size={17} />{t("servers.refresh")}</Button><Button onClick={() => openForm()}><Plus size={18} />{t("servers.add")}</Button></>} />
    {servers.length ? <div className="server-grid">{servers.map((server) => {
      const status = statuses[server.id];
      return <article className="server-card" key={server.id}><div className="server-icon">{status?.icon ? <img src={status.icon} alt="" /> : <Server />}</div><div className="server-main"><div className="server-title"><h3>{server.name}</h3><span className={status?.online ? "status-dot online" : "status-dot"}>{!status ? t("servers.checking") : status.online ? t("servers.online") : t("servers.offline")}</span></div><span className="server-address">{target(server)}</span><p>{status?.motd || status?.error || t("servers.querying")}</p><div className="server-meta">{status?.online ? <><span><Users size={14} />{status.onlinePlayers ?? 0} / {status.maxPlayers ?? 0}</span><span><Signal size={14} />{status.latency ?? 0} ms</span><span>{status.version}</span></> : null}</div></div><div className="server-actions">{server.instanceId ? <Button onClick={() => void play(server)}><Play size={16} />{t("servers.join")}</Button> : <span className="muted">{t("servers.noInstance")}</span>}<Button variant="ghost" className="icon-button" onClick={() => openForm(server)}><Pencil size={16} /></Button><Button variant="ghost" className="icon-button danger-icon" onClick={() => void remove(server)}><Trash2 size={16} /></Button></div></article>;
    })}</div> : <EmptyState icon={<Globe2 size={32} />} title={t("servers.emptyTitle")} description={t("servers.emptyDescription")} action={<Button onClick={() => openForm()}><Plus size={17} />{t("servers.add")}</Button>} />}
    {formOpen ? <Modal title={editing ? t("servers.edit") : t("servers.addTitle")} onClose={() => setFormOpen(false)}><div className="form-grid">
      <label className="field field-full"><span>{t("servers.name")}</span><input autoFocus value={form.name} onChange={(event) => setForm({ ...form, name: event.target.value })} placeholder={t("servers.namePlaceholder")} /></label>
      <label className="field"><span>{t("servers.address")}</span><input value={form.address} onChange={(event) => setForm({ ...form, address: event.target.value })} placeholder="play.exemple.fr" /></label>
      <label className="field"><span>{t("servers.port")}</span><input type="number" min={1} max={65535} value={form.port} onChange={(event) => setForm({ ...form, port: event.target.value })} /></label>
      <label className="field field-full"><span>{t("servers.instance")}</span><select value={form.instanceId} onChange={(event) => setForm({ ...form, instanceId: event.target.value })}><option value="">{t("servers.noAutoJoin")}</option>{instances.map((instance) => <option value={instance.id} key={instance.id}>{instance.name} · {instance.versionId}</option>)}</select></label>
    </div><footer className="modal-footer"><Button variant="secondary" onClick={() => setFormOpen(false)}>{t("servers.cancel")}</Button><Button onClick={() => void save()} disabled={!form.name || !form.address || !validPort}>{t("servers.save")}</Button></footer></Modal> : null}
  </div>;
}
