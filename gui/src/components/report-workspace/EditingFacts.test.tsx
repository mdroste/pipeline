import { act, render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { DocumentEdit, EditSet } from "../../lib/reviewTypes";
import type { StepModelUsage } from "../../lib/runProvenance";
import EditingFacts from "./EditingFacts";

const saved = vi.hoisted(() => ({ notes: "{}", reads: 0 }));
const openUrl = vi.hoisted(() => vi.fn(async () => undefined));
vi.mock("@tauri-apps/plugin-shell", () => ({ open: openUrl }));
vi.mock("../../lib/reviewHistoryClient", () => ({
  reviewHistoryClient: {
    annotations: async () => {
      saved.reads += 1;
      return saved.notes;
    },
  },
}));

const edit = (id: string, kind: string, text?: string): DocumentEdit => ({
  id,
  location: "2. Results, p. 4",
  original: "Smaller classes offer a window onto attendance.",
  reason: "",
  check: "",
  versions: [{ id: "1", kind, text }],
});
const set = (fields: Partial<EditSet> = {}): EditSet => ({
  schema_version: 2,
  source_step_id: "declaude_list",
  source_hash: "",
  edits: [
    edit("M1", "say it", "Attendance rises in smaller classes."),
    edit("M2", "trim", "Smaller classes raise attendance."),
    edit("M3", "cut"),
  ],
  brief: { reviewed: ["Pages 1–14: 40 paragraphs"] },
  ...fields,
});
const reading = (test: Partial<NonNullable<EditSet["reading"]>["test"]> = {}) =>
  ({
    test: {
      finished: true,
      passed: true,
      human: 24,
      human_wrong: 0,
      ai: 24,
      ai_missed: 0,
      ...test,
    },
    paragraphs: [],
  }) satisfies EditSet["reading"];
const provenance = {
  run_id: "run-1",
  usage: [],
  step_usage: [
    { step_id: "declaude_rewrite/item_001", model: "gpt-6.3-astra" },
  ] as StepModelUsage[],
};
const show = async (value: EditSet) => {
  const view = render(<EditingFacts set={value} provenance={provenance} />);
  await act(async () => undefined);
  return view;
};
const fact = (label: string) =>
  screen.getByText(label, { selector: "dt" }).nextElementSibling as HTMLElement;

beforeEach(() => {
  saved.notes = "{}";
  saved.reads = 0;
  openUrl.mockClear();
});
afterEach(() => vi.useRealTimers());

describe("the reader test", () => {
  it("says how the reader did and what a verdict can't show", async () => {
    await show(set({ reading: reading() }));
    expect(fact("Reader test")).toHaveTextContent(
      "All 24 human passages read as human. 24 of 24 AI passages read as AI." +
        "A verdict is one model’s reading. It can’t show who wrote a passage. Light editing by AI usually can’t be seen.",
    );
    expect(fact("Read")).toHaveTextContent("Pages 1–14: 40 paragraphs");
  });

  it("says nothing of verdicts when the model failed", async () => {
    await show(
      set({
        edits: [],
        reading: reading({ passed: false, human_wrong: 6, ai_missed: 8 }),
      }),
    );
    expect(fact("Reader test")).toHaveTextContent(
      /^6 of 24 human passages read as AI. 16 of 24 AI passages read as AI.$/,
    );
    expect(screen.queryByText("Disclosure")).toBeNull();
  });
});

describe("disclosure", () => {
  const accepted = (...ids: string[]) =>
    JSON.stringify(
      Object.fromEntries(
        ids.map((id) => [id, { status: "accept", version: "1", note: "" }]),
      ),
    );

  it("counts the wording used and offers a sentence to edit and copy", async () => {
    saved.notes = accepted("M1", "M2", "M3");
    const user = userEvent.setup();
    await show(set({ reading: reading() }));
    const row = within(fact("Disclosure"));
    expect(
      row.getByText("2 sentences use wording the model wrote."),
    ).toBeVisible();
    const field = row.getByRole("textbox", { name: "Disclosure sentence" });
    expect(field).toHaveValue(
      "We used gpt-6.3-astra through Pipeline to suggest wording for 2 sentences and reviewed each one.",
    );
    await user.clear(field);
    expect(row.getByRole("button", { name: "Copy" })).toBeDisabled();
    await user.type(field, "I used a model.");
    await user.click(row.getByRole("button", { name: "Copy" }));
    expect(await navigator.clipboard.readText()).toBe("I used a model.");

    await user.click(row.getByRole("button", { name: /^AEA/ }));
    expect(openUrl).toHaveBeenCalledWith(
      "https://www.aeaweb.org/journals/aer/submissions",
    );
  });

  it("leaves out a section the author rewrites", async () => {
    const paragraph = (number: number, chapter: string) => ({
      number,
      chapter,
      verdict: "ai" as const,
      text: "Smaller classes offer a window onto attendance.",
    });
    const value = set({
      edits: [
        { ...edit("M1", "say it", "Attendance rises."), paragraph: 1 },
        { ...edit("M2", "trim", "Smaller classes help."), paragraph: 2 },
      ],
      reading: {
        ...reading(),
        paragraphs: [paragraph(1, "1. Data"), paragraph(2, "2. Results")],
      },
    });
    saved.notes = JSON.stringify({
      ...JSON.parse(accepted("M1", "M2")),
      "section:1. Data": { status: "done", note: "" },
    });
    await show(value);
    expect(fact("Disclosure")).toHaveTextContent(
      "1 sentence uses wording the model wrote.",
    );
  });

  it("is absent when no wording is the model's", async () => {
    saved.notes = accepted("M3");
    await show(set({ reading: reading() }));
    expect(screen.queryByText("Disclosure")).toBeNull();
  });

  it("follows a decision saved just after the tab opened", async () => {
    vi.useFakeTimers();
    await show(set({ reading: reading() }));
    expect(screen.queryByText("Disclosure")).toBeNull();
    saved.notes = accepted("M1");
    await act(async () => vi.advanceTimersByTimeAsync(1_000));
    expect(fact("Disclosure")).toHaveTextContent(
      "1 sentence uses wording the model wrote.",
    );
  });
});

it("leaves a review from before the reader as it was", async () => {
  await show(
    set({
      brief: {
        audience: "Economists",
        reviewed: ["Pages 1–14"],
        caveats: ["1 mark was left out."],
      },
    }),
  );
  expect(screen.getAllByRole("term").map((term) => term.textContent)).toEqual([
    "Audience",
    "Read",
    "Caveats",
  ]);
  expect(saved.reads).toBe(0);
});
