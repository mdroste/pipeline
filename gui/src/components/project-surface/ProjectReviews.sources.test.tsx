import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, expect, it, vi } from "vitest";
import ProjectReviews from "./ProjectReviews";
import { HistoryRunOpener } from "../../hooks/app/historyRunOpener";
import type { ArtifactSelectionTarget } from "../../lib/artifactTypes";

const mocks = vi.hoisted(() => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/api/core", () => ({ invoke: mocks.invoke }));

const pageTwelve: ArtifactSelectionTarget = { page: 12 };

beforeEach(() => {
  mocks.invoke.mockReset();
  mocks.invoke.mockImplementation(async (command: string) => {
    if (command === "list_runs")
      return [
        {
          run_id: "in-project",
          created: "2026-09-28T21:14:00Z",
          input_name: "draft_v7.pdf",
          input_path: "/papers/minwage/draft_v7.pdf",
          profile_name: "Auto Paper Review",
          status: "done",
          title: "Review of draft_v7.pdf",
        },
      ];
    if (command === "list_projects")
      return {
        projects: [
          {
            schema_version: 1,
            id: "col-1",
            name: "Minimum wage revision",
            description: "",
            created: "2026-08-30",
            updated: "2026-09-29",
            run_ids: ["in-project"],
            revision_list: { workspace_id: "ws" },
          },
        ],
        warnings: [],
      };
    if (command === "workbench_project_review_links") return [];
    if (command === "sync_project_issue_ledger") {
      const finding = {
        title: "Missing definition",
        body: "Define the term.",
        section: "Model",
        severity: "high",
      };
      return {
        project_id: "col-1",
        warnings: [],
        issues: [
          {
            ...finding,
            id: "item-1",
            status: "open",
            note: "",
            decision_updated: "",
            occurrences: [
              {
                ...finding,
                key: "occ",
                run_id: "in-project",
                issue_id: "def",
                input_name: "draft_v7.pdf",
                observed_at: "2026-09-28T21:14:00Z",
                evidence: [{ page: 12, quote: "The effect is positive." }],
              },
            ],
          },
        ],
      };
    }
    throw new Error(`unexpected ${command}`);
  });
});

it("opens evidence at the cited source and plain runs without one", async () => {
  const openHistoryRun = vi.fn();
  const user = userEvent.setup();
  render(
    <HistoryRunOpener.Provider value={openHistoryRun}>
      <ProjectReviews workspaceId="ws" workspaceRoot="/papers/minwage" />
    </HistoryRunOpener.Provider>,
  );

  await user.click(await screen.findByText("Missing definition"));
  await user.click(
    await screen.findByRole("button", { name: "View Page 12 evidence" }),
  );
  expect(openHistoryRun).toHaveBeenLastCalledWith("in-project", pageTwelve);

  await user.click(screen.getByRole("button", { name: /Review of draft_v7/ }));
  expect(openHistoryRun).toHaveBeenLastCalledWith("in-project", null);
});

it("opens only the reports still in history and keeps the rest on the card", async () => {
  const previous = mocks.invoke.getMockImplementation()!;
  const occurrence = (key: string, run_id: string, input_name: string) => ({
    title: "Missing definition",
    body: "Define the term.",
    section: "Model",
    severity: "high",
    key,
    run_id,
    issue_id: "def",
    input_name,
    observed_at: "2026-09-28T21:14:00Z",
    evidence: [{ page: 12, quote: "The effect is positive." }],
  });
  const issue = (id: string, title: string, occurrences: unknown[]) => ({
    id,
    title,
    body: "Define the term.",
    section: "Model",
    severity: "high",
    status: "open",
    note: "",
    decision_updated: "",
    occurrences,
  });
  mocks.invoke.mockImplementation(async (command: string, args?: unknown) => {
    // A report outside the project folder is still in history.
    if (command === "list_runs")
      return [
        ...(await previous(command, args)),
        {
          run_id: "elsewhere",
          created: "2026-09-20T21:14:00Z",
          input_name: "thing.pdf",
          input_path: "/papers/other/thing.pdf",
          profile_name: "Auto Paper Review",
          status: "done",
          title: "Review of thing.pdf",
        },
      ];
    if (command === "sync_project_issue_ledger")
      return {
        project_id: "col-1",
        warnings: [],
        issues: [
          issue("item-1", "Missing definition", [
            occurrence("occ-old", "trashed", "draft_v6.pdf"),
            occurrence("occ", "in-project", "draft_v7.pdf"),
          ]),
          issue("item-2", "Unclear sample", [
            occurrence("occ-gone", "trashed", "draft_v6.pdf"),
            occurrence("occ-else", "elsewhere", "thing.pdf"),
          ]),
        ],
      };
    return previous(command, args);
  });
  const openHistoryRun = vi.fn();
  const user = userEvent.setup();
  render(
    <HistoryRunOpener.Provider value={openHistoryRun}>
      <ProjectReviews workspaceId="ws" workspaceRoot="/papers/minwage" />
    </HistoryRunOpener.Provider>,
  );

  await user.click(await screen.findByText("Missing definition"));
  expect(
    screen.getByRole("button", { name: /Open finding · draft_v7\.pdf/ }),
  ).toBeInTheDocument();
  expect(
    screen.queryByRole("button", { name: /Open finding · draft_v6\.pdf/ }),
  ).toBeNull();
  expect(
    screen.getByText(/Report moved to Trash or deleted · draft_v6\.pdf/),
  ).toBeInTheDocument();
  // Only the evidence from the report still in history opens.
  expect(
    screen.getAllByRole("button", { name: "View Page 12 evidence" }),
  ).toHaveLength(1);

  // A finding with none of the project's reports left still shows.
  await user.click(screen.getByText("Unclear sample"));
  expect(
    screen.getAllByText(/Report moved to Trash or deleted · draft_v6\.pdf/),
  ).toHaveLength(2);
  expect(
    screen.getByRole("button", { name: /Open finding · thing\.pdf/ }),
  ).toBeInTheDocument();
});
