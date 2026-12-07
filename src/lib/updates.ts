import { check, type Update } from "@tauri-apps/plugin-updater";

export type UpdateInfo = {
  version: string;
  currentVersion: string;
  date?: string;
  body?: string;
};

export const SKIPPED_UPDATE_KEY = "xal-skipped-update";

export async function findUpdate(): Promise<Update | null> {
  return check();
}

export function updateInfo(update: Update): UpdateInfo {
  return {
    version: update.version,
    currentVersion: update.currentVersion,
    date: update.date,
    body: update.body,
  };
}

export function skippedUpdateVersion(): string | null {
  try { return localStorage.getItem(SKIPPED_UPDATE_KEY); } catch { return null; }
}

export function skipUpdateVersion(version: string): void {
  try { localStorage.setItem(SKIPPED_UPDATE_KEY, version); } catch { /* stockage indisponible */ }
}

export function clearSkippedUpdate(): void {
  try { localStorage.removeItem(SKIPPED_UPDATE_KEY); } catch { /* stockage indisponible */ }
}

// Notes de version : on garde les premières lignes, sans perdre le début du texte.
export function releaseNotes(body?: string, maxLines = 14): string {
  if (!body) return "";
  const lines = body.replace(/\r\n/g, "\n").split("\n").map((line) => line.trimEnd());
  while (lines.length && !lines[0].trim()) lines.shift();
  if (lines.length <= maxLines) return lines.join("\n").trim();
  return `${lines.slice(0, maxLines).join("\n").trim()}\n…`;
}
