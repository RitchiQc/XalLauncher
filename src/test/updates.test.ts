import { beforeEach, describe, expect, it } from "vitest";
import { SKIPPED_UPDATE_KEY, clearSkippedUpdate, releaseNotes, skipUpdateVersion, skippedUpdateVersion } from "@/lib/updates";

describe("mises à jour", () => {
  beforeEach(() => localStorage.clear());

  it("mémorise et oublie la version ignorée", () => {
    expect(skippedUpdateVersion()).toBeNull();
    skipUpdateVersion("1.2.3");
    expect(localStorage.getItem(SKIPPED_UPDATE_KEY)).toBe("1.2.3");
    expect(skippedUpdateVersion()).toBe("1.2.3");
    clearSkippedUpdate();
    expect(skippedUpdateVersion()).toBeNull();
  });

  it("tronque les notes de version", () => {
    expect(releaseNotes(undefined)).toBe("");
    expect(releaseNotes("Nouveautés\nCorrections\n\n")).toBe("Nouveautés\nCorrections");
    const long = Array.from({ length: 20 }, (_, index) => `ligne ${index}`).join("\n");
    const notes = releaseNotes(long, 5);
    expect(notes.split("\n")).toHaveLength(6);
    expect(notes.startsWith("ligne 0")).toBe(true);
    expect(notes.endsWith("…")).toBe(true);
  });
});