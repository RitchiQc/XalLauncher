import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { PerfBundlePanel } from "@/components/PerfBundlePanel";
import type { PerfBundleConvertReport, PerfBundleInfo, ProgressEvent } from "@/types";

const mocks = vi.hoisted(() => ({
  perfBundleInfo: vi.fn(),
  scanPerfMods: vi.fn(),
  restoreCompatibleMods: vi.fn(),
  convertInstanceToPerf: vi.fn(),
  openPerfLocalDir: vi.fn(),
  setPerfSelection: vi.fn(),
  listen: vi.fn(),
  perform: vi.fn(),
  refreshInstances: vi.fn(),
}));

vi.mock("@/lib/api", () => ({
  api: {
    perfBundleInfo: mocks.perfBundleInfo,
    scanPerfMods: mocks.scanPerfMods,
    restoreCompatibleMods: mocks.restoreCompatibleMods,
    convertInstanceToPerf: mocks.convertInstanceToPerf,
    openPerfLocalDir: mocks.openPerfLocalDir,
    setPerfSelection: mocks.setPerfSelection,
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
      compose: false,
      nativeVulkan: true,
      disabled: false,
      disabledReason: "",
      warning: "",
      entries: [
        { slug: "sodium", name: "Sodium", version: "0.8.12+mc1.21.11", note: "Rendu du terrain", group: "required", installed: true, provider: "modrinth", repo: "", conflicts: [] },
        { slug: "modernfix-mvus", name: "ModernFix-mVUS", version: "5.26.3-build.2", note: "", group: "required", installed: false, provider: "modrinth", repo: "", conflicts: [] },
        { slug: "debugify", name: "Debugify", version: "1.2", note: "", group: "optional", installed: false, provider: "modrinth", repo: "", conflicts: [] },
        { slug: "cull-fewer-leaves", name: "Cull Fewer Leaves", version: "1.1.2+1.21.11", note: "", group: "optional", installed: false, provider: "modrinth", repo: "", conflicts: ["moreculling"] },
        { slug: "moreculling", name: "More Culling", version: "1.6.2", note: "", group: "optional", installed: false, provider: "modrinth", repo: "", conflicts: [] },
        { slug: "voxy", name: "Voxy", version: "0.2.16-beta", note: "", group: "optional", installed: false, provider: "modrinth", repo: "", conflicts: [] },
        { slug: "c2me-fabric", name: "C2ME", version: "0.4.0-alpha.0.28+1.21.11", note: "", group: "experimental", installed: false, provider: "modrinth", repo: "", conflicts: [] },
        { slug: "scalablelux", name: "ScalableLux", version: "0.3.0-alpha.0.3+1.21.11", note: "", group: "experimental", installed: false, provider: "modrinth", repo: "", conflicts: [] },
      ],
    }],
    local: [
      { slug: "xalvulkan", name: "XalVulkan", version: "", note: "Backend Vulkan", group: "local", installed: false, provider: "local", repo: "RitchiQc/XalVulkan", conflicts: [] },
    ],
    manual: [],
    localDir: "D:/data/local-mods/1.21.11",
    excluded: [],
    curseforgeReady: true,
    selectedProfile: null,
    selectedOptional: [],
    selectedExperimental: false,
    loaderVersion: "0.20.1",
    minLoader: "0.20.1",
    loaderOk: true,
    requiredJava: 21,
    javaOk: true,
    ...overrides,
  };
}

function makeReport(overrides: Partial<PerfBundleConvertReport> = {}): PerfBundleConvertReport {
  return {
    instance: { id: "instance-1" } as PerfBundleConvertReport["instance"],
    installed: ["sodium-fabric.jar"],
    skipped: [],
    failed: [],
    localCopied: [],
    localMissing: ["XalVulkan"],
    excluded: [],
    disabledFiles: [],
    conflicts: [],
    warnings: [],
    backup: null,
    requirements: {
      loaderBefore: "0.20.1",
      loaderAfter: "0.20.1",
      loaderRequired: "0.20.1",
      javaBefore: 21,
      javaAfter: 21,
      javaRequired: 21,
      repaired: [],
      deduplicated: [],
      warnings: [],
    },
    ...overrides,
  };
}

