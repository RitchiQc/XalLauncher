import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { PerfBundlePanel } from "@/components/PerfBundlePanel";
import type { PerfBundleConvertReport, PerfBundleInfo, ProgressEvent } from "@/types";

const mocks = vi.hoisted(() => ({
  perfBundleInfo: vi.fn(),
  convertInstanceToPerf: vi.fn(),
  openPerfLocalDir: vi.fn(),
  listen: vi.fn(),
  perform: vi.fn(),
  refreshInstances: vi.fn(),
}));

vi.mock("@/lib/api", () => ({
  api: {
    perfBundleInfo: mocks.perfBundleInfo,
    convertInstanceToPerf: mocks.convertInstanceToPerf,
    openPerfLocalDir: mocks.openPerfLocalDir,
  },
}));

vi.mock("@tauri-apps/api/event", () => ({ listen: mocks.listen }));

vi.mock("@/state/LauncherContext", () => ({
  useLauncher: () => ({ perform: mocks.perform, refreshInstances: mocks.refreshInstances }),
}));

vi.mock("@/i18n", async () => {
  const { fr } = await vi.importActual<typeof import("@/i18n/fr")>("@/i18n/fr");
  return {
    useI18n: () => ({
      t: (key: keyof typeof fr, params?: Record<string, string | number>) => {
        const template: string = fr[key] ?? key;
        return params ? template.replace(/\{(\w+)\}/g, (_, name: string) => String(params[name] ?? "")) : template;
      },
    }),
  };
});

function makeInfo(overrides: Partial<PerfBundleInfo> = {}): PerfBundleInfo {
  return {
    supported: true,
    minecraft: "1.21.11",
    profiles: [{
      key: "vulkan",
      label: "Performance (Vulkan)",
      description: "Pack performance",
      entries: [
        { slug: "sodium", name: "Sodium", version: "0.8.15+mc1.21.11", note: "Rendu du terrain", group: "required", installed: true, provider: "modrinth", repo: "" },
        { slug: "modernfix", name: "ModernFix", version: "", note: "", group: "required", installed: false, provider: "curseforge", repo: "" },
        { slug: "debugify", name: "Debugify", version: "1.2", note: "", group: "optional", installed: false, provider: "modrinth", repo: "" },
      ],
    }],
    local: [
      { slug: "xalvulkan", name: "XalVulkan", version: "", note: "Backend Vulkan", group: "local", installed: false, provider: "local", repo: "RitchiQc/XalVulkan" },
    ],
    manual: [],
    localDir: "D:/data/local-mods/1.21.11",
    excluded: [],
    curseforgeReady: true,
    ...overrides,
  };
}

function makeReport(): PerfBundleConvertReport {
  return {
    instance: { id: "instance-1" } as PerfBundleConvertReport["instance"],
    installed: ["sodium-fabric.jar"],
    skipped: [],
    failed: [],
    localCopied: [],
    localMissing: ["XalVulkan"],
    excluded: [],
    disabledFiles: [],
    backup: null,
  };
}

afterEach(cleanup);

describe("PerfBundlePanel", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    mocks.perfBundleInfo.mockResolvedValue(makeInfo());
    mocks.perform.mockImplementation(async (action: () => Promise<unknown>) => action());
    mocks.convertInstanceToPerf.mockResolvedValue(makeReport());
    mocks.listen.mockResolvedValue(() => undefined);
  });

  it("affiche les badges Installé/Absent, les fournisseurs CurseForge et GitHub", async () => {
    render(<PerfBundlePanel instanceId="instance-1" />);

    expect(await screen.findByText("Sodium")).toBeInTheDocument();
    expect(screen.getByText("Installé")).toHaveClass("perf-badge", "ok");
    expect(screen.getAllByText("Absent")[0]).toHaveClass("perf-badge");
    expect(screen.getByText("CurseForge")).toBeInTheDocument();
    expect(screen.getByText("GitHub · RitchiQc/XalVulkan")).toBeInTheDocument();
  });

  it("convertit sans dupliquer par défaut puis affiche le rapport et recharge l’état", async () => {
    render(<PerfBundlePanel instanceId="instance-1" />);

    fireEvent.click(await screen.findByRole("button", { name: "Convertir en XalPackPerf" }));

    await waitFor(() => expect(mocks.convertInstanceToPerf).toHaveBeenCalledWith(
      "instance-1", "vulkan", [], false, false, false, false, true,
    ));
    expect(await screen.findByText(/Installés : 1/)).toBeInTheDocument();
    await waitFor(() => expect(mocks.perfBundleInfo).toHaveBeenCalledTimes(2));
    expect(mocks.refreshInstances).toHaveBeenCalled();
  });

  it("affiche la barre de chargement pendant la conversion", async () => {
    let progressHandler: ((event: { payload: ProgressEvent }) => void) | undefined;
    mocks.listen.mockImplementation(async (_event: string, handler: (event: { payload: ProgressEvent }) => void) => {
      progressHandler = handler;
      return () => undefined;
    });
    let resolveConvert: (report: PerfBundleConvertReport) => void = () => undefined;
    mocks.convertInstanceToPerf.mockImplementation(() => new Promise<PerfBundleConvertReport>((resolve) => { resolveConvert = resolve; }));
    render(<PerfBundlePanel instanceId="instance-1" />);

    const button = await screen.findByRole("button", { name: "Convertir en XalPackPerf" });
    fireEvent.click(button);
    await waitFor(() => expect(mocks.convertInstanceToPerf).toHaveBeenCalled());
    expect(button).toBeDisabled();

    act(() => {
      progressHandler?.({ payload: { operation: "perf", label: "Installation des mods du pack", current: 1, total: 4 } });
    });
    expect(await screen.findByText("Installation des mods du pack · 1/4")).toBeInTheDocument();

    await act(async () => { resolveConvert(makeReport()); });
    await waitFor(() => expect(screen.queryByText("Installation des mods du pack · 1/4")).toBeNull());
  });
});
