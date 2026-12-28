import { useEffect, useState, type ReactNode } from "react";
import { fireEvent, render, screen } from "@testing-library/react";
import { beforeEach, expect, it, vi } from "vitest";
import type { ArtifactEntry, RunManifest } from "../../lib/artifactTypes";
import ArtifactExplorer from "../ArtifactExplorer";

const invoke = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", () => ({ invoke }));
// The reader loads once per document and seeks once per reveal object.
vi.mock("../file-workspace/PdfReader", () => ({
  default: function Reader({
    load,
    reveal,
    toolbarExtra,
  }: {
    load: () => Promise<Uint8Array>;
    reveal?: { page: number };
    toolbarExtra: ReactNode;
  }) {
    const [position, seek] = useState(1);
    useEffect(() => {
      void load().catch(() => undefined);
    }, [load]);
    useEffect(() => {
      if (reveal) seek(reveal.page);
    }, [reveal]);
    return (
      <>
        {toolbarExtra}
        <button onClick={() => seek(10)}>Reading page {position}</button>
      </>
    );
  },
}));

const paper: ArtifactEntry = {
  rel_path: "source-snapshot/paper.pdf",
  label: "Paper PDF",
  bytes: 40 * 1024 * 1024,
  kind: "pdf",
  group: "source",
  sha256: "aa",
};
const text = {
  ...paper,
  rel_path: "context/document.md",
  group: "document",
  label: "Text",
  kind: "markdown",
};
const third = {
  ...paper,
  rel_path: "artifacts/pages/page-3.jpg",
  group: "pages",
  label: "Page 3",
  kind: "image",
};
let manifest: RunManifest;
let failed: boolean;
beforeEach(() => {
  manifest = {
    run_id: "run",
    created: "",
    input_path: "paper.pdf",
    input_mode: "document",
    profile_name: "Paper",
    provider: "",
    artifacts: [paper, text],
  };
  failed = false;
  invoke.mockReset().mockImplementation(async (command, args) => {
    if (command === "get_run_manifest") return manifest;
    if (command === "list_run_exhibits") return [];
    if (command === "read_pdf_artifact_raw") {
      if (failed) throw new Error("Read failed");
      return [42];
    }
    if (args.relPath === text.rel_path)
      return { kind: "markdown", text: "Extracted contents" };
    return { kind: "image", base64: "YWJj" };
  });
});
const explorer = (key: number, page?: number, relPath?: string) => (
  <ArtifactExplorer
    runId="run"
    fallbackMarkdown=""
    selectionRequest={{ key, page, relPath }}
  />
);

it("opens the exact indexed preview of a large PDF and navigates pages", async () => {
  manifest.page_artifacts = {
    count: 8,
    digit_width: 1,
    extension: "jpg",
    total_bytes: 500,
  };
  render(explorer(1, 3));
  expect(await screen.findByRole("img", { name: "Page 3" })).toBeVisible();
  expect(invoke).toHaveBeenCalledWith("read_page_artifact", {
    runId: "run",
    page: 3,
  });
  expect(invoke).not.toHaveBeenCalledWith(
    "read_pdf_artifact_raw",
    expect.anything(),
  );
  fireEvent.click(screen.getByRole("button", { name: "Next page" }));
  expect(await screen.findByRole("img", { name: "Page 4" })).toBeVisible();
});

it("uses the matching loose preview on raw failure, never another page", async () => {
  manifest.artifacts = [{ ...paper, bytes: 99 }, third, text];
  failed = true;
  const view = render(explorer(1, 3));
  expect(await screen.findByRole("img", { name: "Page 3" })).toBeVisible();
  expect(invoke).toHaveBeenCalledWith("read_artifact", {
    runId: "run",
    relPath: third.rel_path,
  });
  view.rerender(explorer(2, 4));
  expect(await screen.findByText(/page 4 has no saved preview/)).toBeVisible();
  expect(screen.queryByRole("img")).toBeNull();
});

it("explains when a large original has no page previews", async () => {
  render(<ArtifactExplorer runId="run" fallbackMarkdown="" />);
  expect(await screen.findByText(/no saved page previews/)).toBeVisible();
});

it("defers the PDF on a text visit and seeks again only on explicit visits", async () => {
  manifest.artifacts = [{ ...paper, bytes: 99 }, text];
  const view = render(explorer(1, undefined, text.rel_path));
  expect(await screen.findByText("Extracted contents")).toBeVisible();
  expect(invoke).not.toHaveBeenCalledWith(
    "read_pdf_artifact_raw",
    expect.anything(),
  );
  fireEvent.click(screen.getByRole("radio", { name: "Original" }));
  expect(await screen.findByText("Reading page 1")).toBeVisible();
  view.rerender(explorer(2, 3));
  fireEvent.click(await screen.findByText("Reading page 3"));
  view.rerender(explorer(2, 3));
  expect(screen.getByText("Reading page 10")).toBeVisible();
  view.rerender(explorer(3, 3));
  expect(await screen.findByText("Reading page 3")).toBeVisible();
  expect(
    invoke.mock.calls.filter(
      ([command]) => command === "read_pdf_artifact_raw",
    ),
  ).toHaveLength(1);
});