afterEach(cleanup);

describe("PerfBundlePanel", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    mocks.perfBundleInfo.mockResolvedValue(makeInfo());
    mocks.perform.mockImplementation(async (action: () => Promise<unknown>) => action());
    mocks.scanPerfMods.mockResolvedValue([]);
    mocks.restoreCompatibleMods.mockResolvedValue([]);
    mocks.convertInstanceToPerf.mockResolvedValue(makeReport());
    mocks.setPerfSelection.mockResolvedValue(undefined);
    mocks.listen.mockResolvedValue(() => undefined);
  });

  it("affiche les badges Installé/Absent et les fournisseurs GitHub", async () => {
    render(<PerfBundlePanel instanceId="instance-1" />);

    expect(await screen.findByText("Sodium")).toBeInTheDocument();
    expect(screen.getByText("Installé")).toHaveClass("perf-badge", "ok");
    expect(screen.getAllByText("Absent")[0]).toHaveClass("perf-badge");

    expect(screen.getByText("GitHub · RitchiQc/XalVulkan")).toBeInTheDocument();
    expect(screen.getByRole("checkbox", { name: /^Voxy/ })).toBeInTheDocument();
  });

  it("scanne les mods et restaure les compatibles", async () => {
    mocks.scanPerfMods.mockResolvedValue([
      { fileName: "voicechat.jar", modId: "voicechat", version: "2.6.27", verdict: "compatible", reason: "", evidence: [] },
      { fileName: "resourcify.jar", modId: "resourcify", version: "1.8.7", verdict: "incompatible", reason: "Références OpenGL dans le code de rendu", evidence: ["pkg/Renderer.class [GlTexture]"] },
      { fileName: "malilib.jar", modId: "malilib", version: "0.27.20", verdict: "exception", reason: "Mod du pack XalPackPerf (autorisé)", evidence: [] },
    ]);
    mocks.restoreCompatibleMods.mockResolvedValue(["voicechat.jar"]);
    render(<PerfBundlePanel instanceId="instance-1" />);

    fireEvent.click(await screen.findByRole("button", { name: "Analyser les mods" }));
    expect(await screen.findByText("Incompatible")).toBeInTheDocument();
    expect(screen.getByText(/Références OpenGL dans le code de rendu/)).toBeInTheDocument();
    expect(screen.queryByText("Compatible")).not.toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: "Restaurer les mods compatibles" }));
    expect(await screen.findByText(/Mods restaurés dans mods\/ : voicechat.jar/)).toBeInTheDocument();
    expect(mocks.restoreCompatibleMods).toHaveBeenCalledWith("instance-1");
  });

  it("convertit sans dupliquer par défaut puis affiche le rapport et recharge l’état", async () => {
    render(<PerfBundlePanel instanceId="instance-1" />);

    fireEvent.click(await screen.findByRole("button", { name: "Convertir en XalPackPerf" }));

    await waitFor(() => expect(mocks.convertInstanceToPerf).toHaveBeenCalledWith(
      "instance-1", "vulkan", [], false, false, false,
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

  it("restaure l’état On/Off enregistré des mods optionnels et expérimentaux", async () => {
    mocks.perfBundleInfo.mockResolvedValue(makeInfo({
      selectedOptional: ["moreculling"],
      selectedExperimental: true,
      selectedProfile: "vulkan",
    }));
    render(<PerfBundlePanel instanceId="instance-1" />);

    const moreCulling = await screen.findByRole("checkbox", { name: /^More Culling/ });
    const cullFewerLeaves = screen.getByRole("checkbox", { name: /^Cull Fewer Leaves/ });
    expect(moreCulling).toBeChecked();
    expect(cullFewerLeaves).not.toBeChecked();
    expect(screen.getByRole("checkbox", { name: /^C2ME/ })).toBeChecked();
  });

  it("rend les optionnels en conflit exclusifs et persiste le choix", async () => {
    render(<PerfBundlePanel instanceId="instance-1" />);

    const cullFewerLeaves = await screen.findByRole("checkbox", { name: /^Cull Fewer Leaves/ });
    const moreCulling = screen.getByRole("checkbox", { name: /^More Culling/ });

    fireEvent.click(cullFewerLeaves);
    await waitFor(() => expect(mocks.setPerfSelection).toHaveBeenCalledWith("instance-1", ["cull-fewer-leaves"], false));
    expect(cullFewerLeaves).toBeChecked();

    fireEvent.click(moreCulling);
    await waitFor(() => expect(mocks.setPerfSelection).toHaveBeenLastCalledWith("instance-1", ["moreculling"], false));
    expect(moreCulling).toBeChecked();
    expect(cullFewerLeaves).not.toBeChecked();
  });

  it("affiche les conflits écartés et les avertissements du rapport", async () => {
    mocks.convertInstanceToPerf.mockResolvedValue(makeReport({
      conflicts: ["cull-fewer-leaves"],
      warnings: ["cull-fewer-leaves est déclaré incompatible avec moreculling"],
    }));
    render(<PerfBundlePanel instanceId="instance-1" />);

    fireEvent.click(await screen.findByRole("button", { name: "Convertir en XalPackPerf" }));
    expect(await screen.findByText("Écartés (incompatibles) : cull-fewer-leaves")).toBeInTheDocument();
    expect(screen.getByText(/Conflits détectés :/)).toBeInTheDocument();
  });

  it("signale les prérequis du pack à corriger avant conversion", async () => {
    mocks.perfBundleInfo.mockResolvedValue(makeInfo({
      loaderVersion: "0.19.3",
      minLoader: "0.20.1",
      loaderOk: false,
      requiredJava: 25,
      javaOk: false,
    }));
    render(<PerfBundlePanel instanceId="instance-1" />);

    expect(await screen.findByText(/Fabric Loader 0.20.1 requis/)).toBeInTheDocument();
    expect(screen.getByText(/Java 25 requis/)).toBeInTheDocument();
  });

  it("affiche les prérequis relevés et les versions réparées après conversion", async () => {
    mocks.convertInstanceToPerf.mockResolvedValue(makeReport({
      requirements: {
        loaderBefore: "0.19.3",
        loaderAfter: "0.20.1",
        loaderRequired: "0.20.1",
        javaBefore: 21,
        javaAfter: 25,
        javaRequired: 25,
        repaired: ["Sodium", "Sodium Extra"],
        deduplicated: ["sodium-fabric-0.8.14+mc1.21.11.jar"],
        warnings: [],
      },
    }));
    render(<PerfBundlePanel instanceId="instance-1" />);

    fireEvent.click(await screen.findByRole("button", { name: "Convertir en XalPackPerf" }));
    expect(await screen.findByText("Fabric Loader mis à jour : 0.19.3 → 0.20.1")).toBeInTheDocument();
    expect(screen.getByText(/Java passé à 25/)).toBeInTheDocument();
    expect(screen.getByText("Versions du pack réparées : Sodium, Sodium Extra")).toBeInTheDocument();
    expect(screen.getByText(/Doublons écartés vers mods-disabled/)).toBeInTheDocument();
  });

  it("grise le profil Vulkan + Shaders avec une infobulle", async () => {
    const base = makeInfo();
    mocks.perfBundleInfo.mockResolvedValue({
      ...base,
      profiles: [
        ...base.profiles,
        {
          key: "vulkan-shaders",
          label: "Vulkan + Shaders",
          description: "Avec Iris",
          compose: true,
          nativeVulkan: false,
          disabled: true,
          disabledReason: "Iris Vulkan est en cours de développement — bientôt disponible.",
          warning: "",
          entries: [],
        },
      ],
    });
    render(<PerfBundlePanel instanceId="instance-1" />);

    const button = await screen.findByRole("button", { name: "Vulkan + Shaders" });
    expect(button).toBeDisabled();
    expect(button.parentElement).toHaveAttribute("title", "Iris Vulkan est en cours de développement — bientôt disponible.");
  });
});
