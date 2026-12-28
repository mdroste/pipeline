import {
  fireEvent,
  render,
  renderHook,
  screen,
  waitFor,
} from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import ChangesPane from "./version-control/ChangesPane";
import HistoryPane from "./version-control/HistoryPane";
import ScheduleCard from "./tasks/ScheduleCard";
import ResearchActivity from "./ResearchActivity";
import Followups from "./research-programs/Followups";
import WaveDiagram from "./WaveDiagram";
import { StepMenuItems } from "./pipeline-editor/StepControls";
import WorkflowGalleryPage from "./WorkflowGalleryPage";
import LogLines from "./console/LogLines";
import NowView from "./review-run/NowView";
import { useStepStops } from "./review-run/StopStep";
import Jobs from "./research-studio/Jobs";
import ResizeHandle from "./ResizeHandle";
import SplitView from "./SplitView";
import { selectedStepId } from "../lib/workflowOverview";
import { selectValue } from "../test/selectHelpers";
import type { ChangedFile, RepositoryView } from "../lib/versionControlClient";
import type { RepositoryRemote } from "../lib/repositoryClient";
import type { Schedule } from "../lib/taskTypes";
import type { MergeConfig, StepConfig } from "../lib/workflowTypes";
import type { StepActions } from "./pipeline-editor/useStepActions";
import type { DisplayStage } from "../lib/progressStages";
import type { PipelineState } from "../lib/reviewRuntimeTypes";

const mocks = vi.hoisted(() => ({
  invoke: vi.fn(),
  openUrl: vi.fn(),
  confirm: vi.fn(),
  notify: vi.fn(),
  taskList: vi.fn(),
  updateSchedule: vi.fn(),
  deleteSchedule: vi.fn(),
  interruptTurn: vi.fn(),
}));
vi.mock("@tauri-apps/api/core", () => ({ invoke: mocks.invoke }));
vi.mock("@tauri-apps/plugin-shell", () => ({ open: mocks.openUrl }));
vi.mock("./DialogService", async (original) => ({
  ...(await original<typeof import("./DialogService")>()),
  confirmDialog: mocks.confirm,
  notify: mocks.notify,
}));
vi.mock("../lib/taskClient", () => ({
  taskClient: {
    list: mocks.taskList,
    updateSchedule: mocks.updateSchedule,
    deleteSchedule: mocks.deleteSchedule,
  },
}));
vi.mock("../lib/workbench/runtimeClient", () => ({
  runtimeClient: { interruptTurn: mocks.interruptTurn },
}));

const writeText = vi.fn(async (_text: string) => undefined);
beforeEach(() => {
  vi.clearAllMocks();
  mocks.invoke.mockReset();
  Object.assign(navigator, { clipboard: { writeText } });
});

/** The open menu's items, checked or not, in order. */
const entries = () =>
  Array.from(
    screen
      .getByRole("menu")
      .querySelectorAll<HTMLButtonElement>('[role^="menuitem"]'),
  );
const labelOf = (entry: HTMLElement) =>
  entry.querySelector("span > span")?.textContent;
const menuItems = () => entries().map(labelOf);
function item(name: string) {
  const found = entries().find((entry) => labelOf(entry) === name);
  if (!found) throw new Error(`The menu has no item named ${name}`);
  return found;
}
const choose = (name: string) => fireEvent.click(item(name));
const close = () =>
  fireEvent.keyDown(screen.getByRole("menu"), { key: "Escape" });

