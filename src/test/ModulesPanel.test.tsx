import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { ModulesPanel } from "@/components/ModulesPanel";
import { defaultModules } from "@/types";
import type { Instance } from "@/types";

const mocks = vi.hoisted(() => ({
  updateInstance: vi.fn(),
  readGcScan: vi.fn(),
  perform: vi.fn(),
}));

vi.mock("@/lib/api", () => ({
  api: { updateInstance: mocks.updateInstance, readGcScan: mocks.readGcScan },
}));

vi.mock("@/state/LauncherContext", () => ({
  useLauncher: () => ({ perform: mocks.perform, gcScans: {} }),
}));

function makeInstance(overrides: Partial<Instance> = {}): Instance {
  return {
    id: "instance-1", name: "Test", versionId: "1.21.4", loader: "vanilla", color: "#8b5cf6",
    memoryMin: 512, memoryMax: 4096, resolutionWidth: 1280, resolutionHeight: 720,
    fullscreen: false, closeOnLaunch: false, jvmArguments: "", javaMajor: 21,
    createdAt: "2026-01-01T00:00:00Z", totalPlaySeconds: 0,
    modules: { ...defaultModules, performance: true, performanceJvm: true },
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
    mocks.perform.mockImplementation(async (action: () => Promise<unknown>) => action());
    mocks.updateInstance.mockResolvedValue(makeInstance());
  });

  it("bloque les presets GC trop récents pour le Java de l’instance", async () => {
    renderPanel(makeInstance({ javaMajor: 8 }));

    await waitFor(() => expect(mocks.readGcScan).toHaveBeenCalledWith("instance-1"));
    expect(screen.getByRole("checkbox", { name: /^G1 / })).toBeChecked();
    expect(screen.getByRole("checkbox", { name: "ZGC Java 15+ requis" })).toBeDisabled();
    expect(screen.getByRole("checkbox", { name: "Shenandoah Java 15+ requis" })).toBeDisabled();
    expect(screen.getByRole("checkbox", { name: "Shenandoah générationnel Java 25+ requis" })).toBeDisabled();
    expect(screen.getAllByText("Java 15+ requis").length).toBeGreaterThan(0);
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
});
