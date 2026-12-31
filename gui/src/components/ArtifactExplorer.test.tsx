// Finding a source: the paper, its figures and tables, the reviewers, and the
// page or file an evidence link asks for. How each kind of file is shown is in
// ArtifactExplorer.files.test.tsx.
import { describe, it, expect, vi, beforeEach } from "vitest";
import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import {
  artifactBackend,
  figure,
  imageFile,
  manifest,
  pageImage,
  textContent,
} from "../test/artifactExplorerFixture";
import ArtifactExplorer from "./ArtifactExplorer";

const invoke = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", () => ({ invoke }));

const mockBackend = (contents: Record<string, unknown>) =>
  invoke.mockImplementation(artifactBackend(contents));

describe("ArtifactExplorer", () => {
  beforeEach(() => {
    invoke.mockReset();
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

  it("reads a reviewer’s findings and follows a quotation to its page", async () => {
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
    expect(
      screen.getAllByRole("term").map((label) => label.textContent),
    ).toEqual(["The problem", "What would help"]);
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
    await waitFor(() =>
      expect(
        screen.getByRole("button", { name: "Show sources list" }),
      ).toHaveFocus(),
    );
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
