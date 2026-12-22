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
    if (cmd === "list_run_exhibits")
      return Promise.resolve(contents.exhibits ?? []);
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

const pageImage = (page: number) => ({
  kind: "image",
  bytes: 500,
  text: null,
  base64: "aGVsbG8=",
  truncated: false,
  abs_path: `/runs/x/page-${page}.jpg`,
});

const imageFile = (path: string) => ({
  ...pageImage(1),
  abs_path: `/runs/x/${path}`,
});

const figure = {
  id: "figure-1",
  kind: "figure",
  label: "Figure 1",
  title: "Wages by region",
  notes: "Notes: Invented data.",
  appendix: false,
  parts: [{ page: 1, rel_path: null, region: null, page_size: null }],
  panels: [
    {
      letter: "A",
      title: "North",
      rel_paths: ["artifacts/figures/figure-1.png"],
    },
  ],
  text: null,
};

/** The file tabs load on first use, which a busy machine can make slow. */
const LAZY = { timeout: 8_000 };

/** Open a saved file from the Files list. */
async function openFile(
  user: ReturnType<typeof userEvent.setup>,
  name: string,
) {
  await user.click(await screen.findByRole("button", { name: /^Files/ }));
  await user.click(await screen.findByRole("button", { name }));
}

describe("ArtifactExplorer", () => {
  beforeEach(() => {
    invoke.mockReset();
    openExternal.mockClear();
  });

  it("opens on the paper and lists its figures, tables, files and reviewers", async () => {
    mockBackend({
      "page:1": pageImage(1),
      exhibits: [figure, { ...figure, id: "table-1", kind: "table" }],
    });
    render(
      <ArtifactExplorer runId={manifest.run_id} fallbackMarkdown="fallback" />,
    );
    expect(await screen.findByRole("img", { name: "Page 1" })).toBeVisible();
    const rows = within(screen.getByRole("navigation", { name: "Sources" }));
    expect(rows.getAllByRole("listitem").map((row) => row.textContent)).toEqual(
      ["Paper", "Figures1", "Tables1", "Files9", "Technical"],
    );
    expect(rows.getByRole("button", { name: "Paper" })).toHaveAttribute(
      "aria-current",
      "page",
    );
  });

  it("shows a figure whole, its page, and the way back", async () => {
    const user = userEvent.setup();
    mockBackend({
      "page:1": pageImage(1),
      exhibits: [figure, { ...figure, id: "figure-2", label: "Figure 2" }],
    });
    render(<ArtifactExplorer runId={manifest.run_id} fallbackMarkdown="" />);
    await user.click(await screen.findByRole("button", { name: /^Figures/ }));
    await user.click(
      await screen.findByRole("button", { name: "Figure 1. Wages by region" }),
    );
    expect(await screen.findByText("Notes: Invented data.")).toBeVisible();
    expect(
      await screen.findByRole("img", { name: "Figure 1. Wages by region" }),
    ).toBeVisible();
    await user.keyboard("{ArrowRight}");
    expect(screen.getByText("Figure 2. Wages by region")).toBeVisible();
    expect(screen.getByRole("button", { name: "Next figure" })).toBeDisabled();

    await user.click(screen.getByRole("button", { name: "Page 1" }));
    expect(await screen.findByRole("img", { name: "Page 1" })).toBeVisible();
    await user.click(screen.getByRole("button", { name: "Back to Figure 2" }));
    expect(screen.getByText("Figure 2. Wages by region")).toBeVisible();
    await user.click(screen.getByRole("button", { name: "All figures" }));
    expect(
      screen.getByRole("button", { name: "Figure 1. Wages by region" }),
    ).toBeVisible();
  });

  it("opens the whole figure from a link to one of its panels", async () => {
    mockBackend({
      "page:1": pageImage(1),
      "artifacts/figures/figure-1.png": imageFile("figure-1.png"),
      exhibits: [figure],
    });
    render(
      <ArtifactExplorer
        runId={manifest.run_id}
        fallbackMarkdown=""
        selectionRequest={{ key: 1, relPath: "artifacts/figures/figure-1.png" }}
      />,
    );
    expect(await screen.findByText("Figure 1. Wages by region")).toBeVisible();
  });

  it("crops a figure from its page and shows a table as it was read", async () => {
    const user = userEvent.setup();
    const cropped = {
      ...figure,
      id: "table-2",
      kind: "table",
      label: "Table 2",
      title: "Means",
      parts: [
        {
          page: 1,
          rel_path: null,
          region: [100, 200, 300, 400],
          page_size: [1000, 2000],
        },
      ],
      text: {
        format: "html",
        content:
          "<table><tr><td colspan=2>Wages</td></tr><tr><td>Mean</td><td>4.2</td></tr></table>",
      },
    };
    mockBackend({ "page:1": pageImage(1), exhibits: [cropped] });
    const base = invoke.getMockImplementation()!;
    invoke.mockImplementation((cmd: string, args?: Record<string, unknown>) =>
      cmd === "read_run_page_region"
        ? Promise.resolve({
            mime: "image/jpeg",
            base64: "aGVsbG8=",
            crop: [0.25, 0.5, 0.75, 1],
          })
        : base(cmd, args),
    );
    render(<ArtifactExplorer runId={manifest.run_id} fallbackMarkdown="" />);
    await user.click(await screen.findByRole("button", { name: /^Tables/ }));
    await user.click(
      await screen.findByRole("button", { name: "Table 2. Means" }),
    );
    const image = await screen.findByRole("img", { name: "Table 2. Means" });
    expect(image.querySelector("img")).toHaveStyle({
      width: "200%",
      left: "-50%",
      top: "-100%",
    });
    expect(invoke).toHaveBeenCalledWith("read_run_page_region", {
      runId: manifest.run_id,
      page: 1,
      region: [100, 200, 300, 400],
      pageSize: [1000, 2000],
    });
    const choice = screen.getByRole("radiogroup", {
      name: "Show this table as",
    });
    await user.click(
      within(choice).getByRole("radio", { name: "Extracted text" }),
    );
    expect(await screen.findByRole("cell", { name: "4.2" })).toBeVisible();
  });

  it("reads a reviewer's findings and follows a quotation to its page", async () => {
    const user = userEvent.setup();
    const finding = {
      title: "The sample changes between columns",
      problem: "Column 2 drops firms.",
      what_would_help: "Hold the sample fixed.",
      evidence: [{ page: 1, quote: "We drop firms with missing wages." }],
    };
    const base = manifest.artifacts.find(({ group }) => group === "step")!;
    const review = {
      ...base,
      rel_path: "artifacts/02_methods.json",
      label: "Methods",
      kind: "json",
    };
    const response = (attempt: string, status: string) => ({
      ...review,
      rel_path: `artifacts/agent-responses/methods--aa--attempt-${attempt}-terminal-${status}.md`,
      label: `Methods · Attempt ${Number(attempt)} · Terminal · ${status}`,
      kind: "markdown",
      group: "agent_response",
    });
    const rejected = response("01", "rejected-schema");
    mockBackend({
      "page:1": pageImage(1),
      [review.rel_path]: textContent(
        "json",
        JSON.stringify({ findings: [finding] }),
      ),
      [rejected.rel_path]: textContent(
        "markdown",
        "> **Rejected** · Attempt: 1\n>\n> Not valid.\n\n---\n\nAn answer in prose.",
      ),
    });
    const reply = invoke.getMockImplementation()!;
    invoke.mockImplementation((cmd: string, args?: Record<string, unknown>) =>
      cmd === "get_run_manifest"
        ? Promise.resolve({
            ...manifest,
            artifacts: [
              ...manifest.artifacts,
              review,
              rejected,
              response("02", "accepted"),
            ],
          })
        : reply(cmd, args),
    );
    render(
      <ArtifactExplorer
        runId={manifest.run_id}
        fallbackMarkdown=""
        stepOutputs={[
          {
            step_id: "methods",
            raw_text: JSON.stringify({ findings: [finding] }),
          },
        ]}
      />,
    );
    await user.click(await screen.findByRole("button", { name: /^Methods/ }));
    expect(screen.getByRole("button", { name: /^Methods/ })).toHaveTextContent(
      "Methods1",
    );
    expect(await screen.findByText(finding.title)).toBeVisible();
    expect(screen.getByText("Column 2 drops firms.")).toBeVisible();

    await user.click(screen.getByRole("combobox", { name: "Saved response" }));
    await user.click(
      await screen.findByRole("option", { name: "Attempt 1 (rejected)" }),
    );
    expect(await screen.findByText("An answer in prose.")).toBeVisible();
    expect(screen.queryByText(/Not valid/)).not.toBeInTheDocument();

    await user.click(screen.getByRole("button", { name: /^Methods/ }));
    await user.click(await screen.findByRole("button", { name: "p. 1" }));
    expect(await screen.findByRole("img", { name: "Page 1" })).toBeVisible();
    await user.click(screen.getByRole("button", { name: "Back to Methods" }));
    expect(await screen.findByText(finding.title)).toBeVisible();
  });

  it("reads only the source on screen", async () => {
    const user = userEvent.setup();
    mockBackend({
      "page:1": pageImage(1),
      "artifacts/01_technical.md": textContent(
        "markdown",
        "# Technical source",
      ),
    });
    render(<ArtifactExplorer runId={manifest.run_id} fallbackMarkdown="" />);
    await screen.findByRole("img", { name: "Page 1" });
    expect(
      invoke.mock.calls.filter(([command]) => command === "read_artifact"),
    ).toHaveLength(0);

    await user.click(screen.getByRole("button", { name: "Technical" }));
    expect(
      await screen.findByRole("heading", { name: "Technical source" }),
    ).toBeVisible();
    expect(
      invoke.mock.calls.filter(([command]) => command === "read_artifact"),
    ).toEqual([
      [
        "read_artifact",
        { runId: manifest.run_id, relPath: "artifacts/01_technical.md" },
      ],
    ]);
  });

  it("uses the readable document preloaded by the report workspace", async () => {
    const user = userEvent.setup();
    const readable = textContent(
      "markdown",
      "# Readable paper\n\nPrepared in the background.",
    );
    mockBackend({});
    render(
      <ArtifactExplorer
        runId={manifest.run_id}
        fallbackMarkdown=""
        preload={{
          runId: manifest.run_id,
          manifest: Promise.resolve(manifest),
          readableDocument: Promise.resolve(readable),
        }}
      />,
    );

    await user.click(
      await screen.findByRole("radio", { name: "Extracted text" }),
    );
    expect(
      await screen.findByRole("heading", { name: "Readable paper" }),
    ).toBeVisible();
    expect(invoke).not.toHaveBeenCalledWith("read_artifact", {
      runId: manifest.run_id,
      relPath: "context/document.md",
    });
  });

  it("pages through the paper and lets the sources list collapse", async () => {
    const user = userEvent.setup();
    mockBackend({ "page:1": pageImage(1) });
    render(<ArtifactExplorer runId={manifest.run_id} fallbackMarkdown="" />);

    expect(await screen.findByRole("img", { name: "Page 1" })).toBeVisible();
    expect(screen.getByRole("textbox", { name: "Page number" })).toHaveValue(
      "1",
    );
    await user.click(screen.getByRole("button", { name: "Hide sources list" }));
    expect(
      screen.queryByRole("navigation", { name: "Sources" }),
    ).not.toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Show sources list" }));
    expect(screen.getByRole("navigation", { name: "Sources" })).toBeVisible();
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

  it("says so when a cited page has no saved image", async () => {
    mockBackend({});
    render(
      <ArtifactExplorer
        runId={manifest.run_id}
        fallbackMarkdown=""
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
        selectionRequest={{ key: 1, page: 412 }}
      />,
    );
    await screen.findByRole("status");
    await user.click(screen.getByRole("button", { name: "Technical" }));
    expect(
      await screen.findByRole("heading", { name: "Technical", level: 1 }),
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
    await user.clear(pageInput);
    await user.type(pageInput, "26{enter}");
    expect(await screen.findByRole("img", { name: "Page 26" })).toBeVisible();
    expect(screen.getByRole("textbox", { name: "Page number" })).toHaveValue(
      "26",
    );
    expect(invoke).toHaveBeenCalledWith("read_page_artifact", {
      runId: manifest.run_id,
      page: 26,
    });
  });

  it("keeps legacy per-page manifest entries readable", async () => {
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
      if (cmd === "read_page_artifact") return Promise.resolve(pageImage(1));
      return Promise.reject(new Error("unexpected"));
    });
    render(<ArtifactExplorer runId={manifest.run_id} fallbackMarkdown="" />);
    await userEvent
      .setup()
      .click(await screen.findByRole("button", { name: "Retry" }));
    expect(await screen.findByRole("img", { name: "Page 1" })).toBeVisible();
  });
});
