import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { taskClient } from "../../lib/taskClient";
import { template } from "../../lib/taskTemplates";
import NewAutomation from "./NewAutomation";
import { choose } from "./selectTesting";

const invoke = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", () => ({ invoke }));

const chain = template("prompt", "Summarize {{input:topic}}", "");
chain.name = "Literature update";
chain.limits.maxApiCostCents = 500;

beforeEach(() => {
  localStorage.clear();
  invoke.mockReset().mockImplementation(async (command, args) => {
    switch (command) {
      case "task_saved_chains":
        return [{ id: "papers", chain }];
      case "list_profiles":
      case "mission_methods":
      case "task_preview_times":
        return [];
      case "mission_choices":
        return { workspaceId: "project", checks: [], experiments: [] };
      case "task_sessions":
        return [
          { id: "session", title: "My paper", workspaceName: "Economics" },
          { id: "other", title: "Another paper", workspaceName: "Prices" },
        ];
      case "task_validate_chain":
        return JSON.parse(args.json);
      case "task_prepare":
        return {
          id: "draft",
          chain: args.request.chain,
          inputs: { ...args.request.inputs, __trigger: args.request.trigger },
          dueAt: 1794420000,
          scope: {
            sessionId: args.request.sessionId,
            conversationTitle: "My paper",
            projectName: "Economics",
            permissionProfile: "workbench-inspect",
            profiles: {},
          },
        };
      default:
        throw new Error(`Unexpected ${command}`);
    }
  });
});

afterEach(() => {
  vi.restoreAllMocks();
});

function setup(initialSessionId?: string) {
  const close = vi.fn();
  render(
    <NewAutomation
      initialSessionId={initialSessionId}
      skipChooser={Boolean(initialSessionId)}
      onDirtyChange={vi.fn()}
      onStarted={vi.fn()}
      onMissionStarted={vi.fn()}
      onDiscoveryStarted={vi.fn()}
      onClose={close}
    />,
  );
  return close;
}

const button = (name: string) => screen.getByRole("button", { name });
const title = () => screen.getByRole("heading", { level: 1 });
const picker = { name: "Use a saved template" };
const selectSaved = async () =>
  choose(await screen.findByRole("combobox", picker), chain.name);

it.each(["Follow up", "Investigate a question", "Discover research projects"])(
  "keeps a conversation-only edit when reopening %s from a deep link",
  async (type) => {
    setup("session");
    fireEvent.click(button("Change type"));
    fireEvent.click(button(type));
    const project = await screen.findByLabelText("Project conversation");
    await waitFor(() =>
      expect(project).toHaveAttribute("data-value", "session"),
    );
    await choose(project, "Another paper · Prices");
    fireEvent.click(button("Change type"));
    fireEvent.click(button(type));
    expect(await screen.findByText("Another paper · Prices")).toBeVisible();
    expect(title()).toHaveTextContent(type);
    expect(invoke.mock.calls.map(([name]) => name)).not.toContain(
      "task_control",
    );
  },
);

it("keeps a single title and restores distinct drafts for saved templates and Custom steps", async () => {
  setup();
  expect(title()).toHaveTextContent("New automation");
  expect(
    screen.getByRole("navigation", { name: "Location" }),
  ).toHaveTextContent(/^All automations$/);
  fireEvent.click(button("Custom steps"));
  expect(title()).toHaveTextContent("Custom steps");
  fireEvent.change(screen.getByLabelText("Automation name"), {
    target: { value: "My own steps" },
  });
  fireEvent.click(button("Change type"));
  await selectSaved();
  expect(title()).toHaveTextContent("Custom steps");
  expect(screen.queryByRole("combobox", picker)).toBeNull();
  expect(screen.getByLabelText("Automation name")).toHaveValue(chain.name);
  expect(
    screen.getByLabelText("Automation definition").closest("details"),
  ).not.toHaveAttribute("open");
  fireEvent.change(screen.getByLabelText("Automation name"), {
    target: { value: "Journal alerts" },
  });
  fireEvent.click(button("Change type"));
  fireEvent.click(button("Custom steps"));
  expect(screen.getByLabelText("Automation name")).toHaveValue("My own steps");
  fireEvent.click(button("Change type"));
  await selectSaved();
  expect(screen.getByLabelText("Automation name")).toHaveValue(
    "Journal alerts",
  );
  expect(invoke.mock.calls.map(([name]) => name)).not.toContain("task_prepare");
  expect(invoke.mock.calls.map(([name]) => name)).not.toContain("task_control");
});

