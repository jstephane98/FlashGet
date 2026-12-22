import { describe, expect, it } from "vitest";
import { errorSummary } from "./errorText";

describe("errorSummary", () => {
  it("garde la cause et retire les détails", () => {
    expect(errorSummary("media error: FFmpeg est introuvable\nWARNING: rien\nERROR: x")).toBe("FFmpeg est introuvable");
  });
  it("laisse les autres erreurs telles quelles", () => {
    expect(errorSummary("network error: [timeout]")).toBe("network error: [timeout]");
    expect(errorSummary("")).toBe("");
  });
});
