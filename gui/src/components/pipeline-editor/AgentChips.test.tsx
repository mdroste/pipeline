import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { expect, it, vi } from "vitest";
import AgentChips from "./AgentChips";
import { describeStep } from "./stepSummary";
import type { PipelineConfig, StepConfig } from "../../lib/workflowTypes";

it("uses provider names instead of internal ids", () => {
  render(<AgentChips agents={[]} onChange={vi.fn()} />);

  expect(screen.getByRole("button", { name: "ChatGPT" })).toBeVisible();
  expect(screen.getByRole("button", { name: "Gemini" })).toBeVisible();
  expect(
    screen.queryByRole("button", { name: "Codex" }),
  ).not.toBeInTheDocument();
  expect(
    screen.queryByRole("button", { name: "Antigravity" }),
  ).not.toBeInTheDocument();
});

it("marks the chosen provider and toggles it", async () => {
  const user = userEvent.setup();
  const onChange = vi.fn();
  render(<AgentChips agents={["codex"]} onChange={onChange} />);
  const chatgpt = screen.getByRole("button", { name: "ChatGPT" });
  expect(chatgpt).toHaveAttribute("aria-pressed", "true");
  expect(screen.getByRole("button", { name: "Claude" })).toHaveAttribute(
    "aria-pressed",
    "false",
  );
  await user.click(chatgpt);
  expect(onChange).toHaveBeenLastCalledWith([]);
  await user.click(screen.getByRole("button", { name: "Claude" }));
  expect(onChange).toHaveBeenLastCalledWith(["claude"]);
});

it("names providers in the step summary", () => {
  const step = {
    id: "review",
    label: "Review",
    prompt: "",
    enabled: true,
    phase: "parallel",
    tools: [],
    agents: ["codex", "antigravity"],
    context: { include: [] },
  } satisfies StepConfig;
  const summary = describeStep(step, {
    steps: [step],
  } as unknown as PipelineConfig);

  expect(JSON.stringify(summary)).toContain("ChatGPT and Gemini");
  expect(JSON.stringify(summary)).not.toMatch(/Codex|Antigravity/);
});

it("names the source step of an artifact fan-out", () => {
  const source = {
    id: "synthesis",
    label: "Synthesis",
    prompt: "",
    enabled: true,
    phase: "sequential",
    tools: [],
    agents: [],
    context: { include: [] },
  } satisfies StepConfig;
  const step = {
    ...source,
    id: "verify",
    label: "Verify",
    phase: "parallel",
    for_each: {
      glob: "",
      max: 20,
      artifact: { step: "synthesis", pointer: "/findings" },
    },
  } satisfies StepConfig;
  const { sentence } = describeStep(step, {
    steps: [source, step],
  } as unknown as PipelineConfig);

  expect(sentence).toContain(
    "Runs once per item from Synthesis, up to 20 items.",
  );
  expect(sentence).not.toContain("files matching");
});