it("shows the saved template inputs and prepared project, access, schedule and limits before Start", async () => {
  setup();
  await selectSaved();
  await choose(
    screen.getByLabelText("Project conversation"),
    "My paper · Economics",
  );
  fireEvent.click(button("Review automation →"));
  const field = screen.getByLabelText("Named inputs");
  await waitFor(() => expect(field).toHaveFocus());
  expect(screen.getByRole("alert")).toHaveTextContent(
    "Add a value for “topic”",
  );
  fireEvent.change(field, { target: { value: '{"topic":"monopsony"}' } });
  fireEvent.click(screen.getByRole("radio", { name: "Repeat" }));
  fireEvent.click(button("Review automation →"));
  await screen.findByRole("button", { name: "Start automation" });
  expect(title()).toHaveTextContent("Review automation");
  expect(screen.getByText("Economics")).toBeVisible();
  expect(screen.getByText("Read only · No network")).toBeVisible();
  expect(screen.getByText("monopsony")).toBeVisible();
  expect(screen.queryByText("__trigger")).toBeNull();
  expect(screen.getByText("Repeats")).toBeVisible();
  expect(screen.getByText(/API allowance: \$5\.00/)).toBeVisible();
  expect(invoke).toHaveBeenCalledWith("task_prepare", {
    request: expect.objectContaining({
      sessionId: "session",
      inputs: { topic: "monopsony" },
      trigger: expect.objectContaining({ kind: "calendar" }),
      chain,
    }),
  });
  expect(invoke.mock.calls.map(([name]) => name)).not.toContain("task_control");
});

it("keeps both exits blocked until a failed local save succeeds or the researcher discards the draft", async () => {
  const close = setup();
  await screen.findByRole("combobox", picker);
  fireEvent.click(button("Follow up"));
  const save = vi.spyOn(localStorage, "setItem").mockImplementation(() => {
    throw new Error("Storage full");
  });
  const field = screen.getByLabelText("What should happen next?");
  fireEvent.change(field, { target: { value: "Keep my work" } });
  expect(await screen.findByRole("alert")).toHaveTextContent(
    "Could not save this draft",
  );
  expect(button("All automations")).toBeDisabled();
  expect(button("Change type")).toBeDisabled();
  expect(close).not.toHaveBeenCalled();
  save.mockRestore();
  fireEvent.change(field, { target: { value: "Keep my work!" } });
  expect(button("All automations")).toBeEnabled();
  fireEvent.click(button("Change type"));
  fireEvent.click(button("Follow up"));
  expect(screen.getByLabelText("What should happen next?")).toHaveValue(
    "Keep my work!",
  );
});

it("keeps all six choices available if saved templates fail to load and omits an empty picker", async () => {
  const read = vi
    .spyOn(taskClient, "chains")
    .mockRejectedValueOnce(new Error("Offline"))
    .mockResolvedValueOnce([]);
  setup();
  expect(await screen.findByRole("alert")).toHaveTextContent("Offline");
  fireEvent.click(button("Retry"));
  await waitFor(() => expect(read).toHaveBeenCalledTimes(2));
  expect(screen.queryByRole("alert")).toBeNull();
  expect(screen.queryByRole("combobox", picker)).toBeNull();
  expect(screen.getAllByRole("button")).toHaveLength(7);
});

it("reviews an immediate follow-up without recurring schedule or workflow guidance", async () => {
  setup();
  fireEvent.click(await screen.findByRole("button", { name: "Follow up" }));
  await choose(
    screen.getByLabelText("Project conversation"),
    "My paper · Economics",
  );
  fireEvent.change(screen.getByLabelText("What should happen next?"), {
    target: { value: "Summarize the estimates." },
  });
  fireEvent.click(button("Review automation →"));
  await screen.findByRole("button", { name: "Start automation" });
  expect(screen.getByText(/1 action before retries/)).toBeVisible();
  expect(
    screen.queryByText(/Repeats|Missed runs|Reviews use this automation/),
  ).toBeNull();
  expect(screen.getByText("Read only · No network")).toBeVisible();
  expect(invoke.mock.calls.map(([name]) => name)).not.toContain("task_control");
});
