import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { ContentPanel } from "@/components/ContentPanel";
import type { ContentEntry, ContentUpdate, Instance } from "@/types";

const mocks = vi.hoisted(() => ({
  content: vi.fn(),
  contentPath: vi.fn(),
  deleteContent: vi.fn(),
  toggleContent: vi.fn(),
  importContents: vi.fn(),
  checkContentUpdates: vi.fn(),
  applyContentUpdates: vi.fn(),
  perform: vi.fn(),
  notify: vi.fn(),
  confirmAction: vi.fn(),
}));

vi.mock("@/lib/api", () => ({
  api: {
    content: mocks.content,
    contentPath: mocks.contentPath,
    deleteContent: mocks.deleteContent,
    toggleContent: mocks.toggleContent,
    importContents: mocks.importContents,
    checkContentUpdates: mocks.checkContentUpdates,
    applyContentUpdates: mocks.applyContentUpdates,
  },
  errorMessage: (error: unknown) => typeof error === "string" ? error : "Erreur",
}));
vi.mock("@/state/LauncherContext", () => ({ useLauncher: () => ({ perform: mocks.perform, notify: mocks.notify }) }));
vi.mock("@tauri-apps/api/core", () => ({ convertFileSrc: (path: string) => `asset://${path}` }));
vi.mock("@tauri-apps/api/webview", () => ({ getCurrentWebview: () => ({ onDragDropEvent: () => Promise.resolve(() => undefined) }) }));
vi.mock("@tauri-apps/plugin-dialog", () => ({ open: vi.fn() }));
vi.mock("@/lib/dialog", () => ({ confirmAction: mocks.confirmAction }));
vi.mock("@/lib/security", () => ({ confirmCodeExecution: vi.fn(), confirmHorizonContent: vi.fn() }));

const instance: Instance = {
  id: "instance-1", name: "Test", versionId: "1.21.1", loader: "fabric", color: "#8b5cf6",
  memoryMin: 512, memoryMax: 4096, resolutionWidth: 1280, resolutionHeight: 720,
  fullscreen: false, closeOnLaunch: false, jvmArguments: "", createdAt: "2025-01-01T00:00:00Z", totalPlaySeconds: 0,
};
const screenshots: ContentEntry[] = [
  { fileName: "2026-12-01_10.00.00.png", kind: "screenshot", enabled: true, size: 1024, modifiedAt: "2026-12-01T10:00:00Z" },
  { fileName: "2026-12-02_11.30.00.png", kind: "screenshot", enabled: true, size: 2048, modifiedAt: "2026-12-02T11:30:00Z" },
];
const mods: ContentEntry[] = [
  { fileName: "sodium.jar", kind: "mod", enabled: true, size: 2048, modifiedAt: "2026-12-01T10:00:00Z", projectId: "sodium", projectTitle: "Sodium", versionId: "old", provider: "modrinth" },
  { fileName: "lithium.jar", kind: "mod", enabled: true, size: 1024, modifiedAt: "2026-12-02T11:30:00Z", projectId: "lithium", projectTitle: "Lithium", versionId: "same", provider: "modrinth" },
];
const sodiumUpdate: ContentUpdate = {
  folder: "mods", fileName: "sodium.jar", projectId: "sodium", projectTitle: "Sodium", provider: "modrinth",
  currentVersion: "old", latestVersion: "new", latestNumber: "0.6.1",
};
const lithiumUpdate: ContentUpdate = {
  folder: "mods", fileName: "lithium.jar", projectId: "lithium", projectTitle: "Lithium", provider: "modrinth",
  currentVersion: "same", latestVersion: "newer", latestNumber: "0.5.2",
};

beforeEach(() => {
  vi.clearAllMocks();
  mocks.content.mockResolvedValue(screenshots);
  mocks.contentPath.mockImplementation(async (_id: string, _kind: string, fileName: string) => `C:/shots/${fileName}`);
  mocks.deleteContent.mockResolvedValue(undefined);
  mocks.checkContentUpdates.mockResolvedValue({ updates: [], skipped: [] });
  mocks.applyContentUpdates.mockResolvedValue({ updated: [], failed: [] });
  mocks.confirmAction.mockResolvedValue(true);
  mocks.perform.mockImplementation(async (action: () => Promise<unknown>) => action());
});
afterEach(cleanup);

