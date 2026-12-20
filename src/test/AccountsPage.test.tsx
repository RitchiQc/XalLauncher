import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { AccountsPage } from "@/pages/AccountsPage";
import type { Account } from "@/types";

const mocks = vi.hoisted(() => ({
  login: vi.fn(),
  cancelLogin: vi.fn(),
  openPrivate: vi.fn(),
  perform: vi.fn(),
  refreshAccounts: vi.fn(),
  setActiveAccountId: vi.fn(),
  clearDeviceCode: vi.fn(),
  setCape: vi.fn(),
  context: {} as Record<string, unknown>,
}));

vi.mock("@/lib/api", () => ({
  api: { login: mocks.login, cancelLogin: mocks.cancelLogin, openPrivate: mocks.openPrivate, setCape: mocks.setCape },
  errorMessage: (error: unknown) => typeof error === "string" ? error : "Erreur",
}));
vi.mock("@/state/LauncherContext", () => ({ useLauncher: () => mocks.context }));
vi.mock("@tauri-apps/plugin-opener", () => ({ openUrl: vi.fn() }));
vi.mock("@/lib/dialog", () => ({ confirmAction: vi.fn() }));
vi.mock("@/components/SkinPreview", () => ({
  SkinPreview: ({ capeUrl, backEquipment }: { capeUrl?: string; backEquipment?: string }) =>
    <div data-testid="skin-preview" data-cape={capeUrl ?? ""} data-equipment={backEquipment ?? "cape"} />,
}));

const account: Account = {
  id: "uuid", name: "Player", skinUrl: "https://textures.minecraft.net/texture/skin", skinVariant: "classic",
  capes: [
    { id: "cape-1", alias: "Migrator", url: "https://textures.minecraft.net/texture/cape-1", state: "ACTIVE" },
    { id: "cape-2", alias: "MineCon", url: "https://textures.minecraft.net/texture/cape-2", state: "INACTIVE" },
  ],
  expiresAt: "2027-01-01T00:00:00Z",
};

function setContext(overrides: Record<string, unknown> = {}) {
  mocks.context = {
    accounts: [],
    activeAccount: undefined,
    activeAccountId: "",
    setActiveAccountId: mocks.setActiveAccountId,
    settings: {
      language: "fr", theme: "dark", accent: "#8b5cf6", reducedMotion: false,
      downloadConcurrency: 8, discordEnabled: false, discordShowServer: false, discordHoldSession: true, discordIdlePresence: false, discordDetectGame: true, autoUpdate: true, showHorizonOfficialServer: false,
    },
    refreshAccounts: mocks.refreshAccounts,
    perform: mocks.perform,
    deviceCode: undefined,
    clearDeviceCode: mocks.clearDeviceCode,
    ...overrides,
  };
}

beforeEach(() => {
  vi.clearAllMocks();
  mocks.perform.mockImplementation(async (action: () => Promise<unknown>) => action());
  mocks.login.mockResolvedValue({ id: "uuid", name: "Player", capes: [], expiresAt: "2026-01-01T00:00:00Z" });
  mocks.refreshAccounts.mockResolvedValue(undefined);
  mocks.setCape.mockResolvedValue(undefined);
  setContext();
});

afterEach(cleanup);

describe("AccountsPage", () => {
  it("propose la fenêtre Microsoft intégrée comme mode par défaut", async () => {
    render(<AccountsPage />);
    fireEvent.click(screen.getByRole("button", { name: /connexion microsoft/i }));
    expect(screen.getByText(/Microsoft vous propose de le créer au même moment/i)).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: /ouvrir la fenêtre microsoft/i }));
    await waitFor(() => expect(mocks.login).toHaveBeenCalledWith("xbox"));
  });

  it("conserve le code d’appareil comme mode de repli", async () => {
    render(<AccountsPage />);
    fireEvent.click(screen.getByRole("button", { name: /connexion microsoft/i }));
    fireEvent.click(screen.getByRole("button", { name: /utiliser le code d’appareil/i }));
    expect(screen.queryByText("Identifiant d’application Microsoft Entra")).not.toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: /continuer avec microsoft/i }));
    await waitFor(() => expect(mocks.login).toHaveBeenCalledWith("device"));
  });

  it("ouvre directement la page Microsoft en mode autre compte", async () => {
    render(<AccountsPage />);
    fireEvent.click(screen.getByRole("button", { name: /connexion microsoft/i }));
    fireEvent.click(screen.getByRole("button", { name: /utiliser le code d’appareil/i }));
    fireEvent.click(screen.getByRole("button", { name: /utiliser un autre compte microsoft/i }));
    expect(screen.getByRole("button", { name: /ouvrir la page microsoft/i })).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: /ouvrir la page microsoft/i }));
    await waitFor(() => expect(mocks.login).toHaveBeenCalledWith("browser"));
  });

  it("bascule l’aperçu entre la cape et l’élytra", () => {
    setContext({ accounts: [account], activeAccount: account, activeAccountId: account.id });
    render(<AccountsPage />);

    expect(screen.getByTestId("skin-preview")).toHaveAttribute("data-equipment", "cape");
    expect(screen.getByTestId("skin-preview")).toHaveAttribute("data-cape", "https://textures.minecraft.net/texture/cape-1");

    fireEvent.click(screen.getByRole("button", { name: "Élytra" }));
    expect(screen.getByTestId("skin-preview")).toHaveAttribute("data-equipment", "elytra");

    fireEvent.click(screen.getByRole("button", { name: "Cape" }));
    expect(screen.getByTestId("skin-preview")).toHaveAttribute("data-equipment", "cape");
  });

  it("affiche une cape possédée au survol sans l’appliquer", () => {
    setContext({ accounts: [account], activeAccount: account, activeAccountId: account.id });
    render(<AccountsPage />);

    const card = screen.getByRole("button", { name: /MineCon/ });
    fireEvent.mouseEnter(card);
    expect(screen.getByTestId("skin-preview")).toHaveAttribute("data-cape", "https://textures.minecraft.net/texture/cape-2");
    expect(screen.getByText(/Aperçu de « MineCon »/)).toBeInTheDocument();
    expect(mocks.setCape).not.toHaveBeenCalled();

    fireEvent.click(card);
    expect(mocks.setCape).toHaveBeenCalledWith(account.id, "cape-2");

    fireEvent.mouseLeave(card);
    expect(screen.getByTestId("skin-preview")).toHaveAttribute("data-cape", "https://textures.minecraft.net/texture/cape-1");
  });
});
