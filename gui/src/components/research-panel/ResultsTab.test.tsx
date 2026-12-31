import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { useMemo, useState } from "react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import ResultsTab from "./ResultsTab";
import type {
  ExecutionProfile,
  ResearchExecution,
} from "../../lib/workbench/executionTypes";

const mocks = vi.hoisted(() => ({
  save: vi.fn(),
  remove: vi.fn(),
  confirm: vi.fn(),
  schedules: vi.fn(),
  authorizeExecution: vi.fn(),
  runExecution: vi.fn(),
}));
vi.mock("../../lib/workbench/executionClient", () => ({
  executionClient: {
    saveExecutionProfile: mocks.save,
    deleteExecutionProfile: mocks.remove,
    runExecution: mocks.runExecution,
  },
}));
vi.mock("../../lib/projectClient", () => ({
  projectClient: { authorizeExecution: mocks.authorizeExecution },
}));
vi.mock("../../lib/taskClient", () => ({
  taskClient: { schedules: mocks.schedules },
}));
vi.mock("../DialogService", () => ({ confirmDialog: mocks.confirm }));
vi.mock("./ToolchainPicker", () => ({ default: () => null }));

const profile: ExecutionProfile = {
  id: "profile",
  workspaceId: "w",
  name: "Estimate",
  adapter: "stata",
  argv: ["stata-mp", "-b", "do", "main.do"],
  cwd: "/project/code",
  environment: { LANG: "C" },
  inputs: ["main.do"],
  timeoutSeconds: 900,
  outputs: ["main.log"],
  testedAt: null,
  testStatus: "passed",
  revision: 4,
};
const preview = {
  preview: {
    profileId: "profile",
    boundary: "Runs with your permissions.",
    command: [],
    cwd: "/project",
    inputs: [],
    launch: {},
    outputs: [],
    fingerprint: "f",
  },
  testOnly: true,
};

function Tab({
  reviewing = false,
  executions = [],
  script,
  onExecutionStarted,
  target,
  profiles = [profile],
}: {
  reviewing?: boolean;
  profiles?: ExecutionProfile[];
  executions?: unknown[];
  script?: string;
  onExecutionStarted?: (run: ResearchExecution) => void;
  target?: { id: string; request: number };
}) {
  const [profileName, setProfileName] = useState("Research command");
  const [adapter, setAdapter] =
    useState<ExecutionProfile["adapter"]>("command");
  const [argv, setArgv] = useState('["/usr/bin/true"]');
  const [inputs, setInputs] = useState("");
  const [outputs, setOutputs] = useState("");
  const initialScript = useMemo(
    () => (script ? { path: script, request: 1 } : undefined),
    [script],
  );
  return (
    <ResultsTab
      initialScript={initialScript}
      executionTargetId={target?.id}
      executionTargetRequest={target?.request}
      onExecutionStarted={onExecutionStarted}
      busy={false}
      act={async (fn) => {
        await fn().catch((e) => document.body.append(String(e.message)));
      }}
      workspace={{ id: "w", root: "/project" } as never}
      profileName={profileName}
      setProfileName={setProfileName}
      adapter={adapter}
      setAdapter={setAdapter}
      argv={argv}
      setArgv={setArgv}
      inputs={inputs}
      setInputs={setInputs}
      outputs={outputs}
      setOutputs={setOutputs}
      profiles={profiles}
      hostPreview={reviewing ? (preview as never) : null}
      setHostPreview={vi.fn()}
      executions={executions as never}
      workspaceId="w"
      snapshot={null}
      resultsView="profiles"
      onError={vi.fn()}
    />
  );
}

beforeEach(() => {
  vi.clearAllMocks();
  mocks.save.mockResolvedValue({});
});
afterEach(() => {
  cleanup();
  document.body.textContent = "";
});

it("limits script configuration to profiles associated with that script", () => {
  const view = render(<Tab script="different.do" />);
  expect(
    screen.queryByRole("button", { name: "Edit" }),
  ).not.toBeInTheDocument();
  view.rerender(<Tab script="main.do" />);
  expect(screen.getByRole("button", { name: "Edit" })).toBeInTheDocument();
});

