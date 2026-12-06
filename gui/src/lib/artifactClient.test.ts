import { beforeEach, describe, expect, it, vi } from "vitest";

const invoke = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", () => ({ invoke }));

import { artifactClient } from "./artifactClient";

describe("artifactClient.pdfRaw", () => {
  beforeEach(() => invoke.mockReset());

  it("reads the checked PDF bytes from an ArrayBuffer response", async () => {
    invoke.mockResolvedValue(new Uint8Array([37, 80, 68, 70, 0, 255]).buffer);
    const bytes = await artifactClient.pdfRaw("run-1", "out/report.pdf");
    expect(invoke).toHaveBeenCalledWith("read_pdf_artifact_raw", {
      runId: "run-1",
      relPath: "out/report.pdf",
    });
    expect([...bytes]).toEqual([37, 80, 68, 70, 0, 255]);
  });

  it("reads the same bytes from a number array response", async () => {
    invoke.mockResolvedValue([37, 80, 68, 70, 0, 255]);
    const bytes = await artifactClient.pdfRaw("run-1");
    expect(bytes).toBeInstanceOf(Uint8Array);
    expect([...bytes]).toEqual([37, 80, 68, 70, 0, 255]);
  });
});
