import { describe, it, expect, vi, afterEach } from "vitest";
import { render, screen, fireEvent, cleanup, waitFor } from "@testing-library/react";
import * as api from "../api";
import { ClipboardNotice, EngineNotice } from "./Notices";

vi.mock("../api");
const check = vi.mocked(api.checkEngines);
afterEach(() => { cleanup(); vi.clearAllMocks(); });

describe("EngineNotice", () => {
  it("rien quand tout fonctionne", async () => {
    check.mockResolvedValue({ ffmpeg: "ok", deno: "ok" });
    render(<EngineNotice />);
    await waitFor(() => expect(check).toHaveBeenCalled());
    expect(screen.queryByRole("alert")).toBeNull();
  });

  it("explique un ffmpeg bloqué, puis se ferme", async () => {
    check.mockResolvedValue({ ffmpeg: "blocked", deno: "ok" });
    render(<EngineNotice />);
    expect((await screen.findByRole("alert")).textContent).toContain("bloque FFmpeg");
    fireEvent.click(screen.getByRole("button", { name: "Fermer" }));
    expect(screen.queryByRole("alert")).toBeNull();
  });

  it("signale Deno absent", async () => {
    check.mockResolvedValue({ ffmpeg: "ok", deno: "missing" });
    render(<EngineNotice />);
    expect((await screen.findByRole("alert")).textContent).toContain("YouTube");
  });
});

describe("ClipboardNotice", () => {
  it("télécharger ou ignorer", () => {
    const onDownload = vi.fn(), onDismiss = vi.fn();
    render(<ClipboardNotice url="https://www.exemple.com/a.zip" onDownload={onDownload} onDismiss={onDismiss} />);
    expect(screen.getByRole("status").textContent).toContain("exemple.com");
    fireEvent.click(screen.getByRole("button", { name: "Télécharger" }));
    fireEvent.click(screen.getByRole("button", { name: "Ignorer" }));
    expect(onDownload).toHaveBeenCalledOnce();
    expect(onDismiss).toHaveBeenCalledOnce();
  });
});
