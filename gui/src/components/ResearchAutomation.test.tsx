import {
  act,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@testing-library/react";
import { choose } from "./tasks/selectTesting";
import { beforeEach, describe, expect, it, vi } from "vitest";
import userEvent from "@testing-library/user-event";
import TasksPage from "./TasksPage";
import MissionDetail from "./research-missions/Detail";
import MissionBuilder from "./research-missions/Builder";
import { newMission, type Mission } from "../lib/missionClient";
const mocks = vi.hoisted(() => ({
  invoke: vi.fn(),
  listeners: new Map<string, () => void>(),
}));
vi.mock("@tauri-apps/api/core", () => ({ invoke: mocks.invoke }));
vi.mock("@tauri-apps/api/event", () => ({
  listen: vi.fn(async (name: string, callback: () => void) => {
    mocks.listeners.set(name, callback);
    return () => mocks.listeners.delete(name);
  }),
}));
vi.mock("./ReportViewer", () => ({
  default: ({ markdown }: { markdown: string }) => <pre>{markdown}</pre>,
}));
const scope = {
  sessionId: "investigator",
  workspaceId: "project",
  runtimeRoot: "/research/task-copy",
  profiles: {},
  checks: {},
};
const mission: Mission = {
  id: "mission1",
  revision: 1,
  definition: newMission(),
  state: "draft",
  reason: "Prepared research scope",
  sourceSessionId: "source",
  workspaceId: "project",
  scope,
  plannerScope: { ...scope, sessionId: "planner" },
  challengerScope: { ...scope, sessionId: "challenger" },
  capabilities: [],
  goals: [],
  rounds: [],
  questions: [],
  methods: [],
  selectedMethods: [],
  activeChild: null,
  childIds: [],
  phase: "plan",
  actionsReserved: 0,
  activeSeconds: 0,
  stagnantRounds: 0,
  createdAt: 100,
  updatedAt: 100,
  deadlineAt: null,
  dueAt: null,
  brief: "Retained research brief",
  attentionCount: 0,
  changes: [],
};
beforeEach(() => {
  mocks.invoke.mockReset();
  mocks.listeners.clear();
  localStorage.clear();
  mocks.invoke.mockImplementation(async (name: string) => {
    switch (name) {
      case "task_storage_issues":
      case "automation_list":
      case "task_schedules":
      case "mission_methods":
      case "mission_events":
        return [];
      case "task_background":
        return false;
      case "task_sessions":
        return [
          {
            id: "source",
            title: "Research question",
            workspaceName: "Project",
          },
        ];
      case "list_profiles":
        return [{ id: "review", name: "Paper review" }];
      case "mission_choices":
        return {
          workspaceId: "project",
          root: "/research/task-copy",
          canEdit: false,
          commandNetwork: false,
          canHostCompute: true,
          checks: [{ id: "check", name: "Baseline check" }],
          experiments: [
            { id: "grid", title: "Elasticity grid", kind: "experiment_plan" },
          ],
        };
      case "mission_prepare":
      case "mission_get":
        return mission;
      case "mission_control":
        return { ...mission, state: "queued", revision: 2 };
      case "mission_answer":
        return mission;
      case "mission_evidence":
        return { text: "Exact retained evidence", truncated: false };
      case "mission_export":
        return null;
      default:
        throw new Error(`Unexpected command: ${name}`);
    }
  });
});
it("shows missions without starting a model or loading research configuration", async () => {
  render(<TasksPage />);
  await screen.findByRole("button", { name: "New automation" });
  await waitFor(() =>
    expect(mocks.invoke).toHaveBeenCalledWith("automation_list", {
      view: "active",
      offset: 0,
    }),
  );
  expect(new Set(mocks.invoke.mock.calls.map(([name]) => name))).toEqual(
    new Set([
      "automation_list",
      "task_background",
      "task_storage_issues",
      // The names in the project filter.
      "workbench_list_workspaces",
    ]),
  );
});
it("says when the action limit doesn’t fit one round with the selected Review", async () => {
  render(
    <MissionBuilder
      initialSessionId="source"
      onClose={vi.fn()}
      onStarted={vi.fn()}
    />,
  );
  const limit = await screen.findByLabelText("Maximum actions");
  const change = (value: string) => {
    fireEvent.change(limit, { target: { value } });
    fireEvent.blur(limit);
  };
  change("3");
  expect(screen.queryByText(/for one round/)).toBeNull();
  fireEvent.click(screen.getByText("Tools and review"));
  await choose(screen.getByLabelText("Additional review"), "Paper review");
  expect(
    screen.getByText("Raise Maximum actions to at least 4 for one round."),
  ).toBeInTheDocument();
  change("4");
  expect(screen.queryByText(/for one round/)).toBeNull();
  expect(
    mocks.invoke.mock.calls.some(([name]) => name === "mission_control"),
  ).toBe(false);
});
it("prepares an inspect-only mission and shows its concrete scope before start", async () => {
  render(<TasksPage />);
  fireEvent.click(
    await screen.findByRole("button", { name: "New automation" }),
  );
  fireEvent.click(
    screen.getByRole("button", { name: "Investigate a question" }),
  );
  await choose(
    await screen.findByLabelText("Project conversation"),
    /Research question/,
  );
  const prepare = await screen.findByRole("button", {
    name: "Check setup",
  });
  await waitFor(() => expect(prepare).toBeEnabled());
  fireEvent.click(screen.getByText("Tools and review"));
  expect(screen.getByLabelText("Allow edits in a review copy")).toBeDisabled();
  fireEvent.click(prepare);
  await screen.findByRole("button", { name: "Start automation" });
  expect(screen.getByText("/research/task-copy")).toBeInTheDocument();
  expect(
    mocks.invoke.mock.calls.some(([name]) => name === "mission_control"),
  ).toBe(false);
  fireEvent.click(screen.getByRole("button", { name: "Start automation" }));
  await waitFor(() =>
    expect(mocks.invoke).toHaveBeenCalledWith("mission_control", {
      id: "mission1",
      revision: 1,
      action: "start",
    }),
  );
});
it("keeps a recoverable mission draft after preparation fails", async () => {
  const handler = mocks.invoke.getMockImplementation()!;
  mocks.invoke.mockImplementation((name, ...args) =>
    name === "mission_prepare"
      ? Promise.reject("Captured inputs changed")
      : handler(name, ...args),
  );
  render(
    <MissionBuilder
      initialSessionId="source"
      onStarted={vi.fn()}
      onClose={vi.fn()}
    />,
  );
  await waitFor(() =>
    expect(screen.getByRole("button", { name: "Check setup" })).toBeEnabled(),
  );
  fireEvent.change(screen.getByLabelText("Automation name"), {
    target: { value: "Test the extension" },
  });
  fireEvent.click(screen.getByRole("button", { name: "Check setup" }));
  expect(await screen.findByRole("alert")).toHaveTextContent(
    "Captured inputs changed",
  );
  expect(screen.getByLabelText("Automation name")).toHaveValue(
    "Test the extension",
  );
  expect(
    JSON.parse(localStorage.getItem("pipeline.researchMission.draft.v1")!)
      .definition.name,
  ).toBe("Test the extension");
  expect(
    mocks.invoke.mock.calls.some(([name]) => name === "mission_control"),
  ).toBe(false);
});
it("saves no research draft until the form is edited and ignores an untouched earlier one", async () => {
  const key = "pipeline.researchMission.draft.v1";
  localStorage.setItem(
    key,
    JSON.stringify({
      definition: newMission(),
      sessionId: "source",
      operationId: "earlier",
    }),
  );
  const dirty = vi.fn();
  render(
    <MissionBuilder
      initialSessionId="source"
      onDirtyChange={dirty}
      onStarted={vi.fn()}
      onClose={vi.fn()}
    />,
  );
  await screen.findByLabelText("Automation name");
  expect(localStorage.getItem(key)).toBeNull();
  expect(screen.queryByText(/Draft saved on this device/)).toBeNull();
  fireEvent.change(screen.getByLabelText("Automation name"), {
    target: { value: "Test the extension" },
  });
  expect(JSON.parse(localStorage.getItem(key)!).definition.name).toBe(
    "Test the extension",
  );
  expect(dirty).not.toHaveBeenCalledWith(true);
});
describe("a saved draft and the conversation the builder opened from", () => {
  const key = "pipeline.researchMission.draft.v1";
  const saved = (sessionId: string) => {
    const definition = newMission();
    definition.name = "Earlier draft";
    definition.policy.checkProfileIds = ["other-project-check"];
    definition.methodIds = ["other-project-method"];
    localStorage.setItem(
      key,
      JSON.stringify({ definition, sessionId, operationId: "earlier" }),
    );
  };
  const open = async (initialSessionId: string | null) => {
    render(
      <MissionBuilder
        initialSessionId={initialSessionId}
        onStarted={vi.fn()}
        onClose={vi.fn()}
      />,
    );
    await screen.findByLabelText("Automation name");
    return JSON.parse(localStorage.getItem(key)!);
  };
  it("takes the conversation it opened from, keeping the text but not the other project’s tools", async () => {
    saved("old-conversation");
    const draft = await open("source");
    expect(screen.getByLabelText("Project conversation")).toHaveAttribute(
      "data-value",
      "source",
    );
    expect(screen.getByLabelText("Automation name")).toHaveValue(
      "Earlier draft",
    );
    expect(draft.sessionId).toBe("source");
    expect(draft.definition.policy.checkProfileIds).toEqual([]);
    expect(draft.definition.methodIds).toEqual([]);
    expect(draft.operationId).not.toBe("earlier");
  });
  it("keeps a draft for the same conversation exactly as it was", async () => {
    saved("source");
    const draft = await open("source");
    expect(draft.operationId).toBe("earlier");
    expect(draft.definition.policy.checkProfileIds).toEqual([
      "other-project-check",
    ]);
  });
  it("keeps the draft’s conversation when opened from no conversation", async () => {
    saved("old-conversation");
    const draft = await open(null);
    expect(draft.sessionId).toBe("old-conversation");
    expect(draft.operationId).toBe("earlier");
  });
});
it("shows which check is waiting for approval until the automation ends", async () => {
  const capability = {
    id: "check",
    kind: "check",
    name: "Baseline check",
    fingerprint: "pin",
    parameters: {},
    execution: {},
    timeoutSeconds: 30,
  };
  const waiting = {
    ...mission,
    state: "running",
    capabilities: [{ ...capability, unavailable: true }],
  };
  const view = render(
    <MissionDetail mission={waiting} onUpdated={vi.fn()} onClose={vi.fn()} />,
  );
  expect(
    await screen.findByText(/Waiting for your approval/),
  ).toHaveTextContent("Baseline check");
  view.rerender(
    <MissionDetail
      mission={{ ...waiting, state: "stopped" }}
      onUpdated={vi.fn()}
      onClose={vi.fn()}
    />,
  );
  expect(screen.queryByText(/Waiting for your approval/)).toBeNull();
});
it("passes selected computations as bounded explicit policy", async () => {
  render(
    <MissionBuilder
      initialSessionId="source"
      onStarted={vi.fn()}
      onClose={vi.fn()}
    />,
  );
  await waitFor(() =>
    expect(screen.getByRole("button", { name: "Check setup" })).toBeEnabled(),
  );
  fireEvent.click(screen.getByText("Tools and review"));
  fireEvent.click(screen.getByText("Commands"));
  const access = /run with your computer’s permissions/;
  expect(screen.queryByText(access)).toBeNull();
  fireEvent.click(screen.getByLabelText("Baseline check"));
  expect(screen.getByText(access).closest("details details")).toBeNull();
  fireEvent.click(screen.getByText("Saved analysis plans"));
  fireEvent.click(screen.getByLabelText(/Elasticity grid/));
  fireEvent.click(screen.getByRole("button", { name: "Check setup" }));
  await waitFor(() =>
    expect(mocks.invoke).toHaveBeenCalledWith(
      "mission_prepare",
      expect.objectContaining({
        request: expect.objectContaining({
          definition: expect.objectContaining({
            policy: expect.objectContaining({
              checkProfileIds: ["check"],
              experimentIds: ["grid"],
              allowEdits: false,
            }),
          }),
        }),
      }),
    ),
  );
});
it("does not allow host computations through an isolated task conversation", async () => {
  const handler = mocks.invoke.getMockImplementation()!;
  mocks.invoke.mockImplementation(async (name, ...args) =>
    name === "mission_choices"
      ? {
          ...(await handler(name, ...args)),
          canEdit: true,
          canHostCompute: false,
        }
      : handler(name, ...args),
  );
  render(
    <MissionBuilder
      initialSessionId="source"
      onStarted={vi.fn()}
      onClose={vi.fn()}
    />,
  );
  await waitFor(() =>
    expect(screen.getByRole("button", { name: "Check setup" })).toBeEnabled(),
  );
  fireEvent.click(screen.getByText("Tools and review"));
  fireEvent.click(screen.getByText("Commands"));
  fireEvent.click(screen.getByText("Saved analysis plans"));
  expect(screen.getByLabelText("Baseline check")).toBeDisabled();
  expect(screen.getByLabelText(/Elasticity grid/)).toBeDisabled();
});
it("sends answers with a stable operation and leaves other decisions available", async () => {
  const updated = vi.fn();
  const questions = [
    {
      id: "q1",
      question: "Which sample should be used?",
      whyNeeded: "The target population is unclear.",
      goalIds: ["g1"],
      answer: null,
    },
    {
      id: "q2",
      question: "Which horizon matters?",
      whyNeeded: "An independent experiment can continue.",
      goalIds: ["g2"],
      answer: null,
    },
  ];
  render(
    <MissionDetail
      mission={{ ...mission, state: "waiting", questions }}
      onUpdated={updated}
      onClose={vi.fn()}
    />,
  );
  fireEvent.click(screen.getByRole("tab", { name: "Questions (2)" }));
  fireEvent.change(screen.getByLabelText("Which sample should be used?"), {
    target: { value: "The baseline sample" },
  });
  fireEvent.click(screen.getAllByRole("button", { name: "Send answer" })[0]);
  await waitFor(() =>
    expect(mocks.invoke).toHaveBeenCalledWith(
      "mission_answer",
      expect.objectContaining({
        id: "mission1",
        questionId: "q1",
        answer: "The baseline sample",
        operationId: expect.any(String),
      }),
    ),
  );
  expect(screen.getByLabelText("Which horizon matters?")).toHaveValue("");
});
it("offers reconciliation without automatically retrying an uncertain action", async () => {
  render(
    <MissionDetail
      mission={{
        ...mission,
        state: "attention",
        activeChild: "child1",
        reason: "Turn outcome is unknown",
      }}
      onUpdated={vi.fn()}
      onClose={vi.fn()}
      onTask={vi.fn()}
    />,
  );
  expect(
    screen.getByRole("button", {
      name: "Check saved results",
    }),
  ).toBeEnabled();
  expect(mocks.invoke).not.toHaveBeenCalledWith(
    "mission_control",
    expect.anything(),
  );
  fireEvent.click(
    screen.getByRole("button", {
      name: "Check saved results",
    }),
  );
  await waitFor(() =>
    expect(mocks.invoke).toHaveBeenCalledWith("mission_control", {
      id: "mission1",
      revision: 1,
      action: "reconcile",
    }),
  );
});
it("lets a stuck action be left behind by reconsidering the agenda", async () => {
  mocks.invoke.mockResolvedValue({ ...mission, state: "queued" });
  render(
    <MissionDetail
      mission={{ ...mission, state: "attention", activeChild: "child" }}
      onUpdated={vi.fn()}
      onClose={vi.fn()}
    />,
  );
  fireEvent.click(
    screen.getByRole("button", { name: "More recovery options" }),
  );
  // Choosing Retry says what it can repeat.
  expect(
    screen.getByRole("menuitem", { name: /Retry interrupted action/ }),
  ).toHaveTextContent("May repeat a file change or request");
  const reconsider = screen.getByRole("menuitem", {
    name: /Reconsider the agenda/,
  });
  expect(reconsider).toHaveTextContent("counts toward the limits");
  fireEvent.click(reconsider);
  await waitFor(() =>
    expect(mocks.invoke).toHaveBeenCalledWith("mission_control", {
      id: "mission1",
      revision: 1,
      action: "reconsider",
    }),
  );
});
it("offers only Reconsider the agenda when no action is stuck", () => {
  render(
    <MissionDetail
      mission={{ ...mission, state: "attention" }}
      onUpdated={vi.fn()}
      onClose={vi.fn()}
    />,
  );
  expect(
    screen.getByRole("button", { name: "Reconsider the agenda" }),
  ).toBeInTheDocument();
  expect(screen.getByText(/counts toward the limits/)).toBeInTheDocument();
  expect(
    screen.queryByRole("button", { name: "More recovery options" }),
  ).toBeNull();
});
it("keeps terminal budget outcomes distinct from scientific completion", () => {
  render(
    <MissionDetail
      mission={{ ...mission, state: "exhausted", actionsReserved: 32 }}
      onUpdated={vi.fn()}
      onClose={vi.fn()}
    />,
  );
  expect(screen.getByText("Limit reached")).toBeInTheDocument();
  expect(
    screen.queryByRole("button", { name: "Start automation" }),
  ).not.toBeInTheDocument();
  expect(
    screen.queryByText("Criteria assessed as met"),
  ).not.toBeInTheDocument();
});
it("shows a completed investigation with the shared label and its detail", () => {
  render(
    <MissionDetail
      mission={{ ...mission, state: "completed" }}
      onUpdated={vi.fn()}
      onClose={vi.fn()}
    />,
  );
  expect(screen.getByText("Finished")).toBeInTheDocument();
  expect(screen.getByText(/Criteria assessed as met/)).toBeInTheDocument();
});
it("refreshes a selected mission after a native mission change", async () => {
  const handler = mocks.invoke.getMockImplementation()!;
  mocks.invoke.mockImplementation((name, ...args) =>
    name === "automation_list"
      ? Promise.resolve([
          {
            id: mission.id,
            name: mission.definition.name,
            state: "draft",
            reason: "Prepared",
            kind: "research",
            updatedAt: mission.updatedAt,
            dueAt: null,
          },
        ])
      : handler(name, ...args),
  );
  render(<TasksPage />);
  fireEvent.click(
    await screen.findByRole("button", {
      name: /Investigate a theoretical result/,
    }),
  );
  await screen.findByRole("button", { name: "Start automation" });
  mocks.invoke.mockImplementation((name, ...args) =>
    name === "mission_get"
      ? Promise.resolve({
          ...mission,
          state: "completed",
          reason: "All criteria assessed with evidence",
        })
      : handler(name, ...args),
  );
  act(() => mocks.listeners.get("missions:changed")?.());
  await screen.findByText("All criteria assessed with evidence");
  expect(
    screen.queryByRole("button", { name: "Start automation" }),
  ).not.toBeInTheDocument();
});
it("keeps loaded activity pages and appends new events when the mission updates", async () => {
  const log = Array.from({ length: 150 }, (_, i) => ({
    sequence: i + 1,
    at: 100,
    kind: "note",
    detail: `Event ${i + 1}`,
  }));
  const handler = mocks.invoke.getMockImplementation()!;
  mocks.invoke.mockImplementation((name, args) =>
    name === "mission_events"
      ? Promise.resolve(
          log.filter((e) => e.sequence > args.after).slice(0, 100),
        )
      : handler(name, args),
  );
  const running = { ...mission, state: "running" as const };
  const view = render(
    <MissionDetail mission={running} onUpdated={vi.fn()} onClose={vi.fn()} />,
  );
  fireEvent.click(screen.getByRole("tab", { name: "Activity" }));
  await screen.findByText("Event 100");
  fireEvent.click(screen.getByRole("button", { name: "Show more" }));
  await screen.findByText("Event 150");
  expect(
    screen.queryByRole("button", { name: "Show more" }),
  ).not.toBeInTheDocument();
  log.push({ sequence: 151, at: 101, kind: "note", detail: "Event 151" });
  view.rerender(
    <MissionDetail
      mission={{ ...running, revision: 2 }}
      onUpdated={vi.fn()}
      onClose={vi.fn()}
    />,
  );
  await screen.findByText("Event 151");
  expect(screen.getByText("Event 1")).toBeInTheDocument();
  expect(screen.getByText("Event 120")).toBeInTheDocument();
  expect(
    mocks.invoke.mock.calls
      .filter(([name]) => name === "mission_events")
      .map(([, args]) => args.after),
  ).toEqual([0, 100, 150]);
});
it("brings opened evidence into view and returns focus when it closes", async () => {
  const scroll = vi.fn();
  const original = Element.prototype.scrollIntoView;
  Element.prototype.scrollIntoView = scroll;
  try {
    render(
      <MissionDetail
        mission={{
          ...mission,
          state: "running",
          methods: [
            {
              id: "method1",
              missionId: "mission1",
              workspaceId: "project",
              round: 1,
              name: "Residual check",
              whenToUse: "After calibration",
              procedure: "Compare residuals",
              limitations: "Tested grid only",
              evidenceIds: ["evidence-1"],
              retained: false,
            },
          ],
        }}
        onUpdated={vi.fn()}
        onClose={vi.fn()}
      />,
    );
    fireEvent.click(screen.getByRole("tab", { name: "Methods" }));
    const opener = screen.getByRole("button", { name: "Evidence 1" });
    fireEvent.click(opener);
    const heading = await screen.findByRole("heading", { name: "Evidence 1" });
    await waitFor(() => expect(heading).toHaveFocus());
    expect(scroll).toHaveBeenCalled();
    fireEvent.click(screen.getByRole("button", { name: "Close evidence" }));
    expect(opener).toHaveFocus();
  } finally {
    Element.prototype.scrollIntoView = original;
  }
});
it("ignores blank criteria lines and says what setup needs once it is checked", async () => {
  render(
    <MissionBuilder
      initialSessionId="source"
      onStarted={vi.fn()}
      onClose={vi.fn()}
    />,
  );
  const preview = screen.getByRole("button", {
    name: "Check setup",
  });
  await waitFor(() => expect(preview).toBeEnabled());
  fireEvent.change(screen.getByLabelText("Automation name"), {
    target: { value: " " },
  });
  expect(preview).toBeEnabled();
  expect(screen.queryByRole("alert")).toBeNull();
  fireEvent.click(preview);
  expect(screen.getByRole("alert")).toHaveTextContent("Name the automation.");
  expect(preview).toHaveAccessibleDescription("Name the automation.");
  await waitFor(() =>
    expect(screen.getByLabelText("Automation name")).toHaveFocus(),
  );
  expect(screen.getByLabelText("Automation name")).toBeInvalid();
  fireEvent.change(screen.getByLabelText("Automation name"), {
    target: { value: "Extension" },
  });
  fireEvent.change(screen.getByLabelText(/Completion criteria/), {
    target: { value: "\n" },
  });
  expect(preview).toHaveAccessibleDescription(
    "Add at least one completion criterion.",
  );
  fireEvent.change(screen.getByLabelText(/Completion criteria/), {
    target: { value: "Reproduce the baseline\n\n Explain the gap \n" },
  });
  expect(screen.queryByRole("alert")).toBeNull();
  fireEvent.click(preview);
  await waitFor(() =>
    expect(mocks.invoke).toHaveBeenCalledWith(
      "mission_prepare",
      expect.objectContaining({
        request: expect.objectContaining({
          definition: expect.objectContaining({
            criteria: ["Reproduce the baseline", "Explain the gap"],
          }),
        }),
      }),
    ),
  );
});

it("keeps typed research text when the starting point changes", async () => {
  render(
    <MissionBuilder
      initialSessionId="source"
      onStarted={vi.fn()}
      onClose={vi.fn()}
    />,
  );
  fireEvent.change(screen.getByLabelText("Research question and scope"), {
    target: { value: "Does the result hold with fat tails?" },
  });
  fireEvent.change(screen.getByLabelText(/Completion criteria/), {
    target: { value: "Find a counterexample\nOr prove it" },
  });
  await choose(
    screen.getByLabelText("Starting point"),
    "Empirical investigation",
  );
  const empirical = newMission("empirical");
  expect(screen.getByLabelText("Automation name")).toHaveValue(empirical.name);
  expect(screen.getByLabelText("Research question and scope")).toHaveValue(
    "Does the result hold with fat tails?",
  );
  expect(screen.getByLabelText(/Completion criteria/)).toHaveValue(
    "Find a counterexample\nOr prove it",
  );
  fireEvent.change(screen.getByLabelText("Research question and scope"), {
    target: { value: " " },
  });
  await choose(
    screen.getByLabelText("Starting point"),
    "Literature investigation",
  );
  expect(screen.getByLabelText("Research question and scope")).toHaveValue(
    newMission("literature").objective,
  );
});

it("shows research, limits, and review choices together and keeps them all", async () => {
  const user = userEvent.setup();
  render(
    <MissionBuilder
      initialSessionId="source"
      onStarted={vi.fn()}
      onClose={vi.fn()}
    />,
  );
  const preview = screen.getByRole("button", {
    name: "Check setup",
  });
  await waitFor(() => expect(preview).toBeEnabled());
  for (const section of ["Where", "What", "Limits"])
    expect(screen.getByRole("region", { name: section })).toBeVisible();
  await user.type(
    screen.getByLabelText("Current understanding"),
    "Baseline established.",
  );
  await user.click(screen.getByText("More limits"));
  const actions = screen.getByRole("spinbutton", { name: "Maximum actions" });
  await user.clear(actions);
  await user.type(actions, "48");
  await user.click(screen.getByText("Tools and review"));
  await user.click(screen.getByLabelText("Additional review"));
  await user.click(await screen.findByRole("option", { name: "Paper review" }));
  await user.click(preview);
  await waitFor(() =>
    expect(mocks.invoke).toHaveBeenCalledWith(
      "mission_prepare",
      expect.objectContaining({
        request: expect.objectContaining({
          definition: expect.objectContaining({
            background: "Baseline established.",
            budget: expect.objectContaining({ maxActions: 48 }),
            policy: expect.objectContaining({ reviewProfileId: "review" }),
          }),
        }),
      }),
    ),
  );
  // Review reuses the prepared draft after Edit setup when nothing changed.
  await user.click(await screen.findByRole("button", { name: "Edit setup" }));
  await user.click(screen.getByRole("button", { name: "Check setup" }));
  await screen.findByRole("button", { name: "Start automation" });
  expect(
    mocks.invoke.mock.calls.filter(([name]) => name === "mission_prepare"),
  ).toHaveLength(1);
});

it("keeps a limit within its range and opens More limits only for a changed one", async () => {
  const user = userEvent.setup();
  const props = {
    initialSessionId: "source",
    onStarted: vi.fn(),
    onClose: vi.fn(),
  };
  const view = render(<MissionBuilder {...props} />);
  await waitFor(() =>
    expect(screen.getByRole("button", { name: "Check setup" })).toBeEnabled(),
  );
  const fold = () => screen.getByText("More limits").closest("details");
  expect(fold()).not.toHaveAttribute("open");
  await user.click(screen.getByText("More limits"));
  const actions = screen.getByRole("spinbutton", { name: "Maximum actions" });
  fireEvent.change(actions, { target: { value: "2" } });
  fireEvent.blur(actions);
  expect(actions).toHaveValue(3);
  view.unmount();
  // The draft comes back with its changed limit in view.
  render(<MissionBuilder {...props} />);
  expect(await screen.findByLabelText("Maximum actions")).toHaveValue(3);
  expect(fold()).toHaveAttribute("open");
});

it("opens an action from the line of history that started it", async () => {
  const handler = mocks.invoke.getMockImplementation()!;
  const event = (sequence: number, kind: string, detail: string) => ({
    sequence,
    at: 100,
    kind,
    detail,
  });
  mocks.invoke.mockImplementation((name, ...args) =>
    name === "mission_events"
      ? Promise.resolve([
          event(1, "created", "Prepared"),
          event(2, "dispatched", "Plan round 1"),
          event(3, "dispatched", "Investigate round 1"),
        ])
      : handler(name, ...args),
  );
  const onTask = vi.fn();
  render(
    <MissionDetail
      mission={{
        ...mission,
        state: "running",
        childIds: ["plan", "investigate"],
        activeChild: "investigate",
      }}
      onUpdated={vi.fn()}
      onClose={vi.fn()}
      onTask={onTask}
    />,
  );
  fireEvent.click(screen.getByRole("tab", { name: "Activity" }));
  expect((await screen.findByText("Prepared")).closest("li")).not.toContainHTML(
    "button",
  );
  expect(screen.getByRole("button", { name: "Action 1" })).toBeEnabled();
  fireEvent.click(screen.getByRole("button", { name: "Action 2 · current" }));
  expect(onTask).toHaveBeenCalledWith("investigate");
});

it("uses the full research view for setup and recovers the draft after returning to the list", async () => {
  const user = userEvent.setup();
  render(<TasksPage />);
  await user.click(
    await screen.findByRole("button", { name: "New automation" }),
  );
  await user.click(
    screen.getByRole("button", { name: "Investigate a question" }),
  );
  await screen.findByRole("form", { name: "New investigation" });
  expect(screen.queryByRole("button", { name: "New automation" })).toBeNull();
  fireEvent.change(screen.getByLabelText("Automation name"), {
    target: { value: "Retained draft" },
  });
  await user.click(screen.getByRole("button", { name: "All automations" }));
  await user.click(
    await screen.findByRole("button", { name: "New automation" }),
  );
  await user.click(
    screen.getByRole("button", { name: "Investigate a question" }),
  );
  expect(await screen.findByLabelText("Automation name")).toHaveValue(
    "Retained draft",
  );
});

it("moves between investigation views with the keyboard and names each panel", async () => {
  const user = userEvent.setup();
  render(
    <MissionDetail
      mission={{ ...mission, state: "running" }}
      onUpdated={vi.fn()}
      onClose={vi.fn()}
    />,
  );
  const agenda = screen.getByRole("tab", { name: "Agenda" });
  expect(agenda).toHaveAttribute("aria-selected", "true");
  expect(screen.getByRole("tabpanel", { name: "Agenda" })).toBeVisible();
  agenda.focus();
  await user.keyboard("{ArrowRight}");
  const findings = screen.getByRole("tab", { name: "Findings" });
  expect(findings).toHaveFocus();
  expect(findings).toHaveAttribute("aria-selected", "true");
  expect(screen.getByRole("tabpanel", { name: "Findings" })).toBeVisible();
  await user.keyboard("{End}");
  expect(screen.getByRole("tab", { name: "Brief" })).toHaveFocus();
});

it("names no plans where the project has none", async () => {
  const base = mocks.invoke.getMockImplementation()!;
  mocks.invoke.mockImplementation(async (name: string) =>
    name === "mission_choices"
      ? {
          workspaceId: "project",
          root: "/research",
          canEdit: false,
          commandNetwork: false,
          canHostCompute: true,
          checks: [],
          experiments: [],
        }
      : base(name),
  );
  render(
    <MissionBuilder
      initialSessionId="source"
      onStarted={vi.fn()}
      onClose={vi.fn()}
    />,
  );
  await waitFor(() =>
    expect(screen.getByRole("button", { name: "Check setup" })).toBeEnabled(),
  );
  fireEvent.click(screen.getByText("Tools and review"));
  expect(
    screen.getByText(
      "Add and approve commands in Project settings → Commands.",
    ),
  ).toBeInTheDocument();
  expect(screen.queryByText(/Captured plans|Analyze/)).toBeNull();
});

it("says when an investigation tries again, and can try now", async () => {
  render(
    <MissionDetail
      mission={{
        ...mission,
        state: "running",
        activeChild: "child",
        retryAt: 2_000_000_000,
        reason: "Usage limit reached. Trying again at 2:00 PM.",
      }}
      onUpdated={vi.fn()}
      onClose={vi.fn()}
    />,
  );
  expect(screen.getByText("Trying again")).toBeVisible();
  fireEvent.click(screen.getByRole("button", { name: "Try now" }));
  await waitFor(() =>
    expect(mocks.invoke).toHaveBeenCalledWith("mission_control", {
      id: "mission1",
      revision: 1,
      action: "tryNow",
    }),
  );
});

it("jumps from a waiting investigation to the first unanswered decision and keeps focus on repeated jumps", () => {
  const questions = [
    {
      id: "q1",
      question: "Answered already?",
      whyNeeded: "Known",
      goalIds: [],
      answer: "Yes",
    },
    {
      id: "q2",
      question: "Which data?",
      whyNeeded: "Choose a sample",
      goalIds: [],
      answer: null,
    },
    {
      id: "q3",
      question: "Which year?",
      whyNeeded: "Choose a range",
      goalIds: [],
      answer: null,
    },
  ];
  const waiting = {
    ...mission,
    state: "waiting",
    questions,
    deadlineAt: 2_000_000_000,
  };
  const props = { onUpdated: vi.fn(), onClose: vi.fn() };
  const view = render(<MissionDetail mission={waiting} {...props} />);
  const jump = screen.getByRole("button", { name: "Answer 2 questions" });
  expect(screen.getByText(mission.reason).nextElementSibling).toContainElement(
    jump,
  );
  expect(jump.parentElement).toHaveTextContent("Deadline");
  expect(screen.queryByRole("textbox")).toBeNull();
  fireEvent.click(jump);
  expect(screen.getByRole("tab", { name: "Questions (2)" })).toHaveAttribute(
    "aria-selected",
    "true",
  );
  const answer = screen.getByLabelText("Which data?");
  expect(answer).toHaveFocus();
  fireEvent.change(answer, { target: { value: "Census" } });
  screen.getByLabelText("Which year?").focus();
  fireEvent.click(jump);
  expect(answer).toHaveFocus();
  expect(answer).toHaveValue("Census");
  view.rerender(
    <MissionDetail mission={{ ...waiting, state: "completed" }} {...props} />,
  );
  expect(
    screen.queryByRole("button", { name: /Answer 2 questions/ }),
  ).toBeNull();
  expect(screen.queryByRole("textbox")).toBeNull();
  view.rerender(
    <MissionDetail
      mission={{ ...waiting, questions: questions.slice(0, 1) }}
      {...props}
    />,
  );
  expect(screen.queryByRole("button", { name: /Answer.*question/ })).toBeNull();
});
