import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, expect, it, vi } from "vitest";
import ProjectReviews, { reviewStarter } from "./ProjectReviews";

const mocks = vi.hoisted(() => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/api/core", () => ({ invoke: mocks.invoke }));

const run = (id: string, path: string) => ({
  run_id: id,
  created: "2026-09-28T21:14:00Z",
  input_name: path.split("/").pop(),
  input_path: path,
  input_mode: "document",
  profile_id: "auto",
  profile_name: "Auto Paper Review",
  provider: "claude",
  status: "done",
  duration_secs: 100,
  input_tokens: 1,
  output_tokens: 1,
  cached_input_tokens: 0,
  cache_write_input_tokens: 0,
  step_count: 5,
  artifact_count: 2,
  failed_steps: [],
  resumable: false,
  title: `Review of ${path.split("/").pop()}`,
  tags: [],
});

beforeEach(() => {
  mocks.invoke.mockReset();
  mocks.invoke.mockImplementation(async (command: string) => {
    if (command === "list_runs")
      return [
        run("in-project", "/papers/minwage/draft_v7.pdf"),
        run("elsewhere", "/papers/other/thing.pdf"),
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
          {
            schema_version: 1,
            id: "col-2",
            name: "Unrelated collection",
            description: "",
            created: "2026-08-30",
            updated: "2026-09-29",
            run_ids: ["elsewhere"],
            revision_list: { workspace_id: "other" },
          },
        ],
        warnings: [],
      };
    if (command === "workbench_project_review_links") return [];
    if (command === "sync_project_issue_ledger")
      return {
        schema_version: 1,
        project_id: "col-1",
        updated: "2026-09-29",
        issues: [],
        warnings: [],
      };
    throw new Error(`unexpected ${command}`);
  });
});

it("scopes runs and ledgers to the project folder and files the rest away", async () => {
  render(<ProjectReviews workspaceId="ws" workspaceRoot="/papers/minwage" />);
  // The run under the project root is listed; the other is not.
  expect(await screen.findByText("Review of draft_v7.pdf")).toBeInTheDocument();
  expect(screen.queryByText("Review of thing.pdf")).not.toBeInTheDocument();
  await waitFor(() =>
    expect(mocks.invoke).toHaveBeenCalledWith("sync_project_issue_ledger", {
      projectId: "col-1",
    }),
  );
  expect(screen.queryByText("Unrelated collection")).toBeNull();
  // The page header owns Start a review; the list doesn't repeat the view's name.
  expect(screen.queryByRole("button", { name: "Start a review" })).toBeNull();
  expect(screen.queryByRole("heading", { name: "Reviews" })).toBeNull();
  expect(
    screen.getByRole("region", { name: "Past reviews" }),
  ).toBeInTheDocument();
});

it("starts a review from the project only when it has a current document", () => {
  const send = vi.fn();
  const paper = (archived: boolean) =>
    ({
      paper: { id: "p", archived },
      revision: { id: "r" },
    }) as never;
  reviewStarter([paper(false)], send)();
  expect(send).toHaveBeenCalledTimes(1);
  expect(reviewStarter([paper(true)], send)).not.toBe(send);
  expect(reviewStarter([], undefined)).not.toBe(send);
});

const collection = (
  id: string,
  name: string,
  run_ids: string[],
  document_id?: string,
) => ({
  schema_version: 1,
  id,
  name,
  description: "",
  created: "2026-08-30",
  updated: "2026-09-29",
  run_ids,
  revision_list: { workspace_id: "ws", document_id },
});

function reviewsWith(status = "done") {
  const previous = mocks.invoke.getMockImplementation()!;
  mocks.invoke.mockImplementation(
    async (command: string, args?: { runIds: string[] }) => {
      if (command === "list_runs")
        return [
          { ...run("current", "/papers/minwage/current.pdf"), status },
          run("early", "/papers/minwage/old.pdf"),
        ];
      if (command === "list_projects")
        return { projects: [collection("old", "Old", ["early"])] };
      if (command === "track_project_reviews")
        return [collection("old", "Old", args!.runIds)];
      return previous(command, args);
    },
  );
}
const renderFolder = () =>
  render(
    <ProjectReviews
      workspaceId="ws"
      workspaceName="Minimum wage"
      workspaceRoot="/papers/minwage"
    />,
  );