describe("ContentPanel", () => {
  it("ouvre une capture en grand au clic", async () => {
    render(<ContentPanel instance={instance} kind="screenshot" />);
    fireEvent.click(await screen.findByRole("button", { name: `Agrandir ${screenshots[0].fileName}` }));

    const dialog = await screen.findByRole("dialog");
    expect(screen.getByText("1 / 2")).toBeInTheDocument();
    await waitFor(() => expect(within(dialog).getByRole("img", { name: screenshots[0].fileName })).toBeInTheDocument());
    expect(within(dialog).getByRole("img", { name: screenshots[0].fileName })).toHaveAttribute("src", `asset://C:/shots/${screenshots[0].fileName}`);
  });

  it("supprime une capture sans ouvrir la visionneuse", async () => {
    render(<ContentPanel instance={instance} kind="screenshot" />);
    fireEvent.click((await screen.findAllByTitle("Supprimer"))[0]);

    await waitFor(() => expect(mocks.deleteContent).toHaveBeenCalledWith("instance-1", "screenshot", screenshots[0].fileName));
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
  });

  it("n’affiche le bouton de mise à jour que pour les mods concernés", async () => {
    mocks.content.mockResolvedValue(mods);
    mocks.checkContentUpdates.mockResolvedValue({ updates: [sodiumUpdate], skipped: [] });
    render(<ContentPanel instance={{ ...instance, id: "instance-mods-1" }} kind="mod" />);

    expect(await screen.findByText("Sodium")).toBeInTheDocument();
    expect(await screen.findAllByTitle("Mettre à jour")).toHaveLength(1);
    expect(screen.getByText("0.6.1")).toBeInTheDocument();
    expect(mocks.checkContentUpdates).toHaveBeenCalledWith("instance-mods-1", "mod");
  });

  it("met à jour uniquement le mod sélectionné", async () => {
    mocks.content.mockResolvedValue(mods);
    mocks.checkContentUpdates.mockResolvedValue({ updates: [sodiumUpdate], skipped: [] });
    mocks.applyContentUpdates.mockResolvedValue({ updated: ["Sodium"], failed: [] });
    render(<ContentPanel instance={{ ...instance, id: "instance-mods-2" }} kind="mod" />);

    fireEvent.click(await screen.findByTitle("Mettre à jour"));

    await waitFor(() => expect(mocks.applyContentUpdates).toHaveBeenCalledWith("instance-mods-2", [
      { fileName: "sodium.jar", projectId: "sodium", provider: "modrinth", versionId: "new" },
    ]));
    expect(mocks.applyContentUpdates).toHaveBeenCalledTimes(1);
    await waitFor(() => expect(screen.queryByTitle("Mettre à jour")).not.toBeInTheDocument());
    expect(mocks.notify).toHaveBeenCalledWith("Sodium mis à jour", "success");
  });

  it("demande confirmation avant de tout mettre à jour", async () => {
    mocks.content.mockResolvedValue(mods);
    mocks.checkContentUpdates.mockResolvedValue({ updates: [sodiumUpdate, lithiumUpdate], skipped: [] });
    mocks.applyContentUpdates.mockResolvedValue({ updated: ["Sodium", "Lithium"], failed: [] });
    render(<ContentPanel instance={{ ...instance, id: "instance-mods-3" }} kind="mod" />);

    fireEvent.click(await screen.findByText("Tout mettre à jour (2)"));

    await waitFor(() => expect(mocks.confirmAction).toHaveBeenCalled());
    await waitFor(() => expect(mocks.applyContentUpdates).toHaveBeenCalledWith("instance-mods-3", [
      { fileName: "sodium.jar", projectId: "sodium", provider: "modrinth", versionId: "new" },
      { fileName: "lithium.jar", projectId: "lithium", provider: "modrinth", versionId: "newer" },
    ]));
  });

  it("regroupe en haut les contenus à mettre à jour", async () => {
    mocks.content.mockResolvedValue([mods[1], mods[0]]);
    mocks.checkContentUpdates.mockResolvedValue({ updates: [sodiumUpdate], skipped: [] });
    render(<ContentPanel instance={{ ...instance, id: "instance-mods-4" }} kind="mod" />);

    await screen.findByText("Sodium");
    await waitFor(() => {
      const titles = Array.from(document.querySelectorAll(".content-list .content-info strong")).map((node) => node.textContent);
      expect(titles).toEqual(["Sodium", "Lithium"]);
    });
    expect(document.querySelector(".content-row-update .content-info strong")?.textContent).toBe("Sodium");
  });

  it("liste les contenus non vérifiés avec leur raison", async () => {
    mocks.content.mockResolvedValue(mods);
    mocks.checkContentUpdates.mockResolvedValue({
      updates: [],
      skipped: [{ fileName: "manual.jar", reason: "unidentified" }],
    });
    render(<ContentPanel instance={{ ...instance, id: "instance-mods-5" }} kind="mod" />);

    const note = await screen.findByText("1 contenu(s) non vérifié(s)");
    const title = note.closest("p")?.getAttribute("title") ?? "";
    expect(title).toContain("manual.jar");
    expect(title).toContain("non identifié");
  });
});