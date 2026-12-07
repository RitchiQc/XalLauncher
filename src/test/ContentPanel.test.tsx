import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { ContentPanel } from "@/components/ContentPanel";
import type { ContentEntry, Instance } from "@/types";

const mocks = vi.hoisted(() => ({
  content: vi.fn(),
  contentPath: vi.fn(),
  deleteContent: vi.fn(),
  toggleContent: vi.fn(),
  importContents: vi.fn(),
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

beforeEach(() => {
  vi.clearAllMocks();
  mocks.content.mockResolvedValue(screenshots);
  mocks.contentPath.mockImplementation(async (_id: string, _kind: string, fileName: string) => `C:/shots/${fileName}`);
  mocks.deleteContent.mockResolvedValue(undefined);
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
});