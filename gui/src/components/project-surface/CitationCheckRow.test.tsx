import {
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@testing-library/react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import {
  defaultProjectEnvironment,
  ProjectEnvironment,
} from "../../lib/projectEnvironment";
import CitationCheckRow from "./CitationCheckRow";
import ProjectChecks from "./ProjectChecks";

const { invoke } = vi.hoisted(() => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/api/core", () => ({ invoke }));

const policy = {
  id: "policy",
  revision: 2,
  body: {
    enabled: false,
    sourcePath: "paper.tex",
    bibliographies: ["refs.bib"],
  },
};
const state = {
  id: "state",
  revision: 1,
  body: {
    sourcePath: "paper.tex",
    outcome: "needs_attention",
    checkedAt: new Date().toISOString(),
    details: { missing: ["a", "b", "c", "d"], warnings: ["Duplicate key: e"] },
  },
};
let saved: { policy: boolean; state: boolean };
beforeEach(() => {
  vi.clearAllMocks();
  saved = { policy: true, state: true };
  invoke.mockImplementation(
    async (command: string, args: Record<string, unknown>) => {
      if (command === "workbench_check_policy")
        return { revision: 3, body: args.policy };
      if (args?.kind === "check_policy") return saved.policy ? [policy] : [];
      if (args?.kind === "check_state") return saved.state ? [state] : [];
      if (args?.kind === "check_receipt")
        return [
          {
            id: "receipt",
            createdAt: "2026-11-23T12:00:00Z",
            body: { ...state.body, outcome: "passed", details: {} },
          },
        ];
      return [];
    },
  );
});
afterEach(cleanup);

it("shows the last result on the Checks page and runs the check again", async () => {
  render(<CitationCheckRow workspaceId="ws" />);
  expect(
    await screen.findByText(
      /4 keys not in your bibliographies: a, b, c and 1 more\. Duplicate key: e/,
    ),
  ).toBeVisible();
  fireEvent.click(
    screen.getByRole("button", { name: "Check saved files now" }),
  );
  expect(await screen.findByText("Checked saved files.")).toBeInTheDocument();
  expect(invoke).toHaveBeenCalledWith(
    "workbench_check_run",
    expect.objectContaining({ workspaceId: "ws" }),
  );
});

it("offers only Check settings before the check is set up, and opens its form", async () => {
  saved = { policy: false, state: false };
  const navigate = vi.fn();
  render(
    <ProjectEnvironment.Provider
      value={{ ...defaultProjectEnvironment, navigate }}
    >
      <CitationCheckRow workspaceId="ws" />
    </ProjectEnvironment.Provider>,
  );
  fireEvent.click(screen.getByRole("button", { name: "Check settings" }));
  expect(
    screen.queryByRole("button", { name: "Check saved files now" }),
  ).toBeNull();
  expect(navigate).toHaveBeenCalledWith({
    page: "workspace",
    projectId: "ws",
    destination: "project-settings",
  });
  render(<ProjectChecks workspaceId="ws" />);
  await waitFor(() =>
    expect(screen.getByLabelText("TeX source")).toHaveFocus(),
  );
});

it("reads past results only when they are opened", async () => {
  render(<ProjectChecks workspaceId="ws" />);
  expect(await screen.findByLabelText("TeX source")).toHaveValue("paper.tex");
  const read = () =>
    invoke.mock.calls.filter(([, args]) => args?.kind === "check_receipt");
  expect(read()).toHaveLength(0);
  const past = screen.getByText("Past results").closest("details")!;
  past.open = true;
  fireEvent(past, new Event("toggle"));
  expect(await screen.findByText("Passed")).toBeInTheDocument();
  expect(read()).toHaveLength(1);
});

it("keeps the edited settings and offers Retry when saving fails", async () => {
  render(<ProjectChecks workspaceId="ws" />);
  const source = await screen.findByLabelText("TeX source");
  const save = screen.getByRole("button", { name: "Save check settings" });
  expect(save).toBeDisabled();
  fireEvent.change(source, { target: { value: "other.tex" } });
  expect(screen.getByRole("status")).toHaveTextContent("Unsaved changes");
  const answer = invoke.getMockImplementation()!;
  invoke.mockImplementation((command: string, args: unknown) =>
    command === "workbench_check_policy"
      ? Promise.reject({ code: "conflict", message: "Changed elsewhere." })
      : answer(command, args),
  );
  fireEvent.click(save);
  expect(await screen.findByRole("alert")).toHaveTextContent(
    "Changed elsewhere.",
  );
  expect(source).toHaveValue("other.tex");
  invoke.mockImplementation(answer);
  fireEvent.click(screen.getByRole("button", { name: "Retry" }));
  await waitFor(() =>
    expect(screen.getByRole("status")).toHaveTextContent("Saved"),
  );
});

it("offers Retry when the last result or the settings can’t be read", async () => {
  const answer = invoke.getMockImplementation()!;
  const fail = () =>
    invoke.mockImplementation(() =>
      Promise.reject({ code: "busy", message: "The project is busy." }),
    );
  fail();
  const row = render(<CitationCheckRow workspaceId="ws" />);
  expect(await screen.findByRole("alert")).toHaveTextContent(
    "Couldn’t load the last citation check.",
  );
  invoke.mockImplementation(answer);
  fireEvent.click(screen.getByRole("button", { name: "Retry" }));
  expect(
    await screen.findByRole("button", { name: "Check saved files now" }),
  ).toBeVisible();
  expect(screen.queryByRole("alert")).toBeNull();
  row.unmount();

  fail();
  render(<ProjectChecks workspaceId="ws" />);
  expect(await screen.findByRole("alert")).toHaveTextContent(
    "Couldn’t load the check settings.",
  );
  invoke.mockImplementation(answer);
  fireEvent.click(screen.getByRole("button", { name: "Retry" }));
  expect(await screen.findByLabelText("TeX source")).toHaveValue("paper.tex");
});
