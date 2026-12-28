import { describe, it, expect, vi } from "vitest";
import { act, render, screen } from "@testing-library/react";
import StepList from "./PipelineProgress";
import { buildProgressStages, type ProgressInput } from "../lib/progressStages";
import type { PassTiming, RuntimeStage } from "../lib/reviewRuntimeTypes";
import {
  applyPass,
  applyStage,
  completeRun,
  emptyRunView,
} from "../lib/runViews";
import type {
  PipelineReport,
  PipelineResult,
  ExecutionPlanStage,
} from "../lib/reviewTypes";

// Exercise the step list with the same projection as the live review page.
function PipelineProgress({
  passTimes,
  ...input
}: ProgressInput & { passTimes?: Record<string, PassTiming> }) {
  return (
    <StepList
      progress={buildProgressStages(input)}
      passTimes={passTimes}
      active={input.state.kind !== "error" && input.state.kind !== "done"}
    />
  );
}

const autoReviewPlan: ExecutionPlanStage[] = [
  {
    id: "extract",
    kind: "extracting",
    label: "Creating document bundle",
    stepIds: [],
  },
  {
    id: "orient",
    kind: "orienting",
    label: "Choosing reviewers",
    stepIds: [],
  },
  {
    id: "reviews",
    kind: "dispatching",
    label: "Parallel agent wave",
    stepIds: ["contribution", "claims", "exposition"],
    stepLabels: [
      "Contribution & Literature",
      "Claims & Consistency",
      "Exposition & Argument",
    ],
  },
  {
    id: "review-merges",
    kind: "merging",
    label: "Merge parallel wave 1",
    stepIds: ["contribution", "claims", "exposition"],
    stepLabels: [
      "Contribution & Literature",
      "Claims & Consistency",
      "Exposition & Argument",
    ],
  },
  {
    id: "synthesis",
    kind: "synthesizing",
    label: "Sequential agent wave",
    stepIds: ["auto_synthesis"],
    stepLabels: ["Auto Review Synthesis"],
  },
  { id: "done", kind: "done", label: "Complete", stepIds: [] },
];

const autoReviewRouting = {
  primaryDomain: "Mathematics",
  subject: "Algebraic geometry",
  subjectIds: ["subject_mathematics_algebraic_geometry"],
  subjectLabels: ["Mathematics — Algebraic Geometry"],
  methodIds: ["formal_proofs"],
  methodLabels: ["Method — Formal Proofs"],
  specialistIds: ["subject_mathematics_algebraic_geometry", "formal_proofs"],
  specialistLabels: [
    "Mathematics — Algebraic Geometry",
    "Method — Formal Proofs",
  ],
};