describe("version control", () => {
  const changed = (
    path: string,
    status: ChangedFile["status"],
  ): ChangedFile => ({
    path,
    oldPath: null,
    status,
    staged: false,
    unstaged: true,
    isDirectory: false,
    isSubmodule: false,
    nestedRepository: false,
    conflict: null,
  });
  const view = (
    files: ChangedFile[],
    operation: RepositoryView["operation"] = null,
  ) =>
    ({
      status: { branch: "main" },
      files,
      filesTruncated: false,
      largeFiles: [],
      largeFilesCutShort: false,
      operation,
      outsideConflicts: 0,
      identity: { name: "Ada", email: "ada@example.org" },
      canUndoCommit: false,
    }) as unknown as RepositoryView;
  let workspaces = 0;
  const pane = (
    files: ChangedFile[],
    operation?: RepositoryView["operation"],
  ) => {
    const props = {
      onAct: vi.fn(async () => true),
      onOpenFile: vi.fn(),
    };
    render(
      <ChangesPane
        workspaceId={`changes-${++workspaces}`}
        view={view(files, operation)}
        busy={false}
        stamp={0}
        message={{ summary: "", description: "" }}
        onMessage={vi.fn()}
        {...props}
      />,
    );
    return props;
  };
  const row = (path: string) =>
    screen
      .getAllByTitle(path)
      .find((name) => name.closest("li"))!
      .closest("li")!;

  beforeEach(() => {
    mocks.invoke.mockResolvedValue({ kind: "empty" });
  });

  it("gives a changed file its ⋯ items, a path to copy, and Include", async () => {
    const { onOpenFile } = pane([
      changed("src/clean.R", "modified"),
      changed("data/raw.csv", "untracked"),
    ]);
    expect(fireEvent.contextMenu(row("src/clean.R"))).toBe(false);
    expect(menuItems()).toEqual([
      "Open in Files",
      "Include in commit",
      "Copy path",
      "Discard changes…",
    ]);
    choose("Open in Files");
    expect(onOpenFile).toHaveBeenCalledWith("src/clean.R");

    fireEvent.contextMenu(row("data/raw.csv"));
    expect(menuItems()).toEqual([
      "Open in Files",
      "Include in commit",
      "Copy path",
      "Add to .gitignore",
      "Discard changes…",
    ]);
    expect(item("Include in commit")).toHaveAttribute("aria-checked", "true");
    choose("Include in commit");
    expect(
      screen.getByRole("checkbox", { name: "Include data/raw.csv" }),
    ).not.toBeChecked();
    fireEvent.contextMenu(row("data/raw.csv"));
    choose("Copy path");
    await waitFor(() => expect(writeText).toHaveBeenCalledWith("data/raw.csv"));

    // The ⋯ menu shows the same items in the same order.
    fireEvent.click(
      screen.getByRole("button", { name: "More actions for data/raw.csv" }),
    );
    expect(menuItems()).toEqual([
      "Open in Files",
      "Include in commit",
      "Copy path",
      "Add to .gitignore",
      "Discard changes…",
    ]);
  });

  it("offers a conflicted file the detail pane's choices", async () => {
    const { onAct } = pane([changed("paper.tex", "conflicted")], "merge");
    fireEvent.contextMenu(row("paper.tex"));
    expect(menuItems()).toEqual([
      "Open in Files",
      "Keep this branch’s version…",
      "Keep incoming version…",
      "I fixed this file",
      "Copy path",
    ]);
    choose("I fixed this file");
    await waitFor(() =>
      expect(onAct).toHaveBeenCalledWith({
        kind: "resolve",
        path: "paper.tex",
        choice: "edited",
      }),
    );
  });

  it("copies a commit's SHA and full message, and opens it on the remote", async () => {
    const sha = "c".repeat(40);
    const message = "Fix the sample\n\nDrops duplicate rows.";
    mocks.invoke.mockImplementation(async (command: string) => {
      if (command === "workbench_version_control_history")
        return {
          commits: [
            {
              sha,
              author: "Ada",
              date: "2026-10-01T10:00:00Z",
              subject: "Fix the sample",
              isMerge: false,
              refs: [],
              unpushed: false,
            },
          ],
          hasMore: false,
        };
      if (command === "workbench_version_control_commit")
        return {
          sha,
          author: "Ada",
          date: "2026-10-01T10:00:00Z",
          message,
          files: [],
          filesTruncated: false,
        };
      return { kind: "empty" };
    });
    const remote: RepositoryRemote = {
      name: "origin",
      host: "github.com",
      owner: "ada",
      repo: "wages",
      provider: "github",
      webUrl: "https://github.com/ada/wages",
    };
    render(<HistoryPane workspaceId="history" remote={remote} stamp={0} />);
    const commit = await screen.findByRole("button", {
      name: /^Fix the sample/,
    });
    fireEvent.contextMenu(commit);
    expect(menuItems()).toEqual([
      "Show changes",
      "Copy commit SHA",
      "Copy commit message",
      "Open on GitHub",
    ]);
    choose("Copy commit SHA");
    await waitFor(() => expect(writeText).toHaveBeenCalledWith(sha));
    fireEvent.contextMenu(commit);
    choose("Copy commit message");
    await waitFor(() => expect(writeText).toHaveBeenCalledWith(message));
    fireEvent.contextMenu(commit);
    choose("Open on GitHub");
    expect(mocks.openUrl).toHaveBeenCalledWith(
      `https://github.com/ada/wages/commit/${sha}`,
    );
  });
});

