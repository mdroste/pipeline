// How Sources shows each kind of saved file, and its file tabs.
// Keep the retained Poppler fallback exercised; PDF.js has separate viewer coverage.
vi.mock("./file-workspace/PdfReader", () => ({
  default: ({ fallback }: { fallback: import("react").ReactNode }) => (
    <>{fallback}</>
  ),
}));
import { describe, it, expect, vi, beforeEach } from "vitest";
import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import {
  artifactBackend,
  imageFile,
  manifest,
  openFile,
  pageImage,
  textContent,
} from "../test/artifactExplorerFixture";
import ArtifactExplorer from "./ArtifactExplorer";

const invoke = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", () => ({ invoke }));
const openExternal = vi.hoisted(() => vi.fn(() => Promise.resolve()));
vi.mock("@tauri-apps/plugin-shell", () => ({ open: openExternal }));

/** The file tabs load on first use, which a busy machine can make slow. */
const LAZY = { timeout: 8_000 };

const mockBackend = (contents: Record<string, unknown>) =>
  invoke.mockImplementation(artifactBackend(contents));

describe("ArtifactExplorer files", () => {
  beforeEach(() => {
    invoke.mockReset();
    openExternal.mockClear();
  });

  it("keeps the paths of saved files under Technical details", async () => {
    const user = userEvent.setup();
    mockBackend({ "page:1": pageImage(1) });
    render(<ArtifactExplorer runId={manifest.run_id} fallbackMarkdown="" />);
    await user.click(await screen.findByRole("button", { name: /^Files/ }));
    expect(
      screen.getAllByRole("columnheader").map((cell) => cell.textContent),
    ).toEqual(expect.arrayContaining(["Name", "Size"]));
    expect(screen.queryByText("context/document.md")).toBeNull();
    await user.click(screen.getByText("Technical details"));
    expect(await screen.findByText("context/document.md")).toBeVisible();
  });

  it("puts Find and the reading settings in the toolbar of a Markdown file", async () => {
    const user = userEvent.setup();
    mockBackend({
      "page:1": pageImage(1),
      "report.md": textContent(
        "markdown",
        "# R\n\n## One\n\nText.\n\n## Two\n\nText.\n\n## Three\n\nText.",
      ),
      "artifacts/02_analysis.py": textContent("code", "x = 1"),
    });
    render(<ArtifactExplorer runId={manifest.run_id} fallbackMarkdown="" />);
    await openFile(user, "Report");
    const toolbar = (
      await screen.findByRole("button", { name: "Reading settings" })
    ).closest(".ui-pane-toolbar");
    expect(toolbar).toContainElement(
      screen.getByRole("button", { name: "All files" }),
    );
    expect(
      screen.queryByRole("navigation", { name: "Table of contents" }),
    ).toBeNull();
    expect(screen.getByRole("button", { name: "Show contents" })).toBeVisible();
    await user.click(screen.getByRole("button", { name: "Find" }));
    expect(await screen.findByRole("search")).toBeVisible();

    await openFile(user, "Analysis script");
    await waitFor(() =>
      expect(
        screen.queryByRole("button", { name: "Reading settings" }),
      ).toBeNull(),
    );
  });

  it("leaves file tabs when another source is chosen in the list", async () => {
    localStorage.clear();
    const user = userEvent.setup();
    mockBackend({
      "report.md": textContent("markdown", "# R"),
      "artifacts/01_technical.md": textContent("markdown", "# Technical"),
      "page:1": pageImage(1),
    });
    render(<ArtifactExplorer runId={manifest.run_id} fallbackMarkdown="" />);
    const openFiles = () =>
      screen.queryByRole("tablist", { name: "Open files" });
    await openFile(user, "Report");
    await openFile(user, "Report");
    await screen.findByRole("heading", { name: "R" });
    await user.click(screen.getByRole("button", { name: "Open in tabs" }));
    await waitFor(() => expect(openFiles()).not.toBeNull(), LAZY);
    await user.click(screen.getByRole("button", { name: "Paper" }));
    expect(await screen.findByRole("img", { name: "Page 1" })).toBeVisible();
    expect(openFiles()).toBeNull();

    await openFile(user, "Report");
    await user.click(screen.getByRole("button", { name: "Open in tabs" }));
    await waitFor(() => expect(openFiles()).not.toBeNull(), LAZY);
    await user.click(screen.getByRole("button", { name: "All files" }));
    expect(screen.getByRole("columnheader", { name: "Size" })).toBeVisible();
    expect(openFiles()).toBeNull();
  });

  it("leaves file tabs when an evidence link selects a page", async () => {
    localStorage.clear();
    const user = userEvent.setup();
    mockBackend({
      "report.md": textContent("markdown", "# R"),
      "page:1": {
        kind: "image",
        bytes: 500,
        text: null,
        base64: "aGVsbG8=",
        truncated: false,
        abs_path: "/runs/x/page-1.jpg",
      },
    });
    const view = render(
      <ArtifactExplorer runId={manifest.run_id} fallbackMarkdown="" />,
    );
    await openFile(user, "Report");
    await screen.findByRole("heading", { name: "R" });
    await user.click(screen.getByRole("button", { name: "Open in tabs" }));
    await waitFor(
      () =>
        expect(
          screen.queryByRole("tablist", { name: "Open files" }),
        ).not.toBeNull(),
      LAZY,
    );
    view.rerender(
      <ArtifactExplorer
        runId={manifest.run_id}
        fallbackMarkdown=""
        selectionRequest={{ key: 2, page: 1 }}
      />,
    );
    expect(await screen.findByRole("img", { name: "Page 1" })).toBeVisible();
    expect(
      screen.queryByRole("tablist", { name: "Open files" }),
    ).not.toBeInTheDocument();
  });

  it("renders code artifacts with syntax highlighting", async () => {
    const user = userEvent.setup();
    mockBackend({
      "report.md": textContent("markdown", "# R"),
      "artifacts/02_analysis.py": textContent(
        "code",
        "def f():\n    return 42",
      ),
    });
    const { container } = render(
      <ArtifactExplorer runId={manifest.run_id} fallbackMarkdown="" />,
    );
    await openFile(user, "Analysis script");

    await waitFor(() => {
      expect(container.querySelector("pre code")).not.toBeNull();
    });
    expect(container.querySelector("pre code")?.textContent).toContain(
      "return 42",
    );
    // highlight.js wraps tokens in .hljs-* spans
    expect(container.querySelector("[class*='hljs-']")).not.toBeNull();
  });

  it("renders a human-readable inspection of the extracted document", async () => {
    const user = userEvent.setup();
    const bundle = {
      schema_version: "1.0",
      bundle_id: "doc-0123456789abcdef",
      source_kind: "pdf",
      origins: [
        {
          id: "origin-primary",
          kind: "pdf",
          path: "/papers/draft.pdf",
          role: "primary",
        },
      ],
      pages: [{ number: 1, label: "Page 1", asset_id: "asset-page" }],
      nodes: [
        {
          id: "figure-00002",
          kind: "figure",
          order: 2,
          page: 1,
          label: "Figure 1",
          number: "1",
          text: "Impulse responses after a monetary policy shock.",
          asset_ids: ["asset-figure"],
          representations: [
            {
              format: "orientation_summary",
              content: { what_it_shows: "Output falls." },
            },
          ],
          provenance: {
            origin_id: "origin-primary",
            method: "paddleocr-vl-full",
            confidence: 0.9,
          },
        },
        {
          id: "equation-00003",
          kind: "equation",
          order: 3,
          page: 1,
          label: "Equation block on page 1",
          text: "$$y=\\beta x$$",
          asset_ids: [],
          representations: [
            { format: "paddle_block", content: { block_label: "formula" } },
          ],
          provenance: {
            origin_id: "origin-primary",
            method: "paddleocr-vl-full",
            confidence: 0.9,
          },
        },
        {
          id: "equation-00004",
          kind: "equation",
          order: 4,
          page: 1,
          label: "Equation block on page 1",
          text: "(1)",
          asset_ids: [],
          representations: [
            {
              format: "paddle_block",
              content: { block_label: "formula_number" },
            },
          ],
          provenance: {
            origin_id: "origin-primary",
            method: "paddleocr-vl-full",
            confidence: 0.95,
          },
        },
      ],
      assets: [
        {
          id: "asset-page",
          kind: "page",
          label: "Page 1",
          rel_path: "artifacts/pages/page-1.jpg",
          media_type: "image/jpeg",
          page: 1,
          width: 1200,
          height: 1600,
          provenance: {
            origin_id: "origin-primary",
            method: "pdftoppm",
            confidence: 1,
          },
        },
        {
          id: "asset-figure",
          kind: "figure",
          label: "Figure 1 image",
          rel_path: "artifacts/figures/figure-1.png",
          media_type: "image/png",
          page: 1,
          provenance: {
            origin_id: "origin-primary",
            method: "paddleocr-vl-full",
            confidence: 1,
          },
        },
      ],
      links: [],
      extraction: {
        method: "paddleocr-vl-full",
        source_path: "/papers/draft.pdf",
        paper_hash: "0123456789abcdef",
      },
      quality: [
        {
          severity: "warning",
          scope: "page 1",
          message: "OCR confidence was low.",
        },
      ],
    };
    mockBackend({
      "report.md": textContent("markdown", "# R"),
      "context/document_bundle.json": textContent(
        "json",
        JSON.stringify(bundle),
      ),
    });
    render(<ArtifactExplorer runId={manifest.run_id} fallbackMarkdown="" />);

    await openFile(user, "Extracted document");

    expect(
      await screen.findByRole("heading", {
        name: "Extracted document details",
      }),
    ).toBeInTheDocument();
    expect(
      screen.getAllByText("Impulse responses after a monetary policy shock.")
        .length,
    ).toBeGreaterThan(0);
    expect(screen.getByText("OCR confidence was low.")).toBeInTheDocument();
    const visualAssets = screen
      .getByRole("heading", { name: "Figures and images" })
      .closest("section");
    expect(visualAssets).not.toBeNull();
    expect(within(visualAssets!).getByText("figure_1.png")).toBeInTheDocument();
    expect(
      within(visualAssets!).queryByText("Figure 1 image"),
    ).not.toBeInTheDocument();
    const passages = screen.getByRole("combobox", { name: "Show passages" });
    expect(passages).toHaveTextContent("Sections, math, tables and figures");
    const equationLabel = screen.getByText("Equation block on page 1");
    expect(screen.getAllByText("Equation block on page 1")).toHaveLength(1);
    expect(
      within(equationLabel.closest("details")!).getByText("(1)"),
    ).toBeInTheDocument();
    // Page renders already have a paged browser in the artifact rail; the
    // bundle inspector must not duplicate hundreds of page cards.
    expect(
      screen.queryByText(/1200×1600 · image\/jpeg/),
    ).not.toBeInTheDocument();
    // Ids, methods, formats and paths are in Technical details only.
    for (const stored of [
      "equation-00003",
      "paddle_block",
      "artifacts/figures/figure-1.png",
    ])
      for (const text of screen.getAllByText(stored))
        expect(
          text.closest("details")!.querySelector("summary"),
        ).toHaveTextContent("Technical details");
    await user.click(passages);
    await user.click(
      await screen.findByRole("option", { name: "Equation (1)" }),
    );
    expect(passages).toHaveTextContent("Equation (1)");
    expect(screen.getByText("Equation block on page 1")).toBeInTheDocument();
    expect(screen.queryByText("Figure 1")).not.toBeInTheDocument();
  });

  it("clears the previous artifact while the next one is loading", async () => {
    const user = userEvent.setup();
    let resolveNext: ((value: unknown) => void) | undefined;
    invoke.mockImplementation((cmd: string, args?: Record<string, unknown>) => {
      if (cmd === "get_run_manifest") return Promise.resolve(manifest);
      if (cmd === "read_artifact" && args?.relPath === "report.md") {
        return Promise.resolve(textContent("markdown", "# Previous report"));
      }
      if (
        cmd === "read_artifact" &&
        args?.relPath === "artifacts/02_analysis.py"
      ) {
        return new Promise((resolve) => {
          resolveNext = resolve;
        });
      }
      return Promise.reject(new Error(`unexpected command: ${cmd}`));
    });
    render(<ArtifactExplorer runId={manifest.run_id} fallbackMarkdown="" />);
    await openFile(user, "Report");
    expect(
      await screen.findByRole("heading", { name: "Previous report" }),
    ).toBeInTheDocument();

    await openFile(user, "Analysis script");
    await waitFor(() => {
      expect(
        screen.queryByRole("heading", { name: "Previous report" }),
      ).not.toBeInTheDocument();
    });
    resolveNext?.(textContent("code", "return 42"));
  });

  it("renders CSV artifacts as a table", async () => {
    const user = userEvent.setup();
    mockBackend({
      "report.md": textContent("markdown", "# R"),
      "artifacts/03_results.csv": textContent(
        "csv",
        "name,value\nalpha,1\nbeta,2",
      ),
    });
    render(<ArtifactExplorer runId={manifest.run_id} fallbackMarkdown="" />);
    await openFile(user, "Results table");

    expect(await screen.findByRole("table")).toBeInTheDocument();
    expect(screen.getByText("alpha")).toBeInTheDocument();
    expect(screen.getByText("beta")).toBeInTheDocument();
  });

  it("renders PDF artifacts inline and returns to the files list", async () => {
    const user = userEvent.setup();
    mockBackend({
      "report.md": textContent("markdown", "# R"),
      "artifacts/04_model.pdf": {
        kind: "pdf",
        bytes: 5000,
        text: null,
        base64: null,
        truncated: false,
        abs_path: "/runs/x/artifacts/04_model.pdf",
      },
      "pdf:artifacts/04_model.pdf:page:1": {
        page: 1,
        has_previous: false,
        has_next: false,
        base64: "aGVsbG8=",
        prefetched_next: null,
      },
    });
    render(<ArtifactExplorer runId={manifest.run_id} fallbackMarkdown="" />);
    await openFile(user, "Model PDF");

    expect(
      await screen.findByRole("img", { name: "Model PDF, page 1" }),
    ).toBeVisible();
    expect(invoke).toHaveBeenCalledWith("read_pdf_artifact_page", {
      runId: manifest.run_id,
      relPath: "artifacts/04_model.pdf",
      page: 1,
    });
    expect(
      screen.queryByRole("button", { name: "Open in system viewer" }),
    ).not.toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "All files" }));
    expect(screen.getByRole("button", { name: "Model PDF" })).toBeVisible();
    expect(openExternal).not.toHaveBeenCalled();
  });

  it("reuses a prefetched PDF successor without another backend render", async () => {
    const user = userEvent.setup();
    mockBackend({
      "report.md": textContent("markdown", "# R"),
      "artifacts/04_model.pdf": {
        kind: "pdf",
        bytes: 5000,
        text: null,
        base64: null,
        truncated: false,
        abs_path: "/runs/x/artifacts/04_model.pdf",
      },
      "pdf:artifacts/04_model.pdf:page:1": {
        page: 1,
        has_previous: false,
        has_next: true,
        base64: "cGFnZTE=",
        prefetched_next: {
          page: 2,
          has_previous: true,
          has_next: false,
          base64: "cGFnZTI=",
        },
      },
    });
    render(<ArtifactExplorer runId={manifest.run_id} fallbackMarkdown="" />);
    await openFile(user, "Model PDF");
    expect(
      await screen.findByRole("img", { name: "Model PDF, page 1" }),
    ).toBeVisible();

    await user.click(screen.getByRole("button", { name: "Next PDF page" }));
    expect(
      await screen.findByRole("img", { name: "Model PDF, page 2" }),
    ).toBeVisible();
    expect(
      invoke.mock.calls.filter(
        ([command]) => command === "read_pdf_artifact_page",
      ),
    ).toHaveLength(1);
  });

  it("shows a saved image that belongs to no figure as a file", async () => {
    const user = userEvent.setup();
    mockBackend({
      "artifacts/figures/figure-1.png": imageFile("figure-1.png"),
    });
    render(<ArtifactExplorer runId={manifest.run_id} fallbackMarkdown="" />);
    await openFile(user, "figure_1.png");
    expect(
      await screen.findByRole("img", { name: "figure_1.png" }),
    ).toBeVisible();
  });

  it("surfaces system-viewer plugin failures for other binary artifacts", async () => {
    const user = userEvent.setup();
    const binaryManifest = {
      ...manifest,
      artifacts: [
        ...manifest.artifacts,
        {
          rel_path: "artifacts/data.zip",
          label: "Data archive",
          kind: "binary",
          bytes: 5000,
          sha256: "gg",
          group: "files",
        },
      ],
    };
    invoke.mockImplementation((cmd: string, args?: Record<string, unknown>) => {
      if (cmd === "get_run_manifest") return Promise.resolve(binaryManifest);
      if (cmd === "read_artifact" && args?.relPath === "report.md") {
        return Promise.resolve(textContent("markdown", "# R"));
      }
      if (cmd === "read_artifact" && args?.relPath === "artifacts/data.zip") {
        return Promise.resolve({
          kind: "binary",
          bytes: 5000,
          text: null,
          base64: null,
          truncated: false,
          abs_path: "/runs/x/artifacts/data.zip",
        });
      }
      if (cmd === "open_run_artifact") {
        expect(args?.relPath).toBe("artifacts/data.zip");
        return Promise.reject(new Error("shell plugin unavailable"));
      }
      return Promise.reject(new Error(`unexpected command: ${cmd}`));
    });
    render(<ArtifactExplorer runId={manifest.run_id} fallbackMarkdown="" />);
    await openFile(user, "Data archive");
    await user.click(
      await screen.findByRole("button", { name: "Open in system viewer" }),
    );

    expect(await screen.findByRole("alert")).toHaveTextContent(
      "Couldn’t open this file in the system viewer. shell plugin unavailable",
    );
  });
});
