import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { dismissGcAdvice, gcAdvice } from "@/lib/gcAdvice";
import { defaultModules } from "@/types";
import type { GcScanReport, Instance } from "@/types";

function instance(overrides: Partial<Instance> = {}): Instance {
  return {
    id: "inst", name: "Test", versionId: "1.20.1", loader: "fabric", color: "#8b5cf6",
    memoryMin: 512, memoryMax: 4096, resolutionWidth: 1280, resolutionHeight: 720,
    fullscreen: false, closeOnLaunch: false, jvmArguments: "", createdAt: "2026-01-01T00:00:00Z",
    totalPlaySeconds: 0,
    modules: { ...defaultModules, performance: true, performanceJvm: true, performanceGc: "g1" },
    ...overrides,
  };
}

function scan(overrides: Partial<GcScanReport> = {}): GcScanReport {
  return {
    instanceId: "inst", preset: "g1", samples: 30, pauseAvgMs: 40, pauseMaxMs: 310, gcTimePercent: 12.4,
    heapUsedMb: 2048, heapMaxMb: 4096, elapsedSeconds: 400, confidence: "élevée",
    recommendation: "zgc_generational", reasons: ["Pauses max 310 ms"], running: false,
    updatedAt: "2026-01-02T00:00:00Z", history: [],
    ...overrides,
  };
}

beforeEach(() => localStorage.clear());
afterEach(() => localStorage.clear());

describe("conseil GC", () => {
  it("propose la LTS minimale quand Java bloque le GC recommandé", () => {
    const advice = gcAdvice(instance(), scan());
    expect(advice?.recommended).toBe("zgc_generational");
    expect(advice?.java).toBe(17);
    expect(advice?.javaUpgrade).toEqual({ target: 21, warning: null });
  });

  it("propose un simple changement de GC quand Java suffit", () => {
    const advice = gcAdvice(instance({ versionId: "1.21.1" }), scan());
    expect(advice?.javaUpgrade).toBeUndefined();
    expect(advice?.recommended).toBe("zgc_generational");
  });

  it("avertit pour Java 25 et les anciennes versions de Minecraft", () => {
    const java25 = gcAdvice(instance(), scan({ recommendation: "shenandoah_generational" }));
    expect(java25?.javaUpgrade).toEqual({ target: 25, warning: "java25" });
    const oldMinecraft = gcAdvice(instance({ versionId: "1.16.5" }), scan());
    expect(oldMinecraft?.javaUpgrade).toEqual({ target: 21, warning: "oldMinecraft" });
  });

  it("ignore les analyses trop courtes, le GC courant et Horizon", () => {
    expect(gcAdvice(instance(), scan({ confidence: "faible" }))).toBeNull();
    expect(gcAdvice(instance(), scan({ samples: 3 }))).toBeNull();
    expect(gcAdvice(instance(), scan({ running: true }))).toBeNull();
    expect(gcAdvice(instance(), scan({ recommendation: "g1" }))).toBeNull();
    expect(gcAdvice(instance({ loader: "horizon" }), scan())).toBeNull();
    expect(gcAdvice(instance(), null)).toBeNull();
  });

  it("compare le GC résolu quand l’instance est en mode Automatique", () => {
    const auto = instance({ modules: { ...defaultModules, performance: true, performanceJvm: true, performanceGc: "auto" } });
    const resolution = { key: "auto" as const, resolved: "zgc_generational" as const, auto: true, javaMajor: 21, reasons: [] };
    expect(gcAdvice(auto, scan(), resolution)).toBeNull();
    const advice = gcAdvice(auto, scan({ recommendation: "shenandoah" }), resolution);
    expect(advice?.current).toBe("zgc_generational");
    expect(advice?.recommended).toBe("shenandoah");
  });

  it("expose le gain mesuré sur une session comparable", () => {
    const advice = gcAdvice(instance(), scan({
      history: [{ preset: "zgc_generational", samples: 20, pauseAvgMs: 1, pauseMaxMs: 8, gcTimePercent: 0.4, elapsedSeconds: 300, confidence: "moyenne", finishedAt: "2026-01-03T00:00:00Z" }],
    }));
    expect(advice?.gain).toEqual({ pauseMaxMs: 8, gcTimePercent: 0.4 });
  });

  it("respecte le report « Plus tard »", () => {
    const advice = gcAdvice(instance(), scan());
    expect(advice).not.toBeNull();
    dismissGcAdvice("inst", advice!.key);
    expect(gcAdvice(instance(), scan())).toBeNull();
  });

  it("réaffiche le conseil après expiration du report", () => {
    vi.useFakeTimers();
    vi.setSystemTime(new Date("2026-01-01T00:00:00Z"));
    const advice = gcAdvice(instance(), scan());
    expect(advice).not.toBeNull();
    dismissGcAdvice("inst", advice!.key);
    expect(gcAdvice(instance(), scan())).toBeNull();
    vi.setSystemTime(new Date("2026-01-09T00:00:00Z"));
    expect(gcAdvice(instance(), scan())).not.toBeNull();
    vi.useRealTimers();
  });
});
