import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { UpdateDialog } from "@/components/UpdateDialog";

const mocks = vi.hoisted(() => ({
  installUpdate: vi.fn(),
  dismissUpdatePrompt: vi.fn(),
  skipAvailableUpdate: vi.fn(),
  context: {} as Record<string, unknown>,
}));

vi.mock("@/state/LauncherContext", () => ({ useLauncher: () => mocks.context }));
vi.mock("@tauri-apps/plugin-opener", () => ({ openUrl: vi.fn() }));

function setContext(overrides: Record<string, unknown> = {}) {
  mocks.context = {
    updatePrompt: true,
    availableUpdate: {
      version: "1.5.0",
      currentVersion: "1.4.2",
      date: "2026-12-01T10:00:00Z",
      body: "### Nouveautés\n- Horizon depuis le miroir officiel\n- Fenêtre de mise à jour",
    },
    updatePhase: "idle",
    updateProgress: undefined,
    updateStatus: "Version 1.5.0 disponible.",
    running: new Set<string>(),
    installUpdate: mocks.installUpdate,
    dismissUpdatePrompt: mocks.dismissUpdatePrompt,
    skipAvailableUpdate: mocks.skipAvailableUpdate,
    ...overrides,
  };
}

beforeEach(() => {
  mocks.installUpdate.mockResolvedValue(undefined);
  setContext();
});
afterEach(cleanup);

describe("UpdateDialog", () => {
  it("présente la version disponible et ses notes", () => {
    render(<UpdateDialog />);
    expect(screen.getByRole("dialog", { name: "Mise à jour disponible" })).toBeInTheDocument();
    expect(screen.getByText(/XalLauncher 1\.4\.2 → 1\.5\.0/)).toBeInTheDocument();
    expect(screen.getByLabelText("Notes de version")).toHaveTextContent("Horizon depuis le miroir officiel");
  });

  it("installe la mise à jour depuis la fenêtre", () => {
    render(<UpdateDialog />);
    fireEvent.click(screen.getByRole("button", { name: "Mettre à jour" }));
    expect(mocks.installUpdate).toHaveBeenCalledOnce();
  });

  it("bloque l’installation quand Minecraft tourne", () => {
    setContext({ running: new Set(["instance-1"]) });
    render(<UpdateDialog />);
    expect(screen.getByText(/Fermez le jeu avant d’installer/)).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Mettre à jour" })).toBeDisabled();
  });

  it("affiche la progression pendant le téléchargement", () => {
    setContext({ updatePhase: "downloading", updateProgress: 42 });
    render(<UpdateDialog />);
    expect(screen.getByText("42%")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Plus tard" })).toBeDisabled();
  });

  it("permet d’ignorer la version ou de reporter", () => {
    render(<UpdateDialog />);
    fireEvent.click(screen.getByRole("button", { name: "Ignorer cette version" }));
    expect(mocks.skipAvailableUpdate).toHaveBeenCalledOnce();
    fireEvent.click(screen.getByRole("button", { name: "Plus tard" }));
    expect(mocks.dismissUpdatePrompt).toHaveBeenCalledOnce();
  });

  it("regroupe les actions du footer pour rester dans le cadre", () => {
    render(<UpdateDialog />);
    const footer = screen.getByRole("dialog").querySelector(".update-footer");
    expect(footer?.querySelector(".update-footer-links")?.textContent).toContain("Notes de version");
    expect(footer?.querySelector(".update-footer-links")?.textContent).toContain("Ignorer cette version");
    expect(footer?.querySelector(".update-footer-actions")?.textContent).toContain("Plus tard");
    expect(footer?.querySelector(".update-footer-actions")?.textContent).toContain("Mettre à jour");
  });

  it("ne rend rien sans mise à jour en attente", () => {
    setContext({ updatePrompt: false });
    render(<UpdateDialog />);
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
  });
});