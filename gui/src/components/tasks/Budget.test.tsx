import { render, screen } from "@testing-library/react";
import { expect, it, vi } from "vitest";
import { actionLimitWarnings, groupLimits } from "./Budget";
import BudgetPreview from "../self-discovery/BudgetPreview";
import { newDiscovery } from "../../lib/discoveryClient";
import type { Chain } from "../../lib/taskTypes";
import { invoke } from "@tauri-apps/api/core";
vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));

it("explains the milestone the action limit misses before starting", async () => {
  vi.mocked(invoke).mockResolvedValue({
    batches: 15,
    teamActions: 0,
    beforeAssessment: 31,
    screenedAtLimit: 20,
    firstAssessment: 32,
    shortlistMin: 82,
    portfolioMin: 119,
    conditionalHigh: 304,
    deepLimit: 20,
    reachable: false,
  });
  render(
    <BudgetPreview
      definition={{
        ...newDiscovery(),
        maxActions: 20,
        acquireLiterature: false,
      }}
    />,
  );
  expect(
    await screen.findByText(
      "Raise the limit to at least 119 for the full run, or keep this limit for partial results.",
    ),
  ).toBeInTheDocument();
  expect(
    screen.getByText(/first idea is assessed at action 32/),
  ).toBeInTheDocument();
  expect(invoke).toHaveBeenCalledWith("discovery_budget_preview", {
    definition: expect.objectContaining({ candidateCount: 75, maxActions: 20 }),
  });
});

it("keeps the budget preview while the research brief is edited", async () => {
  vi.mocked(invoke).mockReset().mockResolvedValue({
    batches: 15,
    teamActions: 0,
    beforeAssessment: 31,
    screenedAtLimit: 75,
    firstAssessment: 32,
    shortlistMin: 82,
    portfolioMin: 119,
    conditionalHigh: 304,
    deepLimit: 20,
    reachable: true,
  });
  const definition = { ...newDiscovery(), prompt: "A" };
  const view = render(<BudgetPreview definition={definition} />);
  await screen.findByText(/119–304 actions/);
  view.rerender(
    <BudgetPreview
      definition={{ ...definition, prompt: "AB", rankingPriorities: "x" }}
    />,
  );
  await new Promise((resolve) => setTimeout(resolve, 350));
  expect(screen.getByText(/119–304 actions/)).toBeInTheDocument();
  expect(screen.queryByText(/Calculating/)).not.toBeInTheDocument();
  expect(invoke).toHaveBeenCalledTimes(1);
});

it("explains which parent or group limit will actually apply", () => {
  const limits = { maxActions: 10, actionTimeoutSecs: 60, deadlineHours: 2 };
  const group: Chain = {
    schemaVersion: 1,
    name: "group",
    description: "",
    limits: { maxActions: 1, actionTimeoutSecs: 90, deadlineHours: 1 },
    steps: [
      { id: "a", label: "A", kind: "workspace", prompt: "Read" },
      { id: "b", label: "B", kind: "workspace", prompt: "Write" },
    ],
  };
  const chain: Chain = {
    ...group,
    limits,
    steps: [{ id: "g", label: "Local group", kind: "chain", chain: group }],
  };
  expect(groupLimits(chain)).toEqual([
    {
      id: "g",
      label: "Local group",
      limits: { maxActions: 1, actionTimeoutSecs: 60, deadlineHours: 1 },
      range: [2, 2],
    },
  ]);
  expect(actionLimitWarnings(chain)).toEqual([
    "“Local group” cannot finish within its action limit.",
  ]);
});

it("leaves steps that only wait out of the action count", () => {
  expect(
    actionLimitWarnings({
      schemaVersion: 1,
      name: "Ask later",
      description: "",
      limits: { maxActions: 1, actionTimeoutSecs: 60, deadlineHours: 2 },
      steps: [
        { id: "wait", label: "Wait", kind: "delay", seconds: 60 },
        { id: "answer", label: "Answer", kind: "input", prompt: "Ready?" },
        { id: "ask", label: "Ask", kind: "workspace", prompt: "Read" },
      ],
    }),
  ).toEqual([]);
});
