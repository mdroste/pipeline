import { render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import ReviewWorkflowSteps from "./ReviewWorkflowSteps";
import { ReviewSetupReads } from "../reviewSetupReads";
import type { PipelineConfig } from "../../lib/workflowTypes";

const config: PipelineConfig = {
  use_orientation: false,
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
      agents: ["claude"],
      context: { include: [{ kind: "survey" }] },
    },
    {
      id: "summary",
      label: "Summary",
      prompt: "Combine",
      enabled: true,
      phase: "sequential",
      tools: [],
      agents: [],
      context: {
        include: [{ kind: "step", step: "analysis", parts: ["report"] }],
      },
      run_if: { kind: "output_matches", step: "analysis", pattern: "x" },
    },
  ],
};

function renderSteps(disabled = false) {
  const onConfigure = vi.fn();
  const reads = {
    config: () => Promise.resolve(config),
    workflow: () => Promise.resolve([config, [], "custom"] as const),
  } as unknown as React.ContextType<typeof ReviewSetupReads>;
  render(
    <ReviewSetupReads.Provider value={reads}>
      <ReviewWorkflowSteps
        refreshKey={0}
        disabled={disabled}
        onConfigure={onConfigure}
      />
    </ReviewSetupReads.Provider>,
  );
  return onConfigure;
}

describe("ReviewWorkflowSteps", () => {
  it("shows a step’s details in place instead of opening the designer", async () => {
    const user = userEvent.setup();
    const onConfigure = renderSteps();
    const details = (await screen.findByText("Analysis")).closest("details")!;
    expect(details).not.toHaveAttribute("open");
    await user.click(screen.getByText("Analysis"));
    expect(onConfigure).not.toHaveBeenCalled();
    expect(details).toHaveAttribute("open");
    expect(details).toHaveTextContent("Claude");
    expect(details).toHaveTextContent("Document overview");
    expect(details).toHaveTextContent("Web search");
    expect(details).toHaveTextContent("A written report");

    await user.click(
      within(details).getByRole("button", { name: "Edit in designer" }),
    );
    expect(onConfigure).toHaveBeenCalledWith("analysis");
  });

  it("names what a later step reads and when it runs", async () => {
    const user = userEvent.setup();
    renderSteps();
    const summary = await screen.findByText("Summary");
    await user.click(summary);
    const details = summary.closest("details")!;
    expect(details).toHaveTextContent("Analysis results");
    expect(details).toHaveTextContent("This review’s model");
    expect(details).toHaveTextContent("Only when needed");
  });

  it("offers no way to the designer while setup is busy", async () => {
    const user = userEvent.setup();
    renderSteps(true);
    await user.click(await screen.findByText("Analysis"));
    expect(
      screen.queryByRole("button", { name: "Edit in designer" }),
    ).not.toBeInTheDocument();
  });

  it("shows a stage’s details under the diagram", async () => {
    const user = userEvent.setup();
    renderSteps();
    await user.click(
      await screen.findByRole("button", { name: "View diagram" }),
    );
    const dialog = within(screen.getByRole("dialog", { name: "Review steps" }));
    await user.click(dialog.getByRole("button", { name: /Summary/ }));
    expect(
      dialog.getByRole("region", { name: "Summary details" }),
    ).toHaveTextContent("RunsOnly when needed");
  });
});