describe("PipelineProgress", () => {
  it("renders the base stages without the merge stage by default", () => {
    render(<PipelineProgress state={{ kind: "extracting" }} />);
    // Each preparation stage has a row of its own, so neither name repeats.
    expect(screen.getAllByText("Reading the document")).toHaveLength(1);
    expect(screen.getByText("Planning the review")).toBeInTheDocument();
    expect(screen.getByText("Independent reviewers")).toBeInTheDocument();
    expect(
      screen.getByText("Checking and ranking findings"),
    ).toBeInTheDocument();
    // The report opens by itself, so its arrival is not a step.
    expect(screen.queryByText("Report ready")).not.toBeInTheDocument();
    expect(
      screen.queryByText("Combining reviewers’ comments"),
    ).not.toBeInTheDocument();
  });

  it("supports legacy plans captured before orientation became required", () => {
    render(
      <PipelineProgress
        state={{ kind: "extracting" }}
        plan={[
          {
            id: "extracting",
            kind: "extracting",
            label: "Creating source-tree inventory",
            stepIds: [],
          },
          { id: "done", kind: "done", label: "Complete", stepIds: [] },
        ]}
      />,
    );
    expect(screen.getByText("Reading the source files")).toBeInTheDocument();
    expect(
      screen.queryByText("Creating source-tree inventory"),
    ).not.toBeInTheDocument();
    expect(screen.queryByText("Planning the review")).not.toBeInTheDocument();
  });

  it("names orientation the same way for every workflow", () => {
    render(
      <PipelineProgress
        state={{ kind: "orienting" }}
        plan={[
          {
            id: "extracting",
            kind: "extracting",
            label: "Creating document bundle",
            stepIds: [],
          },
          {
            id: "orienting",
            kind: "orienting",
            label: "Choosing reviewers",
            stepIds: [],
          },
          { id: "done", kind: "done", label: "Complete", stepIds: [] },
        ]}
      />,
    );
    expect(screen.getAllByText("Planning the review")).toHaveLength(1);
    expect(screen.queryByText("Choosing reviewers")).not.toBeInTheDocument();
  });

  it("keeps the reviewer list hidden through extraction and reviewer selection", () => {
    const { rerender } = render(
      <PipelineProgress state={{ kind: "extracting" }} plan={autoReviewPlan} />,
    );

    const expectHidden = () => {
      expect(
        screen
          .getByText("Independent reviewers")
          .closest("li")
          ?.querySelector("ul"),
      ).toBeNull();
      expect(
        screen.queryByText(/Contribution & Literature/),
      ).not.toBeInTheDocument();
      expect(screen.queryByText(/Adaptive agents/)).not.toBeInTheDocument();
      expect(screen.queryByText(/Formal Proofs/)).not.toBeInTheDocument();
    };
    expectHidden();

    rerender(
      <PipelineProgress
        state={{ kind: "orienting" }}
        plan={autoReviewPlan}
        reviewRouting={autoReviewRouting}
      />,
    );
    expectHidden();

    rerender(
      <PipelineProgress
        state={{
          kind: "error",
          failedAt: "orienting",
          message: "Could not read document",
        }}
        plan={autoReviewPlan}
        reviewRouting={autoReviewRouting}
      />,
    );
    expectHidden();
  });

  it("shows routed reviewers after preparation and replaces them with provider passes", () => {
    const { rerender } = render(
      <PipelineProgress
        state={{ kind: "dispatching", passes: {} }}
        plan={autoReviewPlan}
        reviewRouting={autoReviewRouting}
      />,
    );
    let parallelWave = screen
      .getByText("Independent reviewers")
      .closest("[data-status]");
    expect(parallelWave).not.toHaveTextContent("Adaptive agents");
    expect(parallelWave).toHaveTextContent("Contribution & Literature");
    expect(parallelWave).toHaveTextContent("Mathematics — Algebraic Geometry");
    expect(parallelWave).toHaveTextContent("Method — Formal Proofs");

    const stageHistory: RuntimeStage[] = [
      {
        id: "reviews",
        kind: "dispatching",
        label: "Parallel agent wave",
        stepIds: [
          "contribution",
          "claims",
          "exposition",
          "subject_mathematics_algebraic_geometry",
          "formal_proofs",
        ],
        stepLabels: [
          "Contribution & Literature",
          "Claims & Consistency",
          "Exposition & Argument",
          "Mathematics — Algebraic Geometry",
          "Method — Formal Proofs",
        ],
        mergeStepIds: [
          "contribution",
          "claims",
          "exposition",
          "subject_mathematics_algebraic_geometry",
          "formal_proofs",
        ],
        mergeStepLabels: [
          "Contribution & Literature",
          "Claims & Consistency",
          "Exposition & Argument",
          "Mathematics — Algebraic Geometry",
          "Method — Formal Proofs",
        ],
        status: "active",
        passes: {
          "subject_mathematics_algebraic_geometry/claude": "pending",
          "subject_mathematics_algebraic_geometry/codex": "pending",
          "formal_proofs/claude": "pending",
          "formal_proofs/codex": "pending",
        },
      },
    ];
    rerender(
      <PipelineProgress
        state={{ kind: "dispatching", passes: {} }}
        plan={autoReviewPlan}
        stageHistory={stageHistory}
        reviewRouting={autoReviewRouting}
      />,
    );
    parallelWave = screen
      .getByText("Independent reviewers")
      .closest("[data-status]");
    expect(parallelWave).toHaveTextContent(
      "Mathematics — Algebraic Geometry (Claude)",
    );
    expect(parallelWave).toHaveTextContent(
      "Mathematics — Algebraic Geometry (Codex)",
    );
    expect(parallelWave).toHaveTextContent("Method — Formal Proofs (Claude)");
    expect(parallelWave).toHaveTextContent("Method — Formal Proofs (Codex)");

    expect(screen.queryByText("Merge parallel wave 1")).not.toBeInTheDocument();
    const mergeWave = screen
      .getByText("Combining reviewers’ comments")
      .closest("[data-status]");
    expect(mergeWave).toHaveTextContent(
      "Combined comments: Mathematics — Algebraic Geometry",
    );
    expect(mergeWave).toHaveTextContent(
      "Combined comments: Method — Formal Proofs",
    );
  });

  it("shows the merge stage while merging", () => {
    render(<PipelineProgress state={{ kind: "merging", passes: {} }} />);
    expect(
      screen.getByText("Combining reviewers’ comments"),
    ).toBeInTheDocument();
  });

  it("announces stage changes without reading the ticking clocks aloud", () => {
    vi.useFakeTimers();
    try {
      const view = render(
        <PipelineProgress
          state={{ kind: "dispatching", passes: { technical: "running" } }}
          passTimes={{ technical: { start: Date.now() } }}
        />,
      );
      const status = screen.getByRole("status");
      expect(status).toHaveTextContent("Independent reviewers in progress.");
      expect(document.querySelector("[aria-live]")).toBeNull();
      expect(status).not.toContainElement(screen.getByText("0s"));

      act(() => {
        vi.advanceTimersByTime(3_000);
      });
      expect(screen.getByText("3s")).toBeInTheDocument();
      expect(screen.getByRole("status")).toHaveTextContent(
        "Independent reviewers in progress.",
      );

      view.rerender(
        <PipelineProgress
          state={{ kind: "error", message: "boom", failedAt: "extracting" }}
        />,
      );
      expect(screen.getByRole("status")).toHaveTextContent(
        "Reading the document failed.",
      );
    } finally {
      vi.useRealTimers();
    }
  });

  it("formats pass keys into readable labels during dispatch", () => {
    render(
      <PipelineProgress
        state={{
          kind: "dispatching",
          passes: {
            "technical/claude": "running",
            empirical: "done",
          },
        }}
      />,
    );
    const pass = (label: string) => screen.getByText(label).closest("li");
    expect(screen.getByText("Technical (Claude)")).toBeInTheDocument();
    expect(screen.getByText("Empirical")).toBeInTheDocument();
    expect(pass("Technical (Claude)")).toHaveTextContent("Running");
    expect(pass("Empirical")).toHaveTextContent("Finished");
  });

  it("formats merge pass keys", () => {
    render(
      <PipelineProgress
        state={{
          kind: "merging",
          passes: {
            "merge/technical": "running",
            "merge/empirical": "pending",
          },
        }}
      />,
    );
    expect(
      screen.getByText("Combined comments: Technical"),
    ).toBeInTheDocument();
  });

  it("marks the failed stage on error", () => {
    render(
      <PipelineProgress
        state={{ kind: "error", message: "boom", failedAt: "extracting" }}
      />,
    );
    expect(
      screen.getByText("Reading the document").closest("li"),
    ).toHaveTextContent("Failed");
  });

  describe("a stage whose reviewer failed", () => {
    const wave = (status: "active" | "done"): RuntimeStage => ({
      id: "wave-1",
      kind: "dispatching",
      label: "Parallel agent wave",
      stepIds: ["technical", "methods"],
      stepLabels: ["Technical", "Methods"],
      status,
      passes: { technical: "error", methods: "done" },
    });
    const next: RuntimeStage = {
      id: "wave-2",
      kind: "synthesizing",
      label: "Sequential agent wave",
      stepIds: ["synthesis"],
      stepLabels: ["Synthesis"],
      status: "active",
      passes: {},
    };
    const row = (label: string) =>
      screen.getByText(label).closest("[data-status]");
    const finished = {
      kind: "done",
      markdown: "",
      report: {} as PipelineReport,
      extractedText: "",
      runId: null,
    } as const;

    it("shows as failed once the run moves on, and says so aloud", () => {
      render(
        <PipelineProgress
          state={{ kind: "synthesizing", passes: {} }}
          stageHistory={[wave("done"), next]}
        />,
      );
      expect(row("Independent reviewers")).toHaveAttribute(
        "data-status",
        "failed",
      );
      expect(screen.getByRole("status")).toHaveTextContent(
        "Independent reviewers failed. Synthesis in progress.",
      );
    });

    it("stays failed when the researcher stops a later stage", () => {
      render(
        <PipelineProgress
          state={{
            kind: "error",
            message: "Pipeline cancelled",
            failedAt: "synthesizing",
          }}
          stageHistory={[wave("done"), { ...next, status: "failed" }]}
        />,
      );
      expect(row("Independent reviewers")).toHaveTextContent("Failed");
      expect(row("Independent reviewers")).not.toHaveTextContent("Stopped");
      expect(row("Synthesis")).toHaveTextContent("Stopped");
      expect(screen.getByRole("status")).toHaveTextContent(
        "Independent reviewers failed. Synthesis stopped.",
      );
    });

    it("keeps a failed step apart from a later stopped step", () => {
      const first: RuntimeStage = {
        ...next,
        id: "wave-3",
        status: "done",
        passes: { synthesis: "error" },
      };
      const second: RuntimeStage = {
        ...next,
        id: "wave-4",
        stepIds: ["memo"],
        stepLabels: ["Memo"],
        status: "failed",
      };
      render(
        <PipelineProgress
          state={{
            kind: "error",
            message: "Pipeline cancelled",
            failedAt: "synthesizing",
          }}
          stageHistory={[first, second]}
        />,
      );
      // Each sequential step has its own numbered row, so the failure and
      // the stop are reported separately.
      expect(row("Synthesis")).toHaveTextContent("Failed");
      expect(row("Synthesis")).not.toHaveTextContent("Stopped");
      expect(row("Memo")).toHaveTextContent("Stopped");
      expect(screen.getByRole("status")).toHaveTextContent(
        "Synthesis failed. Memo stopped.",
      );
    });

    it("stays failed after the run finishes", () => {
      render(
        <PipelineProgress state={finished} stageHistory={[wave("done")]} />,
      );
      expect(row("Independent reviewers")).toHaveAttribute(
        "data-status",
        "failed",
      );
      expect(screen.getByRole("status")).toHaveTextContent(
        "Independent reviewers failed. Review complete.",
      );
    });

    it("does not mark its other reviewers as failed", () => {
      render(
        <PipelineProgress
          state={{ kind: "synthesizing", passes: {} }}
          stageHistory={[
            {
              ...wave("done"),
              stepIds: ["technical", "methods", "planned"],
              stepLabels: ["Technical", "Methods", "Planned"],
            },
            next,
          ]}
        />,
      );
      expect(screen.getByText("Planned").parentElement).not.toHaveTextContent(
        "Failed",
      );
    });

    it("leaves a clean stage done", () => {
      render(
        <PipelineProgress
          state={finished}
          stageHistory={[
            { ...wave("done"), passes: { technical: "done", methods: "done" } },
          ]}
        />,
      );
      expect(row("Independent reviewers")).toHaveAttribute(
        "data-status",
        "done",
      );
    });
  });

  it("labels a cancelled run as stopped rather than failed", () => {
    render(
      <PipelineProgress
        state={{
          kind: "error",
          message: "Pipeline cancelled",
          failedAt: "dispatching",
        }}
      />,
    );
    expect(screen.getByText("Stopped")).toBeInTheDocument();
    expect(screen.queryByText("Failed")).not.toBeInTheDocument();
    // Stopping on purpose is neutral: no red text and no error marker.
    const row = screen
      .getByText("Independent reviewers")
      .closest("[data-status]");
    expect(screen.getByText("Stopped")).not.toHaveClass("text-danger");
    expect(row?.querySelector(".text-danger")).toBeNull();
  });

  it("labels a failure that only mentions cancellation as failed", () => {
    render(
      <PipelineProgress
        state={{
          kind: "error",
          message: "Provider task was cancelled unexpectedly: join error",
          failedAt: "dispatching",
        }}
      />,
    );
    expect(screen.getByText("Failed")).toBeInTheDocument();
    expect(screen.getByText("Failed")).toHaveClass("text-danger");
    expect(screen.queryByText("Stopped")).not.toBeInTheDocument();
  });

  it("labels a stop the queue reported as stopped", () => {
    render(
      <PipelineProgress
        state={{
          kind: "error",
          message: "Review cancelled.",
          failedAt: "dispatching",
          cancelled: true,
        }}
      />,
    );
    expect(screen.getByText("Stopped")).toBeInTheDocument();
  });

  it("shows the reviewers a stop cut off as stopped, and keeps a real failure red", () => {
    render(
      <PipelineProgress
        state={{
          kind: "error",
          message: "Review cancelled.",
          failedAt: "dispatching",
          cancelled: true,
        }}
        stageHistory={[
          {
            id: "wave-1",
            kind: "dispatching",
            label: "Parallel agent wave",
            stepIds: ["technical", "methods", "exposition", "planned"],
            stepLabels: ["Technical", "Methods", "Exposition", "Planned"],
            status: "failed",
            passes: {
              technical: "running",
              methods: "done",
              exposition: "error",
            },
          },
        ]}
      />,
    );
    const pass = (label: string) =>
      screen.getByText(label).closest("button, div") as HTMLElement;
    for (const label of ["Technical", "Planned"]) {
      expect(pass(label)).toHaveTextContent("Stopped");
      expect(pass(label).querySelector(".text-danger")).toBeNull();
      expect(pass(label).querySelector(".animate-pulse")).toBeNull();
    }
    expect(pass("Methods")).not.toHaveTextContent("Stopped");
    expect(pass("Exposition")).toHaveTextContent("Failed");
    expect(pass("Exposition").querySelector(".text-danger")).not.toBeNull();
    // The stage row itself reads Stopped in muted text.
    const stage = screen.getByText("Independent reviewers")
      .parentElement as HTMLElement;
    expect(stage).toHaveTextContent("Stopped");
    expect(stage).not.toHaveClass("text-danger");
    expect(stage.querySelector(".text-danger")).toBeNull();
  });

  it("gives each sequential wave its own row titled by its step", () => {
    const plan: ExecutionPlanStage[] = [
      {
        id: "extract",
        kind: "extracting",
        label: "Creating document bundle",
        stepIds: [],
      },
      {
        id: "consolidate",
        kind: "synthesizing",
        label: "Sequential agent wave",
        stepIds: ["consolidate"],
        stepLabels: ["Consolidate Feedback"],
      },
      {
        id: "validate",
        kind: "synthesizing",
        label: "Sequential agent wave",
        stepIds: ["validate"],
        stepLabels: ["Validate Feedback"],
      },
      { id: "done", kind: "done", label: "Complete", stepIds: [] },
    ];
    render(
      <PipelineProgress
        state={{ kind: "synthesizing", passes: { validate: "running" } }}
        plan={plan}
        stageHistory={[
          {
            id: "extract",
            kind: "extracting",
            label: "Creating document bundle",
            stepIds: [],
            status: "done",
            passes: {},
          },
          {
            id: "consolidate",
            kind: "synthesizing",
            label: "Sequential agent wave",
            stepIds: ["consolidate"],
            stepLabels: ["Consolidate Feedback"],
            status: "done",
            passes: { consolidate: "done" },
          },
          {
            id: "validate",
            kind: "synthesizing",
            label: "Sequential agent wave",
            stepIds: ["validate"],
            stepLabels: ["Validate Feedback"],
            status: "active",
            passes: { validate: "running" },
          },
        ]}
      />,
    );

    expect(
      screen.queryByText("Checking and ranking findings"),
    ).not.toBeInTheDocument();
    expect(screen.queryByText("Sequential agent wave")).not.toBeInTheDocument();
    // A one-pass wave shows its pass inline rather than repeating the name.
    expect(screen.getAllByText("Consolidate Feedback")).toHaveLength(1);
    const consolidate = screen
      .getByText("Consolidate Feedback")
      .closest("[data-status]");
    expect(consolidate).toHaveAttribute("data-status", "done");
    expect(consolidate).toHaveTextContent("Finished");
    const validate = screen
      .getByText("Validate Feedback")
      .closest("[data-status]");
    expect(validate).toHaveAttribute("data-status", "active");
    expect(validate).toHaveTextContent("Running");
  });

  it("shows one quiet row per step for a prose edit with unused optional editors", () => {
    const ids = [
      "declaude_referee_1",
      "declaude_referee_2",
      "declaude_referee_3",
    ];
    const labels = [
      "Edit Document Prose",
      "Edit Second Subject (Optional)",
      "Edit Third Subject (Optional)",
    ];
    const wave = {
      id: "edit",
      kind: "dispatching" as const,
      label: "Parallel agent wave",
      stepIds: ids,
      stepLabels: labels,
    };
    const plan: ExecutionPlanStage[] = [
      ...autoReviewPlan.slice(0, 2),
      wave,
      {
        id: "combine",
        kind: "synthesizing",
        label: "Sequential agent wave",
        stepIds: ["declaude_editor"],
        stepLabels: ["Reconcile Proposed Edits"],
      },
      { id: "done", kind: "done", label: "Complete", stepIds: [] },
    ];
    // Skips are announced before the editor that runs.
    const passes = {
      declaude_referee_2: "skipped",
      declaude_referee_3: "skipped",
      declaude_referee_1: "running",
    } as const;
    render(
      <PipelineProgress
        state={{ kind: "dispatching", passes }}
        plan={plan}
        stageHistory={[
          {
            id: "extract",
            kind: "extracting",
            label: "",
            stepIds: [],
            status: "done",
            passes: {},
            startedAt: 0,
            endedAt: 310_000,
          },
          {
            id: "orient",
            kind: "orienting",
            label: "",
            stepIds: [],
            status: "done",
            passes: {},
          },
          { ...wave, status: "active", passes },
        ]}
      />,
    );
    const rows = screen.getAllByRole("listitem");
    expect(rows.map((row) => row.dataset.status)).toEqual([
      "done",
      "done",
      "active",
      "pending",
    ]);
    expect(rows.map((row) => row.textContent)).toEqual([
      "Reading the document5m 10sFinished",
      "Planning the reviewFinished",
      "Edit the proseRunning",
      "Combine the editsNot started",
    ]);
  });

  it("counts finished reviewers beside a step that has several", () => {
    render(
      <PipelineProgress
        state={{ kind: "dispatching", passes: {} }}
        stageHistory={[
          {
            id: "wave",
            kind: "dispatching",
            label: "Parallel agent wave",
            stepIds: ["a", "b", "c"],
            stepLabels: ["First", "Second", "Third"],
            status: "active",
            passes: { c: "done", a: "running", b: "error" },
          },
        ]}
      />,
    );
    const stage = screen.getByText("Independent reviewers").closest("li")!;
    expect(stage).toHaveTextContent("2 of 3");
    expect(
      [...stage.querySelectorAll("li")].map((row) => row.textContent),
    ).toEqual(["FirstRunning", "SecondFailed", "ThirdFinished"]);
  });

  it("retains completed passes across alternating parallel and sequential waves", () => {
    const plan: ExecutionPlanStage[] = [
      {
        id: "extract",
        kind: "extracting",
        label: "Creating document bundle",
        stepIds: [],
      },
      {
        id: "p1",
        kind: "dispatching",
        label: "Parallel agent wave",
        stepIds: ["first"],
        stepLabels: ["First review"],
      },
      {
        id: "s1",
        kind: "synthesizing",
        label: "Sequential agent wave",
        stepIds: ["middle"],
        stepLabels: ["Editorial synthesis"],
      },
      {
        id: "p2",
        kind: "dispatching",
        label: "Parallel agent wave",
        stepIds: ["last"],
        stepLabels: ["Final check"],
      },
      { id: "done", kind: "done", label: "Complete", stepIds: [] },
    ];
    const stageHistory: RuntimeStage[] = [
      {
        id: "extract",
        kind: "extracting",
        label: "Creating document bundle",
        stepIds: [],
        status: "done",
        passes: {},
      },
      {
        id: "p1",
        kind: "dispatching",
        label: "Parallel agent wave",
        stepIds: ["first"],
        stepLabels: ["First review"],
        status: "done",
        passes: { first: "done" },
      },
      {
        id: "s1",
        kind: "synthesizing",
        label: "Sequential agent wave",
        stepIds: ["middle"],
        stepLabels: ["Editorial synthesis"],
        status: "done",
        passes: { middle: "done" },
      },
      {
        id: "p2",
        kind: "dispatching",
        label: "Parallel agent wave",
        stepIds: ["last"],
        stepLabels: ["Final check"],
        status: "active",
        passes: { last: "running" },
      },
    ];
    render(
      <PipelineProgress
        state={{ kind: "dispatching", passes: { last: "running" } }}
        plan={plan}
        stageHistory={stageHistory}
      />,
    );

    // A wave with one step is that step, not a heading above it.
    expect(screen.queryByText("Independent reviewers")).toBeNull();
    expect(screen.getByText("First review")).toBeInTheDocument();
    expect(screen.getByText("Editorial synthesis")).toBeInTheDocument();
    expect(screen.getByText("Final check")).toBeInTheDocument();
    expect(
      screen.getByText("First review").closest("[data-status]"),
    ).toHaveAttribute("data-status", "done");
    expect(
      screen.getByText("Final check").closest("[data-status]"),
    ).toHaveAttribute("data-status", "active");
  });

  it("uses stable IDs when adjacent planned stages have the same kind", () => {
    const plan: ExecutionPlanStage[] = [
      {
        id: "extract",
        kind: "extracting",
        label: "Extract input",
        stepIds: [],
      },
      {
        id: "guarded",
        kind: "dispatching",
        label: "Conditional wave",
        stepIds: ["guarded"],
      },
      {
        id: "later",
        kind: "dispatching",
        label: "Later wave",
        stepIds: ["later"],
      },
      { id: "done", kind: "done", label: "Complete", stepIds: [] },
    ];
    render(
      <PipelineProgress
        state={{ kind: "dispatching", passes: {} }}
        plan={plan}
        stageHistory={[
          {
            id: "extract",
            kind: "extracting",
            label: "Extract input",
            stepIds: [],
            status: "done",
            passes: {},
          },
          {
            id: "guarded",
            kind: "dispatching",
            label: "Conditional wave",
            stepIds: ["guarded"],
            status: "done",
            passes: {},
          },
          {
            id: "later",
            kind: "dispatching",
            label: "Later wave",
            stepIds: ["later"],
            status: "active",
            passes: {},
          },
        ]}
      />,
    );
    expect(
      screen.getByText("Guarded").closest("[data-status]"),
    ).toHaveAttribute("data-status", "done");
    expect(screen.getByText("Later").closest("[data-status]")).toHaveAttribute(
      "data-status",
      "active",
    );
  });

  it("shows waves stopped by a Review limit as skipped after the run completes", () => {
    const plan: ExecutionPlanStage[] = [
      {
        id: "extracting",
        kind: "extracting",
        label: "Creating document bundle",
        stepIds: [],
      },
      {
        id: "wave-1-parallel",
        kind: "dispatching",
        label: "Parallel agent wave",
        stepIds: ["methods"],
        stepLabels: ["Methods review"],
      },
      {
        id: "wave-2-sequential",
        kind: "synthesizing",
        label: "Sequential agent wave",
        stepIds: ["consolidate"],
        stepLabels: ["Consolidate Feedback"],
      },
      {
        id: "wave-3-sequential",
        kind: "synthesizing",
        label: "Sequential agent wave",
        stepIds: ["validate"],
        stepLabels: ["Validate Feedback"],
      },
      { id: "done", kind: "done", label: "Complete", stepIds: [] },
    ];
    let view = emptyRunView(0);
    view = applyStage(view, {
      stage: "extracting",
      id: "extracting",
      label: "Creating document bundle",
      stepIds: [],
    });
    view = applyStage(view, {
      stage: "dispatching",
      id: "wave-1-parallel",
      label: "Parallel agent wave",
      stepIds: ["methods"],
      stepLabels: ["Methods review"],
    });
    view = applyPass(view, { name: "methods", status: "done" }, 1);
    // The executor's events when the limit stops scheduling: a skipped stage
    // for every unstarted wave, then the not-started errors.
    view = applyStage(view, {
      stage: "synthesizing",
      id: "wave-2-sequential",
      label: "Sequential agent wave",
      stepIds: ["consolidate"],
      stepLabels: ["Consolidate Feedback"],
      skipped: true,
    });
    view = applyStage(view, {
      stage: "synthesizing",
      id: "wave-3-sequential",
      label: "Sequential agent wave",
      stepIds: ["validate"],
      stepLabels: ["Validate Feedback"],
      skipped: true,
    });
    view = applyPass(view, { name: "consolidate", status: "error" }, 2);
    view = applyPass(view, { name: "validate", status: "error" }, 2);
    view = completeRun(view, {
      markdown: "",
      extracted_text: "",
      report: {},
    } as unknown as PipelineResult);

    render(
      <PipelineProgress
        state={view.state}
        plan={plan}
        stageHistory={view.stageHistory}
      />,
    );
    expect(
      screen.getByText("Methods review").closest("[data-status]"),
    ).toHaveAttribute("data-status", "done");
    expect(
      screen.getByText("Consolidate Feedback").closest("[data-status]"),
    ).toHaveAttribute("data-status", "skipped");
    expect(
      screen.getByText("Validate Feedback").closest("[data-status]"),
    ).toHaveAttribute("data-status", "skipped");
    // The errors did not land in the parallel wave that ran before them.
    expect(screen.queryByText("Consolidate")).toBeNull();
    expect(screen.queryByText("Validate")).toBeNull();
  });

  it("shows an explicitly skipped planned stage without shifting a later same-kind stage", () => {
    const plan: ExecutionPlanStage[] = [
      {
        id: "merge-1",
        kind: "merging",
        label: "Merge wave 1",
        stepIds: ["first"],
      },
      {
        id: "merge-2",
        kind: "merging",
        label: "Merge wave 2",
        stepIds: ["second"],
      },
      { id: "done", kind: "done", label: "Complete", stepIds: [] },
    ];
    render(
      <PipelineProgress
        state={{ kind: "merging", passes: {} }}
        plan={plan}
        stageHistory={[
          {
            id: "merge-1",
            kind: "merging",
            label: "Merge wave 1",
            stepIds: ["first"],
            status: "skipped",
            passes: {},
          },
          {
            id: "merge-2",
            kind: "merging",
            label: "Merge wave 2",
            stepIds: ["second"],
            status: "active",
            passes: {},
          },
        ]}
      />,
    );
    // Both rows share the merge stage name; the executor's wave labels stay
    // off the screen.
    expect(screen.queryByText("Merge wave 1")).toBeNull();
    const rows = screen
      .getAllByText("Combining reviewers’ comments")
      .map((label) => label.closest("[data-status]"));
    expect(rows.map((row) => row?.getAttribute("data-status"))).toEqual([
      "skipped",
      "active",
    ]);
    expect(rows[0]).toHaveTextContent("Skipped");
  });
});
