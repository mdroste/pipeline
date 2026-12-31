// Sources opened from a finding: the quoted passage, the way back, and the
// compact pane beside the findings.
import { beforeEach, describe, expect, it, vi } from "vitest";
import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import ArtifactExplorer from "../ArtifactExplorer";
import { SourceReading, SourceReadingButtons } from "./SourceReading";

const invoke = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", () => ({ invoke }));

const manifest = {
  run_id: "run",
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
      rel_path: "artifacts/01_technical.md",
      label: "Technical",
      kind: "markdown",
      bytes: 80,
      sha256: "cc",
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
    const key =
      cmd === "read_page_artifact"
        ? `page:${args?.page}`
        : String(args?.relPath);
    if (key in contents) return Promise.resolve(contents[key]);
    return Promise.reject(new Error(`no content for ${key}`));
  });
}

describe("ArtifactExplorer opened from a finding", () => {
  const page = {
    "page:1": {
      kind: "image",
      bytes: 500,
      text: null,
      base64: "aGVsbG8=",
      truncated: false,
      abs_path: "/runs/x/page-1.jpg",
    },
  };
  beforeEach(() => {
    invoke.mockReset();
  });

  it("shows the quoted passage above a page image and a way back", async () => {
    const onReturn = vi.fn();
    const user = userEvent.setup();
    mockBackend(page);
    render(
      <ArtifactExplorer
        runId={"run"}
        fallbackMarkdown=""
        selectionRequest={{ key: 1, page: 1, quote: "the sign flips" }}
        returnTo={{ label: "Back to finding 3", onReturn }}
      />,
    );
    expect(await screen.findByRole("img", { name: "Page 1" })).toBeVisible();
    expect(
      screen.getByRole("note", { name: "Quoted passage" }),
    ).toHaveTextContent("Quoted passage:the sign flips");
    await user.click(screen.getByRole("button", { name: "Back to finding 3" }));
    expect(onReturn).toHaveBeenCalledOnce();
  });

  it("marks the quotation in a Markdown file instead of opening file tabs", async () => {
    mockBackend({
      "artifacts/01_technical.md": textContent(
        "markdown",
        "# Technical\n\nThe coefficient on wages is negative in every column.",
      ),
    });
    const { container } = render(
      <ArtifactExplorer
        runId={"run"}
        fallbackMarkdown=""
        selectionRequest={{
          key: 1,
          relPath: "artifacts/01_technical.md",
          line: 3,
          quote: "wages is negative",
        }}
      />,
    );
    await screen.findByRole("heading", { name: "Technical", level: 1 });
    await waitFor(() =>
      expect(
        container.querySelector("mark.report-quote-hit"),
      ).toHaveTextContent("wages is negative"),
    );
    expect(
      screen.queryByRole("tablist", { name: "Open files" }),
    ).not.toBeInTheDocument();
  });

  it("says when a text source does not contain the quotation", async () => {
    mockBackend({
      "artifacts/01_technical.md": textContent("markdown", "# Technical"),
    });
    render(
      <ArtifactExplorer
        runId={"run"}
        fallbackMarkdown=""
        selectionRequest={{
          key: 1,
          relPath: "artifacts/01_technical.md",
          quote: "an invented sentence",
        }}
      />,
    );
    expect(
      await screen.findByText("Not found in this text"),
    ).toBeInTheDocument();
  });

  it("leaves Find and the reading settings to the pane around a compact source", async () => {
    mockBackend({
      "artifacts/01_technical.md": textContent("markdown", "# Technical"),
    });
    const user = userEvent.setup();
    render(
      <SourceReading>
        <SourceReadingButtons />
        <ArtifactExplorer
          runId={"run"}
          fallbackMarkdown=""
          compact
          selectionRequest={{ key: 1, relPath: "artifacts/01_technical.md" }}
        />
      </SourceReading>,
    );
    expect(screen.queryByRole("button", { name: "Find" })).toBeNull();
    await screen.findByRole("heading", { name: "Technical" });
    await user.click(screen.getByRole("button", { name: "Find" }));
    expect(await screen.findByRole("search")).toBeVisible();
  });

  it("shows only the requested file in the compact pane", async () => {
    mockBackend(page);
    render(
      <ArtifactExplorer
        runId={"run"}
        fallbackMarkdown=""
        compact
        selectionRequest={{ key: 1, page: 1 }}
      />,
    );
    expect(await screen.findByRole("img", { name: "Page 1" })).toBeVisible();
    expect(
      screen.queryByRole("button", { name: "Report" }),
    ).not.toBeInTheDocument();
    expect(
      screen.queryByRole("button", { name: "Open in tabs" }),
    ).not.toBeInTheDocument();
  });
});