describe("automations and activity", () => {
  const schedule: Schedule = {
    id: "weekly",
    revision: 4,
    name: "Weekly review",
    enabled: true,
    chain: {
      schemaVersion: 1,
      name: "Weekly review",
      description: "",
      limits: { maxActions: 64, deadlineHours: 168, actionTimeoutSecs: 7200 },
      steps: [],
    },
    scope: {
      sessionId: "conversation",
      workspaceId: "project",
      runtimeRoot: "/project",
      profiles: {},
      checks: {},
    },
    trigger: { kind: "interval", seconds: 3600, anchor: 0 },
    nextDueAt: 1000,
  };

  it("shows a schedule's ⋯ items on right-click", async () => {
    mocks.updateSchedule.mockResolvedValue(schedule);
    const onUpdated = vi.fn();
    render(
      <ScheduleCard
        schedule={schedule}
        onUpdated={onUpdated}
        onError={vi.fn()}
      />,
    );
    const expected = [
      "Run now",
      "Past runs",
      "Use current conversation settings",
      "Delete schedule…",
    ];
    fireEvent.click(
      screen.getByRole("button", { name: "Actions for Weekly review" }),
    );
    expect(menuItems()).toEqual(expected);
    close();
    fireEvent.contextMenu(
      screen.getByRole("heading", { name: "Weekly review" }),
    );
    expect(menuItems()).toEqual(expected);
    choose("Use current conversation settings");
    await waitFor(() => expect(onUpdated).toHaveBeenCalledOnce());
    expect(mocks.updateSchedule).toHaveBeenCalledWith(
      schedule,
      true,
      null,
      true,
    );
  });

  it("opens or stops a running turn from its Activity row", async () => {
    mocks.taskList.mockResolvedValue([]);
    mocks.interruptTurn.mockResolvedValue(undefined);
    mocks.invoke.mockImplementation(async (command: string) =>
      command === "list_runs" || command === "automation_list"
        ? []
        : {
            turns: [
              {
                sessionId: "session",
                title: "Working conversation",
                threadId: "thread",
                turnId: "turn",
                state: "running",
              },
            ],
            jobs: [],
            pendingRequests: [],
          },
    );
    const onSession = vi.fn();
    render(
      <ResearchActivity
        onSession={onSession}
        onProject={vi.fn()}
        onTasks={vi.fn()}
        onReview={vi.fn()}
      />,
    );
    const title = await screen.findByText("Working conversation");
    fireEvent.contextMenu(title);
    expect(menuItems()).toEqual(["Open", "Stop response"]);
    choose("Open");
    expect(onSession).toHaveBeenCalledWith("session");
    fireEvent.contextMenu(title);
    choose("Stop response");
    expect(mocks.interruptTurn).toHaveBeenCalledWith("thread", "turn");
  });

  it("gives a queued follow-up its buttons on right-click", async () => {
    const followup = {
      id: "next",
      position: 0,
      revision: 3,
      request: {
        text: "Check the robustness table",
        model: null,
        effort: null,
        binding: { runtimeRoot: "/project" },
        context: { items: [] },
        turnBudget: 1,
      },
      state: "queued",
      fingerprint: "f",
      result: null,
    };
    mocks.invoke.mockImplementation(
      async (_command: string, args?: { action?: { action: string } }) =>
        args?.action?.action === "list" ? [followup] : {},
    );
    render(
      <Followups
        sessionId="session"
        active={false}
        model=""
        effort=""
        onError={vi.fn()}
        onRefresh={vi.fn(async () => undefined)}
        onBranch={vi.fn(async () => undefined)}
      />,
    );
    const text = await screen.findByText("Check the robustness table");
    fireEvent.contextMenu(text);
    expect(menuItems()).toEqual([
      "Review current context",
      "Run next",
      "Copy to next draft",
      "Copy message",
      "Move up",
      "Move down",
      "Remove from queue",
    ]);
    choose("Move up");
    await waitFor(() =>
      expect(mocks.invoke).toHaveBeenCalledWith("workbench_followups", {
        sessionId: "session",
        action: { action: "control", id: "next", revision: 3, control: "up" },
      }),
    );
  });
});

