import type { ReactElement } from "react";
import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { MemoryRouter } from "react-router-dom";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { ProjectBrowser, resetPackContentsCache } from "@/components/ProjectBrowser";
import { ModPicker } from "@/components/ModPicker";
import type { ContentEntry, Instance, ModrinthVersion, ProjectHit } from "@/types";

const mocks = vi.hoisted(() => ({
  search: vi.fn(),
  searchCurseforge: vi.fn(),
  searchCurseforgeBySlug: vi.fn(),
  searchHorizon: vi.fn(),
  projectVersions: vi.fn(),
  curseforgeVersions: vi.fn(),
  horizonVersions: vi.fn(),
  installProject: vi.fn(),
  installCurseforgeProject: vi.fn(),
  installHorizonProject: vi.fn(),
  installHorizonModpack: vi.fn(),
  installModpack: vi.fn(),
  installCurseforgeModpack: vi.fn(),
  inspectCurseforgeModpack: vi.fn(),
  curseforgeKeyStatus: vi.fn(),
  crossProviderMatches: vi.fn(),
  categories: vi.fn(),
  providerProjects: vi.fn(),
  modpackContents: vi.fn(),
  listPackContents: vi.fn(),
  versions: vi.fn(),
  perform: vi.fn(),
  notify: vi.fn(),
  onContentInstalled: vi.fn(),
  onModpackInstalled: vi.fn(),
}));

vi.mock("@/lib/api", () => ({
  api: {
    search: mocks.search,
    searchCurseforge: mocks.searchCurseforge,
    searchCurseforgeBySlug: mocks.searchCurseforgeBySlug,
    searchHorizon: mocks.searchHorizon,
    projectVersions: mocks.projectVersions,
    curseforgeVersions: mocks.curseforgeVersions,
    horizonVersions: mocks.horizonVersions,
    installProject: mocks.installProject,
    installCurseforgeProject: mocks.installCurseforgeProject,
    installHorizonProject: mocks.installHorizonProject,
    installHorizonModpack: mocks.installHorizonModpack,
    installModpack: mocks.installModpack,
    installCurseforgeModpack: mocks.installCurseforgeModpack,
    inspectCurseforgeModpack: mocks.inspectCurseforgeModpack,
    curseforgeKeyStatus: mocks.curseforgeKeyStatus,
    crossProviderMatches: mocks.crossProviderMatches,
    categories: mocks.categories,
    providerProjects: mocks.providerProjects,
    modpackContents: mocks.modpackContents,
    listPackContents: mocks.listPackContents,
    versions: mocks.versions,
  },
  errorMessage: (error: unknown) => typeof error === "string" ? error : "Erreur",
}));
vi.mock("@/state/LauncherContext", () => ({
  useLauncher: () => ({ perform: mocks.perform, notify: mocks.notify }),
}));
vi.mock("@tauri-apps/plugin-opener", () => ({ openUrl: vi.fn() }));
vi.mock("@/lib/security", () => ({ confirmCodeExecution: vi.fn().mockResolvedValue(true), confirmHorizonModpack: vi.fn().mockResolvedValue(true), confirmHorizonNative: vi.fn().mockResolvedValue(true) }));

const instance: Instance = {
  id: "instance-1", name: "Test", versionId: "1.21.1", loader: "fabric", color: "#8b5cf6",
  memoryMin: 512, memoryMax: 4096, resolutionWidth: 1280, resolutionHeight: 720,
  fullscreen: false, closeOnLaunch: false, jvmArguments: "", createdAt: "2025-01-01T00:00:00Z", totalPlaySeconds: 0,
};
const project: ProjectHit = {
  projectId: "sodium", slug: "sodium", title: "Sodium", description: "Optimisations", author: "CaffeineMC",
  downloads: 1000, follows: 100, projectType: "mod", versions: ["1.21.1"],
};
const versions: ModrinthVersion[] = [
  { id: "new", name: "Sodium 0.7", versionNumber: "0.7.0", versionType: "release", datePublished: "2025-02-01T00:00:00Z", gameVersions: ["1.21.1"], loaders: ["fabric"] },
  { id: "old", name: "Sodium 0.6", versionNumber: "0.6.13", versionType: "release", datePublished: "2025-01-01T00:00:00Z", gameVersions: ["1.21.1"], loaders: ["fabric"] },
];
const installed: ContentEntry = {
  fileName: "sodium.jar", kind: "mod", enabled: true, size: 100, modifiedAt: "2025-02-01T00:00:00Z",
  projectId: "sodium", projectTitle: "Sodium", versionId: "new",
};
const horizonInstance: Instance = { ...instance, versionId: "26.3", loader: "horizon" };
const horizonProject: ProjectHit = {
  projectId: "coords_hud", slug: "coords_hud", title: "Coordinates HUD", description: "Coordonnées",
  author: "Horizon", downloads: 2000, follows: 50, projectType: "mod", versions: ["26.3"],
  provider: "horizon",
};
const horizonVersions: ModrinthVersion[] = [
  { id: "0.1.0", name: "Coordinates HUD 0.1.0", versionNumber: "0.1.0", versionType: "release", datePublished: "2026-11-09", gameVersions: ["26.3"], loaders: ["horizon"] },
];
const curseforgeProject: ProjectHit = {
  projectId: "238222", slug: "jei", title: "JEI", description: "Recettes", author: "mezz",
  downloads: 3000, follows: 200, projectType: "mod", versions: ["1.21.1"], provider: "curseforge",
};
const curseforgeVersions: ModrinthVersion[] = [
  { id: "5000", name: "JEI 19.0", versionNumber: "19.0", versionType: "release", datePublished: "2025-03-01T00:00:00Z", gameVersions: ["1.21.1"], loaders: ["Fabric"], fileName: "jei-1.21.1.jar" },
];
const nativeHorizonProject: ProjectHit = {
  projectId: "zoom", slug: "zoom", title: "Zoom", description: "Zoom natif", author: "Horizon",
  downloads: 4000, follows: 80, projectType: "native-mod", versions: ["26.3"], provider: "horizon",
};
const nativeHorizonVersions: ModrinthVersion[] = [
  { id: "2.0.0", name: "Zoom 2.0.0", versionNumber: "2.0.0", versionType: "release", datePublished: "2026-10-29", gameVersions: ["26.3"], loaders: ["horizon"] },
];
const horizonModpackProject: ProjectHit = {
  projectId: "atomic_industry", slug: "atomic_industry", title: "Atomic Industry", description: "Pack tech", author: "bioneisme",
  downloads: 1200, follows: 40, projectType: "modpack", versions: ["26.3"], provider: "horizon",
};
const horizonPackInstance: Instance = { ...horizonInstance, id: "horizon-pack", name: "Atomic Industry" };

