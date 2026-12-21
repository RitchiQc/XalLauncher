import { useEffect, useState } from "react";
import { LoaderCircle } from "lucide-react";
import { useI18n } from "@/i18n";
import { api, errorMessage } from "@/lib/api";
import { loaderLabels } from "@/lib/format";
import { useLauncher } from "@/state/LauncherContext";
import { defaultModules } from "@/types";
import type { GraphicsMode, HardwareInfo, Instance, InstanceInput, Loader, LoaderVersion, MinecraftVersion } from "@/types";
import { Button, Modal, Toggle } from "./UI";

const loaders: Loader[] = ["vanilla", "fabric", "forge", "neoforge", "quilt", "horizon"];
const colors = ["#8b5cf6", "#06b6d4", "#22c55e", "#f59e0b", "#ef4444", "#ec4899"];
const javaVersions = [25, 21, 17, 11, 8];

function inputFrom(instance?: Instance): InstanceInput {
  return instance ? {
    name: instance.name, versionId: instance.versionId, loader: instance.loader, loaderVersion: instance.loaderVersion,
    color: instance.color, memoryMin: instance.memoryMin, memoryMax: instance.memoryMax,
    resolutionWidth: instance.resolutionWidth, resolutionHeight: instance.resolutionHeight,
    fullscreen: instance.fullscreen, closeOnLaunch: instance.closeOnLaunch, javaPath: instance.javaPath,
    javaMajor: instance.javaMajor, jvmArguments: instance.jvmArguments, serverAddress: instance.serverAddress,
    modules: instance.modules ?? defaultModules,
    graphicsMode: instance.graphicsMode ?? "auto",
  } : {
    name: "", versionId: "", loader: "vanilla", color: colors[0], memoryMin: 512, memoryMax: 4096,
    resolutionWidth: 1280, resolutionHeight: 720, fullscreen: false, closeOnLaunch: false, jvmArguments: "",
    modules: defaultModules,
    graphicsMode: "auto",
  };
}

