import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { ScreenshotViewer } from "@/components/ScreenshotViewer";
import type { ContentEntry } from "@/types";

const items: ContentEntry[] = [
  { fileName: "2026-12-01_10.00.00.png", kind: "screenshot", enabled: true, size: 1024, modifiedAt: "2026-12-01T10:00:00Z" },
  { fileName: "2026-12-02_11.30.00.png", kind: "screenshot", enabled: true, size: 2048, modifiedAt: "2026-12-02T11:30:00Z" },
  { fileName: "2026-12-03_12.00.00.png", kind: "screenshot", enabled: true, size: 4096, modifiedAt: "2026-12-03T12:00:00Z" },
];
const paths: Record<string, string> = { "2026-12-01_10.00.00.png": "asset://screenshots/2026-12-01_10.00.00.png" };

afterEach(cleanup);

describe("ScreenshotViewer", () => {
  it("affiche la capture en grand avec son compteur", () => {
    render(<ScreenshotViewer items={items} fileName={items[0].fileName} paths={paths} onChange={vi.fn()} onClose={vi.fn()} />);
    expect(screen.getByRole("img", { name: items[0].fileName })).toHaveAttribute("src", paths[items[0].fileName]);
    expect(screen.getByText("1 / 3")).toBeInTheDocument();
  });

  it("navigue au clavier et à la souris", () => {
    const onChange = vi.fn();
    render(<ScreenshotViewer items={items} fileName={items[1].fileName} paths={paths} onChange={onChange} onClose={vi.fn()} />);
    expect(screen.getByText("2 / 3")).toBeInTheDocument();
    fireEvent.keyDown(window, { key: "ArrowRight" });
    expect(onChange).toHaveBeenCalledWith(items[2].fileName);
    fireEvent.keyDown(window, { key: "ArrowLeft" });
    expect(onChange).toHaveBeenCalledWith(items[0].fileName);
    fireEvent.click(screen.getByRole("button", { name: "Suivante" }));
    expect(onChange).toHaveBeenCalledWith(items[2].fileName);
  });

  it("désactive la navigation aux extrémités", () => {
    render(<ScreenshotViewer items={items} fileName={items[0].fileName} paths={paths} onChange={vi.fn()} onClose={vi.fn()} />);
    expect(screen.getByRole("button", { name: "Précédente" })).toBeDisabled();
    expect(screen.getByRole("button", { name: "Suivante" })).toBeEnabled();
  });

  it("ferme avec Échap", () => {
    const onClose = vi.fn();
    render(<ScreenshotViewer items={items} fileName={items[0].fileName} paths={paths} onChange={vi.fn()} onClose={onClose} />);
    fireEvent.keyDown(window, { key: "Escape" });
    expect(onClose).toHaveBeenCalled();
  });
});