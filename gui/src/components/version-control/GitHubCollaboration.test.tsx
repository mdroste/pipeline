import { fireEvent, render, screen } from "@testing-library/react";
import { beforeEach, expect, it, vi } from "vitest";
import { invoke } from "@tauri-apps/api/core";
import GitHubCollaboration from "./GitHubCollaboration";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/plugin-shell", () => ({ open: vi.fn() }));

const pullRequest = {
  number: 4,
  title: "Revise the model",
  url: "https://github.com/owner/repo/pull/4",
  state: "OPEN",
  isDraft: false,
  headRefOid: "0123456789abcdef",
  baseRefName: "main",
  headRefName: "research",
  statusCheckRollup: [
    {
      name: "Replicate",
      status: "COMPLETED",
      conclusion: "FAILURE",
      detailsUrl: "https://github.com/owner/repo/runs/1",
    },
    { context: "docs", state: "SUCCESS" },
    { name: "Lint", status: "IN_PROGRESS", conclusion: "" },
  ],
  comments: [{ id: "c1", body: "Check table 2.", url: "", createdAt: "" }],
};
beforeEach(() => {
  vi.mocked(invoke)
    .mockReset()
    .mockResolvedValue({
      id: "snapshot",
      body: {
        repository: "owner/repo",
        branch: "research",
        head: "abc",
        checkedAt: "2026-11-23T12:00:00Z",
        scope: "Exact commit",
        pullRequests: [
          pullRequest,
          { ...pullRequest, number: 5, statusCheckRollup: null, comments: [] },
        ],
        runs: [],
        issues: [],
      },
    });
});
const panel = (head = "abc", open = true) => (
  <GitHubCollaboration
    workspaceId="ws"
    head={head}
    open={open}
    onClose={vi.fn()}
    onRefresh={vi.fn()}
  />
);

it("lists a pull request’s checks by name and result, with no commit IDs or JSON", async () => {
  render(panel());
  fireEvent.click(screen.getByText("Check pull requests"));
  const checks = await screen.findByRole("list", {
    name: "Checks on pull request 4",
    hidden: true,
  });
  expect(checks.children).toHaveLength(3);
  const [failed, passed, running] = checks.children;
  expect(failed).toHaveTextContent(/Replicate.*Failure/);
  expect(failed.querySelector("a")).toHaveAttribute(
    "href",
    "https://github.com/owner/repo/runs/1",
  );
  expect(passed).toHaveTextContent(/docs.*Success/);
  expect(running).toHaveTextContent(/Lint.*In progress/);
  expect(screen.getAllByText("Not your latest commit")).toHaveLength(2);
  // GitHub gives no list for a pull request without checks.
  expect(screen.getByText("#5 Revise the model")).toBeVisible();
  expect(
    screen.queryByRole("list", {
      name: "Checks on pull request 5",
      hidden: true,
    }),
  ).toBeNull();
  expect(screen.getByRole("dialog").textContent).not.toMatch(/0123456|[{}]/);

  fireEvent.click(screen.getByText("Comment from GitHub"));
  fireEvent.click(screen.getByText("Add as action item"));
  expect(await screen.findByText("Added as action item")).toBeDisabled();
});

it("keeps a half-written draft while the panel is closed", async () => {
  const view = render(panel());
  fireEvent.click(screen.getByText("Check pull requests"));
  fireEvent.click(await screen.findByText("Prepare draft pull request"));
  const title = () => screen.getByLabelText("Pull request title");
  fireEvent.change(title(), { target: { value: "Research update" } });
  view.rerender(panel("abc", false));
  expect(screen.queryByRole("dialog")).toBeNull();
  view.rerender(panel("newer"));
  expect(title()).toHaveValue("Research update");
  expect(
    screen.getByText("Your latest commit has changed. Check again."),
  ).toBeVisible();
  expect(invoke).toHaveBeenCalledOnce();
});
