import { useEffect, useMemo, useRef, useState } from "react";
import { Search, ShieldAlert, Terminal } from "lucide-react";
import { api } from "@/lib/api";
import { useI18n } from "@/i18n";
import { useLauncher } from "@/state/LauncherContext";
import { Button } from "./UI";

export function LogPanel({ instanceId }: { instanceId: string }) {
  const { t } = useI18n();
  const { logs, crashReports, diagnoseCrash } = useLauncher();
  const report = crashReports[instanceId];
  const [stored, setStored] = useState("");
  const [query, setQuery] = useState("");
  const [errorsOnly, setErrorsOnly] = useState(false);
  const bottom = useRef<HTMLDivElement>(null);
  useEffect(() => { void api.log(instanceId).then(setStored); }, [instanceId]);
  const lines = useMemo(() => {
    const live = logs.filter((log) => log.instanceId === instanceId).map((log) => `[${log.stream}] ${log.line}`);
    return [...stored.split("\n").filter(Boolean), ...live].filter((line) => (!query || line.toLowerCase().includes(query.toLowerCase())) && (!errorsOnly || /error|exception|caused by|\[stderr\]/i.test(line)));
  }, [stored, logs, instanceId, query, errorsOnly]);
  useEffect(() => { bottom.current?.scrollIntoView({ block: "end" }); }, [lines.length]);

  return <section className="content-section"><div className="section-toolbar"><div><h3>{t("logs.title")}</h3><span className="muted">{t("logs.subtitle")}</span></div><div><Button variant="secondary" onClick={() => void diagnoseCrash(instanceId)}><ShieldAlert size={16} />{t("logs.diagnose")}</Button><Button variant={errorsOnly ? "primary" : "secondary"} onClick={() => setErrorsOnly(!errorsOnly)}>{t("logs.errorsOnly")}</Button></div></div>
    <label className="search-field log-search"><Search size={17} /><input placeholder={t("logs.search")} value={query} onChange={(event) => setQuery(event.target.value)} /></label>
    {report ? <section className={`crash-report panel ${report.severity}`}><header><ShieldAlert size={17} /><div><strong>Diagnostic du dernier crash</strong><small>{report.summary}</small></div></header><ul>{report.causes.map((cause) => <li key={cause.id}><strong>{cause.title}</strong><span>{cause.detail}</span><small>{cause.action}</small></li>)}</ul>{report.mods.length ? <p className="crash-mods">Mods cités : {report.mods.join(", ")}</p> : null}<pre>{report.logExcerpt}</pre></section> : null}
    <div className="log-console">{lines.length ? lines.map((line, index) => <div className={/error|exception|\[stderr\]/i.test(line) ? "log-line error" : "log-line"} key={`${index}-${line.slice(0, 30)}`}><span>{String(index + 1).padStart(4, "0")}</span>{line}</div>) : <div className="log-empty"><Terminal /><p>{t("logs.empty")}</p></div>}<div ref={bottom} /></div>
  </section>;
}
