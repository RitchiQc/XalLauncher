import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { GcAdviceCard } from "@/components/GcAdvisor";
import { defaultModules } from "@/types";
import type { GcScanReport, Instance } from "@/types";

const mocks = vi.hoisted(() => ({ applyGcPreset: vi.fn(), navigate: vi.fn() }));

vi.mock("@/state/LauncherContext", () => ({ useLauncher: () => ({ applyGcPreset: mocks.applyGcPreset }) }));
vi.mock("react-router-dom", () => ({ useNavigate: () => mocks.navigate, useLocation: () => ({ pathname: "/" }) }));

const baseInstance: Instance = {
  id: "inst", name: "Test", versionId: "1.20.1", loader: "fabric", color: "#8b5cf6",
  memoryMin: 512, memoryMax: 4096, resolutionWidth: 1280, resolutionHeight: 720,
  fullscreen: false, closeOnLaunch: false, jvmArguments: "", createdAt: "2026-01-01T00:00:00Z",
  totalPlaySeconds: 0,
  modules: { ...defaultModules, performance: true, performanceJvm: true, performanceGc: "g1" },
};

const scan: GcScanReport = {
  instanceId: "inst", preset: "g1", samples: 30, pauseAvgMs: 40, pauseMaxMs: 310, gcTimePercent: 12.4,
  heapUsedMb: 2048, heapMaxMb: 4096, elapsedSeconds: 400, confidence: "élevée",
  recommendation: "zgc_generational", reasons: ["Pauses max 310 ms"], running: false,
  updatedAt: "2026-01-02T00:00:00Z", history: [],
};

beforeEach(() => { localStorage.clear(); vi.clearAllMocks(); });
afterEach(cleanup);

describe("carte de conseil GC", () => {
  it("propose de passer à Java 21 en une seule action", () => {
    render(<GcAdviceCard instance={baseInstance} scan={scan} />);
    fireEvent.click(screen.getByRole("button", { name: "Passer à Java 21 et activer ZGC générationnel" }));
    expect(mocks.applyGcPreset).toHaveBeenCalledWith("inst", "zgc_generational", { javaMajor: 21 });
  });

  it("applique directement le GC quand Java est suffisant", () => {
    render(<GcAdviceCard instance={{ ...baseInstance, versionId: "1.21.1", javaMajor: 21 }} scan={scan} />);
    fireEvent.click(screen.getByRole("button", { name: "Appliquer ZGC générationnel" }));
    expect(mocks.applyGcPreset).toHaveBeenCalledWith("inst", "zgc_generational", undefined);
  });

  it("masque le conseil après « Plus tard »", () => {
    render(<GcAdviceCard instance={baseInstance} scan={scan} />);
    fireEvent.click(screen.getByRole("button", { name: "Plus tard" }));
    expect(screen.queryByRole("button", { name: /Java 21/ })).toBeNull();
  });
});
