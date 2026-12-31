import { fireEvent, render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import RunPreview from "./RunPreview";
import type { PipelineConfig } from "../lib/workflowTypes";

const config: PipelineConfig = {
  use_orientation: true,
  orientation_prompt: "",
  extraction: { method: "pdftotext", input_mode: "document" },
  parallel_context_template: "{step_prompt}",
  variables: [],
  context_cache: { enabled: false },
  merge: { enabled: false, prompt: "", agents: [] },
  steps: [
    {
      id: "analysis",
      label: "Analysis",
      prompt: "Review",
      enabled: true,
      phase: "parallel",
      tools: ["WebSearch"],
      agents: ["claude", "antigravity"],
      context: {
        include: [
          { kind: "primary", parts: ["text", "visuals"] },
          { kind: "survey" },
        ],
      },
      for_each: { glob: "*.tex", max: 3 },
    },
    {
      id: "synthesis",
      label: "Synthesis",
      prompt: "Combine",
      enabled: true,
      phase: "sequential",
      tools: [],
      agents: ["local"],
      context: {
        include: [{ kind: "step", step: "analysis", parts: ["report"] }],
      },
    },
  ],
};

/** A step of the one list, with its details. */
const steps = () => within(screen.getByRole("list", { name: "Review steps" }));
const step = (label: string) => steps().getByText(label).closest("li")!;
const stepNames = () =>
  steps()
    .getAllByRole("listitem")
    .map((item) => item.querySelector("summary")?.textContent);

describe("RunPreview", () => {
  it("lists optional documents once and identifies the steps that can consult them", () => {
    const [analysis, synthesis] = config.steps;
    render(
      <RunPreview
        config={{
          ...config,
          steps: [
            {
              ...analysis,
              context: { ...analysis.context, attachments: false },
            },
            {
              ...synthesis,
              context: { ...synthesis.context, attachments: true },
            },
          ],
        }}
        inputPath="/papers/draft.pdf"
        attachments={["/private/appendix.pdf", "/replication"]}
        plan={{
          profileId: "review",
          inputMode: "document",
          inputInterpretation: "document",
          stages: [],
        }}
        batchCount={2}
        onCancel={() => {}}
      />,
    );
    expect(screen.getByText("appendix.pdf")).toBeVisible();
    expect(screen.getByText("replication")).toBeVisible();
    expect(screen.getByText(/Every review in the batch/)).toHaveTextContent(
      /estimate excludes/,
    );
    expect(step("Synthesis")).toHaveTextContent(
      "ReadsAnalysis results · Optional documents",
    );
    expect(step("Analysis")).toHaveTextContent(
      "ReadsDocument text, visuals · Document overviewTools",
    );
  });
  it("summarizes the run and keeps what each step reads inside it", async () => {
    const user = userEvent.setup();
    render(
      <RunPreview
        config={config}
        inputPath="/papers/draft.pdf"
        plan={{
          profileId: "review",
          inputMode: "document",
          inputInterpretation: "document",
          providers: ["claude", "antigravity", "local"],
          orientationAgent: "claude",
          stages: [
            {
              id: "extract",
              kind: "extracting",
              label: "Create bundle",
              stepIds: [],
            },
            {
              id: "wave",
              kind: "dispatching",
              label: "Parallel wave",
              stepIds: ["analysis"],
              stepLabels: ["Analysis"],
            },
            { id: "done", kind: "done", label: "Complete", stepIds: [] },
          ],
        }}
        batchCount={2}
        onCancel={() => {}}
        onRun={() => {}}
      />,
    );

    expect(screen.getByText("2 documents").parentElement).toHaveTextContent(
      "2 documents · Document",
    );
    expect(screen.getByText("About 4–16 model calls")).toBeVisible();
    expect(screen.getByText(/^Claude, Gemini, Local/)).toBeVisible();
    expect(screen.queryByText(/default provider/i)).not.toBeInTheDocument();

    const details = screen.getByText(
      "Document text, visuals · Document overview",
    );
    expect(details).not.toBeVisible();
    await user.click(screen.getByText("Analysis"));
    expect(details).toBeVisible();
    expect(step("Analysis")).toHaveTextContent("CallsUp to 6");
    expect(step("Analysis")).toHaveTextContent("ToolsWeb search");
    expect(screen.getByText("Planning the review")).toBeVisible();
  });

  it("names the providers that handle orientation and specialists", () => {
    render(
      <RunPreview
        config={{
          ...config,
          orientation_schema: { "x-pipeline-contract": "auto-review-v2" },
        }}
        inputPath="/papers/draft.pdf"
        plan={{
          profileId: "review",
          inputMode: "document",
          inputInterpretation: "document",
          providers: ["codex"],
          orientationAgent: "codex",
          stages: [],
        }}
        onCancel={() => {}}
        onRun={() => {}}
      />,
    );

    expect(step("Planning the review")).toHaveTextContent(
      "ModelChatGPTCalls1–3",
    );
    expect(step("Subject and method specialists")).toHaveTextContent(
      "ModelClaude, GeminiCalls4–12",
    );
    expect(screen.queryByText(/default provider/i)).not.toBeInTheDocument();
  });

  it("uses the specialists’ assigned model while keeping the first reviewer’s file access", () => {
    render(
      <RunPreview
        config={{
          ...config,
          orientation_schema: { "x-pipeline-contract": "auto-review-v2" },
        }}
        inputPath="/draft.pdf"
        attachments={["/code"]}
        plan={{
          profileId: "review",
          inputMode: "document",
          inputInterpretation: "document",
          stages: [],
          modelRoster: [
            {
              stage: "adaptive",
              label: "Subject and method specialists",
              step_ids: [],
              step_labels: [],
              provider: "codex",
              transport: "cli",
              model: { mode: "automatic" },
              effort: "high",
              source: "review",
              note: null,
            },
          ],
        }}
        onCancel={() => {}}
      />,
    );
    const row = step("Subject and method specialists");
    expect(row).toHaveTextContent("ModelChatGPT · AutomaticCalls2–6");
    expect(row).toHaveTextContent(
      "Document text, visuals · Document overview · Optional documents",
    );
    expect(screen.getByText("About 4–16 model calls")).toBeVisible();
  });

  it("warns when the usage-limit backup couldn’t run", () => {
    const plan = {
      profileId: "review",
      inputMode: "document",
      inputInterpretation: "document",
      providers: ["claude", "codex"],
      orientationAgent: "claude",
      stages: [],
    };
    const props = {
      config,
      inputPath: "/papers/draft.pdf",
      onCancel: () => {},
      onRun: () => {},
    };
    const { rerender } = render(<RunPreview {...props} plan={plan} />);
    expect(screen.queryByText(/isn’t connected/)).not.toBeInTheDocument();

    rerender(
      <RunPreview {...props} plan={{ ...plan, backupUnavailable: "codex" }} />,
    );
    expect(
      screen.getByText(
        "Your backup, ChatGPT, isn’t connected. If you reach a usage limit, this review stops.",
      ),
    ).toBeVisible();
    expect(screen.getByRole("button", { name: "Start review" })).toBeEnabled();
  });

  it("says when the editors will match the author’s writing", () => {
    const plan = {
      profileId: "declaude",
      inputMode: "document",
      inputInterpretation: "document",
      providers: ["claude"],
      orientationAgent: "claude",
      stages: [],
    };
    const props = {
      config,
      inputPath: "/papers/draft.pdf",
      onCancel: () => {},
      onRun: () => {},
    };
    const { rerender } = render(<RunPreview {...props} plan={plan} />);
    expect(screen.queryByText("Your writing")).not.toBeInTheDocument();
    rerender(<RunPreview {...props} plan={plan} matchWriting />);
    const row = screen.getByText("Your writing").parentElement as HTMLElement;
    expect(row).toHaveTextContent("Editors match your writing");
    expect(row).toHaveTextContent("not your background");
  });

  it("says what a selected folder will leave out", () => {
    const notice =
      "package holds 3.6 GB in 23 files. 13 files (3.4 GB) will be left out.";
    render(
      <RunPreview
        plan={{
          profileId: "review",
          inputMode: "folder",
          inputInterpretation: "source_tree",
          providers: ["claude"],
          orientationAgent: "claude",
          stages: [],
          inputNotices: [notice],
        }}
        config={config}
        inputPath="/work/package"
        onCancel={() => {}}
        onRun={() => {}}
      />,
    );
    expect(screen.getByText(notice)).toBeVisible();
  });

  it("gives each warning once: in the list to check, or beside the estimate", () => {
    const notice = "13 files (3.4 GB) will be left out.";
    const reason =
      "This estimate may exceed your limit. At the limit, Pipeline skips steps that have not started and saves completed results as a partial report.";
    const details = (confirmReasons: string[]) => (
      <RunPreview
        plan={{
          profileId: "review",
          inputMode: "folder",
          inputInterpretation: "source_tree",
          stages: [],
          inputNotices: [notice],
          usageEstimate: {
            documentTokens: 1000,
            callsLow: 8,
            callsHigh: 12,
            inputTokensLow: 1,
            inputTokensHigh: 2,
            cachedInputTokensLow: 0,
            cachedInputTokensHigh: 0,
            outputTokensLow: 1,
            outputTokensHigh: 2,
            unpricedCalls: 0,
            subscriptionCallsHigh: 12,
            maxCalls: 10,
            exceedsCostLimit: false,
            exceedsCallLimit: true,
          },
        }}
        config={config}
        inputPath="/work/package"
        confirmReasons={confirmReasons}
        onCancel={() => {}}
        onRun={() => {}}
      />
    );
    const { rerender } = render(details([]));
    expect(screen.queryByText("Check before starting.")).toBeNull();
    expect(screen.getAllByText(reason)).toHaveLength(1);
    expect(screen.getAllByText(notice)).toHaveLength(1);
    rerender(details([reason, notice]));
    const check = screen
      .getByText("Check before starting.")
      .closest<HTMLElement>('[role="status"]')!;
    expect(within(check).getByText(reason)).toBeVisible();
    expect(within(check).getByText(notice)).toBeVisible();
    expect(screen.getAllByText(reason)).toHaveLength(1);
    expect(screen.getAllByText(notice)).toHaveLength(1);
  });

  it("opens the diagram and the designer from the prepared review", async () => {
    const user = userEvent.setup();
    const onConfigure = vi.fn();
    render(
      <RunPreview
        config={config}
        inputPath="/papers/draft.pdf"
        plan={{
          profileId: "review",
          inputMode: "document",
          inputInterpretation: "document",
          stages: [],
        }}
        onConfigure={onConfigure}
        onCancel={() => {}}
        onRun={() => {}}
      />,
    );
    await user.click(screen.getByRole("button", { name: "View diagram" }));
    const dialog = screen.getByRole("dialog", { name: "Review steps" });
    await user.keyboard("{Escape}");
    expect(dialog).not.toBeInTheDocument();
    await user.click(screen.getByText("Analysis"));
    await user.click(
      within(step("Analysis")).getByRole("button", {
        name: "Edit in designer",
      }),
    );
    expect(onConfigure).toHaveBeenCalledWith("analysis");
  });

  it("requires an explicit confirmation", async () => {
    const onRun = vi.fn();
    const onCancel = vi.fn();
    const user = userEvent.setup();
    render(
      <RunPreview
        config={{ ...config, steps: [] }}
        inputPath="/papers/draft.pdf"
        plan={{
          profileId: "review",
          inputMode: "document",
          inputInterpretation: "document",
          stages: [],
        }}
        onCancel={onCancel}
        onRun={onRun}
      />,
    );
    expect(
      screen.queryByRole("button", { name: "Close" }),
    ).not.toBeInTheDocument();
    expect(
      fireEvent.keyDown(screen.getByRole("button", { name: "Start review" }), {
        key: "Enter",
        keyCode: 229,
      }),
    ).toBe(false);
    expect(onRun).not.toHaveBeenCalled();
    await user.click(screen.getByRole("button", { name: "Start review" }));
    expect(onRun).toHaveBeenCalledOnce();
    expect(onCancel).not.toHaveBeenCalled();
  });

  it("offers Close in the tutorial’s stand-in for the sheet", async () => {
    const onCancel = vi.fn();
    render(
      <RunPreview
        embedded
        config={{ ...config, steps: [] }}
        inputPath="/papers/draft.pdf"
        plan={{
          profileId: "review",
          inputMode: "document",
          inputInterpretation: "document",
          stages: [],
        }}
        onCancel={onCancel}
        onRun={vi.fn()}
      />,
    );
    expect(
      screen.getByRole("region", { name: "Review details" }),
    ).toBeVisible();
    await userEvent
      .setup()
      .click(screen.getByRole("button", { name: "Close" }));
    expect(onCancel).toHaveBeenCalledOnce();
  });

  it("explains in the details why a start needs confirming", () => {
    render(
      <RunPreview
        config={{ ...config, steps: [] }}
        inputPath="/papers/draft.pdf"
        plan={{
          profileId: "review",
          inputMode: "document",
          inputInterpretation: "document",
          stages: [],
        }}
        confirmReasons={["This estimate may exceed your limit."]}
        queued
        onCancel={() => {}}
        onRun={() => {}}
      />,
    );
    expect(
      screen.getByText("Check before starting.").closest('[role="status"]'),
    ).toHaveTextContent("This estimate may exceed your limit.");
    expect(screen.getByRole("button", { name: "Add to queue" })).toBeEnabled();
  });

  it("lists every step once, in the order it runs", () => {
    render(
      <RunPreview
        config={config}
        inputPath="/papers/draft.pdf"
        plan={{
          profileId: "review",
          inputMode: "document",
          inputInterpretation: "document",
          stages: [],
        }}
        busy
        onCancel={() => {}}
        onRun={() => {}}
      />,
    );
    expect(stepNames()).toEqual([
      "1Planning the review",
      "2Analysis",
      "3Synthesis",
    ]);
    expect(screen.queryByText(/Parallel|Sequential/)).not.toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Starting…" })).toBeDisabled();
  });

  it("counts conditional steps in the maximum but not the minimum work estimate", () => {
    render(
      <RunPreview
        config={{
          ...config,
          use_orientation: true,
          steps: [
            {
              ...config.steps[1],
              id: "conditional",
              label: "Conditional",
              run_if: {
                kind: "survey_path",
                pointer: "/review_plan/specialist_ids",
                contains: "formal_proofs",
              },
            },
          ],
        }}
        inputPath="/papers/draft.pdf"
        plan={{
          profileId: "auto-review",
          inputMode: "document",
          inputInterpretation: "document",
          stages: [],
        }}
        onCancel={() => {}}
        onRun={() => {}}
      />,
    );
    // The required orientation call contributes the fixed unit.
    expect(screen.getByText("About 1–2 model calls")).toBeVisible();
    expect(stepNames()).toEqual([
      "1Planning the review",
      "2ConditionalOnly when needed",
    ]);
  });

  it("shows bounded runtime-assembled specialists for Auto Review", () => {
    const coreContext = {
      include: [
        {
          kind: "primary" as const,
          parts: ["text" as const, "visuals" as const],
        },
        { kind: "survey" as const },
      ],
    };
    const coreStep = (id: string, label: string) => ({
      ...config.steps[0],
      id,
      label,
      agents: [],
      for_each: undefined,
      tools: [],
      context: coreContext,
    });
    const autoConfig: PipelineConfig = {
      ...config,
      orientation_schema: { "x-pipeline-contract": "auto-review-v2" },
      steps: [
        coreStep("auto_contribution", "Contribution & Literature"),
        coreStep("auto_consistency", "Claims & Consistency"),
        coreStep("auto_exposition", "Exposition & Architecture"),
        {
          ...config.steps[1],
          id: "auto_synthesis",
          label: "Consolidate",
          context: {
            include: [
              { kind: "step", step: "auto_contribution", parts: ["report"] },
              { kind: "step", step: "auto_consistency", parts: ["report"] },
              { kind: "step", step: "auto_exposition", parts: ["report"] },
            ],
          },
        },
      ],
    };
    render(
      <RunPreview
        config={autoConfig}
        inputPath="/papers/draft.pdf"
        plan={{
          profileId: "auto-review",
          inputMode: "document",
          inputInterpretation: "document",
          stages: [
            {
              id: "extract",
              kind: "extracting",
              label: "Preparing document bundle",
              stepIds: [],
            },
            {
              id: "orient",
              kind: "orienting",
              label: "Choosing reviewers",
              stepIds: [],
            },
            {
              id: "parallel-1",
              kind: "dispatching",
              label: "Parallel agent wave",
              stepIds: [
                "auto_contribution",
                "auto_consistency",
                "auto_exposition",
              ],
              stepLabels: [
                "Contribution & Literature",
                "Claims & Consistency",
                "Exposition & Architecture",
              ],
            },
            {
              id: "synthesis",
              kind: "synthesizing",
              label: "Sequential agent wave",
              stepIds: ["auto_synthesis"],
              stepLabels: ["Consolidate"],
            },
            { id: "done", kind: "done", label: "Complete", stepIds: [] },
          ],
        }}
        onCancel={() => {}}
        onRun={() => {}}
      />,
    );
    expect(stepNames()).toEqual([
      "1Planning the review",
      "2Contribution & Literature",
      "3Claims & Consistency",
      "4Exposition & Architecture",
      "5Subject and method specialists2–6 for each document",
      "6Consolidate",
    ]);
    expect(screen.getByText("About 7–13 model calls")).toBeVisible();
    expect(screen.getByText(/Specialist results \(2–6\)/)).toBeInTheDocument();
    expect(
      screen.getByText(/Exposition & Architecture results/),
    ).toBeInTheDocument();
  });

  it("uses the Quick schema range in work estimates and routing details", () => {
    const parallel = {
      ...config.steps[0],
      agents: [],
      for_each: undefined,
      tools: [],
    };
    const quickConfig: PipelineConfig = {
      ...config,
      orientation_schema: {
        "x-pipeline-contract": "auto-review-v2",
        properties: {
          review_plan: {
            properties: {
              subject_specialist_ids: { minItems: 1, maxItems: 2 },
              method_specialist_ids: { minItems: 1, maxItems: 2 },
            },
          },
        },
      },
      steps: [
        { ...parallel, id: "auto_consistency", label: "Claims & Consistency" },
        {
          ...parallel,
          id: "auto_exposition",
          label: "Exposition & Architecture",
        },
        {
          ...config.steps[1],
          id: "auto_synthesis",
          label: "Consolidate Feedback",
        },
      ],
    };
    render(
      <RunPreview
        config={quickConfig}
        inputPath="/papers/draft.pdf"
        plan={{
          profileId: "auto-review-quick",
          inputMode: "document",
          inputInterpretation: "document",
          stages: [
            {
              id: "parallel",
              kind: "dispatching",
              label: "Parallel agent wave",
              stepIds: ["auto_consistency", "auto_exposition"],
              stepLabels: ["Claims & Consistency", "Exposition & Architecture"],
            },
          ],
        }}
        onCancel={() => {}}
        onRun={() => {}}
      />,
    );

    expect(screen.getByText("2–4 for each document")).toBeVisible();
    expect(screen.getByText("About 6–10 model calls")).toBeVisible();
    expect(step("Subject and method specialists")).toHaveTextContent(
      "Calls2–4",
    );
  });
});

it("shows the exact batch note, its edit action, and each model step’s access", async () => {
  const user = userEvent.setup();
  const onEdit = vi.fn();
  const note = "Model assumptions\n{var:literal} <b>plain text</b>";
  render(
    <RunPreview
      config={config}
      inputPath="/paper.pdf"
      plan={{
        profileId: "paper",
        inputMode: "document",
        inputInterpretation: "document",
        stages: [],
      }}
      authorNote={note}
      batchCount={3}
      onEditAuthorNote={onEdit}
      onCancel={vi.fn()}
      onRun={vi.fn()}
    />,
  );
  expect(screen.getByText(/Model assumptions/).textContent).toBe(note);
  expect(
    screen.getByText("Sent to every reviewer, for all 3 documents."),
  ).toBeVisible();
  await user.click(screen.getByRole("button", { name: "Edit" }));
  expect(onEdit).toHaveBeenCalledOnce();
  expect(screen.getAllByText(/^Additional instructions · /)).toHaveLength(3);
});
