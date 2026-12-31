import { describe, expect, it, vi } from "vitest";
import { act, render, screen, waitFor, within } from "@testing-library/react";
import RunSetupPanel from "./RunSetupPanel";
import {
  ReviewSetupEnvironment,
  type ReviewSetupEnvironmentValue,
} from "./reviewSetupEnvironment";
import { ReviewSetupReads } from "./reviewSetupReads";
import type {
  PipelineConfig,
  PrimaryInputSelection,
  ProfileSummary,
} from "../lib/workflowTypes";
import type { ReviewLaunchSummary } from "../hooks/app/useReviewLaunch";
import type { PreparedLaunch } from "../lib/appRunPreparation";

vi.mock("./PaperSelector", () => ({
  default: ({ selection }: { selection?: PrimaryInputSelection | null }) => (
    <p>Shown input: {selection?.paths.join(", ") ?? "none"}</p>
  ),
}));
vi.mock("./WorkflowPanel", () => ({ default: () => <p>Workflow selector</p> }));
vi.mock("./ReviewPdfOptions", () => ({ default: () => null }));
vi.mock("./review-setup/usePdfMethod", () => ({
  usePdfMethod: () => ({ own: null }),
}));
vi.mock("./RunModelChoice", () => ({
  default: () => <p>Model choices</p>,
}));
vi.mock("./RunPreview", () => ({
  default: ({ onRun }: { onRun?: () => void }) => (
    <button onClick={onRun}>Start from details</button>
  ),
}));
vi.mock("./review-setup/ReviewWorkflowSteps", () => ({
  default: () => <p>Workflow steps</p>,
}));

const prepared = {
  snapshot: {
    profileId: "auto-paper-review",
    profileConfigSnapshotId: "cfg",
    inputMode: "document",
    variables: [],
    inputSlots: [],
    paperPath: "/papers/draft.pdf",
    inputSelection: null,
  },
  plan: {
    profileId: "auto-paper-review",
    profileConfigSnapshotId: "cfg",
    profileSnapshotId: "run",
    inputMode: "document",
    inputInterpretation: "document",
    variables: [],
    inputSlots: [],
    readiness: { deps: [], ready: true },
    stages: [],
    providers: ["codex"],
    usageEstimate: {
      documentTokens: 1000,
      callsLow: 18,
      callsHigh: 30,
      inputTokensLow: 100,
      inputTokensHigh: 200,
      cachedInputTokensLow: 0,
      cachedInputTokensHigh: 0,
      outputTokensLow: 10,
      outputTokensHigh: 20,
      unpricedCalls: 0,
      subscriptionCallsHigh: 30,
      maxCostUsd: 5,
      maxMinutes: 60,
      exceedsCostLimit: false,
      exceedsCallLimit: false,
    },
    modelRoster: [
      {
        stage: "parallel",
        label: "Reviewers",
        step_ids: [],
        step_labels: [],
        provider: "codex",
        transport: "cli",
        model: { mode: "pinned", model: "gpt-5.2" },
        effort: "high",
        source: "review",
        note: null,
      },
    ],
  },
  config: {},
  parallelOverrides: null,
} as unknown as PreparedLaunch;

function summary(
  overrides: Partial<ReviewLaunchSummary> = {},
): ReviewLaunchSummary {
  return {
    prepared: null,
    estimate: null,
    estimateKey: null,
    onEstimate: vi.fn(),
    onShowReadiness: vi.fn(),
    detailsOpen: false,
    confirming: false,
    confirmReasons: [],
    onDetails: vi.fn(),
    onCloseDetails: vi.fn(),
    onStartPrepared: vi.fn(),
    onEditAuthorNote: vi.fn(),
    ...overrides,
  };
}

const selection: PrimaryInputSelection = {
  paths: ["/papers/draft.pdf"],
  interpretation: "document",
  selectionKind: "file",
};

function panel(props: Partial<Parameters<typeof RunSetupPanel>[0]> = {}) {
  localStorage.setItem("pipeline.privacyNoticeAcknowledged.v1", "true");
  return (
    <RunSetupPanel
      authorNote=""
      onAuthorNoteChange={vi.fn()}
      configVersion={0}
      configError={null}
      configLoading={false}
      dependenciesError={null}
      inputMode="document"
      inputSelection={selection}
      listenersReady
      localLlmActive={false}
      paperPath="/papers/draft.pdf"
      preparingRun={false}
      parallelOverrides={null}
      selectionKey={0}
      onConfigureWorkflow={vi.fn()}
      onStart={vi.fn()}
      onPaperPathChange={vi.fn()}
      onInputSelectionChange={vi.fn()}
      onPrivacyDetails={vi.fn()}
      onParallelOverridesChange={vi.fn()}
      onProfileChange={vi.fn()}
      onRetryConfig={vi.fn()}
      onRetryDependencies={vi.fn()}
      {...props}
    />
  );
}