it.each([
  ["done", true],
  ["degraded", true],
  ["partial", false],
  ["failed", false],
  ["running", false],
])(
  "automatically groups a %s review only if finished",
  async (status, finished) => {
    reviewsWith(status);
    renderFolder();
    await waitFor(() =>
      expect(mocks.invoke).toHaveBeenCalledWith("sync_project_issue_ledger", {
        projectId: "old",
      }),
    );
    expect(screen.queryByText("Track findings")).toBeNull();
    expect(
      mocks.invoke.mock.calls.filter(
        ([command]) => command === "track_project_reviews",
      ),
    ).toHaveLength(finished ? 1 : 0);
    // Every folder review shares one list, named after the project.
    if (finished)
      expect(mocks.invoke).toHaveBeenCalledWith("track_project_reviews", {
        name: "Minimum wage findings",
        runIds: ["current", "early"],
        workspaceId: "ws",
        documentId: null,
        projectRunIds: ["current", "early"],
      });
  },
);

it("keeps reports and the existing list when new findings cannot be added", async () => {
  reviewsWith();
  const previous = mocks.invoke.getMockImplementation()!;
  let failed = false;
  mocks.invoke.mockImplementation(
    async (command: string, args?: { runIds: string[] }) => {
      if (command === "track_project_reviews" && !failed) {
        failed = true;
        throw new Error("Some saved reviews could not be read.");
      }
      return previous(command, args);
    },
  );
  renderFolder();
  const notice = (
    await screen.findByText("Couldn't add new findings to the revision list.")
  ).closest('[role="status"]');
  expect(notice).toHaveTextContent("Some saved reviews could not be read.");
  expect(screen.queryByRole("alert")).toBeNull();
  expect(screen.getByText("Review of current.pdf")).toBeVisible();
  expect(mocks.invoke).toHaveBeenCalledWith("sync_project_issue_ledger", {
    projectId: "old",
  });
  fireEvent.click(screen.getByRole("button", { name: "Retry" }));
  await waitFor(() =>
    expect(
      mocks.invoke.mock.calls.filter(
        ([command]) => command === "track_project_reviews",
      ),
    ).toHaveLength(2),
  );
  await waitFor(() =>
    expect(screen.queryByText(/Couldn't add new findings/)).toBeNull(),
  );
});

it("asks for a folder when the project has none", async () => {
  render(<ProjectReviews workspaceRoot={null} />);
  expect(await screen.findByText("Past reviews")).toBeInTheDocument();
  expect(
    screen.getByText("No reviews of this project's documents yet."),
  ).toBeInTheDocument();
});

it("lists a folderless project's handed-off papers by immutable staged path or explicit run ID", async () => {
  mocks.invoke.mockImplementation(async (command: string) => {
    if (command === "list_runs")
      return [
        run("first", "/handoffs/one/manuscript.tex"),
        run("linked", "/relocated/two.pdf"),
        run("other", "/other/manuscript.tex"),
      ];
    if (command === "list_projects") return { projects: [] };
    if (command === "track_project_reviews") return [];
    if (command === "workbench_project_review_links")
      return [
        {
          id: "one",
          stagedPath: "/handoffs/one/manuscript.tex",
          externalReference: "linked",
          contentHash: "hash",
        },
      ];
    throw Error(command);
  });
  render(<ProjectReviews workspaceId="w" workspaceRoot={null} />);
  expect(
    await screen.findByText("Review of manuscript.tex"),
  ).toBeInTheDocument();
  expect(screen.getByText("Review of two.pdf")).toBeInTheDocument();
  expect(screen.getAllByText("Review of manuscript.tex")).toHaveLength(1);
});

it("tracks findings separately for the paper and each slide deck", async () => {
  const stored = new Map<string, ReturnType<typeof collection>>();
  const runs = [
    run("paper-run", "/review/paper.pdf"),
    run("deck-run", "/review/deck.pdf"),
  ];
  mocks.invoke.mockImplementation(async (command, args) => {
    if (command === "list_runs") return runs;
    if (command === "list_projects")
      return { projects: [...stored.values()], warnings: [] };
    if (command === "workbench_project_review_links")
      return runs.map((run, i) => ({
        id: `handoff-${i}`,
        externalReference: run.run_id,
        stagedPath: run.input_path,
        paperId: i ? "deck" : "paper",
        revisionId: `rev-${i}`,
        contentHash: "hash",
      }));
    if (command === "track_project_reviews") {
      const item = collection(
        "collection-" + stored.size,
        args.name,
        args.runIds,
        args.documentId ?? undefined,
      );
      stored.set(item.id, item);
      return [item];
    }
    if (command === "sync_project_issue_ledger")
      return {
        schema_version: 1,
        project_id: args.projectId,
        updated: "now",
        issues: [],
        warnings: [],
      };
    throw new Error(command);
  });
  render(<ProjectReviews workspaceId="ws" workspaceRoot={null} />);

  await waitFor(() =>
    expect([...stored.values()].map((item) => item.run_ids)).toEqual([
      ["paper-run"],
      ["deck-run"],
    ]),
  );
});
