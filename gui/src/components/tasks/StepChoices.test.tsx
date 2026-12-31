import { fireEvent, render, screen } from "@testing-library/react";
import { useState } from "react";
import { beforeEach, expect, it, vi } from "vitest";
import type { Chain, Step } from "../../lib/taskTypes";
import OutlineEditor from "./OutlineEditor";
import { choose, optionNames } from "./selectTesting";
import type { StepPlace } from "./StepChoices";

const mocks = vi.hoisted(() => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/api/core", () => ({ invoke: mocks.invoke }));

const profile = (id: string, name: string, testStatus: string | null) => ({
  id,
  name,
  testStatus,
});
beforeEach(() => {
  mocks.invoke.mockReset();
  mocks.invoke.mockImplementation(async (command: string) => {
    if (command === "workbench_list_execution_profiles")
      return [
        profile("p1", "Rebuild tables", "passed"),
        profile("p2", "Rebuild figures", null),
      ];
    if (command === "workbench_claude_model_catalog")
      return {
        models: [
          {
            model: "opus",
            displayName: "Opus",
            description: "",
            supportedReasoningEfforts: [
              { reasoningEffort: "high", description: "High" },
            ],
          },
        ],
      };
    return [];
  });
});

const place: StepPlace = { workspaceId: "ws", connectionId: "claude" };
let current: Chain;
function Editor({ step, at }: { step: Step; at: StepPlace | null }) {
  const [chain, setChain] = useState<Chain>({
    schemaVersion: 1,
    name: "Test",
    description: "",
    steps: [step],
    limits: { maxActions: 64, deadlineHours: 168, actionTimeoutSecs: 7200 },
  });
  current = chain;
  return (
    <OutlineEditor chain={chain} onChange={setChain} profiles={[]} place={at} />
  );
}

it("picks a command by name from the conversation’s project", async () => {
  render(
    <Editor
      step={{ id: "c", label: "Run a command", kind: "check", profileId: "" }}
      at={place}
    />,
  );
  fireEvent.click(screen.getByRole("button", { name: /^Run a command/ }));
  const field = await screen.findByRole("combobox", { name: "Command" });
  await vi.waitFor(() => expect(field).toBeEnabled());
  expect(optionNames(field)).toEqual(["Rebuild tables", "Rebuild figures"]);
  await choose(field, /^Rebuild tables/);
  expect(current.steps[0]).toMatchObject({
    profileId: "p1",
    label: "Run Rebuild tables",
  });
  expect(screen.queryByText("p1")).toBeNull();
});

it("says a command needs a project before one is chosen", () => {
  render(
    <Editor
      step={{ id: "c", label: "Run a command", kind: "check", profileId: "" }}
      at={null}
    />,
  );
  fireEvent.click(screen.getByRole("button", { name: /^Run a command/ }));
  expect(
    screen.getByText("Choose a conversation in a project to see its commands."),
  ).toBeVisible();
  expect(mocks.invoke).not.toHaveBeenCalled();
});

it("gives one step its own model and thinking, and takes them back", async () => {
  render(
    <Editor
      step={{ id: "a", label: "Ask", kind: "workspace", prompt: "Compare" }}
      at={place}
    />,
  );
  fireEvent.click(screen.getByRole("button", { name: /^Ask/ }));
  const model = screen.getByRole("combobox", { name: "Model" });
  expect(screen.queryByRole("combobox", { name: "Thinking" })).toBeNull();
  await choose(model, "Opus");
  await choose(screen.getByRole("combobox", { name: "Thinking" }), "High");
  expect(current.steps[0]).toMatchObject({ model: "opus", effort: "high" });
  await choose(model, "The conversation’s model");
  expect(current.steps[0]).not.toHaveProperty("model");
  expect(current.steps[0]).not.toHaveProperty("effort");
});
