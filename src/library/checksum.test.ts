import { describe, expect, it } from "vitest";
import { matchesSha256 } from "./checksum";

const A = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";

describe("matchesSha256", () => {
  it("accepte majuscules, espaces et nom de fichier", () => {
    expect(matchesSha256(A, `  ${A.toUpperCase()}  setup.exe\n`)).toBe(true);
    expect(matchesSha256(A, `sha256:${A}`)).toBe(true);
  });
  it("signale une différence", () => {
    expect(matchesSha256(A, "0".repeat(64))).toBe(false);
  });
  it("ne conclut rien sans empreinte complète", () => {
    for (const s of ["", "abc", A.slice(1), A + "0"]) expect(matchesSha256(A, s)).toBeNull();
  });
});
