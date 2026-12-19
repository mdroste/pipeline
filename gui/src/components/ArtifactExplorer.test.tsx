// Keep the retained Poppler fallback exercised; PDF.js has separate viewer coverage.
vi.mock("./file-workspace/PdfReader", () => ({
  default: ({ fallback }: { fallback: import("react").ReactNode }) => (
    <>{fallback}</>
  ),
}));
import { describe, it, expect, vi, beforeEach } from "vitest";
import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import ArtifactExplorer from "./ArtifactExplorer";

const invoke = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", () => ({ invoke }));
const openExternal = vi.hoisted(() => vi.fn(() => Promise.resolve()));
vi.mock("@tauri-apps/plugin-shell", () => ({ open: openExternal }));

const manifest = {
  run_id: "abc123_20260703-010000",
  created: "2026-07-03T01:00:00Z",
  input_path: "/papers/draft.pdf",
  input_mode: "document",
  profile_name: "Deep Review",
  provider: "claude",
  page_artifacts: {
    count: 1,
    digit_width: 1,
    extension: "jpg",
    total_bytes: 500,
  },
  artifacts: [
    {
      rel_path: "report.md",
      label: "Report",
      kind: "markdown",
      bytes: 100,
      sha256: "aa",
      group: "report",
    },
    {
      rel_path: "context/document_bundle.json",
      label: "Document bundle",
      kind: "json",
      bytes: 500,
      sha256: "ab",
      group: "document",
    },
    {
      rel_path: "context/document.md",
      label: "Readable document",
      kind: "markdown",
      bytes: 700,
      sha256: "ac",
      group: "document",
    },
    {
      rel_path: "context/orientation.json",
      label: "Document overview",
      kind: "json",
      bytes: 50,
      sha256: "bb",
      group: "context",
    },
    {
      rel_path: "artifacts/figures/figure-1.png",
      label: "figure_1.png",
      kind: "image",
      bytes: 500,
      sha256: "bd",
      group: "figures",
    },
    {
      rel_path: "artifacts/01_technical.md",
      label: "Technical",
      kind: "markdown",
      bytes: 80,
      sha256: "cc",
      group: "step",
    },
    {
      rel_path: "artifacts/02_analysis.py",
      label: "Analysis script",
      kind: "code",
      bytes: 60,
      sha256: "dd",
      group: "step",
    },
    {
      rel_path: "artifacts/03_results.csv",
      label: "Results table",
      kind: "csv",
      bytes: 40,
      sha256: "ee",
      group: "step",
    },
    {
      rel_path: "artifacts/04_model.pdf",
      label: "Model PDF",
      kind: "pdf",
      bytes: 5000,
      sha256: "ff",
      group: "step",
    },
  ],
};

function textContent(kind: string, text: string) {
  return {
    kind,
    bytes: text.length,
    text,
    base64: null,
    truncated: false,
    abs_path: `/runs/x/${kind}`,
  };
}

function mockBackend(contents: Record<string, unknown>) {
  invoke.mockImplementation((cmd: string, args?: Record<string, unknown>) => {
    if (cmd === "get_run_manifest") return Promise.resolve(manifest);
    if (cmd === "read_artifact") {
      const rel = args?.relPath as string;
      if (rel in contents) return Promise.resolve(contents[rel]);
      return Promise.reject(new Error(`no content for ${rel}`));
    }
    if (cmd === "read_page_artifact") {
      const key = `page:${args?.page}`;
      if (key in contents) return Promise.resolve(contents[key]);
      return Promise.reject(new Error(`no content for ${key}`));
    }
    if (cmd === "read_pdf_artifact_page") {
      const key = `pdf:${args?.relPath}:page:${args?.page}`;
      if (key in contents) return Promise.resolve(contents[key]);
      return Promise.reject(new Error(`no content for ${key}`));
    }
    return Promise.reject(new Error(`unexpected command: ${cmd}`));
  });
}

