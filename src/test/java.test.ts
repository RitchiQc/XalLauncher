import { describe, expect, it } from "vitest";
import { effectiveJava, gcPresetInfo, requiredJava } from "@/lib/java";

describe("requiredJava", () => {
  it("suit les exigences des versions Minecraft", () => {
    expect(requiredJava("1.16.5")).toBe(8);
    expect(requiredJava("1.17.1")).toBe(16);
    expect(requiredJava("1.18.2")).toBe(17);
    expect(requiredJava("1.20.4")).toBe(17);
    expect(requiredJava("1.20.5")).toBe(21);
    expect(requiredJava("1.21.4")).toBe(21);
    expect(requiredJava("26.3")).toBe(25);
    expect(requiredJava("25w02a")).toBe(21);
  });

  it("préfère la version de Java forcée sur l’instance", () => {
    expect(effectiveJava({ javaMajor: 8, versionId: "1.21.4" })).toBe(8);
    expect(effectiveJava({ versionId: "1.21.4" })).toBe(21);
  });

  it("expose les seuils des presets GC", () => {
    expect(gcPresetInfo("auto").minimumJava).toBe(8);
    expect(gcPresetInfo("g1").minimumJava).toBe(8);
    expect(gcPresetInfo("zgc").minimumJava).toBe(15);
    expect(gcPresetInfo("zgc_generational").minimumJava).toBe(21);
    expect(gcPresetInfo("shenandoah").minimumJava).toBe(15);
    expect(gcPresetInfo("shenandoah_generational").minimumJava).toBe(25);
  });
});