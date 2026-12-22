import { describe, it, expect, vi, afterEach } from "vitest";
import { render, screen, fireEvent, cleanup } from "@testing-library/react";
import * as api from "../../api";
import { ChecksumBox } from "./ChecksumBox";

vi.mock("../../api");
const sha = vi.mocked(api.fileSha256);
const A = "a".repeat(64);
afterEach(() => { cleanup(); vi.clearAllMocks(); });

describe("ChecksumBox", () => {
  it("calcule à la demande puis compare", async () => {
    sha.mockResolvedValue(A);
    render(<ChecksumBox id="x" />);
    expect(sha).not.toHaveBeenCalled();
    fireEvent.click(screen.getByRole("button"));
    expect(await screen.findByText(A)).toBeTruthy();
    const input = screen.getByRole("textbox");
    fireEvent.change(input, { target: { value: A } });
    expect(screen.getByRole("status").textContent).toContain("identique");
    fireEvent.change(input, { target: { value: "b".repeat(64) } });
    expect(screen.getByRole("status").textContent).toContain("différente");
    fireEvent.change(input, { target: { value: "abc" } });
    expect(screen.getByRole("status").textContent).toContain("64");
  });

  it("affiche l'échec et permet de réessayer", async () => {
    sha.mockRejectedValue("fichier absent");
    render(<ChecksumBox id="x" />);
    fireEvent.click(screen.getByRole("button"));
    expect((await screen.findByRole("alert")).textContent).toBe("fichier absent");
    expect((screen.getByRole("button") as HTMLButtonElement).disabled).toBe(false);
  });
});