function renderPanel(props: Partial<Parameters<typeof RunSetupPanel>[0]> = {}) {
  return render(panel(props));
}

describe("RunSetupPanel", () => {
  it("puts the workflow before the document, then the model", () => {
    renderPanel();
    const input = screen.getByRole("region", { name: "Review document" });
    expect(
      screen.getByText("Workflow selector").compareDocumentPosition(input) &
        Node.DOCUMENT_POSITION_FOLLOWING,
    ).toBeTruthy();
    expect(
      input.compareDocumentPosition(screen.getByText("Model choices")) &
        Node.DOCUMENT_POSITION_FOLLOWING,
    ).toBeTruthy();
  });

  it("explains workflows with no document instead of asking for a file", () => {
    renderPanel({ inputMode: "none", paperPath: null, inputSelection: null });
    expect(
      screen.getByText("This workflow runs without a source document."),
    ).toBeVisible();
    expect(screen.queryByText(/Shown input:/)).not.toBeInTheDocument();
  });

  it("offers optional documents only to workflows with a reader", async () => {
    const withStep = (step: object) => {
      const config = {
        steps: [{ enabled: true, ...step }],
      } as unknown as PipelineConfig;
      const reads = {
        config: () => Promise.resolve(config),
        workflow: () =>
          Promise.resolve([config, [], "review"] as [
            PipelineConfig,
            ProfileSummary[],
            string,
          ]),
      };
      return (
        <ReviewSetupReads.Provider value={reads}>
          {panel({ onAttachmentsChange: vi.fn() })}
        </ReviewSetupReads.Provider>
      );
    };
    const { rerender } = render(
      withStep({
        context: { include: [{ kind: "primary", parts: ["text"] }] },
      }),
    );
    expect(
      await screen.findByRole("button", { name: "Add files…" }),
    ).toBeVisible();
    rerender(withStep({ context: { include: [], attachments: false } }));
    expect(
      await screen.findByText(/To share optional documents/),
    ).toBeVisible();
    expect(screen.queryByRole("button", { name: "Add files…" })).toBeNull();
    rerender(withStep({ kind: "analyzer", context: { include: [] } }));
    await waitFor(() =>
      expect(screen.queryByText(/To share optional documents/)).toBeNull(),
    );
    expect(screen.queryByRole("button", { name: "Add files…" })).toBeNull();
  });

  it("hides the instructions when no model reads them, but never text already typed", async () => {
    const step = {
      id: "package",
      label: "Package",
      kind: "analyzer",
      enabled: true,
      phase: "sequential",
      context: { include: [] },
    };
    const config = { steps: [step] } as unknown as PipelineConfig;
    const reads = {
      config: () => Promise.resolve(config),
      workflow: () =>
        Promise.resolve([config, [], "checks"] as [
          PipelineConfig,
          ProfileSummary[],
          string,
        ]),
    };
    const shown = (authorNote: string) => (
      <ReviewSetupReads.Provider value={reads}>
        {panel({ authorNote })}
      </ReviewSetupReads.Provider>
    );
    const { rerender } = render(shown(""));
    await waitFor(() =>
      expect(
        screen.queryByRole("textbox", { name: /Additional instructions/ }),
      ).toBeNull(),
    );
    rerender(shown("Focus on the README."));
    expect(
      screen.getByRole("textbox", { name: /Additional instructions/ }),
    ).toHaveValue("Focus on the README.");
  });

  it("points at the first missing required file and keeps optional files out of the way", () => {
    const inputs = {
      inputSlots: [
        { key: "rubric", label: "Rubric", mode: "document", required: true },
        { key: "context", label: "Background", mode: "folder" },
      ],
      onExtraInput: vi.fn(),
    };
    const { rerender } = renderPanel(inputs);
    expect(screen.getByRole("button", { name: "Start review" })).toBeDisabled();
    screen.getByRole("button", { name: "Choose Rubric to continue." }).click();
    expect(screen.getByRole("textbox", { name: /Rubric/ })).toHaveFocus();
    expect(
      screen.getByText(/Optional files and folders/).closest("details"),
    ).not.toHaveAttribute("open");
    rerender(
      panel({
        ...inputs,
        extraInputs: { rubric: "guide.pdf", context: "examples" },
      }),
    );
    expect(screen.getByRole("button", { name: "Start review" })).toBeEnabled();
    expect(screen.getByRole("textbox", { name: /Background/ })).toHaveValue(
      "examples",
    );
  });
  it("replaces the previous input picker when starting a new review", () => {
    const { rerender } = renderPanel();
    rerender(panel({ selectionKey: 1, inputSelection: null, paperPath: null }));

    expect(screen.queryByText("Shown input: /papers/draft.pdf")).toBeNull();
    expect(screen.getByText("Shown input: none")).toBeVisible();
  });

  it("shows the input the app holds, so a remount does not hide it", () => {
    renderPanel();
    expect(
      screen.getByText("Shown input: /papers/draft.pdf"),
    ).toBeInTheDocument();
  });

  it("reports a refused launch without blocking another attempt", () => {
    renderPanel({
      launchError: "Couldn’t prepare the review. code is invalid",
    });
    const alert = screen.getByRole("alert");
    expect(alert).toHaveTextContent("Couldn’t prepare the review.");
    expect(alert).toHaveTextContent("code is invalid");
    expect(alert).not.toHaveTextContent("could not be loaded");
    expect(
      screen.queryByRole("button", { name: "Retry workflow" }),
    ).not.toBeInTheDocument();
    expect(screen.getByRole("button", { name: /Start review/ })).toBeEnabled();
  });

  it("offers Match my writing only when it applies", async () => {
    const { rerender } = renderPanel();
    expect(
      screen.queryByRole("checkbox", { name: /Match my writing/ }),
    ).toBeNull();
    const onMatchWritingChange = vi.fn();
    rerender(
      panel({
        matchWritingAvailable: true,
        matchWriting: true,
        onMatchWritingChange,
      }),
    );
    const box = screen.getByRole("checkbox", { name: /Match my writing/ });
    expect(box).toBeChecked();
    expect(box).toHaveAccessibleDescription(/writing samples from About you/);
    box.click();
    expect(onMatchWritingChange).toHaveBeenCalledWith(false);
    rerender(
      panel({
        matchWritingAvailable: true,
        matchWriting: true,
        onMatchWritingChange,
        preparingRun: true,
      }),
    );
    expect(
      screen.getByRole("checkbox", { name: /Match my writing/ }),
    ).toBeDisabled();
  });

  it("offers the LaTeX beside a PDF to a workflow that edits prose", async () => {
    const inputFiles = vi.fn(async () => [
      "/papers/draft.pdf",
      "/papers/Draft.tex",
      "/papers/notes.tex",
    ]);
    const onPaperPathChange = vi.fn();
    const onInputSelectionChange = vi.fn();
    const inEnvironment = (
      props: Partial<Parameters<typeof RunSetupPanel>[0]>,
    ) => (
      <ReviewSetupEnvironment.Provider
        value={{ inputFiles } as unknown as ReviewSetupEnvironmentValue}
      >
        {panel({
          inputSelection: {
            paths: ["/papers/draft.pdf"],
            interpretation: "document",
            selectionKind: "file",
          },
          onPaperPathChange,
          onInputSelectionChange,
          ...props,
        })}
      </ReviewSetupEnvironment.Provider>
    );
    const { rerender } = render(inEnvironment({}));
    expect(inputFiles).not.toHaveBeenCalled();

    rerender(inEnvironment({ prefersLatex: true }));
    const use = await screen.findByRole("button", {
      name: "Use Draft.tex instead",
    });
    expect(inputFiles).toHaveBeenCalledWith("/papers/");
    use.click();
    expect(onPaperPathChange).toHaveBeenCalledWith("/papers/Draft.tex");
    expect(onInputSelectionChange).toHaveBeenCalledWith({
      paths: ["/papers/Draft.tex"],
      interpretation: "document",
      selectionKind: "file",
    });
  });

  it("still blocks Start review when the workflow setup failed to load", () => {
    renderPanel({ configError: "profile unreadable" });
    expect(screen.getByText(/Couldn.t load the workflow/)).toBeInTheDocument();
    expect(screen.getByRole("button", { name: /Start review/ })).toBeDisabled();
  });
});

