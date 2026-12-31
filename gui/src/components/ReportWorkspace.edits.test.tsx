import { expect, it, vi } from "vitest";
import { render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import type { PipelineReport } from "../lib/reviewTypes";
import ReportWorkspace from "./ReportWorkspace";

const selection = vi.hoisted(() => vi.fn());
let pages: { count: number } | undefined;
vi.mock("@tauri-apps/api/core", () => ({
  invoke: vi.fn(async (command: string) => {
    if (command === "get_run_manifest")
      return { run_id: "run", artifacts: [], page_artifacts: pages };
    if (command === "get_annotations") return "{}";
    throw new Error(command);
  }),
}));
vi.mock("./ArtifactExplorer", () => ({
  default: ({
    selectionRequest,
    returnTo,
  }: {
    selectionRequest: unknown;
    returnTo: { label: string; onReturn: () => void } | null;
  }) => {
    selection(selectionRequest);
    return returnTo ? (
      <button onClick={returnTo.onReturn}>{returnTo.label}</button>
    ) : null;
  },
}));

const report = {
  orientation: { document: { title: "Who Benefits?" } },
  step_outputs: [
    { step_id: "declaude_report", phase: "sequential", raw_text: "{}" },
  ],
  products: {
    schema_version: 2,
    primary_step_id: "declaude_report",
    edits: {
      schema_version: 1,
      source_step_id: "declaude_report",
      source_hash: "abc",
      edits: [
        {
          id: "e1",
          title: "Pads the result",
          page: 5,
          section: "Section 1",
          location: "Section 1, p. 5",
          original: "The estimates are, notably, large.",
          replacement: "The estimates are large.",
          reason: "One word adds nothing.",
          check: "",
        },
      ],
      brief: {
        audience: "Economists",
        style: "Direct exposition",
        reviewed: ["Abstract", "Section 1"],
        caveats: ["Figures were not inspected."],
      },
    },
  },
  quality: {
    schema_version: 1,
    status: "degraded",
    limitations: [
      "Conditionally skipped steps: declaude_referee_2.",
      "Provider responses required 1 additional attempt(s).",
    ],
  },
  report_date: "2026-12-21",
  paper_hash: "hash",
} as unknown as PipelineReport;

function setup() {
  render(
    <ReportWorkspace
      runId="run"
      report={report}
      markdown={"# Deslopify review\n\n**Style target**\n\nInternal brief"}
    />,
  );
}

it("opens a prose edit on its edits, with the brief in Details", async () => {
  pages = { count: 9 };
  setup();
  const user = userEvent.setup();
  expect(
    await screen.findByRole("article", { name: "Edit 1, Pads the result" }),
  ).toBeVisible();
  expect(
    screen.getByRole("heading", { level: 1, name: "Who Benefits?" }),
  ).toBeVisible();
  expect(screen.getByRole("tab", { name: /^Edits/ })).toHaveTextContent("1");
  expect(screen.queryByText("Internal brief")).toBeNull();
  // An unused optional editor and a repeated request limit nothing.
  expect(screen.queryByText(/limitation/)).toBeNull();

  await user.click(screen.getByRole("tab", { name: "Details" }));
  const editing = await screen.findByRole("region", { name: "Editing" });
  expect(editing).toHaveTextContent("Direct exposition");
  expect(
    within(editing).getByText("Figures were not inspected."),
  ).toBeVisible();
  const checks = screen.getByRole("region", { name: "Checks" });
  expect(checks).toHaveTextContent("None reported by the automatic checks");
  expect(checks).not.toHaveTextContent("Quotations");
});

it("counts a paragraph and its sentences as one edit in the tab", async () => {
  const read = structuredClone(report);
  const edits = read.products!.edits!;
  const [edit] = edits.edits;
  const text = `${edit.original} They hold in every state.`;
  edits.edits = [
    { ...edit, id: "P1", original: text, whole: true, paragraph: 1 },
    { ...edit, paragraph: 1 },
  ];
  edits.reading = {
    test: {
      finished: true,
      passed: true,
      human: 24,
      human_wrong: 0,
      ai: 24,
      ai_missed: 0,
    },
    paragraphs: [
      {
        number: 1,
        chapter: "1. Results",
        verdict: "ai",
        quote: "",
        reason: "",
        text,
      },
    ],
  };
  render(<ReportWorkspace runId="run" report={read} markdown="# Report" />);
  expect(await screen.findByRole("tab", { name: /^Edits/ })).toHaveTextContent(
    /^Edits 1$/,
  );
});

it("says in the header what the editors did not read", async () => {
  pages = { count: 9 };
  const partial = structuredClone(report);
  partial.products!.edits!.brief.not_read = ["Appendix C"];
  render(<ReportWorkspace runId="run" report={partial} markdown="# Report" />);
  const user = userEvent.setup();
  await user.click(await screen.findByRole("button", { name: /1 limitation/ }));
  expect(
    screen.getByText("The editors did not read Appendix C."),
  ).toBeVisible();
});

it("opens a passage in Sources and comes back to the edit", async () => {
  pages = { count: 9 };
  setup();
  const user = userEvent.setup();
  await user.click(
    await screen.findByRole("button", { name: "p. 5 · Section 1" }),
  );
  expect(selection).toHaveBeenLastCalledWith(
    expect.objectContaining({
      page: 5,
      quote: "The estimates are, notably, large.",
    }),
  );
  await user.click(
    await screen.findByRole("button", { name: "Back to edit 1" }),
  );
  expect(screen.getByRole("tab", { name: /^Edits/ })).toHaveAttribute(
    "aria-selected",
    "true",
  );
});

it("opens the readable text when the run saved no page images", async () => {
  pages = undefined;
  setup();
  const user = userEvent.setup();
  const link = await screen.findByRole("button", { name: "p. 5 · Section 1" });
  await vi.waitFor(async () => {
    await user.click(link);
    expect(selection).toHaveBeenLastCalledWith(
      expect.objectContaining({
        page: undefined,
        relPath: "context/document.md",
      }),
    );
  });
});
