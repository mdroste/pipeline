// One finished review with a file of each kind, and the host that serves it, for
// the ArtifactExplorer tests.
import { screen } from "@testing-library/react";
import type userEvent from "@testing-library/user-event";

export const manifest = {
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

export function textContent(kind: string, text: string) {
  return {
    kind,
    bytes: text.length,
    text,
    base64: null,
    truncated: false,
    abs_path: `/runs/x/${kind}`,
  };
}

/** The host's answers for that review: a file by its path, a page image by
 * "page:1", a page of a saved PDF by "pdf:<path>:page:1". */
export function artifactBackend(contents: Record<string, unknown>) {
  return (cmd: string, args?: Record<string, unknown>): Promise<unknown> => {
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
  };
}

export const pageImage = (page: number) => ({
  kind: "image",
  bytes: 500,
  text: null,
  base64: "aGVsbG8=",
  truncated: false,
  abs_path: `/runs/x/page-${page}.jpg`,
});

export const imageFile = (path: string) => ({
  ...pageImage(1),
  abs_path: `/runs/x/${path}`,
});

export const figure = {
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

/** Open a saved file from the Files list. */
export async function openFile(
  user: ReturnType<typeof userEvent.setup>,
  name: string,
) {
  await user.click(await screen.findByRole("button", { name: /^Files/ }));
  await user.click(await screen.findByRole("button", { name }));
}
