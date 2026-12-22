import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { ModulesPanel } from "@/components/ModulesPanel";
import { defaultModules } from "@/types";
import type { Instance } from "@/types";

const mocks = vi.hoisted(() => ({
  updateInstance: vi.fn(),
  readGcScan: vi.fn(),
  perform: vi.fn(),
  gcResolutions: {} as Record<string, unknown>,
  performanceResolutions: {} as Record<string, unknown>,
}));

vi.mock("@/lib/api", () => ({
  api: { updateInstance: mocks.updateInstance, readGcScan: mocks.readGcScan },
}));

vi.mock("@/state/LauncherContext", () => ({
  useLauncher: () => ({ perform: mocks.perform, gcScans: {}, gcResolutions: mocks.gcResolutions, performanceResolutions: mocks.performanceResolutions }),
}));

function makeInstance(overrides: Partial<Instance> = {}): Instance {
  return {
    id: "instance-1", name: "Test", versionId: "1.21.4", loader: "vanilla", color: "#8b5cf6",
    memoryMin: 512, memoryMax: 4096, resolutionWidth: 1280, resolutionHeight: 720,
    fullscreen: false, closeOnLaunch: false, jvmArguments: "", javaMajor: 21,
    createdAt: "2026-01-01T00:00:00Z", totalPlaySeconds: 0,
    modules: { ...defaultModules, performance: true, performanceAuto: false, performanceJvm: true },
    ...overrides,
  };
}

function renderPanel(instance = makeInstance()) {
  const onSaved = vi.fn();
  render(<ModulesPanel instance={instance} onSaved={onSaved} />);
  return { onSaved };
}

afterEach(cleanup);