export function InstanceForm({ existing, onClose, onSaved }: { existing?: Instance; onClose: () => void; onSaved: (instance: Instance) => void }) {
  const { perform } = useLauncher();
  const { t } = useI18n();
  const [input, setInput] = useState(() => inputFrom(existing));
  const [system, setSystem] = useState<HardwareInfo>();
  const [versions, setVersions] = useState<MinecraftVersion[]>([]);
  const [loaderVersions, setLoaderVersions] = useState<LoaderVersion[]>([]);
  const [snapshots, setSnapshots] = useState(false);
  const [loading, setLoading] = useState(true);
  const [versionError, setVersionError] = useState("");
  const [versionsAttempt, setVersionsAttempt] = useState(0);
  const [loaderLoading, setLoaderLoading] = useState(false);
  const [saving, setSaving] = useState(false);
  const patch = <K extends keyof InstanceInput>(key: K, value: InstanceInput[K]) => setInput((current) => ({ ...current, [key]: value }));
  const isHorizon = input.loader === "horizon";

  useEffect(() => {
    let active = true;
    void api.hardwareInfo().then((value) => { if (active) setSystem(value); }).catch(() => undefined);
    return () => { active = false; };
  }, []);

  useEffect(() => {
    let active = true;
    setLoading(true);
    setVersionError("");
    void api.versions().then((items) => {
      if (!active) return;
      setVersions(items);
      setInput((current) => current.versionId ? current : { ...current, versionId: items.find((item) => item.kind === "release")?.id ?? items[0]?.id ?? "" });
    }).catch((error) => {
      if (!active) return;
      setVersions([]);
      setVersionError(errorMessage(error));
    }).finally(() => { if (active) setLoading(false); });
    return () => { active = false; };
  }, [versionsAttempt]);

  useEffect(() => {
    if (!input.versionId || input.loader === "vanilla") { setLoaderVersions([]); return; }
    setLoaderLoading(true);
    void api.loaderVersions(input.loader, input.versionId)
      .then((items) => {
        setLoaderVersions(items);
        if (!items.some((item) => item.version === input.loaderVersion)) patch("loaderVersion", items.find((item) => item.stable)?.version ?? items[0]?.version);
      })
      .catch(() => setLoaderVersions([]))
      .finally(() => setLoaderLoading(false));
  }, [input.loader, input.versionId]);

  async function submit() {
    setSaving(true);
    const result = await perform(() => existing ? api.updateInstance(existing.id, input) : api.createInstance(input), existing ? t("form.updated") : t("form.created"));
    setSaving(false);
    if (result) onSaved(result);
  }

  return <Modal title={existing ? t("form.editTitle") : t("form.newTitle")} description={t("form.description")} onClose={onClose} wide>
    <div className="form-grid">
      <label className="field field-full"><span>{t("form.name")}</span><input autoFocus value={input.name} onChange={(event) => patch("name", event.target.value)} placeholder={t("form.namePlaceholder")} maxLength={48} /></label>
      <label className="field"><span>{t("form.minecraft")}</span><div className="select-with-icon"><select value={input.versionId} onChange={(event) => patch("versionId", event.target.value)} disabled={loading || !versions.length || isHorizon}>
        {loading ? <option value="">{t("form.loadingVersions")}</option> : null}
        {!loading && !versions.length ? <option value="">{t("form.noVersions")}</option> : null}
        {isHorizon && !versions.some((version) => version.id === "26.3") ? <option value="26.3">{t("form.horizonRequired")}</option> : null}
        {versions.filter((version) => isHorizon ? version.id === "26.3" : snapshots || version.kind === "release").map((version) => <option key={version.id} value={version.id}>{version.id}{version.kind === "snapshot" ? " · Snapshot" : ""}</option>)}
      </select>{loading ? <LoaderCircle className="spin" size={16} /> : null}</div></label>
      <label className="field"><span>{t("form.engine")}</span><select value={input.loader} onChange={(event) => { const loader = event.target.value as Loader; setInput((current) => ({ ...current, loader, ...(loader === "horizon" ? { versionId: "26.3", loaderVersion: "nightly", javaMajor: undefined, jvmArguments: "" } : {}) })); }}>{loaders.map((loader) => <option value={loader} key={loader}>{loaderLabels[loader]}</option>)}</select></label>
      {versionError ? <div className="form-error field-full" role="alert"><span>{t("form.versionError")} {versionError}</span><Button type="button" variant="secondary" onClick={() => setVersionsAttempt((current) => current + 1)}>{t("form.retry")}</Button></div> : null}
      {input.loader !== "vanilla" ? <label className="field field-full"><span>{isHorizon ? t("form.horizonBuild") : t("form.loaderVersion", { loader: loaderLabels[input.loader] })}</span><div className="select-with-icon"><select value={input.loaderVersion ?? ""} onChange={(event) => patch("loaderVersion", event.target.value)} disabled={loaderLoading || !loaderVersions.length}>
        <option value="">{loaderLoading ? t("form.loadingVersions") : loaderVersions.length ? t("form.select") : t("form.noCompatible")}</option>
        {input.loaderVersion && !loaderVersions.some((version) => version.version === input.loaderVersion) ? <option value={input.loaderVersion}>{input.loaderVersion}</option> : null}
        {loaderVersions.map((version) => <option value={version.version} key={version.version}>{isHorizon ? (version.version === "nightly" ? t("form.nightly") : version.version) : `${version.version}${version.stable ? t("form.stable") : t("form.experimental")}`}</option>)}
      </select>{loaderLoading ? <LoaderCircle className="spin" size={16} /> : null}</div></label> : null}
      <div className="field field-full"><span>{t("form.color")}</span><div className="color-picker">{colors.map((color) => <button type="button" key={color} className={input.color === color ? "selected" : ""} style={{ background: color }} onClick={() => patch("color", color)} aria-label={t("form.colorAria", { color })} />)}</div></div>
      {isHorizon ? <div className="field"><span>{t("form.nativeEngine")}</span><small>{t("form.horizonNote")}</small></div> : <label className="field"><span>{t("form.memory", { gb: (input.memoryMax / 1024).toFixed(1) })}</span><input type="range" min={1024} max={16384} step={512} value={input.memoryMax} onChange={(event) => patch("memoryMax", Number(event.target.value))} />{system ? <small>{t("instance.memory.recommended", { memory: Math.round(system.recommendedMemoryMb / 1024), total: Math.round(system.memoryMb / 1024) })}</small> : null}</label>}
      <label className="field"><span>{t("form.server")}</span><input value={input.serverAddress ?? ""} onChange={(event) => patch("serverAddress", event.target.value || undefined)} placeholder="play.exemple.fr:25565" /></label>
      <div className="field-full inline-options">{!isHorizon ? <Toggle checked={snapshots} onChange={setSnapshots} label={t("form.showSnapshots")} /> : null}<Toggle checked={input.fullscreen} onChange={(value) => patch("fullscreen", value)} label={t("form.fullscreen")} /><Toggle checked={input.closeOnLaunch} onChange={(value) => patch("closeOnLaunch", value)} label={t("form.hideLauncher")} /></div>
      <details className="advanced field-full"><summary>{t("form.advanced")}</summary><div className="form-grid">
        <label className="field"><span>{t("form.resolutionWidth")}</span><input type="number" min={640} value={input.resolutionWidth} onChange={(event) => patch("resolutionWidth", Number(event.target.value))} /></label>
        <label className="field"><span>{t("form.resolutionHeight")}</span><input type="number" min={360} value={input.resolutionHeight} onChange={(event) => patch("resolutionHeight", Number(event.target.value))} /></label>
        <label className="field"><span>{t("form.graphicsMode")}</span><select aria-label={t("form.graphicsMode")} value={input.graphicsMode ?? "auto"} onChange={(event) => patch("graphicsMode", event.target.value as GraphicsMode)}>
          <option value="auto">{t("form.graphicsModeAuto")}</option>
          <option value="vulkan">{t("form.graphicsModeVulkan")}</option>
          <option value="opengl">{t("form.graphicsModeOpengl")}</option>
        </select><small>{t("form.graphicsModeHint")}</small></label>
        {!isHorizon ? <><label className="field"><span>{t("form.java")}</span><select aria-label={t("form.java")} value={input.javaMajor ?? ""} onChange={(event) => patch("javaMajor", event.target.value ? Number(event.target.value) : undefined)}>
          <option value="">{t("form.javaAuto")}</option>
          {javaVersions.map((major) => <option key={major} value={major}>{t("form.javaLts", { major })}</option>)}
        </select><small>{t("form.javaHint")}</small></label>
        <label className="field field-full"><span>{t("form.jvmArgs")}</span><input value={input.jvmArguments} onChange={(event) => patch("jvmArguments", event.target.value)} placeholder="-XX:+UseG1GC" /></label></> : <p className="field-full muted">{t("form.horizonJava")}</p>}
      </div></details>
    </div>
    <footer className="modal-footer"><Button variant="secondary" onClick={onClose}>{t("form.cancel")}</Button><Button onClick={() => void submit()} loading={saving} disabled={!input.name.trim() || !input.versionId || (input.loader !== "vanilla" && !input.loaderVersion)}>{existing ? t("form.save") : t("form.create")}</Button></footer>
  </Modal>;
}
