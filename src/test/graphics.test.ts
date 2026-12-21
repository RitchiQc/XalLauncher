import { afterEach, describe, expect, it } from "vitest";
import { setActiveLanguage } from "@/i18n/locale";
import {
  graphicsBackendLabel,
  graphicsClassLabel,
  graphicsModeLabel,
  graphicsReason,
  graphicsWarning,
  graphicsWarningMessage,
} from "@/lib/graphics";
import type { GraphicsDecision } from "@/types";

function decision(overrides: Partial<GraphicsDecision> = {}): GraphicsDecision {
  return {
    mode: "auto",
    backend: "vulkan",
    optionsValue: "\"vulkan\"",
    supportsVulkan: true,
    reasons: ["auto.vulkan_available"],
    warnings: [],
    detected: [],
    ...overrides,
  };
}

afterEach(() => setActiveLanguage("fr"));

describe("mode graphique", () => {
  it("traduit les modes et les moteurs", () => {
    expect(graphicsModeLabel("auto")).toBe("Automatique");
    expect(graphicsModeLabel("vulkan")).toBe("Vulkan");
    expect(graphicsModeLabel("opengl")).toBe("OpenGL");
    expect(graphicsBackendLabel(decision())).toBe("Vulkan");
    expect(graphicsBackendLabel(decision({ backend: "opengl" }))).toBe("OpenGL");
  });

  it("interpole les mods concernés dans les raisons", () => {
    const withVoxy = decision({
      backend: "opengl",
      reasons: ["auto.gl_only_mods"],
      detected: [{ id: "voxy", name: "Voxy", version: "0.4.0", class: "glOnly" }],
    });
    expect(graphicsReason(withVoxy, "auto.gl_only_mods")).toBe("Mods nécessitant OpenGL : Voxy");

    const withSodium = decision({
      reasons: ["auto.needs_patch_mods"],
      detected: [{ id: "sodium", name: "Sodium", version: "0.8.7", class: "needsPatch" }],
    });
    expect(graphicsReason(withSodium, "auto.needs_patch_mods")).toContain("Sodium");
  });

  it("compose les avertissements avant le lancement", () => {
    const forced = decision({
      mode: "vulkan",
      warnings: ["forced.vulkan_unsupported"],
    });
    expect(graphicsWarning(forced, "forced.vulkan_unsupported", "26.1")).toContain("26.1");
    expect(graphicsWarningMessage(forced, "26.1")).toContain("OpenGL");

    const withVoxy = decision({
      mode: "vulkan",
      backend: "opengl",
      warnings: ["forced.vulkan_gl_only_mods"],
      detected: [{ id: "voxy", name: "Voxy", version: "0.4.0", class: "glOnly" }],
    });
    expect(graphicsWarning(withVoxy, "forced.vulkan_gl_only_mods", "26.4")).toContain("Voxy");
  });

  it("laisse passer les codes inconnus et traduit les classes de mods", () => {
    expect(graphicsReason(decision(), "unknown.code")).toBe("unknown.code");
    expect(graphicsClassLabel("glOnly")).toBe("OpenGL uniquement");
    expect(graphicsClassLabel("needsPatch")).toBe("Patch requis (XalVulkan)");
    setActiveLanguage("en");
    expect(graphicsModeLabel("auto")).toBe("Automatic");
  });
});