describe("workflows", () => {
  const step = (overrides: Partial<StepConfig> & { id: string }) =>
    ({
      label: overrides.id,
      prompt: "",
      enabled: true,
      phase: "parallel",
      tools: [],
      agents: [],
      context: { include: [] },
      ...overrides,
    }) as StepConfig;
  const merge: MergeConfig = { enabled: true, prompt: "", agents: [] };

  it("gives a step card the Step actions items on right-click", () => {
    const steps = [
      step({ id: "technical", label: "Technical" }),
      step({ id: "consolidate", label: "Consolidate", phase: "sequential" }),
      step({ id: "validate", label: "Validate", phase: "sequential" }),
    ];
    const actions = {
      updateStepEnabled: vi.fn(),
      moveSequentialStep: vi.fn(),
      removeStep: vi.fn(),
    } as unknown as StepActions;
    const onSelect = vi.fn();
    render(
      <WaveDiagram
        steps={steps}
        merge={merge}
        selectedId={null}
        onSelect={onSelect}
        stepMenu={(id) => {
          const target = steps.find(
            (candidate) => candidate.id === selectedStepId(id),
          );
          return target ? (
            <StepMenuItems
              step={target}
              steps={steps}
              actions={actions}
              onOpen={() => onSelect(id)}
            />
          ) : null;
        }}
      />,
    );
    fireEvent.contextMenu(screen.getByRole("button", { name: "Consolidate" }));
    expect(menuItems()).toEqual([
      "Open step",
      "Enabled",
      "Move up",
      "Move down",
      "Remove step",
    ]);
    expect(item("Move up")).toBeDisabled();
    choose("Move down");
    expect(actions.moveSequentialStep).toHaveBeenCalledWith("consolidate", 1);

    fireEvent.contextMenu(screen.getByRole("button", { name: "Technical" }));
    expect(menuItems()).toEqual(["Open step", "Enabled", "Remove step"]);
    choose("Enabled");
    expect(actions.updateStepEnabled).toHaveBeenCalledWith("technical", false);
    fireEvent.contextMenu(screen.getByRole("button", { name: "Technical" }));
    choose("Remove step");
    expect(actions.removeStep).toHaveBeenCalledWith("technical");

    // Preparation has no step actions, so it gets no menu.
    fireEvent.contextMenu(screen.getByRole("button", { name: "Extract" }));
    expect(screen.queryByRole("menu")).toBeNull();
  });

  it("adds a gallery workflow from its card's right-click menu", async () => {
    mocks.invoke.mockImplementation(async (command: string) =>
      command === "list_profiles" ? [] : new Promise(() => undefined),
    );
    render(<WorkflowGalleryPage onInstalled={vi.fn()} />);
    const card = (
      await screen.findByRole("heading", { name: "Revision Response Check" })
    ).closest("article")!;
    fireEvent.contextMenu(card);
    expect(menuItems()).toEqual(["Add workflow"]);
    choose("Add workflow");
    await waitFor(() =>
      expect(mocks.invoke).toHaveBeenCalledWith(
        "create_profile",
        expect.anything(),
      ),
    );
  });
});

