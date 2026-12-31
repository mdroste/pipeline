import { beforeEach, expect, it, vi } from "vitest";
import { render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import PipelinePage from "./PipelinePage";
import type { PipelineConfig } from "../lib/workflowTypes";

const invoke = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", () => ({ invoke }));
vi.mock("./DialogService", () => ({ confirmDialog: vi.fn(), notify: vi.fn() }));
const config: PipelineConfig = {
  steps: [
    {
      id: "read",
      label: "Read",
      prompt: "Read carefully.",
      enabled: true,
      phase: "parallel",
      tools: [],
      agents: ["claude"],
      context: { include: [{ kind: "primary", parts: ["text"] }] },
    },
  ],
  merge: { enabled: true, prompt: "", agents: [] },
  use_orientation: true,
  orientation_prompt: "",
  extraction: { method: "" },
  parallel_context_template: "",
};
beforeEach(() => {
  invoke.mockReset();
  invoke.mockImplementation((command: string) => {
    if (command === "get_pipeline_config") return Promise.resolve(config);
    if (command === "list_profiles")
      return Promise.resolve([
        { id: "review", name: "Review", step_count: 1, builtin: false },
      ]);
    if (command === "get_active_profile") return Promise.resolve("review");
    return Promise.resolve(null);
  });
});

it("keeps all export actions, skips disabled steps, and restores trigger focus", async () => {
  const user = userEvent.setup();
  render(<PipelinePage onClose={() => {}} />);
  const trigger = await screen.findByRole("button", {
    name: "More workflow actions",
  });
  await user.click(trigger);
  const menu = screen.getByRole("menu", { name: "Workflow actions" });
  const selectedStep = within(menu).getByRole("menuitem", {
    name: "Export selected step…",
  });
  expect(selectedStep).toBeDisabled();
  const exportDesign = within(menu).getByRole("menuitem", {
    name: /Export workflow/,
  });
  within(menu).getByRole("menuitem", { name: "Import…" }).focus();
  await user.keyboard("{ArrowDown}");
  expect(exportDesign).toHaveFocus();
  await user.keyboard("{ArrowDown}");
  expect(
    within(menu).getByRole("menuitem", {
      name: "Export all workflows and settings…",
    }),
  ).toHaveFocus();
  await user.keyboard("{Escape}");
  expect(screen.queryByRole("menu")).not.toBeInTheDocument();
  expect(trigger).toHaveFocus();
  expect(invoke).not.toHaveBeenCalledWith("export_profile", expect.anything());
});

it("opens a stage from the overview in the step editor and preserves its draft", async () => {
  const user = userEvent.setup();
  render(<PipelinePage onClose={() => {}} initialStageId="read" />);
  const prompt = await screen.findByRole("textbox", {
    name: "Prompt for Read",
  });
  await user.type(prompt, " Cite the evidence.");
  await user.click(screen.getByRole("button", { name: "Back to overview" }));
  const diagram = screen.getByRole("region", { name: "Workflow overview" });
  const returningStage = within(diagram).getByRole("button", { name: "Read" });
  expect(returningStage).toHaveFocus();
  await user.keyboard("{Enter}");
  expect(screen.getByRole("textbox", { name: "Prompt for Read" })).toHaveValue(
    "Read carefully. Cite the evidence.",
  );
  expect(screen.getByRole("button", { name: "Save" })).toBeEnabled();
});

it("opens a disabled reviewer from the picker even when the graph has no enabled steps", async () => {
  const off = {
    ...config,
    steps: config.steps.map((step) => ({ ...step, enabled: false })),
  };
  invoke.mockImplementation((command) =>
    Promise.resolve(
      command === "get_pipeline_config"
        ? off
        : command === "list_profiles"
          ? [{ id: "review", name: "Declaude" }]
          : command === "get_active_profile"
            ? "review"
            : null,
    ),
  );
  const user = userEvent.setup();
  render(<PipelinePage onClose={() => {}} />);
  const picker = await screen.findByRole("combobox", {
    name: "Choose a stage",
  });
  expect(screen.getByRole("combobox", { name: "Workflow" })).toHaveTextContent(
    "Declaude",
  );
  expect(screen.queryByRole("button", { name: "Read" })).toBeNull();
  await user.click(picker);
  await user.click(screen.getByRole("option", { name: /Read.*Disabled/ }));
  await user.click(screen.getByRole("switch", { name: "Enabled" }));
  await user.click(screen.getByRole("button", { name: "Back to overview" }));
  expect(screen.getByRole("button", { name: "Read" })).toHaveFocus();
});
it("adds model settings and schemas in Advanced and opens the selected step’s schema", async () => {
  const user = userEvent.setup();
  render(<PipelinePage onClose={() => {}} initialStageId="read" />);
  await user.click(await screen.findByRole("radio", { name: "Advanced" }));
  await user.click(screen.getByRole("tab", { name: "Model and agents" }));
  expect(screen.getByRole("tab", { name: "Model and agents" })).toHaveAttribute(
    "aria-selected",
    "true",
  );
  await user.click(screen.getByRole("combobox", { name: "Choose a stage" }));
  await user.click(screen.getByRole("option", { name: /^Schemas/ }));
  expect(
    screen.getByRole("button", { name: "Read output schema" }),
  ).toHaveAttribute("aria-pressed", "true");
});