describe("ModulesPanel", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    mocks.readGcScan.mockResolvedValue(null);
    mocks.gcResolutions = {};
    mocks.performanceResolutions = {};
    mocks.perform.mockImplementation(async (action: () => Promise<unknown>) => action());
    mocks.updateInstance.mockResolvedValue(makeInstance());
  });

  it("bloque les presets GC trop récents pour le Java de l’instance", async () => {
    mocks.gcResolutions = { "instance-1": { key: "auto", resolved: "g1", auto: true, javaMajor: 8, reasons: [] } };
    renderPanel(makeInstance({ javaMajor: 8 }));

    await waitFor(() => expect(mocks.readGcScan).toHaveBeenCalledWith("instance-1"));
    const auto = screen.getByRole("checkbox", { name: /^Automatique / });
    expect(auto).toBeChecked();
    expect(auto).toHaveAccessibleName(/Résolu sur ce PC : G1/);
    expect(screen.getByRole("checkbox", { name: "ZGC Java 15+ requis" })).toBeDisabled();
    expect(screen.getByRole("checkbox", { name: "Shenandoah Java 15+ requis" })).toBeDisabled();
    expect(screen.getByRole("checkbox", { name: "Shenandoah générationnel Java 25+ requis" })).toBeDisabled();
    expect(screen.getAllByText("Java 15+ requis").length).toBeGreaterThan(0);
  });

  it("affiche le GC résolu sur ce PC pour le mode Automatique", async () => {
    mocks.gcResolutions = { "instance-1": { key: "auto", resolved: "zgc_generational", auto: true, javaMajor: 21, reasons: [] } };
    renderPanel(makeInstance({ javaMajor: 21 }));

    const auto = await screen.findByRole("checkbox", { name: /^Automatique / });
    expect(auto).toBeChecked();
    expect(auto).toHaveAccessibleName(/Résolu sur ce PC : ZGC générationnel/);
  });

  it("enregistre le preset GC choisi quand Java le permet", async () => {
    const { onSaved } = renderPanel(makeInstance({ javaMajor: 21 }));
    const zgc = screen.getByRole("checkbox", { name: /^ZGC pauses/ });

    expect(zgc).toBeEnabled();
    fireEvent.click(zgc);

    await waitFor(() => expect(mocks.updateInstance).toHaveBeenCalled());
    const modules = mocks.updateInstance.mock.calls[0][1].modules;
    expect(modules.performanceGc).toBe("zgc");
    expect(onSaved).toHaveBeenCalled();
  });

  it("affiche la recommandation issue du scan et l’applique", async () => {
    mocks.readGcScan.mockResolvedValue({
      instanceId: "instance-1", preset: "g1", samples: 24, pauseAvgMs: 12.5, pauseMaxMs: 320,
      gcTimePercent: 11.2, heapUsedMb: 2048, heapMaxMb: 4096, allocationMbPerMin: 900,
      elapsedSeconds: 120, confidence: "moyenne", recommendation: "zgc_generational",
      reasons: ["Pauses max 320 ms", "Temps GC 11.2 % du temps de jeu"], running: false,
      updatedAt: "2026-01-01T00:00:00Z",
    });
    renderPanel(makeInstance({ javaMajor: 21 }));

    const apply = await screen.findByRole("button", { name: "Appliquer ZGC générationnel" });
    expect(screen.getByText(/Recommandé/)).toBeInTheDocument();
    fireEvent.click(apply);

    await waitFor(() => expect(mocks.updateInstance).toHaveBeenCalled());
    const modules = mocks.updateInstance.mock.calls[0][1].modules;
    expect(modules.performanceGc).toBe("zgc_generational");
    expect(modules.performanceJvm).toBe(true);
  });

  it("compare les sessions et permet de revenir à un ancien preset", async () => {
    mocks.readGcScan.mockResolvedValue({
      instanceId: "instance-1", preset: "zgc_generational", samples: 30, pauseAvgMs: 0.5, pauseMaxMs: 2,
      gcTimePercent: 3, heapUsedMb: 2048, heapMaxMb: 4096, allocationMbPerMin: 900,
      elapsedSeconds: 600, confidence: "moyenne", recommendation: "zgc_generational",
      reasons: ["Pauses max 2 ms"], running: false, updatedAt: "2026-01-02T00:00:00Z",
      history: [
        { preset: "zgc_generational", samples: 30, pauseAvgMs: 0.5, pauseMaxMs: 2, gcTimePercent: 3, elapsedSeconds: 600, confidence: "moyenne", finishedAt: "2026-01-02T00:00:00Z" },
        { preset: "g1", samples: 24, pauseAvgMs: 80, pauseMaxMs: 320, gcTimePercent: 11.2, elapsedSeconds: 600, confidence: "moyenne", finishedAt: "2026-01-01T00:00:00Z" },
      ],
      bestPreset: "zgc_generational",
    });
    const { onSaved } = renderPanel(makeInstance({
      javaMajor: 21,
      modules: { ...defaultModules, performance: true, performanceAuto: false, performanceJvm: true, performanceGc: "zgc_generational" },
    }));

    expect(await screen.findByText("Comparaison des sessions")).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: /^Appliquer/ })).toBeNull();
    fireEvent.click(await screen.findByRole("button", { name: "Revenir à G1" }));

    await waitFor(() => expect(mocks.updateInstance).toHaveBeenCalled());
    const modules = mocks.updateInstance.mock.calls[0][1].modules;
    expect(modules.performanceGc).toBe("g1");
    expect(onSaved).toHaveBeenCalled();
  });

  it("ne repropose pas G1 quand le preset courant est déjà le meilleur mesuré", async () => {
    mocks.readGcScan.mockResolvedValue({
      instanceId: "instance-1", preset: "zgc", samples: 30, pauseAvgMs: 0.5, pauseMaxMs: 2,
      gcTimePercent: 3, heapUsedMb: 2048, heapMaxMb: 4096, allocationMbPerMin: 900,
      elapsedSeconds: 600, confidence: "moyenne", recommendation: "zgc",
      reasons: ["Pauses max 2 ms", "Temps GC 3.0 % : ZGC reste le meilleur choix"], running: false,
      updatedAt: "2026-01-02T00:00:00Z",
      history: [
        { preset: "zgc", samples: 30, pauseAvgMs: 0.5, pauseMaxMs: 2, gcTimePercent: 3, elapsedSeconds: 600, confidence: "moyenne", finishedAt: "2026-01-02T00:00:00Z" },
        { preset: "g1", samples: 24, pauseAvgMs: 80, pauseMaxMs: 320, gcTimePercent: 11.2, elapsedSeconds: 600, confidence: "moyenne", finishedAt: "2026-01-01T00:00:00Z" },
      ],
      bestPreset: "zgc",
    });
    renderPanel(makeInstance({
      javaMajor: 21,
      modules: { ...defaultModules, performance: true, performanceAuto: false, performanceJvm: true, performanceGc: "zgc" },
    }));

    expect(await screen.findByText(/Recommandé/)).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: /^Appliquer/ })).toBeNull();
    expect(screen.queryByRole("button", { name: "Revenir à ZGC" })).toBeNull();
  });

  it("signale une analyse en cours qui ne mesure encore aucune pause", async () => {
    mocks.readGcScan.mockResolvedValue({
      instanceId: "instance-1", preset: "zgc_generational", samples: 0, pauseAvgMs: 0, pauseMaxMs: 0,
      gcTimePercent: 0, heapUsedMb: 2048, heapMaxMb: 4096, allocationMbPerMin: null,
      elapsedSeconds: 12, confidence: "faible", recommendation: "zgc_generational",
      reasons: [], running: true, updatedAt: "2026-01-02T00:00:00Z",
    });
    renderPanel(makeInstance({
      javaMajor: 21,
      modules: { ...defaultModules, performance: true, performanceAuto: false, performanceJvm: true, performanceGc: "zgc_generational" },
    }));

    expect(await screen.findByText(/Aucune pause GC mesurée/)).toBeInTheDocument();
    expect(screen.queryByText("Comparaison des sessions")).toBeNull();
  });

  it("affiche les pauses ZGC en microsecondes sans arrondir à zéro", async () => {
    mocks.readGcScan.mockResolvedValue({
      instanceId: "instance-1", preset: "zgc_generational", samples: 405, pauseAvgMs: 0.008, pauseMaxMs: 0.061,
      gcTimePercent: 0.0012, heapUsedMb: 6566, heapMaxMb: 10240, allocationMbPerMin: 834,
      elapsedSeconds: 311, confidence: "élevée", recommendation: "zgc_generational",
      reasons: ["Pauses max 61 µs"], running: true, updatedAt: "2026-01-02T00:00:00Z",
    });
    renderPanel(makeInstance({
      javaMajor: 25,
      modules: { ...defaultModules, performance: true, performanceAuto: false, performanceJvm: true, performanceGc: "zgc_generational" },
    }));

    expect(await screen.findByText("8 µs moy. · 61 µs max")).toBeInTheDocument();
    expect(screen.getByText("0.001 %")).toBeInTheDocument();
    expect(screen.getByText("6566 / 10240 Mo")).toBeInTheDocument();
  });

  it("affiche les réglages détectés automatiquement par défaut", async () => {
    mocks.performanceResolutions = {
      "instance-1": {
        enabled: true, auto: true, javaMajor: 21, logicalCores: 24, hybrid: true,
        jvm: true, priority: true, ecoqos: true, affinity: true, affinityCores: 8,
        gc: "zgc_generational", gcKey: "auto", gcScan: true, shenandoah: true,
        reasons: ["Java 21, 16 cœurs, heap 8192 Mo, RAM 32768 Mo : ZGC générationnel"],
      },
    };
    renderPanel(makeInstance({ modules: { ...defaultModules } }));

    expect(await screen.findByText("Réglages détectés automatiquement")).toBeInTheDocument();
    expect(screen.getByText(/ZGC générationnel · automatique/)).toBeInTheDocument();
    expect(screen.getByText(/activée · 8 P-cores \/ 24 threads/)).toBeInTheDocument();
    expect(screen.getByText("CPU hybride")).toBeInTheDocument();
    expect(screen.queryByRole("checkbox", { name: /^Automatique / })).toBeNull();
  });

  it("passe en mode manuel avec les valeurs détectées puis revient en automatique", async () => {
    mocks.performanceResolutions = {
      "instance-1": {
        enabled: true, auto: true, javaMajor: 21, logicalCores: 16, hybrid: false,
        jvm: true, priority: true, ecoqos: true, affinity: false, affinityCores: null,
        gc: "g1", gcKey: "auto", gcScan: true, shenandoah: true, reasons: [],
      },
    };
    const { onSaved } = renderPanel(makeInstance({ modules: { ...defaultModules } }));
    fireEvent.click(await screen.findByRole("button", { name: "Personnaliser" }));

    await waitFor(() => expect(mocks.updateInstance).toHaveBeenCalled());
    const manual = mocks.updateInstance.mock.calls[0][1].modules;
    expect(manual.performanceAuto).toBe(false);
    expect(manual.performanceJvm).toBe(true);
    expect(manual.performancePriority).toBe(true);
    expect(manual.performanceAffinity).toBe(false);
    expect(onSaved).toHaveBeenCalled();

    fireEvent.click(screen.getByRole("button", { name: "Revenir en automatique" }));
    await waitFor(() => expect(mocks.updateInstance).toHaveBeenCalledTimes(2));
    const restored = mocks.updateInstance.mock.calls[1][1].modules;
    expect(restored.performanceAuto).toBe(true);
    expect(restored.performanceGc).toBe("auto");
  });
});
