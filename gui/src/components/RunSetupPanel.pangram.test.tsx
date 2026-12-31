// New review with Pangram Check chosen: the account, the price, and the text.
import { useState } from "react";
import { act, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { RunModelOverrides } from "../lib/reviewModelTypes";
import type {
  PipelineConfig,
  PrimaryInputSelection,
  ProfileSummary,
} from "../lib/workflowTypes";
import { HistoryRunOpener } from "../hooks/app/historyRunOpener";
import RunSetupPanel from "./RunSetupPanel";
import { ReviewSetupReads } from "./reviewSetupReads";

const invoke = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", () => ({ invoke }));
const open = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/plugin-shell", () => ({ open }));
vi.mock("./PaperSelector", () => ({ default: () => null }));
vi.mock("./WorkflowPanel", () => ({ default: () => null }));
vi.mock("./RunModelChoice", () => ({
  default: ({ leading }: { leading?: React.ReactNode }) => leading ?? null,
}));
vi.mock("./review-setup/usePdfMethod", () => ({
  usePdfMethod: () => ({ own: null }),
}));
const pdfOptions = vi.hoisted(() => vi.fn());
vi.mock("./ReviewPdfOptions", () => ({
  default: (props: { localOnly?: boolean }) => {
    pdfOptions(props.localOnly);
    return null;
  },
}));

const config = {
  extraction: { method: "local", input_mode: "document", extra_inputs: [] },
  steps: [
    {
      id: "pangram_check",
      label: "Pangram Check",
      kind: "analyzer",
      analyzer: { id: "pangram_check", version: 1 },
      enabled: true,
      phase: "sequential",
      context: { include: [] },
    },
  ],
} as unknown as PipelineConfig;
const reads = {
  config: () => Promise.resolve(config),
  workflow: () =>
    Promise.resolve([
      config,
      [{ id: "pangram-check", name: "Pangram Check", builtin: true }],
      "pangram-check",
    ] as unknown as [PipelineConfig, ProfileSummary[], string]),
};
const quote = {
  approval: "a".repeat(32),
  main: { words: 11_420, cost: 5.75, maxWords: 13_233 },
  whole: { words: 15_800, cost: 7.9, maxWords: 18_270 },
  upTo: false,
  limit: null as number | null,
  earlier: null as unknown,
  earlierWithAppendices: null as unknown,
};

let answers: Record<string, unknown>;
const choices: (RunModelOverrides | null)[] = [];
const onStart = vi.fn();
const openRun = vi.fn();
const onLimits = vi.fn();

function Harness({
  path = "/papers/draft.pdf",
  interpretation = "document",
}: {
  path?: string | null;
  interpretation?: PrimaryInputSelection["interpretation"];
}) {
  const [value, setValue] = useState<RunModelOverrides | null>(null);
  choices.push(value);
  return (
    <HistoryRunOpener.Provider value={openRun}>
      <ReviewSetupReads.Provider value={reads}>
        <RunSetupPanel
          authorNote=""
          onAuthorNoteChange={vi.fn()}
          configVersion={0}
          configError={null}
          configLoading={false}
          dependenciesError={null}
          inputMode="document"
          inputSelection={
            path
              ? { paths: [path], interpretation, selectionKind: "file" }
              : null
          }
          listenersReady
          localLlmActive={false}
          paperPath={path}
          preparingRun={false}
          parallelOverrides={value}
          selectionKey={0}
          onConfigureWorkflow={vi.fn()}
          onStart={onStart}
          onLimits={onLimits}
          onPaperPathChange={vi.fn()}
          onInputSelectionChange={vi.fn()}
          onPrivacyDetails={vi.fn()}
          onParallelOverridesChange={setValue}
          onProfileChange={vi.fn()}
          onRetryConfig={vi.fn()}
          onRetryDependencies={vi.fn()}
        />
      </ReviewSetupReads.Provider>
    </HistoryRunOpener.Provider>
  );
}
const start = () => screen.getByRole("button", { name: "Start review" });

describe("Pangram Check on New review", () => {
  beforeEach(() => {
    choices.length = 0;
    vi.clearAllMocks();
    open.mockResolvedValue(undefined);
    answers = {
      pangram_account: { connected: true, credits: null },
      pangram_credits: { connected: true, credits: 12.5 },
      pangram_quote: quote,
    };
    invoke.mockImplementation((command: string) => {
      const value = answers[command];
      if (value instanceof Error) return Promise.reject(value);
      return value === undefined
        ? Promise.reject(new Error("Unexpected command " + command))
        : Promise.resolve(value);
    });
  });

  it("shows the price and what is left, and starts with exactly that", async () => {
    render(<Harness />);
    expect(
      await screen.findByText("Pangram Check · about $5.75 in Pangram credits"),
    ).toBeInTheDocument();
    expect(
      await screen.findByText("Sends the main text to Pangram · $12.50 left"),
    ).toBeInTheDocument();
    await waitFor(() => expect(start()).toBeEnabled());
    expect(choices.at(-1)?.pangram).toEqual({
      approval: "a".repeat(32),
      max_words: 13_233,
      appendices: false,
    });
    // No model reads instructions, and none may read the PDF.
    expect(screen.queryByText("Additional instructions")).toBeNull();
    expect(pdfOptions).toHaveBeenLastCalledWith(true);
    // Settling on a price takes a few renders, not an endless loop.
    expect(choices.length).toBeLessThan(12);
  });

  it("prices the appendices when they are chosen", async () => {
    const user = userEvent.setup();
    render(<Harness />);
    await screen.findByText(/about \$5\.75/);
    await user.click(screen.getByRole("combobox", { name: "Text to check" }));
    await user.click(
      await screen.findByRole("option", {
        name: /Main text and appendices · 15,800 words/,
      }),
    );
    expect(await screen.findByText(/about \$7\.90/)).toBeInTheDocument();
    expect(choices.at(-1)?.pangram).toMatchObject({
      max_words: 18_270,
      appendices: true,
    });
  });

  it("connects in place the first time, keeping the document", async () => {
    answers.pangram_account = { connected: false, credits: null };
    answers.pangram_connect = { connected: true, credits: 20 };
    const user = userEvent.setup();
    render(<Harness />);
    await user.click(
      await screen.findByRole("button", { name: "Connect Pangram to start." }),
    );
    expect(start()).toBeDisabled();
    await user.type(screen.getByLabelText("Pangram API key"), "pk-1{Enter}");
    await waitFor(() => expect(start()).toBeEnabled());
    expect(screen.getByText(/\$20\.00 left/)).toBeInTheDocument();
  });

  it("stops at too little credit and at the review limit, with the way out", async () => {
    answers.pangram_credits = { connected: true, credits: 2.1 };
    const user = userEvent.setup();
    const { unmount } = render(<Harness />);
    await user.click(
      await screen.findByRole("button", {
        name: "$2.10 left. Add credits to start.",
      }),
    );
    expect(open).toHaveBeenCalledWith("https://www.pangram.com/apikey");
    expect(start()).toBeDisabled();
    unmount();

    answers.pangram_quote = { ...quote, limit: 5 };
    render(<Harness />);
    await user.click(
      await screen.findByRole("button", {
        name: "Costs more than your $5.00 limit for a review.",
      }),
    );
    expect(onLimits).toHaveBeenCalled();
  });

  it("offers an earlier result before paying again", async () => {
    answers.pangram_quote = {
      ...quote,
      earlier: {
        runId: "run-1",
        checkedAt: "2026-12-20T12:00:00Z",
        unfinished: false,
      },
    };
    const user = userEvent.setup();
    render(<Harness />);
    expect(
      await screen.findByText(/You checked this document on Dec 20, 2026/),
    ).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Open the result" }));
    expect(openRun).toHaveBeenCalledWith("run-1", null);
    // Checking again stays possible.
    await waitFor(() => expect(start()).toBeEnabled());
  });

  it("offers only the whole document when its end can’t be found", async () => {
    answers.pangram_quote = { ...quote, main: null, upTo: true };
    render(<Harness />);
    expect(await screen.findByText(/up to \$7\.90/)).toBeInTheDocument();
    expect(
      screen.getByRole("combobox", { name: "Text to check" }),
    ).toHaveTextContent("Whole document · up to 15,800 words");
    await waitFor(() => expect(choices.at(-1)?.pangram?.appendices).toBe(true));
  });

  it("says why it can’t start", async () => {
    answers.pangram_quote = new Error("Pangram needs at least 50 words.");
    const { rerender } = render(<Harness />);
    expect(
      await screen.findByText("Pangram needs at least 50 words."),
    ).toBeInTheDocument();
    expect(start()).toBeDisabled();
    await act(async () => rerender(<Harness interpretation="batch" />));
    expect(
      screen.getByText("Pangram Check takes one document at a time."),
    ).toBeInTheDocument();
    await act(async () => rerender(<Harness path={null} />));
    expect(screen.getByText("Choose a document to start.")).toBeInTheDocument();
  });
});
