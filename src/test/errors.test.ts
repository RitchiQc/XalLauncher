import { afterEach, describe, expect, it } from "vitest";
import { setActiveLanguage } from "@/i18n/locale";
import { errorMessage } from "@/lib/api";

afterEach(() => setActiveLanguage("fr"));

describe("erreurs backend", () => {
  it("traduit les erreurs qui portent un code", () => {
    const payload = { code: "instanceNotFound", message: "Instance introuvable" };
    expect(errorMessage(payload)).toBe("Instance introuvable");
    setActiveLanguage("en");
    expect(errorMessage(payload)).toBe("Instance not found");
  });

  it("conserve le message quand le code est inconnu ou absent", () => {
    expect(errorMessage({ code: "unknown_code", message: "Message brut" })).toBe("Message brut");
    expect(errorMessage({ message: "Sans code" })).toBe("Sans code");
    expect(errorMessage("texte simple")).toBe("texte simple");
  });

  it("lit aussi les instances Error", () => {
    expect(errorMessage(new Error("Boom"))).toBe("Boom");
  });
});