it("prevents launching an over-limit author note without discarding it", () => {
  renderPanel({ authorNote: "x".repeat(4001) });
  expect(screen.getByRole("button", { name: /Start review/ })).toBeDisabled();
  expect(screen.getByRole("textbox")).toHaveValue("x".repeat(4001));
  expect(screen.getByRole("alert")).toHaveTextContent("4,000");
});

it("keeps review updates errors separate from workflow errors and retains diagnostics", () => {
  renderPanel({
    listenersReady: false,
    configError: {
      message:
        "Couldn’t receive review updates. Reload the window to reconnect.",
      details: "event permission denied",
    },
  });
  expect(screen.getByRole("alert")).toHaveTextContent(
    "Couldn’t receive review updates",
  );
  expect(screen.getByRole("button", { name: /Start review/ })).toBeDisabled();
  expect(screen.queryByRole("button", { name: "Retry workflow" })).toBeNull();
  expect(
    screen.getByText("event permission denied").closest("details"),
  ).not.toHaveAttribute("open");
  expect(screen.getByText("Error details")).toBeVisible();
});

describe("summary bar", () => {
  it("flags files left out of the estimate before a one-click start", () => {
    const snapshot = {
      ...prepared.snapshot,
      attachments: ["/code", "/guide.pdf"],
    };
    renderPanel({ summary: summary({ prepared: { ...prepared, snapshot } }) });
    expect(
      screen.getByRole("region", { name: "This review" }),
    ).toHaveTextContent("Estimate excludes 2 optional documents");
  });

  it("states the estimate and any limits, and starts from the bar", () => {
    const onStart = vi.fn();
    renderPanel({ summary: summary({ prepared }), onStart });
    const bar = screen.getByRole("region", { name: "This review" });
    expect(bar).toHaveTextContent(
      "About 18–30 model calls · counts toward your ChatGPT plan",
    );
    expect(bar).toHaveTextContent("Limits: $5.00 · 60 minutes");
    expect(bar).toHaveTextContent("Nothing is sent until you start");
    within(bar)
      .getByRole("button", { name: /Start review/ })
      .click();
    expect(onStart).toHaveBeenCalled();
  });

  it("estimates the draft once it settles, and opens Details on request", () => {
    vi.useFakeTimers();
    try {
      const onEstimate = vi.fn();
      const onDetails = vi.fn();
      renderPanel({
        summary: summary({ estimateKey: "draft", onEstimate, onDetails }),
      });
      expect(
        screen.getByRole("region", { name: "This review" }),
      ).toHaveTextContent("Estimating use…");
      expect(onEstimate).not.toHaveBeenCalled();
      act(() => vi.advanceTimersByTime(700));
      expect(onEstimate).toHaveBeenCalledTimes(1);
      screen.getByRole("button", { name: "Details" }).click();
      expect(onDetails).toHaveBeenCalled();
    } finally {
      vi.useRealTimers();
    }
  });

  it("names a batch and adds it to the queue instead of starting one review", () => {
    renderPanel({
      summary: summary(),
      inputSelection: {
        paths: ["/papers/a.pdf", "/papers/b.pdf"],
        interpretation: "batch",
        selectionKind: "file",
      },
    });
    expect(
      screen.getByRole("button", { name: /Add 2 reviews to queue/ }),
    ).toBeEnabled();
    expect(
      screen.getByRole("region", { name: "This review" }),
    ).toHaveTextContent("2 documents, each reviewed separately");
  });

  it("shows Review details with the prepared start in a side sheet", () => {
    const onStartPrepared = vi.fn();
    renderPanel({
      summary: summary({ prepared, detailsOpen: true, onStartPrepared }),
    });
    const sheet = screen.getByRole("dialog", { name: "Review details" });
    within(sheet).getByRole("button", { name: "Start from details" }).click();
    expect(onStartPrepared).toHaveBeenCalled();
  });

  it("shows the workflow’s steps in Details before a plan is ready", () => {
    renderPanel({
      inputSelection: null,
      paperPath: null,
      summary: summary({ detailsOpen: true }),
    });
    const sheet = screen.getByRole("dialog", { name: "Review details" });
    expect(sheet).toHaveTextContent("Choose a document to start.");
    expect(sheet).toHaveTextContent("Workflow steps");
  });

  it("says when a connection stops the estimate", () => {
    const onShowReadiness = vi.fn();
    renderPanel({
      summary: summary({
        estimateKey: "draft",
        estimate: {
          status: "blocked",
          key: "draft",
          readiness: { deps: [], ready: false },
        },
        onShowReadiness,
      }),
    });
    expect(
      screen.getByRole("region", { name: "This review" }),
    ).toHaveTextContent("A connection needs attention.");
    screen.getByRole("button", { name: "Check connections" }).click();
    expect(onShowReadiness).toHaveBeenCalled();
  });
});
