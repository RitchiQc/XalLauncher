import type { SyntheticEvent } from "react";
import { activeLocale } from "@/i18n/locale";
import { t } from "@/i18n/translate";
import type { MessageKey } from "@/i18n/messages";
import type { ExportReport, ImportSummary } from "@/types";

export function formatBytes(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) return `0 ${t("units.byte")}`;
  const units = [t("units.byte"), t("units.kilobyte"), t("units.megabyte"), t("units.gigabyte"), t("units.terabyte")];
  const index = Math.min(Math.floor(Math.log(bytes) / Math.log(1024)), units.length - 1);
  return `${(bytes / 1024 ** index).toFixed(index > 1 ? 1 : 0)} ${units[index]}`;
}

function plural(count: number, one: MessageKey, other: MessageKey): string {
  return `${count} ${t(count > 1 ? other : one)}`;
}

export function formatImportSummary(summary: ImportSummary): string {
  const parts = [plural(summary.imported.length, "format.imported.one", "format.imported.other")];
  if (summary.skipped.length) parts.push(plural(summary.skipped.length, "format.skipped.one", "format.skipped.other"));
  if (summary.failed.length) parts.push(plural(summary.failed.length, "format.failed.one", "format.failed.other"));
  return parts.join(" · ");
}

export function formatExportReport(report: ExportReport): string {
  return `${plural(report.files, "format.files.one", "format.files.other")} · ${formatBytes(report.bytes)}`;
}

export function formatNumber(value: number): string {
  return new Intl.NumberFormat(activeLocale(), { notation: value > 9999 ? "compact" : "standard", maximumFractionDigits: 1 }).format(value);
}


export function formatDuration(seconds: number): string {
  if (seconds < 60) return `${seconds} s`;
  const hours = Math.floor(seconds / 3600);
  const minutes = Math.floor((seconds % 3600) / 60);
  return hours ? `${hours} h ${minutes} min` : `${minutes} min`;
}

/** Pauses GC : ZGC descend sous la milliseconde, un arrondi entier afficherait « 0 ms ». */
export function formatMilliseconds(value: number): string {
  if (!Number.isFinite(value) || value <= 0) return "0 ms";
  if (value < 1) return `${Math.round(value * 1000)} µs`;
  if (value < 10) return `${value.toFixed(2)} ms`;
  return `${Math.round(value)} ms`;
}

/** Temps GC en pourcentage : conserve trois décimales sous 0,1 %. */
export function formatGcPercent(value: number): string {
  if (!Number.isFinite(value) || value <= 0) return "0 %";
  return value < 0.1 ? `${value.toFixed(3)} %` : `${value.toFixed(1)} %`;
}

export function formatDate(value?: string): string {
  if (!value) return t("common.never");
  return new Intl.DateTimeFormat(activeLocale(), { dateStyle: "medium", timeStyle: "short" }).format(new Date(value));
}

export const loaderLabels = { vanilla: "Vanilla", fabric: "Fabric", quilt: "Quilt", forge: "Forge", neoforge: "NeoForge", horizon: "Horizon" } as const;

// mc-heads est utilisé en premier : Crafatar répond régulièrement HTTP 500.
export function avatarUrl(uuid: string, size = 128): string {
  return `https://mc-heads.net/avatar/${uuid}/${size}`;
}

export function avatarFallback(uuid: string, size = 128): string {
  return `https://crafatar.com/avatars/${uuid}?size=${size}&overlay=true`;
}

export function handleAvatarError(event: SyntheticEvent<HTMLImageElement>) {
  const image = event.currentTarget;
  const fallback = image.dataset.fallback;
  if (fallback && image.src !== fallback) { image.src = fallback; return; }
  image.style.visibility = "hidden";
}