describe("logs, steps and jobs", () => {
  it("copies a log line or all of them", async () => {
    const line = (text: string) => ({
      line: text,
      session: null,
      label: null,
      level: "info",
      t: 0,
    });
    render(
      <LogLines
        lines={[line("Extracting text"), line("Wave 1 started")]}
        timestamps={false}
        copyText={vi.fn()}
        allText={() => "Extracting text\nWave 1 started"}
      />,
    );
    fireEvent.contextMenu(screen.getByText("Wave 1 started"));
    expect(menuItems()).toEqual(["Copy line", "Copy all lines"]);
    choose("Copy line");
    await waitFor(() =>
      expect(writeText).toHaveBeenCalledWith("Wave 1 started"),
    );
    expect(mocks.notify).toHaveBeenCalledWith("Copied line.", "success");
    fireEvent.contextMenu(screen.getByText("Extracting text"));
    choose("Copy all lines");
    await waitFor(() =>
      expect(writeText).toHaveBeenCalledWith("Extracting text\nWave 1 started"),
    );
  });

  it("opens or stops a running step from the Now view", () => {
    mocks.invoke.mockResolvedValue(undefined);
    const stages: DisplayStage[] = [
      {
        id: "wave",
        kind: "dispatching",
        label: "Parallel agent wave",
        status: "active",
        subitems: [
          { key: "a", label: "Technical", status: "running", passKey: "p-a" },
          { key: "b", label: "Empirical", status: "running", passKey: "p-b" },
        ],
      },
    ];
    const onSelect = vi.fn();
    const { result } = renderHook(() => useStepStops("run", true));
    render(
      <NowView
        stopFor={result.current}
        state={{ kind: "dispatching", passes: {} } as PipelineState}
        cancelled={false}
        stages={stages}
        runElapsed={null}
        active
        passTimes={{}}
        latest={{ byPass: new Map(), byStage: new Map() }}
        providers={new Map()}
        reviewRouting={null}
        onSelect={onSelect}
      />,
    );
    const row = screen.getByRole("button", { name: /Empirical/ });
    fireEvent.contextMenu(row);
    expect(menuItems()).toEqual(["Open this step", "Stop step"]);
    choose("Open this step");
    expect(onSelect).toHaveBeenCalledWith({ kind: "pass", key: "p-b" });
    fireEvent.contextMenu(row);
    choose("Stop step");
    expect(mocks.invoke).toHaveBeenCalledWith("cancel_pass", {
      passKey: "p-b",
      runKey: "run",
    });
  });

  it("gives a local job its buttons and its command to copy", async () => {
    mocks.invoke.mockImplementation(async (command: string) =>
      command === "workbench_list_jobs"
        ? [
            {
              execution: {
                id: "job-1",
                command: ["Rscript", "clean.R"],
                adapter: "r",
                inputManifest: {},
                outputManifest: {},
                validation: {},
              },
              state: "running",
              owner: "detached",
              durationSeconds: 4,
              canReconcile: false,
              resource: "project",
            },
          ]
        : undefined,
    );
    render(<Jobs workspaceId="project" onCompleted={vi.fn()} />);
    const command = await screen.findByText("Rscript clean.R");
    fireEvent.contextMenu(command);
    expect(menuItems()).toEqual(["Show log", "Stop job", "Copy command"]);
    choose("Copy command");
    await waitFor(() =>
      expect(writeText).toHaveBeenCalledWith("Rscript clean.R"),
    );
    fireEvent.contextMenu(command);
    choose("Stop job");
    await waitFor(() =>
      expect(mocks.invoke).toHaveBeenCalledWith("workbench_cancel_execution", {
        request: { executionId: "job-1" },
      }),
    );
  });
});

describe("resize handles and split view", () => {
  it("resets a pane or asks for its size", () => {
    const onResize = vi.fn();
    render(
      <div>
        <div>
          <ResizeHandle
            label="Resize sidebar"
            min={100}
            max={500}
            currentWidth={200}
            defaultWidth={300}
            onResize={onResize}
          />
        </div>
      </div>,
    );
    const handle = screen.getByRole("separator", { name: "Resize sidebar" });
    fireEvent.contextMenu(handle);
    expect(menuItems()).toEqual(["Reset size", "Set size…"]);
    choose("Reset size");
    expect(onResize).toHaveBeenCalledWith(300);
    fireEvent.keyDown(handle, { key: "F10", shiftKey: true });
    choose("Set size…");
    expect(
      screen.getByRole("dialog", { name: "Resize sidebar" }),
    ).toBeVisible();
  });

  it("arranges a split view from its toolbar's right-click menu", () => {
    render(
      <SplitView
        first={<p>Draft</p>}
        second={<p>Rendered</p>}
        firstLabel="Source"
        secondLabel="Preview"
        storageKey="split-menu-test"
      />,
    );
    fireEvent.contextMenu(
      screen.getByRole("group", { name: "Source and Preview layout" }),
    );
    expect(menuItems()).toEqual([
      "Automatic",
      "Side by side",
      "Stacked",
      "Source",
      "Preview",
    ]);
    expect(item("Automatic")).toHaveAttribute("aria-checked", "true");
    choose("Stacked");
    expect(
      selectValue(screen.getByRole("combobox", { name: "Pane arrangement" })),
    ).toBe("vertical");
  });
});