it("reports the launched execution only after command authorization", async () => {
  const started = { id: "execution" } as ResearchExecution;
  mocks.authorizeExecution.mockResolvedValue(undefined);
  mocks.runExecution.mockResolvedValue(started);
  const onExecutionStarted = vi.fn();
  render(<Tab reviewing onExecutionStarted={onExecutionStarted} />);
  fireEvent.click(screen.getByRole("button", { name: "Allow and test" }));
  await vi.waitFor(() =>
    expect(onExecutionStarted).toHaveBeenCalledWith(started),
  );
  expect(mocks.authorizeExecution).toHaveBeenCalledWith("profile", "f");
  expect(mocks.authorizeExecution.mock.invocationCallOrder[0]).toBeLessThan(
    mocks.runExecution.mock.invocationCallOrder[0],
  );
});

it("saves the time limit the researcher chose", async () => {
  render(<Tab />);
  const limit = screen.getByLabelText("Time limit (seconds)");
  expect(limit).toHaveValue(300);
  expect(screen.getByText(/The default is 300 seconds/)).toBeInTheDocument();
  fireEvent.change(limit, { target: { value: "3600" } });
  fireEvent.click(screen.getByRole("button", { name: "Save command" }));
  await vi.waitFor(() => expect(mocks.save).toHaveBeenCalledOnce());
  expect(mocks.save.mock.calls[0][0]).toMatchObject({
    profileId: null,
    timeoutSeconds: 3600,
    expectedRevision: null,
  });
});

it.each(["0", "7201", "12.5", ""])(
  "refuses a time limit of %j before saving",
  async (value) => {
    render(<Tab />);
    fireEvent.change(screen.getByLabelText("Time limit (seconds)"), {
      target: { value },
    });
    fireEvent.click(screen.getByRole("button", { name: "Save command" }));
    await screen.findByText(/Enter a time limit from 1 to/);
    expect(mocks.save).not.toHaveBeenCalled();
  },
);

it("shows the time limit in the command review", () => {
  render(<Tab reviewing />);
  expect(
    screen.getByRole("heading", { name: "Run this command?" }),
  ).toBeInTheDocument();
  expect(screen.getByText("Time limit").nextElementSibling).toHaveTextContent(
    "900 seconds",
  );
});

it("edits a saved profile in place and keeps what the form does not show", async () => {
  render(<Tab />);
  fireEvent.click(screen.getByRole("button", { name: "Edit" }));
  expect(screen.getByText("Edit Estimate")).toBeInTheDocument();
  const limit = screen.getByLabelText("Time limit (seconds)");
  expect(limit).toHaveValue(900);
  fireEvent.change(limit, { target: { value: "7200" } });
  fireEvent.click(screen.getByRole("button", { name: "Save changes" }));
  await vi.waitFor(() => expect(mocks.save).toHaveBeenCalledOnce());
  expect(mocks.save.mock.calls[0][0]).toMatchObject({
    profileId: "profile",
    name: "Estimate",
    adapter: "stata",
    argv: profile.argv,
    cwd: "/project/code",
    environment: { LANG: "C" },
    inputs: ["main.do"],
    outputs: ["main.log"],
    timeoutSeconds: 7200,
    expectedRevision: 4,
  });
  await screen.findByText("New command");
});

it("names every field of the profile form", () => {
  render(<Tab />);
  for (const label of [
    "Name",
    "Input paths (one per line)",
    "Expected output paths (one per line)",
  ])
    expect(screen.getByLabelText(label)).toBeInTheDocument();
});

it("does not colour a queued run as a failure", () => {
  const run = (id: string, outcome: string) => ({
    id,
    outcome,
    adapter: "stata",
    dependencyHash: "abc",
    command: [],
    inputManifest: {},
    validation: {},
  });
  render(<Tab executions={[run("a", "queued"), run("b", "timed_out")]} />);
  expect(screen.getByText("Queued")).not.toHaveClass("text-danger");
  expect(screen.getByText("Timed out")).toHaveClass("text-danger");
  expect(screen.getAllByText(/Stata do-file/).length).toBeGreaterThan(0);
});