function renderBrowser(ui: ReactElement) {
  return render(<MemoryRouter>{ui}</MemoryRouter>);
}

afterEach(cleanup);
beforeEach(() => {
  vi.clearAllMocks();
  localStorage.clear();
  resetPackContentsCache();
  vi.stubGlobal("IntersectionObserver", class {
    private callback: IntersectionObserverCallback;
    constructor(callback: IntersectionObserverCallback) { this.callback = callback; }
    observe() { this.callback([{ isIntersecting: true } as IntersectionObserverEntry], this as unknown as IntersectionObserver); }
    unobserve() { return undefined; }
    disconnect() { return undefined; }
    takeRecords() { return []; }
  });
  mocks.search.mockResolvedValue([project]);
  mocks.searchCurseforge.mockResolvedValue([curseforgeProject]);
  mocks.searchCurseforgeBySlug.mockResolvedValue([]);
  mocks.searchHorizon.mockResolvedValue([horizonProject]);
  mocks.projectVersions.mockResolvedValue(versions);
  mocks.curseforgeVersions.mockResolvedValue(curseforgeVersions);
  mocks.horizonVersions.mockResolvedValue(horizonVersions);
  mocks.installProject.mockResolvedValue({ fileName: "sodium.jar" });
  mocks.installCurseforgeProject.mockResolvedValue({ fileName: "jei.jar" });
  mocks.installHorizonProject.mockResolvedValue({ fileName: "coords_hud.hmod" });
  mocks.installHorizonModpack.mockResolvedValue(horizonPackInstance);
  mocks.installCurseforgeModpack.mockResolvedValue({
    instance: { id: "cf-pack", name: "JEI Pack", versionId: "1.21.1", loader: "fabric", color: "#8b5cf6", memoryMin: 512, memoryMax: 4096, resolutionWidth: 1280, resolutionHeight: 720, fullscreen: false, closeOnLaunch: false, jvmArguments: "", createdAt: "2025-03-01T00:00:00Z", totalPlaySeconds: 0 },
    skipped: [],
    substituted: [],
  });
  mocks.inspectCurseforgeModpack.mockResolvedValue({ installable: true, packBlocked: false, fileCount: 12, blocked: [] });
  mocks.curseforgeKeyStatus.mockResolvedValue({ configured: true, source: "vault" });
  mocks.crossProviderMatches.mockResolvedValue([]);
  mocks.categories.mockResolvedValue([]);
  mocks.providerProjects.mockResolvedValue([]);
  mocks.modpackContents.mockResolvedValue([]);
  mocks.listPackContents.mockResolvedValue([]);
  mocks.versions.mockResolvedValue([]);
  mocks.perform.mockImplementation(async (action: () => Promise<unknown>) => action());
  mocks.onContentInstalled.mockResolvedValue(undefined);
});

