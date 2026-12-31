import {
  act,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@testing-library/react";
import { choose } from "./selectTesting";
import { beforeEach, expect, it, vi } from "vitest";
import { useState } from "react";
import Builder from "./Builder";
import Detail from "./Detail";
import NewAutomation from "./NewAutomation";
import OutlineEditor from "./OutlineEditor";
import PaperInput from "./PaperInput";
import { Timing } from "./Timing";
import { template } from "../../lib/taskTemplates";
import { taskClient } from "../../lib/taskClient";
import { router } from "../../lib/router";
import type { Chain, TaskRun, Trigger } from "../../lib/taskTypes";
const mocks = vi.hoisted(() => ({ invoke: vi.fn(), open: vi.fn() }));
vi.mock("@tauri-apps/api/core", () => ({ invoke: mocks.invoke }));
vi.mock("@tauri-apps/plugin-dialog", () => ({ open: mocks.open }));
const savedChain = template("prompt", "Saved instructions", "auto");
const run: TaskRun = {
  id: "run",
  name: "My automation",
  revision: 8,
  state: "draft",
  reason: null,
  createdAt: 1,
  updatedAt: 2,
  dueAt: 1794420000,
  deadlineAt: 9999999999,
  sessionId: "chat-id",
  scheduleId: null,
  chain: savedChain,
  scope: {
    sessionId: "chat-id",
    conversationTitle: "My paper",
    projectName: "Economics",
    workspaceId: "project-id",
    runtimeRoot: "C:/research",
    profiles: {},
    checks: {},
  },
  inputs: {
    __trigger: {
      kind: "calendar",
      timezone: "America/New_York",
      hour: 9,
      minute: 0,
      weekdays: [0],
    },
  },
  progress: { actions: 0, receipts: {}, outputs: {}, limitReached: false },
};
beforeEach(() => {
  localStorage.clear();
  mocks.invoke.mockReset();
  mocks.open.mockReset();
  mocks.invoke.mockImplementation(async (command, args) => {
    if (command === "list_profiles")
      return [{ id: "auto", name: "Automatic Paper Review" }];
    if (command === "task_sessions")
      return [{ id: "chat-id", title: "My paper", workspaceName: "Economics" }];
    if (command === "task_saved_chains")
      return [{ id: "saved", chain: savedChain }];
    if (command === "task_validate_chain") return JSON.parse(args.json);
    if (command === "task_save_chain") return "saved";
    if (command === "task_preview_times" || command === "task_events")
      return [];
    if (command === "task_control")
      return { ...run, revision: 9, state: "queued" };
    if (command === "task_validate_input_file")
      return {
        root: "C:/research",
        path: "papers/draft.pdf",
        name: "draft.pdf",
      };
    if (command === "task_input_files")
      return {
        directory: "",
        entries: [
          { path: "papers/draft.pdf", name: "draft.pdf", kind: "file" },
        ],
        truncated: false,
      };
    throw new Error(`Unexpected ${command}`);
  });
});
it("restores edited structures, names, quick fields, and timing per type", async () => {
  render(
    <NewAutomation
      initialSessionId="chat-id"
      skipChooser
      onStarted={vi.fn()}
      onMissionStarted={vi.fn()}
      onDiscoveryStarted={vi.fn()}
      onDirtyChange={vi.fn()}
      onClose={vi.fn()}
    />,
  );
  const type = (name: string) => {
    fireEvent.click(screen.getByRole("button", { name: "Change type" }));
    fireEvent.click(screen.getByRole("button", { name }));
  };
  await screen.findByText("Automatic Paper Review");
  fireEvent.change(screen.getByLabelText("Idea or instructions"), {
    target: { value: "My idea" },
  });
  fireEvent.change(screen.getByLabelText("Automation name"), {
    target: { value: "My revised paper" },
  });
  fireEvent.click(screen.getByRole("radio", { name: "Repeat" }));
  fireEvent.click(screen.getByRole("radio", { name: "Weekly" }));
  const limit = screen.getByLabelText("Maximum actions");
  fireEvent.change(limit, { target: { value: "80" } });
  fireEvent.blur(limit);
  type("Follow up");
  fireEvent.change(screen.getByLabelText("What should happen next?"), {
    target: { value: "My follow-up" },
  });
  type("Review and revise");
  expect(screen.getByLabelText("Automation name")).toHaveValue(
    "My revised paper",
  );
  expect(screen.getByLabelText("Maximum actions")).toHaveValue(80);
  expect(screen.getByRole("radio", { name: "Repeat" })).toBeChecked();
  expect(screen.getByRole("radio", { name: "Weekly" })).toBeChecked();
  expect(screen.getByLabelText("Automation definition").textContent).toContain(
    "My idea",
  );
  // A changed limit made the steps the researcher's own.
  expect(screen.queryByLabelText("Idea or instructions")).toBeNull();
  expect(screen.getByText(/^Steps \(/).closest("details")).toHaveProperty(
    "open",
    true,
  );
  type("Follow up");
  expect(screen.getByLabelText("What should happen next?")).toHaveValue(
    "My follow-up",
  );
});
it("saves an edited copy of a saved template as a template", async () => {
  render(
    <NewAutomation
      initialSessionId="chat-id"
      onStarted={vi.fn()}
      onMissionStarted={vi.fn()}
      onDiscoveryStarted={vi.fn()}
      onDirtyChange={vi.fn()}
      onClose={vi.fn()}
    />,
  );
  await choose(
    await screen.findByRole("combobox", { name: "Use a saved template" }),
    savedChain.name,
  );
  fireEvent.change(screen.getByLabelText("Automation name"), {
    target: { value: "My saved version" },
  });
  const save = screen.getByRole("button", {
    name: "Save as template",
    hidden: true,
  });
  expect(save.closest("details")).toHaveTextContent("Template and definition");
  fireEvent.click(save);
  await waitFor(() =>
    expect(mocks.invoke).toHaveBeenCalledWith("task_save_chain", {
      chain: expect.objectContaining({ name: "My saved version" }),
    }),
  );
  expect(
    await screen.findByText("Saved “My saved version” as a template."),
  ).toBeVisible();
});
it("shows scope and local readiness without silently enabling background mode", async () => {
  const setup = vi.fn();
  render(
    <Detail
      run={run}
      background={false}
      onBackgroundSetup={setup}
      onUpdated={vi.fn()}
      onClose={vi.fn()}
    />,
  );
  expect(screen.getByText("My paper")).toBeVisible();
  expect(screen.getByText("Economics")).toBeVisible();
  expect(
    screen.getByText("Pipeline must stay running and this computer awake."),
  ).toBeVisible();
  expect(
    screen.getByText(/Keep running when the window closes: Off/),
  ).toBeVisible();
  fireEvent.click(screen.getByRole("button", { name: "Turn on" }));
  expect(setup).toHaveBeenCalledOnce();
  expect(
    mocks.invoke.mock.calls.some(([name]) => name === "task_background"),
  ).toBe(false);
});
it("previews the exact unfinished actions before retry and preserves the revision", async () => {
  const receipt = {
    address: "action",
    stepId: "action",
    label: "Revise paper",
    state: "unknown",
    operation: "op",
    startedAt: 1,
    finishedAt: null,
    wakeAt: null,
    error: null,
    output: null,
  };
  render(
    <Detail
      run={{
        ...run,
        state: "attention",
        progress: { ...run.progress, receipts: { action: receipt } },
      }}
      onUpdated={vi.fn()}
      onClose={vi.fn()}
    />,
  );
  fireEvent.click(
    screen.getByRole("button", { name: "More recovery options" }),
  );
  fireEvent.click(
    await screen.findByRole("menuitem", { name: "Retry unfinished steps…" }),
  );
  expect(
    mocks.invoke.mock.calls.some(([name]) => name === "task_control"),
  ).toBe(false);
  expect(screen.getByLabelText("Retry preview")).toHaveTextContent(
    "Revise paper",
  );
  fireEvent.click(
    screen.getByRole("button", { name: "Retry unfinished steps" }),
  );
  await waitFor(() =>
    expect(mocks.invoke).toHaveBeenCalledWith("task_control", {
      id: "run",
      revision: 8,
      action: "retry",
    }),
  );
});
it("opens a review result from its readable label", async () => {
  const navigate = vi.spyOn(router, "navigate").mockResolvedValue(true);
  const receipt = {
    address: "review",
    stepId: "review",
    label: "Review revised paper",
    state: "completed",
    operation: "op",
    startedAt: 1,
    finishedAt: 2,
    wakeAt: null,
    error: null,
    output: { runId: "review-id", complete: true, highPriorityCount: 2 },
  };
  render(
    <Detail
      run={{
        ...run,
        state: "finished",
        progress: { ...run.progress, receipts: { review: receipt } },
      }}
      onUpdated={vi.fn()}
      onClose={vi.fn()}
    />,
  );
  fireEvent.click(
    screen.getByRole("button", { name: "Open review · Review revised paper" }),
  );
  expect(navigate).toHaveBeenCalledWith({
    page: "history",
    runId: "review-id",
  });
  navigate.mockRestore();
});
it("selects a project paper and validates a native Browse choice inline", async () => {
  const validity = vi.fn();
  function Harness() {
    const [value, setValue] = useState("");
    return (
      <PaperInput
        sessionId="chat-id"
        value={value}
        onChange={setValue}
        onValidChange={validity}
      />
    );
  }
  render(<Harness />);
  fireEvent.click(
    screen.getByRole("button", { name: "Choose from project files" }),
  );
  fireEvent.click(await screen.findByRole("button", { name: "draft.pdf" }));
  await screen.findByText(/papers\/draft\.pdf/);
  expect(screen.queryByText(/saved as Markdown/)).toBeNull();
  expect(validity).toHaveBeenLastCalledWith(true);
  mocks.open.mockResolvedValue("C:/outside.pdf");
  const validate = vi
    .spyOn(taskClient, "validateInputFile")
    .mockRejectedValue("Choose a file inside this conversation’s folder.");
  fireEvent.click(screen.getByRole("button", { name: "Browse…" }));
  expect(await screen.findByRole("alert")).toHaveTextContent(
    "inside this conversation",
  );
  expect(validity).toHaveBeenLastCalledWith(false);
  validate.mockRestore();
});
it("keeps a paper chosen with Browse as its path inside the folder", async () => {
  mocks.open.mockResolvedValue("/project/papers/main.tex");
  const validate = vi.spyOn(taskClient, "validateInputFile").mockResolvedValue({
    root: "/project",
    path: "papers/main.tex",
    name: "main.tex",
  });
  const changed = vi.fn();
  function Harness() {
    const [value, setValue] = useState("");
    return (
      <PaperInput
        sessionId="chat-id"
        value={value}
        onChange={(path) => {
          changed(path);
          setValue(path);
        }}
        onValidChange={vi.fn()}
      />
    );
  }
  render(<Harness />);
  fireEvent.click(screen.getByRole("button", { name: "Browse…" }));
  await waitFor(() =>
    expect(changed).toHaveBeenLastCalledWith("papers/main.tex"),
  );
  await waitFor(() =>
    expect(validate).toHaveBeenLastCalledWith("chat-id", "papers/main.tex"),
  );
  expect(changed).toHaveBeenCalledTimes(2);
  validate.mockRestore();
});
it("ignores stale file validation after switching conversation", async () => {
  let resolve!: (value: { root: string; path: string; name: string }) => void;
  const validate = vi
    .spyOn(taskClient, "validateInputFile")
    .mockImplementationOnce(
      () =>
        new Promise((done) => {
          resolve = done;
        }),
    )
    .mockRejectedValueOnce("Missing in this conversation");
  const valid = vi.fn();
  const { rerender } = render(
    <PaperInput
      sessionId="one"
      value="draft.pdf"
      onChange={vi.fn()}
      onValidChange={valid}
    />,
  );
  rerender(
    <PaperInput
      sessionId="two"
      value="draft.pdf"
      onChange={vi.fn()}
      onValidChange={valid}
    />,
  );
  await screen.findByRole("alert");
  await act(async () =>
    resolve({ root: "old", path: "draft.pdf", name: "draft.pdf" }),
  );
  expect(valid).toHaveBeenLastCalledWith(false);
  expect(screen.queryByText("old")).toBeNull();
  validate.mockRestore();
});

it("saves a project-file selection in the draft without reporting it unsaved", async () => {
  const dirty = vi.fn();
  render(
    <Builder
      initialSessionId="chat-id"
      onDirtyChange={dirty}
      onChooseType={vi.fn()}
      onStarted={vi.fn()}
      onClose={vi.fn()}
    />,
  );
  await screen.findByText("Automatic Paper Review");
  fireEvent.click(screen.getByText("Start from an existing paper"));
  fireEvent.click(
    screen.getByRole("button", { name: "Choose from project files" }),
  );
  fireEvent.click(await screen.findByRole("button", { name: "draft.pdf" }));
  await waitFor(() =>
    expect(screen.getByRole("button", { name: "Check setup" })).toBeEnabled(),
  );
  expect(
    JSON.parse(localStorage.getItem("pipeline.automation.review.draft.v1")!)
      .path,
  ).toBe("papers/draft.pdf");
  expect(dirty).not.toHaveBeenCalledWith(true);
});

it("says at set-up when a paper is too long for a revision to include", async () => {
  mocks.invoke.mockImplementation(async (command, args) => {
    if (command === "list_profiles")
      return [{ id: "auto", name: "Automatic Paper Review" }];
    if (command === "task_sessions")
      return [{ id: "chat-id", title: "My paper", workspaceName: "Economics" }];
    if (command === "task_saved_chains" || command === "task_preview_times")
      return [];
    if (command === "task_validate_chain") return JSON.parse(args.json);
    if (command === "task_validate_input_file")
      return {
        root: "/research",
        path: "long.md",
        name: "long.md",
        textTooLong: true,
      };
    throw new Error(`Unexpected ${command}`);
  });
  render(
    <Builder
      initialSessionId="chat-id"
      initialKind="review"
      initialPath="long.md"
      onChooseType={vi.fn()}
      onStarted={vi.fn()}
      onClose={vi.fn()}
    />,
  );
  await screen.findByText("Automatic Paper Review");
  await screen.findByText("long.md");
  const review = screen.getByRole("button", { name: "Check setup" });
  const prepared = () =>
    mocks.invoke.mock.calls.some(([name]) => name === "task_prepare");
  fireEvent.click(review);
  expect(await screen.findByRole("alert")).toHaveTextContent(
    "This paper is longer than the 20,000 words or so that a revision can include.",
  );
  expect(prepared()).toBe(false);
  // One review never revises, so the length does not matter.
  const reviews = screen.getByLabelText("Maximum reviews");
  fireEvent.change(reviews, { target: { value: "1" } });
  fireEvent.blur(reviews);
  fireEvent.click(review);
  await waitFor(() => expect(prepared()).toBe(true));
});

it("explains the context replacement before applying it", async () => {
  render(
    <Detail
      run={{ ...run, state: "attention" }}
      onUpdated={vi.fn()}
      onClose={vi.fn()}
    />,
  );
  fireEvent.click(
    screen.getByRole("button", { name: "More recovery options" }),
  );
  fireEvent.click(
    await screen.findByRole("menuitem", {
      name: "Use the conversation as it is now…",
    }),
  );
  expect(
    screen.getByLabelText("Conversation update preview"),
  ).toHaveTextContent("connection, folder, tools, permissions, and commands");
  expect(
    mocks.invoke.mock.calls.some(([name]) => name === "task_control"),
  ).toBe(false);
  fireEvent.click(
    screen.getByRole("button", { name: "Use the conversation as it is now" }),
  );
  await waitFor(() =>
    expect(mocks.invoke).toHaveBeenCalledWith("task_control", {
      id: "run",
      revision: 8,
      action: "refreshContext",
    }),
  );
});
it("applies calendar presets and converts interval units", async () => {
  const changed = vi.fn();
  function Harness() {
    const [value, setValue] = useState<Trigger>({ kind: "now" });
    return (
      <Timing
        value={value}
        onChange={(v) => {
          changed(v);
          setValue(v);
        }}
      />
    );
  }
  render(<Harness />);
  // The presets belong to Repeat, which starts from weekdays.
  expect(screen.getByRole("radio", { name: "Now" })).toBeChecked();
  expect(screen.queryByRole("radio", { name: "Weekdays" })).toBeNull();
  fireEvent.click(screen.getByRole("radio", { name: "Repeat" }));
  expect(changed).toHaveBeenLastCalledWith(
    expect.objectContaining({ kind: "calendar", weekdays: [0, 1, 2, 3, 4] }),
  );
  expect(screen.getByRole("radio", { name: "Weekdays" })).toBeChecked();
  fireEvent.change(screen.getByLabelText("Time of day"), {
    target: { value: "14:30" },
  });
  fireEvent.click(screen.getByRole("radio", { name: "Daily" }));
  expect(changed).toHaveBeenLastCalledWith(
    expect.objectContaining({
      weekdays: [0, 1, 2, 3, 4, 5, 6],
      hour: 14,
      minute: 30,
    }),
  );
  fireEvent.click(screen.getByRole("radio", { name: "Hourly" }));
  expect(screen.getByLabelText("Interval amount")).toHaveValue(1);
  await choose(screen.getByRole("combobox", { name: "Interval unit" }), "days");
  expect(changed).toHaveBeenLastCalledWith(
    expect.objectContaining({ kind: "interval", seconds: 86400 }),
  );
  // Still repeating, but no longer hourly.
  expect(screen.getByRole("radio", { name: "Repeat" })).toBeChecked();
  expect(screen.getByRole("radio", { name: "Hourly" })).not.toBeChecked();
  fireEvent.click(screen.getByRole("radio", { name: "Once" }));
  expect(changed).toHaveBeenLastCalledWith(
    expect.objectContaining({ kind: "once" }),
  );
  expect(screen.queryByRole("radio", { name: "Hourly" })).toBeNull();
});

it("explains a blocked preview and reveals and focuses the invalid field", async () => {
  render(
    <Builder
      initialSessionId="chat-id"
      onChooseType={vi.fn()}
      onStarted={vi.fn()}
      onClose={vi.fn()}
    />,
  );
  await screen.findByText("Automatic Paper Review");
  fireEvent.change(screen.getByLabelText("Automation name"), {
    target: { value: "" },
  });
  // Nothing is said about what is missing until the first attempt.
  const preview = screen.getByRole("button", { name: "Check setup" });
  expect(preview).toBeEnabled();
  expect(preview).not.toHaveAccessibleDescription();
  expect(screen.queryByText("Name the automation.")).toBeNull();
  fireEvent.click(preview);
  expect(screen.getByRole("alert")).toHaveTextContent("Name the automation.");
  expect(preview).toHaveAccessibleDescription("Name the automation.");
  await waitFor(() =>
    expect(screen.getByLabelText("Automation name")).toHaveFocus(),
  );
  expect(
    mocks.invoke.mock.calls.some(([name]) => name === "task_prepare"),
  ).toBe(false);
});

it("asks for a project conversation first and opens the fold around a missing paper", async () => {
  render(
    <Builder
      initialPath="missing.pdf"
      onChooseType={vi.fn()}
      onStarted={vi.fn()}
      onClose={vi.fn()}
    />,
  );
  await screen.findByText("Automatic Paper Review");
  const check = screen.getByRole("button", { name: "Check setup" });
  fireEvent.click(check);
  expect(
    screen.getByText("Choose a project conversation."),
  ).toBeInTheDocument();
  const conversation = screen.getByRole("combobox", {
    name: "Project conversation",
  });
  await waitFor(() => expect(conversation).toHaveFocus());
  expect(conversation).toHaveAccessibleDescription(
    "Choose a project conversation.",
  );
  const paper = screen
    .getByText("Start from an existing paper")
    .closest("details");
  expect(paper).toHaveProperty("open", false);
  const validate = vi
    .spyOn(taskClient, "validateInputFile")
    .mockRejectedValue("This file is missing.");
  await choose(conversation, "My paper · Economics");
  await screen.findByText("This file is missing.");
  fireEvent.click(check);
  await waitFor(() => expect(paper).toHaveProperty("open", true));
  expect(
    screen.getByText(
      "Choose an available paper in this conversation’s project.",
    ),
  ).toBeInTheDocument();
  expect(
    screen.getByRole("button", { name: "Choose from project files" }),
  ).toHaveFocus();
  validate.mockRestore();
});

it("explains invalid named inputs in plain words and opens the field", async () => {
  render(
    <Builder
      initialSessionId="chat-id"
      initialKind="prompt"
      onChooseType={vi.fn()}
      onStarted={vi.fn()}
      onClose={vi.fn()}
    />,
  );
  await waitFor(() =>
    expect(
      screen.getByRole("combobox", { name: "Project conversation" }),
    ).toHaveAttribute("data-value", "chat-id"),
  );
  fireEvent.change(screen.getByLabelText("What should happen next?"), {
    target: { value: "Summarize the draft" },
  });
  // Named inputs appear only for a definition whose steps read one.
  expect(screen.queryByLabelText("Named inputs")).toBeNull();
  const definition = {
    schemaVersion: 1,
    name: "Snapshot the paper",
    description: "",
    steps: [
      {
        id: "save",
        label: "Save the paper",
        kind: "snapshot",
        input: { kind: "input", key: "paper" },
        filename: "paper.md",
      },
    ],
    limits: { maxActions: 20, deadlineHours: 24, actionTimeoutSecs: 600 },
  };
  fireEvent.change(screen.getByLabelText("Definition file"), {
    target: {
      files: [
        new File([JSON.stringify(definition)], "paper.json", {
          type: "application/json",
        }),
      ],
    },
  });
  fireEvent.change(await screen.findByLabelText("Named inputs"), {
    target: { value: "{paper: draft.pdf" },
  });
  mocks.invoke.mockClear();
  fireEvent.click(screen.getByRole("button", { name: "Check setup" }));
  await waitFor(() =>
    expect(screen.getByLabelText("Named inputs")).toHaveFocus(),
  );
  // The closed Advanced disclosure opens to show the field.
  expect(
    screen.getByLabelText("Named inputs").closest("details"),
  ).toHaveProperty("open", true);
  expect(screen.getByRole("alert")).toHaveTextContent(
    'Named inputs must be a JSON object, for example {"paper": "draft.pdf"}.',
  );
  expect(screen.queryByText(/SyntaxError|JSON Parse/)).toBeNull();
  expect(screen.queryByRole("link", { name: "Report this" })).toBeNull();
  expect(
    mocks.invoke.mock.calls.some(
      ([name]) => name === "task_validate_chain" || name === "task_prepare",
    ),
  ).toBe(false);
});

it("says an imported automation file is too large without internal terms", async () => {
  render(
    <Builder
      initialSessionId="chat-id"
      onChooseType={vi.fn()}
      onStarted={vi.fn()}
      onClose={vi.fn()}
    />,
  );
  await screen.findByText("Automatic Paper Review");
  const file = new File(["{}"], "big.json", { type: "application/json" });
  Object.defineProperty(file, "size", { value: 300_000 });
  fireEvent.change(screen.getByLabelText("Definition file"), {
    target: { files: [file] },
  });
  expect(screen.getByRole("alert")).toHaveTextContent(
    "This automation file is larger than 256 KB.",
  );
  expect(screen.queryByText(/Chain|KiB/)).toBeNull();
  expect(screen.queryByRole("link", { name: "Report this" })).toBeNull();
});

it("asks for the inputs an imported automation’s prompts read", async () => {
  render(
    <Builder
      initialSessionId="chat-id"
      initialKind="prompt"
      onChooseType={vi.fn()}
      onStarted={vi.fn()}
      onClose={vi.fn()}
    />,
  );
  await waitFor(() =>
    expect(
      screen.getByRole("combobox", { name: "Project conversation" }),
    ).toHaveAttribute("data-value", "chat-id"),
  );
  const definition = {
    schemaVersion: 1,
    name: "New work",
    description: "",
    steps: [
      { id: "wait", label: "Wait", kind: "input", prompt: "Ready?" },
      {
        id: "ask",
        label: "Ask",
        kind: "workspace",
        prompt: "Summarise new work on {{input:topic}}",
      },
    ],
    limits: { maxActions: 20, deadlineHours: 24, actionTimeoutSecs: 600 },
  };
  fireEvent.change(screen.getByLabelText("Definition file"), {
    target: {
      files: [
        new File([JSON.stringify(definition)], "work.json", {
          type: "application/json",
        }),
      ],
    },
  });
  const field = await screen.findByLabelText("Named inputs");
  expect(JSON.parse((field as HTMLTextAreaElement).value)).toEqual({
    topic: "",
  });
  mocks.invoke.mockClear();
  const review = screen.getByRole("button", { name: "Check setup" });
  fireEvent.click(review);
  expect(await screen.findByRole("alert")).toHaveTextContent(
    "Add a value for “topic” under Named inputs.",
  );
  expect(
    mocks.invoke.mock.calls.some(([name]) => name === "task_prepare"),
  ).toBe(false);
  fireEvent.change(field, { target: { value: '{"topic": "monopsony"}' } });
  fireEvent.click(review);
  await waitFor(() =>
    expect(mocks.invoke).toHaveBeenCalledWith("task_prepare", {
      request: expect.objectContaining({ inputs: { topic: "monopsony" } }),
    }),
  );
});
it("takes a value for a tested input and starts without one the steps can do without", async () => {
  render(
    <Builder
      initialSessionId="chat-id"
      initialKind="prompt"
      onChooseType={vi.fn()}
      onStarted={vi.fn()}
      onClose={vi.fn()}
    />,
  );
  await waitFor(() =>
    expect(
      screen.getByRole("combobox", { name: "Project conversation" }),
    ).toHaveAttribute("data-value", "chat-id"),
  );
  const onlyIf = (key: string) => ({
    id: key,
    label: "Only if",
    kind: "if",
    condition: { op: "exists", value: { kind: "input", key } },
    thenSteps: [
      {
        id: `${key}-read`,
        label: "Read",
        kind: "workspace",
        prompt: `Start with {{input:${key}}}`,
      },
    ],
  });
  const definition = {
    schemaVersion: 1,
    name: "Read the paper",
    description: "",
    steps: [
      onlyIf("paper"),
      onlyIf("notes"),
      {
        id: "ask",
        label: "Ask",
        kind: "workspace",
        prompt: "Summarise {{input:paper}}",
      },
    ],
    limits: { maxActions: 20, deadlineHours: 24, actionTimeoutSecs: 600 },
  };
  fireEvent.change(screen.getByLabelText("Definition file"), {
    target: {
      files: [
        new File([JSON.stringify(definition)], "paper.json", {
          type: "application/json",
        }),
      ],
    },
  });
  const field = await screen.findByLabelText("Named inputs");
  expect(JSON.parse((field as HTMLTextAreaElement).value)).toEqual({
    notes: "",
    paper: "",
  });
  const review = screen.getByRole("button", { name: "Check setup" });
  fireEvent.click(review);
  expect(await screen.findByRole("alert")).toHaveTextContent(
    "Add a value for “paper” under Named inputs.",
  );
  fireEvent.change(field, {
    target: { value: '{"notes": "", "paper": "draft.pdf"}' },
  });
  fireEvent.click(review);
  // The blank one is left out: sent as "", its test would find a value.
  await waitFor(() =>
    expect(mocks.invoke).toHaveBeenCalledWith("task_prepare", {
      request: expect.objectContaining({ inputs: { paper: "draft.pdf" } }),
    }),
  );
});
it("lets the days to look back be cleared and typed again", () => {
  const change = vi.fn();
  const chain: Chain = {
    schemaVersion: 1,
    name: "Papers",
    description: "",
    steps: [
      {
        id: "find",
        label: "Find",
        kind: "paperSearch",
        query: "monopsony",
        days: 7,
      },
    ],
    limits: { maxActions: 20, deadlineHours: 24, actionTimeoutSecs: 600 },
  };
  render(
    <OutlineEditor
      chain={chain}
      onChange={change}
      profiles={[]}
      place={null}
    />,
  );
  fireEvent.click(screen.getByRole("button", { name: /^Find/ }));
  const days = screen.getByRole("spinbutton", { name: "Days to look back" });
  fireEvent.change(days, { target: { value: "" } });
  expect(days).toHaveValue(null);
  fireEvent.change(days, { target: { value: "14" } });
  fireEvent.blur(days);
  expect(change.mock.lastCall?.[0].steps[0].days).toBe(14);
});