it("warns on the closed row when Stata may still be running", () => {
  const run = {
    id: "a",
    outcome: "interrupted",
    adapter: "stata",
    command: ["stata-mp", "-b", "do", "main.do"],
    inputManifest: {},
    validation: { stataCleanupRequired: true },
  };
  render(<Tab executions={[run]} />);
  expect(
    screen
      .getByText(/Check that no Stata process is still running/)
      .closest("details"),
  ).toBeNull();
});

it("opens the same run again on a second request after it was closed", () => {
  const run = {
    id: "a",
    outcome: "completed",
    adapter: "command",
    dependencyHash: "abc",
    command: [],
    inputManifest: {},
    validation: {},
  };
  const view = render(
    <Tab executions={[run]} target={{ id: "a", request: 1 }} />,
  );
  const row = screen
    .getByText("Finished")
    .closest("li")!
    .querySelector("details")!;
  expect(row.open).toBe(true);
  row.open = false;
  view.rerender(<Tab executions={[run]} target={{ id: "a", request: 2 }} />);
  expect(row.open).toBe(true);
});

it("opens a script’s saved command instead of starting a second one", async () => {
  const saved = { ...profile, entrypoint: "main.do", argv: ["stata-se"] };
  const view = render(<Tab script="main.do" profiles={[]} />);
  expect(
    screen.getByText("New command", { selector: ":not(button)" }),
  ).toBeInTheDocument();
  // The saved profiles are read after the sheet opens.
  view.rerender(<Tab script="main.do" profiles={[saved]} />);
  expect(screen.getByText("Edit Estimate")).toBeInTheDocument();
  mocks.save.mockResolvedValue({ ...saved, revision: 5 });
  fireEvent.click(screen.getByRole("button", { name: "Save changes" }));
  await vi.waitFor(() => expect(mocks.save).toHaveBeenCalledOnce());
  expect(mocks.save.mock.calls[0][0]).toMatchObject({
    profileId: "profile",
    argv: ["stata-se"],
    expectedRevision: 4,
  });
  // Saving again changes the same setup, at its new revision.
  fireEvent.click(await screen.findByRole("button", { name: "Save changes" }));
  await vi.waitFor(() => expect(mocks.save).toHaveBeenCalledTimes(2));
  expect(mocks.save.mock.calls[1][0]).toMatchObject({
    profileId: "profile",
    expectedRevision: 5,
  });
  fireEvent.click(screen.getByRole("button", { name: "New command" }));
  expect(
    screen.getByText("New command", { selector: ":not(button)" }),
  ).toBeInTheDocument();
  expect(screen.getByLabelText("Name")).toHaveValue("main.do");
  expect(screen.getByLabelText("Time limit (seconds)")).toHaveValue(300);
});

it("deletes a saved profile after naming the automations that use it", async () => {
  render(<Tab />);
  mocks.schedules.mockResolvedValue([
    { name: "Nightly", chain: { steps: [{ profileId: "profile" }] } },
    { name: "Other", chain: { steps: [{ profileId: "another" }] } },
  ]);
  mocks.confirm.mockResolvedValueOnce(false);
  fireEvent.click(screen.getByRole("button", { name: "Delete" }));
  await vi.waitFor(() => expect(mocks.confirm).toHaveBeenCalledOnce());
  expect(mocks.confirm.mock.calls[0][0]).toBe(
    "Its past runs are kept. The automation “Nightly” uses it and will need another command.",
  );
  expect(mocks.remove).not.toHaveBeenCalled();
  mocks.confirm.mockResolvedValueOnce(true);
  fireEvent.click(screen.getByRole("button", { name: "Delete" }));
  await vi.waitFor(() =>
    expect(mocks.remove).toHaveBeenCalledWith(
      expect.objectContaining({ workspaceId: "w", profileId: "profile" }),
    ),
  );
});

it("shows a command as one line and says how its test ended", () => {
  render(
    <Tab
      profiles={[
        {
          ...profile,
          argv: ["/Applications/Stata MP/stata-mp", "-b", "do", "main.do"],
          testStatus: "failed",
        },
      ]}
    />,
  );
  expect(
    screen.getByText('"/Applications/Stata MP/stata-mp" -b do main.do'),
  ).toBeInTheDocument();
  expect(screen.getByText("Test failed")).toHaveClass("text-danger");
  expect(screen.getByRole("button", { name: "Run" })).toBeDisabled();
});