describe("ProjectBrowser", () => {
  it("installe une ancienne version choisie sans avertissement pour un mod Modrinth", async () => {
    const confirm = vi.spyOn(window, "confirm");
    renderBrowser(<ProjectBrowser kind="mod" instance={instance} onContentInstalled={mocks.onContentInstalled} />);

    fireEvent.click(await screen.findByRole("button", { name: "Installer" }));
    const select = await screen.findByRole("combobox", { name: "Version du contenu" });
    expect(select).toHaveValue("new");
    expect(screen.getByRole("option", { name: "0.6.13 · release" })).toBeInTheDocument();

    fireEvent.change(select, { target: { value: "old" } });
    fireEvent.click(screen.getByRole("button", { name: "Installer cette version" }));

    await waitFor(() => expect(mocks.installProject).toHaveBeenCalledWith("sodium", "instance-1", "old"));
    expect(mocks.projectVersions).toHaveBeenCalledWith("sodium", "instance-1");
    expect(mocks.onContentInstalled).toHaveBeenCalledOnce();
    expect(confirm).not.toHaveBeenCalled();
  });

  it("marque la version installée et permet seulement son remplacement par une autre", async () => {
    renderBrowser(<ProjectBrowser kind="mod" instance={instance} installedContent={[installed]} onContentInstalled={mocks.onContentInstalled} />);

    expect(await screen.findByText("Installé")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Versions" }));
    const select = await screen.findByRole("combobox", { name: "Version du contenu" });
    expect(select).toHaveValue("new");
    expect(screen.getByRole("option", { name: "0.7.0 · release · installée" })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Version installée" })).toBeDisabled();

    fireEvent.change(select, { target: { value: "old" } });
    fireEvent.click(screen.getByRole("button", { name: "Remplacer par cette version" }));
    await waitFor(() => expect(mocks.installProject).toHaveBeenCalledWith("sodium", "instance-1", "old"));
    expect(mocks.onContentInstalled).toHaveBeenCalledOnce();
  });

  it("marque un mod natif Horizon installé", async () => {
    mocks.searchHorizon.mockResolvedValue([nativeHorizonProject]);
    mocks.horizonVersions.mockResolvedValue(nativeHorizonVersions);
    const installedNative: ContentEntry = {
      fileName: "zoom", kind: "native-mod", enabled: true, size: 2048, modifiedAt: "2026-10-29T00:00:00Z",
      projectId: "zoom", projectTitle: "Zoom", versionId: "2.0.0", provider: "horizon",
    };
    renderBrowser(<ProjectBrowser kind="native-mod" instance={horizonInstance} installedContent={[installedNative]} onContentInstalled={mocks.onContentInstalled} />);

    expect(await screen.findByText("Zoom")).toBeInTheDocument();
    expect(screen.getByText("Installé")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Versions" })).toBeInTheDocument();
  });

  it("charge la page suivante avec le bon décalage", async () => {
    const firstPage = Array.from({ length: 24 }, (_, index) => ({
      ...project, projectId: `mod-${index}`, slug: `mod-${index}`, title: `Mod ${index}`,
    }));
    mocks.search.mockReset();
    mocks.search.mockResolvedValueOnce(firstPage).mockResolvedValueOnce([project]);

    renderBrowser(<ProjectBrowser kind="mod" instance={instance} onContentInstalled={mocks.onContentInstalled} />);
    expect(await screen.findByText("Mod 0")).toBeInTheDocument();
    await waitFor(() => expect(mocks.search).toHaveBeenLastCalledWith("", "mod", "1.21.1", "fabric", 24, "relevance", undefined));
    expect(await screen.findByText("Sodium")).toBeInTheDocument();
  });

  it("trie les résultats côté Modrinth", async () => {
    renderBrowser(<ProjectBrowser kind="mod" instance={instance} onContentInstalled={mocks.onContentInstalled} />);
    await screen.findByText("Sodium");
    fireEvent.change(screen.getByRole("combobox", { name: "Trier les résultats" }), { target: { value: "downloads" } });
    await waitFor(() => expect(mocks.search).toHaveBeenLastCalledWith("", "mod", "1.21.1", "fabric", 0, "downloads", undefined));
  });

  it("interroge le registre Horizon pour une instance Horizon", async () => {
    renderBrowser(<ProjectBrowser kind="mod" instance={horizonInstance} onContentInstalled={mocks.onContentInstalled} />);

    expect(await screen.findByText("Coordinates HUD")).toBeInTheDocument();
    expect(mocks.searchHorizon).toHaveBeenCalledWith("", "mod", "26.3", "horizon", 0, "relevance", undefined);
    expect(mocks.search).not.toHaveBeenCalled();

    fireEvent.click(screen.getByRole("button", { name: "Installer" }));
    const select = await screen.findByRole("combobox", { name: "Version du contenu" });
    expect(select).toHaveValue("0.1.0");
    fireEvent.click(screen.getByRole("button", { name: "Installer cette version" }));

    await waitFor(() => expect(mocks.installHorizonProject).toHaveBeenCalledWith("coords_hud", "instance-1", "0.1.0"));
    expect(mocks.horizonVersions).toHaveBeenCalledWith("coords_hud", "instance-1");
    expect(mocks.onContentInstalled).toHaveBeenCalledOnce();
  });

  it("interroge le registre Horizon pour les mods natifs et affiche le build requis", async () => {
    mocks.searchHorizon.mockResolvedValue([nativeHorizonProject]);
    mocks.horizonVersions.mockResolvedValue(nativeHorizonVersions);
    renderBrowser(<ProjectBrowser kind="native-mod" instance={horizonInstance} onContentInstalled={mocks.onContentInstalled} />);

    expect(await screen.findByText("Zoom")).toBeInTheDocument();
    expect(mocks.searchHorizon).toHaveBeenCalledWith("", "native-mod", "26.3", "horizon", 0, "relevance", undefined);
    fireEvent.click(screen.getByRole("button", { name: "Installer" }));
    expect(await screen.findByText(/horizon-native-mods/)).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Installer cette version" }));

    await waitFor(() => expect(mocks.installHorizonProject).toHaveBeenCalledWith("zoom", "instance-1", "2.0.0"));
    expect(mocks.onContentInstalled).toHaveBeenCalledOnce();
  });

  it("installe un modpack Horizon depuis la Bibliothèque", async () => {
    mocks.searchHorizon.mockResolvedValue([horizonModpackProject]);
    renderBrowser(<ProjectBrowser kind="modpack" onModpackInstalled={mocks.onModpackInstalled} />);
    await screen.findByText("Sodium");

    fireEvent.click(screen.getByRole("button", { name: "Horizon" }));
    expect(await screen.findByText("Atomic Industry")).toBeInTheDocument();
    expect(mocks.searchHorizon).toHaveBeenCalledWith("", "modpack", "26.3", "horizon", 0, "relevance", undefined);

    fireEvent.click(screen.getByRole("button", { name: "Installer" }));

    await waitFor(() => expect(mocks.installHorizonModpack).toHaveBeenCalledWith("atomic_industry"));
    expect(mocks.onModpackInstalled).toHaveBeenCalledWith(expect.objectContaining({ id: "horizon-pack" }));
  });

  it("bascule sur CurseForge et interroge l’API avec la clé configurée", async () => {
    renderBrowser(<ProjectBrowser kind="mod" instance={instance} onContentInstalled={mocks.onContentInstalled} />);
    await screen.findByText("Sodium");

    fireEvent.click(screen.getByRole("button", { name: "CurseForge" }));

    expect(await screen.findByText("JEI")).toBeInTheDocument();
    expect(mocks.curseforgeKeyStatus).toHaveBeenCalled();
    expect(mocks.searchCurseforge).toHaveBeenCalledWith("", "mod", "1.21.1", "fabric", 0, "relevance", undefined);
  });

  it("demande la clé CurseForge quand elle n’est pas configurée", async () => {
    mocks.curseforgeKeyStatus.mockResolvedValue({ configured: false });
    renderBrowser(<ProjectBrowser kind="mod" instance={instance} onContentInstalled={mocks.onContentInstalled} />);
    await screen.findByText("Sodium");

    fireEvent.click(screen.getByRole("button", { name: "CurseForge" }));

    expect(await screen.findByText("Clé API CurseForge requise")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Configurer CurseForge" })).toBeInTheDocument();
    expect(mocks.searchCurseforge).not.toHaveBeenCalled();
  });

  it("installe une version CurseForge", async () => {
    renderBrowser(<ProjectBrowser kind="mod" instance={instance} onContentInstalled={mocks.onContentInstalled} />);
    await screen.findByText("Sodium");
    fireEvent.click(screen.getByRole("button", { name: "CurseForge" }));
    await screen.findByText("JEI");

    fireEvent.click(screen.getByRole("button", { name: "Installer" }));
    const select = await screen.findByRole("combobox", { name: "Version du contenu" });
    expect(select).toHaveValue("5000");
    fireEvent.click(screen.getByRole("button", { name: "Installer cette version" }));

    await waitFor(() => expect(mocks.installCurseforgeProject).toHaveBeenCalledWith("238222", "instance-1", "5000"));
    expect(mocks.curseforgeVersions).toHaveBeenCalledWith("238222", "instance-1");
    expect(mocks.onContentInstalled).toHaveBeenCalledOnce();
  });

  it("installe un modpack CurseForge depuis la Bibliothèque", async () => {
    mocks.searchCurseforge.mockResolvedValue([{ ...curseforgeProject, projectType: "modpack" }]);
    renderBrowser(<ProjectBrowser kind="modpack" onModpackInstalled={mocks.onModpackInstalled} />);
    await screen.findByText("Sodium");
    fireEvent.click(screen.getByRole("button", { name: "CurseForge" }));
    await screen.findByText("JEI");

    fireEvent.click(screen.getByRole("button", { name: "Installer" }));

    await waitFor(() => expect(mocks.inspectCurseforgeModpack).toHaveBeenCalledWith("238222"));
    await waitFor(() => expect(mocks.installCurseforgeModpack).toHaveBeenCalledWith("238222", false));
    expect(mocks.onModpackInstalled).toHaveBeenCalledWith(expect.objectContaining({ id: "cf-pack" }));
  });

  it("propose une installation partielle quand des mods CurseForge sont bloqués", async () => {
    const blocked = [{ projectId: "111", name: "Create Train Parts", url: "https://www.curseforge.com/minecraft/mc-mods/create-train-parts" }];
    mocks.searchCurseforge.mockResolvedValue([{ ...curseforgeProject, projectType: "modpack" }]);
    mocks.inspectCurseforgeModpack.mockResolvedValue({ installable: true, packBlocked: false, fileCount: 42, blocked });
    mocks.installCurseforgeModpack.mockResolvedValue({
      instance: { id: "cf-pack", name: "JEI Pack", versionId: "1.21.1", loader: "fabric", color: "#8b5cf6", memoryMin: 512, memoryMax: 4096, resolutionWidth: 1280, resolutionHeight: 720, fullscreen: false, closeOnLaunch: false, jvmArguments: "", createdAt: "2025-03-01T00:00:00Z", totalPlaySeconds: 0 },
      skipped: blocked,
      substituted: [],
    });
    renderBrowser(<ProjectBrowser kind="modpack" onModpackInstalled={mocks.onModpackInstalled} />);
    await screen.findByText("Sodium");
    fireEvent.click(screen.getByRole("button", { name: "CurseForge" }));
    await screen.findByText("JEI");

    fireEvent.click(screen.getByRole("button", { name: "Installer" }));

    expect(await screen.findByText("Téléchargement partiel")).toBeInTheDocument();
    expect(screen.getByText("Create Train Parts")).toBeInTheDocument();
    expect(mocks.installCurseforgeModpack).not.toHaveBeenCalled();

    fireEvent.click(screen.getByRole("button", { name: "Installer sans ces mods" }));

    await waitFor(() => expect(mocks.installCurseforgeModpack).toHaveBeenCalledWith("238222", true));
    expect(await screen.findByText("Modpack installé partiellement")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Ouvrir l’instance" }));
    expect(mocks.onModpackInstalled).toHaveBeenCalledWith(expect.objectContaining({ id: "cf-pack" }));
  });

  it("récupère automatiquement les mods bloqués identiques sur Modrinth", async () => {
    const substituted = [{
      projectId: "111",
      name: "Structory",
      substitute: { provider: "modrinth", projectId: "structory", versionId: "v1", fileName: "structory-1.20.1.jar" },
    }];
    mocks.searchCurseforge.mockResolvedValue([{ ...curseforgeProject, projectType: "modpack" }]);
    mocks.inspectCurseforgeModpack.mockResolvedValue({ installable: true, packBlocked: false, fileCount: 42, blocked: substituted });
    mocks.installCurseforgeModpack.mockResolvedValue({
      instance: { id: "cf-pack", name: "JEI Pack", versionId: "1.21.1", loader: "fabric", color: "#8b5cf6", memoryMin: 512, memoryMax: 4096, resolutionWidth: 1280, resolutionHeight: 720, fullscreen: false, closeOnLaunch: false, jvmArguments: "", createdAt: "2025-03-01T00:00:00Z", totalPlaySeconds: 0 },
      skipped: [],
      substituted,
    });
    renderBrowser(<ProjectBrowser kind="modpack" onModpackInstalled={mocks.onModpackInstalled} />);
    await screen.findByText("Sodium");
    fireEvent.click(screen.getByRole("button", { name: "CurseForge" }));
    await screen.findByText("JEI");

    fireEvent.click(screen.getByRole("button", { name: "Installer" }));

    await waitFor(() => expect(mocks.installCurseforgeModpack).toHaveBeenCalledWith("238222", true));
    expect(screen.queryByText("Téléchargement partiel")).not.toBeInTheDocument();
    expect(mocks.onModpackInstalled).toHaveBeenCalledWith(expect.objectContaining({ id: "cf-pack" }));
  });

  it("sépare les mods récupérables des mods à télécharger manuellement", async () => {
    const recoverable = {
      projectId: "111",
      name: "Structory",
      substitute: { provider: "modrinth", projectId: "structory", versionId: "v1", fileName: "structory.jar" },
    };
    const manual = [
      { projectId: "222", name: "Create Train Parts", url: "https://www.curseforge.com/minecraft/mc-mods/create-train-parts" },
      { projectId: "333", name: "Better Lanterns", url: "https://www.curseforge.com/minecraft/mc-mods/better-lanterns" },
    ];
    mocks.searchCurseforge.mockResolvedValue([{ ...curseforgeProject, projectType: "modpack" }]);
    mocks.inspectCurseforgeModpack.mockResolvedValue({ installable: true, packBlocked: false, fileCount: 42, blocked: [recoverable, ...manual] });
    renderBrowser(<ProjectBrowser kind="modpack" onModpackInstalled={mocks.onModpackInstalled} />);
    await screen.findByText("Sodium");
    fireEvent.click(screen.getByRole("button", { name: "CurseForge" }));
    await screen.findByText("JEI");

    fireEvent.click(screen.getByRole("button", { name: "Installer" }));

    expect(await screen.findByText("Téléchargement partiel")).toBeInTheDocument();
    expect(screen.getByText("Structory")).toBeInTheDocument();
    expect(screen.getByText(/Modrinth · structory\.jar/)).toBeInTheDocument();
    expect(screen.getByText("Better Lanterns")).toBeInTheDocument();
    expect(mocks.installCurseforgeModpack).not.toHaveBeenCalled();

    fireEvent.click(screen.getByRole("button", { name: "Installer sans les 2 mods restants" }));

    await waitFor(() => expect(mocks.installCurseforgeModpack).toHaveBeenCalledWith("238222", true));
  });

  it("bloque l'installation d'un projet CurseForge interdit par son auteur", async () => {
    mocks.searchCurseforge.mockResolvedValue([{ ...curseforgeProject, projectType: "modpack", distributionBlocked: true }]);
    renderBrowser(<ProjectBrowser kind="modpack" onModpackInstalled={mocks.onModpackInstalled} />);
    await screen.findByText("Sodium");
    fireEvent.click(screen.getByRole("button", { name: "CurseForge" }));
    await screen.findByText("JEI");

    const card = screen.getByText("JEI").closest("article") as HTMLElement;
    expect(within(card).getByText("Téléchargement API indisponible")).toBeInTheDocument();
    expect((card.querySelector(".project-install") as HTMLElement).textContent).toContain("Ouvrir sur CurseForge");
    expect(within(card).queryByRole("button", { name: "Installer" })).not.toBeInTheDocument();
  });

  it("reconnaît un contenu CurseForge déjà installé depuis Modrinth", async () => {
    mocks.crossProviderMatches.mockResolvedValue([
      { projectId: "238222", fileName: "jei-1.21.1.jar", installedProvider: "modrinth" },
    ]);
    renderBrowser(<ProjectBrowser kind="mod" instance={instance} onContentInstalled={mocks.onContentInstalled} />);
    await screen.findByText("Sodium");

    fireEvent.click(screen.getByRole("button", { name: "CurseForge" }));
    await screen.findByText("JEI");
    expect(mocks.crossProviderMatches).toHaveBeenCalledWith("instance-1", "mod", "curseforge");

    const row = screen.getByText("JEI").closest("article");
    expect(row).not.toBeNull();
    fireEvent.click(within(row as HTMLElement).getByRole("button", { name: "Versions" }));

    expect(await screen.findByText(/Déjà installé depuis Modrinth/)).toBeInTheDocument();
    const select = await screen.findByRole("combobox", { name: "Version du contenu" });
    expect(select).toHaveValue("5000");
    expect(screen.getByRole("button", { name: "Version installée" })).toBeDisabled();
    expect(mocks.installCurseforgeProject).not.toHaveBeenCalled();
  });

  it("conserve la liste pendant l'installation", async () => {
    renderBrowser(<ProjectBrowser kind="mod" instance={instance} onContentInstalled={mocks.onContentInstalled} />);
    fireEvent.click(await screen.findByRole("button", { name: "Installer" }));
    fireEvent.click(await screen.findByRole("button", { name: "Installer cette version" }));

    await waitFor(() => expect(mocks.onContentInstalled).toHaveBeenCalledOnce());
    expect(screen.getByText("Sodium")).toBeInTheDocument();
    expect(document.querySelectorAll(".skeleton")).toHaveLength(0);
  });

  it("propose de remonter en haut une fois la liste défilée", async () => {
    const { container } = render(<MemoryRouter><div className="content"><ProjectBrowser kind="mod" instance={instance} onContentInstalled={mocks.onContentInstalled} /></div></MemoryRouter>);
    await screen.findByText("Sodium");
    const scroller = container.querySelector(".content") as HTMLElement;
    let top = 0;
    Object.defineProperty(scroller, "scrollTop", { configurable: true, get: () => top, set: (value: number) => { top = value; } });
    const scrollTo = vi.fn();
    Object.defineProperty(scroller, "scrollTo", { configurable: true, value: scrollTo });

    top = 640;
    fireEvent.scroll(scroller);
    const button = await screen.findByRole("button", { name: "Remonter en haut" });
    fireEvent.click(button);
    expect(scrollTo).toHaveBeenCalledWith({ top: 0, behavior: expect.any(String) });
  });

  it("active « Correspondants seulement » dès qu'un mod est mémorisé", async () => {
    const packA: ProjectHit = { ...project, projectId: "pack-a", slug: "pack-a", title: "Pack A", projectType: "modpack" };
    const packB: ProjectHit = { ...project, projectId: "pack-b", slug: "pack-b", title: "Pack B", projectType: "modpack" };
    mocks.search.mockResolvedValue([packA, packB]);
    mocks.modpackContents.mockImplementation(async (_provider: string, ids: string[]) => ids.map((id) => ({
      provider: "modrinth" as const,
      projectId: id,
      versionId: "v1",
      projectIds: id === "pack-a" ? ["iris", "sodium"] : ["sodium"],
      fileNames: [],
      resolvedAt: "2026-01-01T00:00:00Z",
    })));
    localStorage.setItem("xal-required-mods", JSON.stringify({
      modrinth: [{ projectId: "iris", slug: "iris", title: "Iris", description: "", author: "", downloads: 0, follows: 0, projectType: "mod", versions: [] }],
    }));

    renderBrowser(<ProjectBrowser kind="modpack" onModpackInstalled={mocks.onModpackInstalled} />);

    await waitFor(() => expect(mocks.search).toHaveBeenCalled());
    expect(await screen.findByText("Pack A")).toBeInTheDocument();
    await waitFor(() => expect(mocks.modpackContents).toHaveBeenCalledWith("modrinth", ["pack-a", "pack-b"]));

    // Le filtre est coché automatiquement et masque les non-correspondants.
    const filter = screen.getByRole("checkbox", { name: /Correspondants seulement/ });
    expect(filter).toBeChecked();
    expect(screen.queryByText("Pack B")).not.toBeInTheDocument();

    // Décoché volontairement : les autres packs réapparaissent avec leur statut.
    fireEvent.click(filter);
    expect(await screen.findByText("Il manque des mods requis")).toBeInTheDocument();
    expect(screen.getByText("Pack B")).toBeInTheDocument();
    expect(screen.getByText("1/1 mods requis")).toBeInTheDocument();
  });

  it("désactive « Correspondants seulement » quand aucun mod n'est choisi", async () => {
    renderBrowser(<ProjectBrowser kind="modpack" onModpackInstalled={mocks.onModpackInstalled} />);
    await waitFor(() => expect(mocks.search).toHaveBeenCalled());
    expect(screen.getByRole("checkbox", { name: /Correspondants seulement/ })).toBeDisabled();
  });

  it("charge automatiquement les pages suivantes pour trouver les correspondants", async () => {
    const firstPage = Array.from({ length: 24 }, (_, index) => ({
      ...project, projectId: `pack-${index}`, slug: `pack-${index}`, title: `Pack ${index}`, projectType: "modpack",
    }));
    const secondPage: ProjectHit[] = [{ ...project, projectId: "target", slug: "target", title: "Pack Cible", projectType: "modpack" }];
    mocks.search.mockReset();
    mocks.search.mockResolvedValueOnce(firstPage).mockResolvedValue(secondPage);
    mocks.modpackContents.mockImplementation(async (_provider: string, ids: string[]) => ids.map((id) => ({
      provider: "modrinth" as const,
      projectId: id,
      versionId: "v1",
      projectIds: id === "target" ? ["iris"] : ["sodium"],
      fileNames: [],
      resolvedAt: "2026-01-01T00:00:00Z",
    })));
    localStorage.setItem("xal-required-mods", JSON.stringify({
      modrinth: [{ projectId: "iris", slug: "iris", title: "Iris", description: "", author: "", downloads: 0, follows: 0, projectType: "mod", versions: [] }],
    }));

    renderBrowser(<ProjectBrowser kind="modpack" onModpackInstalled={mocks.onModpackInstalled} />);

    // Sans aucun clic : la page suivante est demandée puis le correspondant apparaît.
    await waitFor(() => expect(mocks.search).toHaveBeenCalledWith("", "modpack", undefined, undefined, 24, "relevance", undefined));
    expect(await screen.findByText("Pack Cible")).toBeInTheDocument();
  });

  it("garde les modpacks visibles pendant l'analyse et signale les échecs", async () => {
    const packA: ProjectHit = { ...project, projectId: "pack-a", slug: "pack-a", title: "Pack A", projectType: "modpack" };
    const packB: ProjectHit = { ...project, projectId: "pack-b", slug: "pack-b", title: "Pack B", projectType: "modpack" };
    mocks.search.mockResolvedValue([packA, packB]);
    mocks.modpackContents.mockResolvedValue([
      { provider: "modrinth" as const, projectId: "pack-a", versionId: "v1", projectIds: ["iris"], fileNames: [], resolvedAt: "2026-01-01T00:00:00Z" },
      { provider: "modrinth" as const, projectId: "pack-b", versionId: "", projectIds: [], fileNames: [], unavailable: "Distribution restreinte : analyse du modpack impossible", unavailableKind: "restricted", resolvedAt: "2026-01-01T00:00:00Z" },
    ]);
    localStorage.setItem("xal-required-mods", JSON.stringify({
      modrinth: [{ projectId: "iris", slug: "iris", title: "Iris", description: "", author: "", downloads: 0, follows: 0, projectType: "mod", versions: [] }],
    }));

    renderBrowser(<ProjectBrowser kind="modpack" onModpackInstalled={mocks.onModpackInstalled} />);

    await waitFor(() => expect(mocks.search).toHaveBeenCalled());
    expect(await screen.findByText("Pack A")).toBeInTheDocument();
    // Le filtre auto-masque les non-correspondants : on le décoche pour inspecter les échecs.
    fireEvent.click(screen.getByRole("checkbox", { name: /Correspondants seulement/ }));
    expect(await screen.findByText("Pack B")).toBeInTheDocument();
    expect((await screen.findAllByText("Bloqué par l’auteur")).length).toBeGreaterThan(0);
    expect(screen.getByRole("button", { name: "Réessayer" })).toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: "Réessayer" }));
    await waitFor(() => expect(mocks.modpackContents).toHaveBeenCalledTimes(2));
  });

  it("masque les autres résultats quand on ne veut que les correspondants", async () => {
    const packA: ProjectHit = { ...project, projectId: "pack-a", slug: "pack-a", title: "Pack A", projectType: "modpack" };
    const packB: ProjectHit = { ...project, projectId: "pack-b", slug: "pack-b", title: "Pack B", projectType: "modpack" };
    mocks.search.mockResolvedValue([packA, packB]);
    mocks.modpackContents.mockResolvedValue([
      { provider: "modrinth" as const, projectId: "pack-a", versionId: "v1", projectIds: ["iris"], fileNames: [], resolvedAt: "2026-01-01T00:00:00Z" },
      { provider: "modrinth" as const, projectId: "pack-b", versionId: "v1", projectIds: ["sodium"], fileNames: [], resolvedAt: "2026-01-01T00:00:00Z" },
    ]);
    localStorage.setItem("xal-required-mods", JSON.stringify({
      modrinth: [{ projectId: "iris", slug: "iris", title: "Iris", description: "", author: "", downloads: 0, follows: 0, projectType: "mod", versions: [] }],
    }));

    renderBrowser(<ProjectBrowser kind="modpack" onModpackInstalled={mocks.onModpackInstalled} />);
    await waitFor(() => expect(mocks.modpackContents).toHaveBeenCalled());
    const filter = await screen.findByRole("checkbox", { name: /Correspondants seulement/ });
    expect(filter).toBeChecked();
    expect(await screen.findByText("Pack A")).toBeInTheDocument();
    expect(screen.queryByText("Pack B")).not.toBeInTheDocument();

    // Décocher réaffiche les autres résultats, recocher les masque à nouveau.
    fireEvent.click(filter);
    expect(await screen.findByText("Pack B")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("checkbox", { name: /Correspondants seulement/ }));
    await waitFor(() => expect(screen.queryByText("Pack B")).not.toBeInTheDocument());
    expect(screen.getByText("Pack A")).toBeInTheDocument();
  });

  it("restaure les pages déjà chargées quand on revient sur une recherche connue", async () => {
    const firstPage = Array.from({ length: 24 }, (_, index) => ({
      ...project, projectId: `mod-${index}`, slug: `mod-${index}`, title: `Mod ${index}`,
    }));
    mocks.search.mockReset();
    mocks.search.mockResolvedValueOnce(firstPage).mockResolvedValue([]);

    renderBrowser(<ProjectBrowser kind="mod" instance={instance} onContentInstalled={mocks.onContentInstalled} />);
    expect(await screen.findByText("Mod 0")).toBeInTheDocument();
    await waitFor(() => expect(mocks.search).toHaveBeenCalledWith("", "mod", "1.21.1", "fabric", 24, "relevance", undefined));
    expect(await screen.findByText("Mod 23")).toBeInTheDocument();

    fireEvent.change(screen.getByRole("combobox", { name: "Trier les résultats" }), { target: { value: "downloads" } });
    await waitFor(() => expect(mocks.search).toHaveBeenLastCalledWith("", "mod", "1.21.1", "fabric", 0, "downloads", undefined));

    fireEvent.change(screen.getByRole("combobox", { name: "Trier les résultats" }), { target: { value: "relevance" } });
    // Retour sur la signature initiale : les packs déjà chargés sont restaurés sans nouvelle requête.
    expect(await screen.findByText("Mod 23")).toBeInTheDocument();
    expect(mocks.search).toHaveBeenCalledTimes(3);
  });

  it("plafonne la sélection à dix mods obligatoires", () => {
    const selected: ProjectHit[] = Array.from({ length: 10 }, (_, index) => ({
      ...project, projectId: `mod-${index}`, slug: `mod-${index}`, title: `Mod ${index}`,
    }));
    renderBrowser(<ModPicker provider="modrinth" selected={selected} requireAll onChange={vi.fn()} onRequireAllChange={vi.fn()} />);

    expect(screen.getByText(/Mods obligatoires · 10\/10/)).toBeInTheDocument();
    expect(screen.getByPlaceholderText("Rechercher un mod à exiger…")).toBeDisabled();
    expect(screen.getByText(/Plafond atteint/)).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Tous requis" })).toHaveClass("active");
  });

  it("applique les catégories de la recherche avancée", async () => {
    mocks.categories.mockResolvedValue([{ id: "adventure", name: "Adventure" }]);
    renderBrowser(<ProjectBrowser kind="modpack" onModpackInstalled={mocks.onModpackInstalled} />);
    await screen.findByText("Sodium");

    fireEvent.click(screen.getByRole("button", { name: /Recherche avancée/ }));
    expect(mocks.categories).toHaveBeenCalledWith("modrinth", "modpack");
    fireEvent.click(await screen.findByRole("button", { name: "Adventure" }));

    await waitFor(() => expect(mocks.search).toHaveBeenLastCalledWith("", "modpack", undefined, undefined, 0, "relevance", { categories: ["adventure"] }));
  });

  it("filtre les résultats CurseForge hors sujet et récupère le mod par slug", async () => {
    const noise: ProjectHit[] = [
      { ...curseforgeProject, projectId: "111", slug: "mob-capture", title: "Mob Capture & Ally", description: "Create mob capture parcels", author: "WADYASI" },
      { ...curseforgeProject, projectId: "222", slug: "apotheosis-workbench", title: "Apotheosis Workbench", description: "Create powerful gear", author: "max888" },
    ];
    const create: ProjectHit = { ...curseforgeProject, projectId: "328085", slug: "create", title: "Create", description: "Aesthetic technology", author: "simibubi" };
    mocks.searchCurseforge.mockResolvedValue(noise);
    mocks.searchCurseforgeBySlug.mockResolvedValue([create]);

    renderBrowser(<ModPicker provider="curseforge" selected={[]} requireAll onChange={vi.fn()} onRequireAllChange={vi.fn()} />);
    fireEvent.change(screen.getByPlaceholderText("Rechercher un mod à exiger…"), { target: { value: "create" } });

    expect(await screen.findByText("Create")).toBeInTheDocument();
    expect(screen.queryByText("Mob Capture & Ally")).not.toBeInTheDocument();
    expect(screen.queryByText("Apotheosis Workbench")).not.toBeInTheDocument();
    await waitFor(() => expect(mocks.searchCurseforgeBySlug).toHaveBeenCalledWith("create", "mod"));
  });

  it("affiche une note quand CurseForge ne renvoie aucune correspondance pertinente", async () => {
    mocks.searchCurseforge.mockResolvedValue([
      { ...curseforgeProject, projectId: "111", slug: "mob-capture", title: "Mob Capture & Ally", description: "Capture mobs", author: "WADYASI" },
    ]);
    mocks.searchCurseforgeBySlug.mockResolvedValue([]);

    renderBrowser(<ModPicker provider="curseforge" selected={[]} requireAll onChange={vi.fn()} onRequireAllChange={vi.fn()} />);
    fireEvent.change(screen.getByPlaceholderText("Rechercher un mod à exiger…"), { target: { value: "create" } });

    expect(await screen.findByText(/ne renvoie pas de correspondance pertinente/)).toBeInTheDocument();
    expect(screen.queryByText("Mob Capture & Ally")).not.toBeInTheDocument();
  });
});