describe("ArtifactExplorer", () => {
  beforeEach(() => {
    invoke.mockReset();
    openExternal.mockClear();
  });

  it("renders the manifest tree grouped by section and shows the report by default", async () => {
    mockBackend({
      "report.md": textContent("markdown", "# Final Report\n\nAll good."),
    });
    render(
      <ArtifactExplorer runId={manifest.run_id} fallbackMarkdown="fallback" />,
    );

    // Group headings (h4) — "Report" also names the artifact button, so
    // query by role to disambiguate.
    expect(
      await screen.findByRole("heading", { name: "Report", level: 4 }),
    ).toBeInTheDocument();
    expect(
      screen.getByRole("heading", { name: "Review inputs", level: 4 }),
    ).toBeInTheDocument();
    expect(
      screen.getByRole("heading", {
        name: "Combined results by reviewer",
        level: 4,
      }),
    ).toBeInTheDocument();
    expect(
      screen.getByRole("button", { name: "Analysis script" }),
    ).toBeInTheDocument();
    expect(
      await screen.findByRole("heading", { name: "Final Report" }),
    ).toBeInTheDocument();
  });

  it("orders agent reports by step and groups sibling agents with their merge", async () => {
    const groupedManifest = {
      ...manifest,
      artifacts: [
        {
          rel_path:
            "artifacts/agent-responses/technical-antigravity--111111111111--attempt-01-terminal-accepted.md",
          label: "Technical antigravity · Attempt 1 · Terminal · Accepted",
          kind: "markdown",
          bytes: 80,
          sha256: "a1",
          group: "agent_response",
        },
        {
          rel_path:
            "artifacts/agent-responses/merge-contribution--222222222222--attempt-01-terminal-accepted.md",
          label: "Merge contribution · Attempt 1 · Terminal · Accepted",
          kind: "markdown",
          bytes: 80,
          sha256: "a2",
          group: "agent_response",
        },
        {
          rel_path:
            "artifacts/agent-responses/contribution-codex--333333333333--attempt-01-terminal-accepted.md",
          label: "Contribution codex · Attempt 1 · Terminal · Accepted",
          kind: "markdown",
          bytes: 80,
          sha256: "a3",
          group: "agent_response",
        },
        {
          rel_path: "artifacts/02_technical.md",
          label: "Technical",
          kind: "markdown",
          bytes: 80,
          sha256: "s2",
          group: "step",
        },
        {
          rel_path:
            "artifacts/agent-responses/contribution-claude--444444444444--attempt-01-terminal-accepted.md",
          label: "Contribution claude · Attempt 1 · Terminal · Accepted",
          kind: "markdown",
          bytes: 80,
          sha256: "a4",
          group: "agent_response",
        },
        {
          rel_path: "artifacts/01_contribution.md",
          label: "Contribution [Claude]",
          kind: "markdown",
          bytes: 80,
          sha256: "s1",
          group: "step",
        },
      ],
    };
    invoke.mockImplementation((cmd: string) => {
      if (cmd === "get_run_manifest") return Promise.resolve(groupedManifest);
      return Promise.reject(new Error(`unexpected command: ${cmd}`));
    });

    render(
      <ArtifactExplorer
        runId={manifest.run_id}
        fallbackMarkdown=""
        deferInitialArtifact
      />,
    );

    expect(
      await screen.findByRole("heading", {
        name: "Reviewer responses",
        level: 4,
      }),
    ).toBeInTheDocument();
    const stepHeadings = screen.getAllByRole("heading", { level: 5 });
    expect(stepHeadings.map((heading) => heading.textContent)).toEqual([
      "Contribution",
      "Technical",
    ]);

    const contribution = stepHeadings[0].closest("section");
    expect(contribution).not.toBeNull();
    expect(
      within(contribution!)
        .getAllByRole("button")
        .map((button) => button.textContent),
    ).toEqual([
      "Contribution claude · Attempt 1 · Terminal · Accepted",
      "Contribution codex · Attempt 1 · Terminal · Accepted",
      "Merge contribution · Attempt 1 · Terminal · Accepted",
    ]);
    const technical = stepHeadings[1].closest("section");
    expect(technical).not.toBeNull();
    expect(
      within(technical!).getByRole("button", {
        name: "Technical antigravity · Attempt 1 · Terminal · Accepted",
      }),
    ).toBeInTheDocument();
  });

  it("can defer all artifact reads until the user chooses a source", async () => {
    const user = userEvent.setup();
    mockBackend({
      "artifacts/01_technical.md": textContent(
        "markdown",
        "# Technical source",
      ),
    });
    render(
      <ArtifactExplorer
        runId={manifest.run_id}
        fallbackMarkdown=""
        deferInitialArtifact
      />,
    );

    expect(
      await screen.findByText("Select a file to preview it."),
    ).toBeVisible();
    expect(
      invoke.mock.calls.filter(([command]) => command === "read_artifact"),
    ).toHaveLength(0);

    await user.click(screen.getByRole("button", { name: "Technical" }));
    expect(
      await screen.findByRole("heading", { name: "Technical source" }),
    ).toBeVisible();
    expect(invoke).toHaveBeenCalledWith("read_artifact", {
      runId: manifest.run_id,
      relPath: "artifacts/01_technical.md",
    });
  });

  it("uses the readable document preloaded by the report workspace", async () => {
    const user = userEvent.setup();
    const readable = textContent(
      "markdown",
      "# Readable paper\n\nPrepared in the background.",
    );
    render(
      <ArtifactExplorer
        runId={manifest.run_id}
        fallbackMarkdown=""
        deferInitialArtifact
        preload={{
          runId: manifest.run_id,
          manifest: Promise.resolve(manifest),
          readableDocument: Promise.resolve(readable),
        }}
      />,
    );

    await user.click(
      await screen.findByRole("button", { name: "Readable document" }),
    );
    expect(
      await screen.findByRole("heading", { name: "Readable paper" }),
    ).toBeVisible();
    expect(invoke).not.toHaveBeenCalledWith("read_artifact", {
      runId: manifest.run_id,
      relPath: "context/document.md",
    });
  });

  it("uses a compact direct page navigator and lets the artifact rail collapse", async () => {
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
    render(<ArtifactExplorer runId={manifest.run_id} fallbackMarkdown="" />);

    const pageInput = await screen.findByRole("textbox", {
      name: "Page number",
    });
    expect(pageInput).toBeVisible();
    expect(
      screen.queryByRole("textbox", { name: "Search pages" }),
    ).not.toBeInTheDocument();
    await user.type(pageInput, "1{enter}");
    expect(await screen.findByRole("img", { name: "Page 1" })).toBeVisible();
    expect(invoke).toHaveBeenCalledWith("read_page_artifact", {
      runId: manifest.run_id,
      page: 1,
    });
    await user.click(screen.getByRole("button", { name: "Hide file list" }));
    expect(
      screen.queryByRole("textbox", { name: "Page number" }),
    ).not.toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Show file list" }));
    expect(screen.getByRole("textbox", { name: "Page number" })).toBeVisible();
  });

  it("opens a compact page from an external evidence request", async () => {
    mockBackend({
      "page:1": {
        kind: "image",
        bytes: 500,
        text: null,
        base64: "aGVsbG8=",
        truncated: false,
        abs_path: "/runs/x/page-1.jpg",
      },
    });
    render(
      <ArtifactExplorer
        runId={manifest.run_id}
        fallbackMarkdown=""
        deferInitialArtifact
        selectionRequest={{ key: 1, page: 1 }}
      />,
    );

    expect(await screen.findByRole("img", { name: "Page 1" })).toBeVisible();
    expect(invoke).toHaveBeenCalledWith("read_page_artifact", {
      runId: manifest.run_id,
      page: 1,
    });
  });

  it("applies a selection request once so the user can navigate away from it", async () => {
    const user = userEvent.setup();
    mockBackend({
      "context/document.md": textContent("markdown", "# Readable document"),
      "artifacts/01_technical.md": textContent(
        "markdown",
        "# Technical source",
      ),
    });
    render(
      <ArtifactExplorer
        runId={manifest.run_id}
        fallbackMarkdown=""
        deferInitialArtifact
        selectionRequest={{ key: 1, relPath: "context/document.md", line: 3 }}
      />,
    );
    expect(
      await screen.findByRole("heading", { name: "Readable document" }),
    ).toBeVisible();

    await user.click(screen.getByRole("button", { name: "Technical" }));
    expect(
      await screen.findByRole("heading", { name: "Technical source" }),
    ).toBeVisible();
    await new Promise((resolve) => setTimeout(resolve, 50));
    expect(
      screen.getByRole("heading", { name: "Technical source" }),
    ).toBeVisible();
    expect(
      screen.queryByRole("heading", { name: "Readable document" }),
    ).not.toBeInTheDocument();
  });

  it("leaves file tabs when a page or another file is chosen in the file list", async () => {
    localStorage.clear();
    const user = userEvent.setup();
    mockBackend({
      "report.md": textContent("markdown", "# R"),
      "artifacts/01_technical.md": textContent("markdown", "# Technical"),
      "page:1": {
        kind: "image",
        bytes: 500,
        text: null,
        base64: "aGVsbG8=",
        truncated: false,
        abs_path: "/runs/x/page-1.jpg",
      },
    });
    render(<ArtifactExplorer runId={manifest.run_id} fallbackMarkdown="" />);
    await screen.findByRole("heading", { name: "R" });
    const openFiles = () =>
      screen.queryByRole("tablist", { name: "Open files" });
    await user.click(screen.getByRole("button", { name: "Open in tabs" }));
    await waitFor(() => expect(openFiles()).not.toBeNull());
    await user.type(
      screen.getByRole("textbox", { name: "Page number" }),
      "1{enter}",
    );
    expect(await screen.findByRole("img", { name: "Page 1" })).toBeVisible();
    expect(openFiles()).toBeNull();

    await user.click(screen.getByRole("button", { name: "Technical" }));
    await user.click(screen.getByRole("button", { name: "Open in tabs" }));
    await waitFor(() => expect(openFiles()).not.toBeNull());
    await user.click(screen.getByRole("button", { name: "Report" }));
    expect(await screen.findByRole("heading", { name: "R" })).toBeVisible();
    expect(openFiles()).toBeNull();
  });

  it("says so when a cited page has no saved image", async () => {
    mockBackend({});
    render(
      <ArtifactExplorer
        runId={manifest.run_id}
        fallbackMarkdown=""
        deferInitialArtifact
        selectionRequest={{ key: 1, page: 412 }}
      />,
    );
    expect(
      (await screen.findByText("Page 412 has no saved image.")).closest(
        '[role="status"]',
      ),
    ).not.toBeNull();
    expect(invoke).not.toHaveBeenCalledWith(
      "read_page_artifact",
      expect.anything(),
    );
  });

  it("clears the missing-page notice once a file is chosen", async () => {
    const user = userEvent.setup();
    mockBackend({
      "artifacts/01_technical.md": textContent("markdown", "# Technical"),
    });
    render(
      <ArtifactExplorer
        runId={manifest.run_id}
        fallbackMarkdown=""
        deferInitialArtifact
        selectionRequest={{ key: 1, page: 412 }}
      />,
    );
    await screen.findByRole("status");
    await user.click(screen.getByRole("button", { name: "Technical" }));
    expect(
      await screen.findByRole("heading", { name: "Technical" }),
    ).toBeVisible();
    expect(screen.queryByRole("status")).not.toBeInTheDocument();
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
    await screen.findByRole("heading", { name: "R" });
    await user.click(screen.getByRole("button", { name: "Open in tabs" }));
    await waitFor(() =>
      expect(
        screen.queryByRole("tablist", { name: "Open files" }),
      ).not.toBeNull(),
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

  it("keeps the next compact page after an evidence request opened an earlier one", async () => {
    const user = userEvent.setup();
    const pagedManifest = {
      ...manifest,
      page_artifacts: {
        count: 3,
        digit_width: 1,
        extension: "jpg",
        total_bytes: 1500,
      },
    };
    const page = (n: number) => ({
      kind: "image",
      bytes: 500,
      text: null,
      base64: "aGVsbG8=",
      truncated: false,
      abs_path: `/runs/x/page-${n}.jpg`,
    });
    invoke.mockImplementation((cmd: string, args?: Record<string, unknown>) => {
      if (cmd === "get_run_manifest") return Promise.resolve(pagedManifest);
      if (cmd === "read_page_artifact")
        return Promise.resolve(page(args?.page as number));
      return Promise.reject(new Error(`unexpected command: ${cmd}`));
    });
    render(
      <ArtifactExplorer
        runId={manifest.run_id}
        fallbackMarkdown=""
        deferInitialArtifact
        selectionRequest={{ key: 1, page: 2 }}
      />,
    );
    expect(await screen.findByRole("img", { name: "Page 2" })).toBeVisible();
    await user.click(screen.getByRole("button", { name: "Next page" }));
    expect(await screen.findByRole("img", { name: "Page 3" })).toBeVisible();
    await new Promise((resolve) => setTimeout(resolve, 50));
    expect(screen.getByRole("img", { name: "Page 3" })).toBeVisible();
    expect(
      screen.queryByRole("img", { name: "Page 2" }),
    ).not.toBeInTheDocument();
  });

  it("jumps directly through a long compact page index without materializing page buttons", async () => {
    const user = userEvent.setup();
    const longManifest = {
      ...manifest,
      page_artifacts: {
        count: 200,
        digit_width: 3,
        extension: "jpg",
        total_bytes: 30_000_000,
      },
    };
    invoke.mockImplementation((cmd: string, args?: Record<string, unknown>) => {
      if (cmd === "get_run_manifest") return Promise.resolve(longManifest);
      if (cmd === "read_artifact" && args?.relPath === "report.md") {
        return Promise.resolve(textContent("markdown", "# R"));
      }
      if (cmd === "read_page_artifact" && args?.page === 26) {
        return Promise.resolve({
          kind: "image",
          bytes: 500,
          text: null,
          base64: "aGVsbG8=",
          truncated: false,
          abs_path: "/runs/x/page-26.jpg",
        });
      }
      return Promise.reject(new Error(`unexpected command: ${cmd}`));
    });
    render(<ArtifactExplorer runId={manifest.run_id} fallbackMarkdown="" />);

    const pageInput = await screen.findByRole("textbox", {
      name: "Page number",
    });
    expect(
      screen.queryByRole("button", { name: /^Page \d+$/ }),
    ).not.toBeInTheDocument();
    await user.type(pageInput, "26{enter}");
    expect(await screen.findByRole("img", { name: "Page 26" })).toBeVisible();
    expect(pageInput).toHaveValue("26");
    expect(invoke).toHaveBeenCalledWith("read_page_artifact", {
      runId: manifest.run_id,
      page: 26,
    });
  });

  it("keeps legacy per-page manifest entries readable", async () => {
    const user = userEvent.setup();
    const legacyManifest = {
      ...manifest,
      page_artifacts: undefined,
      artifacts: [
        ...manifest.artifacts,
        {
          rel_path: "artifacts/pages/page-1.png",
          label: "Page 1",
          kind: "image",
          bytes: 600,
          sha256: "legacy",
          group: "pages",
        },
      ],
    };
    invoke.mockImplementation((cmd: string, args?: Record<string, unknown>) => {
      if (cmd === "get_run_manifest") return Promise.resolve(legacyManifest);
      if (cmd === "read_artifact" && args?.relPath === "report.md") {
        return Promise.resolve(textContent("markdown", "# R"));
      }
      if (
        cmd === "read_artifact" &&
        args?.relPath === "artifacts/pages/page-1.png"
      ) {
        return Promise.resolve({
          kind: "image",
          bytes: 600,
          text: null,
          base64: "aGVsbG8=",
          truncated: false,
          abs_path: "/runs/x/page-1.png",
        });
      }
      return Promise.reject(new Error(`unexpected command: ${cmd}`));
    });
    render(<ArtifactExplorer runId={manifest.run_id} fallbackMarkdown="" />);

    await user.type(
      await screen.findByRole("textbox", { name: "Page number" }),
      "1{enter}",
    );
    expect(await screen.findByRole("img", { name: "Page 1" })).toBeVisible();
    expect(invoke).toHaveBeenCalledWith("read_artifact", {
      runId: manifest.run_id,
      relPath: "artifacts/pages/page-1.png",
    });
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
    await user.click(
      await screen.findByRole("button", { name: "Analysis script" }),
    );

    await waitFor(() => {
      expect(container.querySelector("pre code")).not.toBeNull();
    });
    expect(container.querySelector("pre code")?.textContent).toContain(
      "return 42",
    );
    // highlight.js wraps tokens in .hljs-* spans
    expect(container.querySelector("[class*='hljs-']")).not.toBeNull();
  });

  it("shows every document artifact group and renders a human-readable bundle inspection", async () => {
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

    expect(
      await screen.findByRole("heading", { name: "Document", level: 4 }),
    ).toBeInTheDocument();
    expect(
      screen.getByRole("heading", { name: "Pages", level: 4 }),
    ).toBeInTheDocument();
    expect(
      screen.getByRole("heading", { name: "Figures", level: 4 }),
    ).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Document bundle" }));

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
    const passageFilters = within(
      screen.getByRole("radiogroup", { name: "Passage filters" }),
    );
    expect(
      passageFilters.getByRole("radio", { name: "Structural" }),
    ).toHaveAttribute("aria-checked", "true");
    expect(
      passageFilters.getByRole("radio", { name: "Equation (1)" }),
    ).toBeInTheDocument();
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
    await user.click(
      passageFilters.getByRole("radio", { name: "Equation (1)" }),
    );
    expect(
      passageFilters.getByRole("radio", { name: "Equation (1)" }),
    ).toHaveAttribute("aria-checked", "true");
    expect(screen.getByText("Equation block on page 1")).toBeInTheDocument();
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
    expect(
      await screen.findByRole("heading", { name: "Previous report" }),
    ).toBeInTheDocument();

    await user.click(screen.getByRole("button", { name: "Analysis script" }));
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
    await user.click(
      await screen.findByRole("button", { name: "Results table" }),
    );

    expect(await screen.findByRole("table")).toBeInTheDocument();
    expect(screen.getByText("alpha")).toBeInTheDocument();
    expect(screen.getByText("beta")).toBeInTheDocument();
  });

  it("renders PDF artifacts inline and returns to the previous artifact", async () => {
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
    await user.click(await screen.findByRole("button", { name: "Model PDF" }));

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
    await user.click(screen.getByRole("button", { name: "Back" }));
    expect(await screen.findByRole("heading", { name: "R" })).toBeVisible();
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
    await user.click(await screen.findByRole("button", { name: "Model PDF" }));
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

  it("shows Back when previewing an image artifact", async () => {
    const user = userEvent.setup();
    mockBackend({
      "report.md": textContent("markdown", "# R"),
      "artifacts/figures/figure-1.png": {
        kind: "image",
        bytes: 500,
        text: null,
        base64: "aGVsbG8=",
        truncated: false,
        abs_path: "/runs/x/artifacts/figures/figure-1.png",
      },
    });
    render(<ArtifactExplorer runId={manifest.run_id} fallbackMarkdown="" />);
    await user.click(
      await screen.findByRole("button", { name: "figure_1.png" }),
    );

    expect(
      await screen.findByRole("img", { name: "figure_1.png" }),
    ).toBeVisible();
    await user.click(screen.getByRole("button", { name: "Back" }));
    expect(await screen.findByRole("heading", { name: "R" })).toBeVisible();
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
    await user.click(
      await screen.findByRole("button", { name: "Data archive" }),
    );
    await user.click(
      await screen.findByRole("button", { name: "Open in system viewer" }),
    );

    expect(await screen.findByRole("alert")).toHaveTextContent(
      "Couldn’t open this file in the system viewer. shell plugin unavailable",
    );
  });

  it("falls back to the plain report when the manifest cannot load", async () => {
    invoke.mockImplementation((cmd: string) =>
      cmd === "get_run_manifest"
        ? Promise.reject(new Error("no manifest"))
        : Promise.reject(new Error("unexpected")),
    );
    render(
      <ArtifactExplorer
        runId="missing"
        fallbackMarkdown={"# Fallback Report"}
      />,
    );
    expect(
      await screen.findByRole("heading", { name: "Fallback Report" }),
    ).toBeInTheDocument();
    expect(screen.getByRole("alert")).toHaveTextContent("no manifest");
    expect(screen.getByRole("button", { name: "Retry" })).toBeInTheDocument();
  });

  it("retries a failed manifest request", async () => {
    let attempts = 0;
    invoke.mockImplementation((cmd: string) => {
      if (cmd === "get_run_manifest" && attempts++ === 0) {
        return Promise.reject(new Error("temporary failure"));
      }
      if (cmd === "get_run_manifest") return Promise.resolve(manifest);
      if (cmd === "read_artifact")
        return Promise.resolve(textContent("markdown", "# Recovered"));
      return Promise.reject(new Error("unexpected"));
    });
    render(<ArtifactExplorer runId={manifest.run_id} fallbackMarkdown="" />);
    await userEvent
      .setup()
      .click(await screen.findByRole("button", { name: "Retry" }));
    expect(
      await screen.findByRole("heading", { name: "Recovered" }),
    ).toBeInTheDocument();
  });
});
