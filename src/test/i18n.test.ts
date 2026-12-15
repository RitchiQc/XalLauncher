import { afterEach, describe, expect, it } from "vitest";
import { en } from "@/i18n/en";
import { fr } from "@/i18n/fr";
import { setActiveLanguage } from "@/i18n/locale";
import { t, translate } from "@/i18n/translate";

afterEach(() => setActiveLanguage("fr"));

describe("i18n", () => {
  it("couvre exactement les mêmes clés en français et en anglais", () => {
    expect(Object.keys(en).sort()).toEqual(Object.keys(fr).sort());
    expect(translate("fr", "app.nav.home")).toBe("Accueil");
    expect(translate("en", "app.nav.home")).toBe("Home");
  });

  it("interpole les paramètres du message", () => {
    expect(translate("fr", "app.sidebar.update", { version: "1.4.0" })).toBe("Mise à jour 1.4.0");
    expect(translate("en", "app.sidebar.update", { version: "1.4.0" })).toBe("Update 1.4.0");
    expect(translate("fr", "gc.javaTitle", { preset: "ZGC", java: 21, current: 17 })).toContain("Java 21");
  });

  it("suit la langue active pour les messages hors composant", () => {
    expect(t("common.never")).toBe("Jamais");
    setActiveLanguage("en");
    expect(t("common.never")).toBe("Never");
  });

  it("formate les tailles et les dates dans la langue active", async () => {
    const { formatBytes, formatDate } = await import("@/lib/format");
    expect(formatBytes(1024)).toBe("1 Ko");
    setActiveLanguage("en");
    expect(formatBytes(1024)).toBe("1 KB");
    expect(formatDate()).toBe("Never");
  });
});
