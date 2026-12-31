import { act, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import ProjectIssueLedgerPanel from "./ProjectIssueLedgerPanel";
import { chooseOption, selectValue } from "../test/selectHelpers";

const invoke = vi.hoisted(() => vi.fn());
const confirm = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", () => ({ invoke }));
vi.mock("./DialogService", async (original) => ({
  ...(await original<typeof import("./DialogService")>()),
  confirmDialog: confirm,
}));
vi.mock("@tauri-apps/plugin-dialog", () => ({ save: vi.fn() }));

const project = {
  schema_version: 1,
  id: "mixed-project",
  name: "Mixed review project",
  description: "",
  created: "2026-08-01T00:00:00Z",
  updated: "2026-08-10T00:00:00Z",
  run_ids: ["run_paper", "run_code"],
};

const runs = [
  { run_id: "run_paper", input_name: "paper.pdf", title: "Paper review" },
  { run_id: "run_code", input_name: "src", title: "Code review" },
] as never[];

const ledger = {
  schema_version: 1,
  project_id: project.id,
  updated: "2026-08-10T00:00:00Z",
  warnings: [],
  issues: [
    {
      id: "issue-paper",
      title: "Identification assumption is unstated",
      severity: "high",
      section: "Model",
      status: "open",
      note: "",
      created: "2026-08-02T00:00:00Z",
      updated: "2026-08-02T00:00:00Z",
      decision_updated: "",
      occurrences: [
        {
          key: "occ-paper",
          run_id: "run_paper",
          issue_id: "ID-1",
          observed_at: "2026-08-02T00:00:00Z",
          profile_id: "paper-review",
          profile_name: "Paper Review",
          input_name: "paper.pdf",
          input_mode: "document",
          input_interpretation: "document",
          step_id: "synthesis",
          step_label: "Synthesis",
          title: "Identification assumption is unstated",
          severity: "high",
          section: "Model",
          body: "The identifying restriction is used but never stated.",
          evidence: [
            {
              page: 7,
              node_id: "paragraph-12",
              description: "Model statement",
            },
          ],
        },
      ],
    },
    {
      id: "issue-code",
      title: "Retry loop has no bound",
      severity: "medium",
      section: "src/worker.rs",
      status: "regressed",
      note: "Reappeared after the refactor.",
      created: "2026-08-03T00:00:00Z",
      updated: "2026-08-09T00:00:00Z",
      decision_updated: "2026-08-09T00:00:00Z",
      occurrences: [
        {
          key: "occ-code",
          run_id: "run_code",
          issue_id: "RETRY-1",
          observed_at: "2026-08-09T00:00:00Z",
          profile_id: "code-review",
          profile_name: "Code Review",
          input_name: "src",
          input_mode: "folder",
          input_interpretation: "source_tree",
          step_id: "synthesis",
          step_label: "Synthesis",
          title: "Retry loop has no bound",
          severity: "medium",
          section: "src/worker.rs",
          body: "The worker retries permanently after a terminal response.",
          evidence: [
            {
              artifact_path: "artifacts/source/src/worker.rs",
              line_start: 41,
              line_end: 45,
              description: "Retry implementation",
            },
          ],
        },
      ],
    },
  ],
};

describe("ProjectIssueLedgerPanel", () => {
  beforeEach(() => {
    invoke.mockReset();
    invoke.mockImplementation(
      (command: string, args?: { status?: string; note?: string }) => {
        if (command === "sync_project_issue_ledger")
          return Promise.resolve(ledger);
        if (command === "update_project_issue") {
          return Promise.resolve({
            ...ledger,
            issues: ledger.issues.map((issue) =>
              issue.id === "issue-paper"
                ? {
                    ...issue,
                    status:
                      args?.status === "automatic" ? "open" : args?.status,
                    note: args?.note ?? "",
                  }
                : issue,
            ),
          });
        }
        return Promise.reject(new Error(`unexpected command: ${command}`));
      },
    );
  });

  it("tracks generic report findings and opens cited source evidence", async () => {
    const user = userEvent.setup();
    const onOpenRun = vi.fn();
    render(
      <ProjectIssueLedgerPanel
        project={project}
        runs={runs}
        onOpenRun={onOpenRun}
      />,
    );

    expect(
      await screen.findByText("Identification assumption is unstated"),
    ).toBeVisible();
    await user.click(
      screen.getByRole("button", {
        name: /^Identification assumption is unstated/,
      }),
    );
    await user.click(
      screen.getByRole("button", { name: "Open Page 7 from Paper review" }),
    );
    expect(onOpenRun).toHaveBeenCalledWith("run_paper", {
      page: 7,
      relPath: undefined,
    });

    await chooseOption(
      userEvent.setup(),
      screen.getByRole("combobox", {
        name: "Decision for Identification assumption is unstated",
      }),
      "Addressed",
    );
    await waitFor(() =>
      expect(invoke).toHaveBeenCalledWith("update_project_issue", {
        projectId: project.id,
        issueId: "issue-paper",
        status: "addressed",
        note: "",
        expectedUpdated: "2026-08-02T00:00:00Z",
      }),
    );
  });

  it("counts each status in the one status filter and names evidence without ids", async () => {
    const user = userEvent.setup();
    const [paper, code] = ledger.issues;
    invoke.mockResolvedValue({
      ...ledger,
      warnings: ["report.json is missing"],
      issues: [
        {
          ...paper,
          occurrences: [
            {
              ...paper.occurrences[0],
              evidence: [{ node_id: "n-91", source_hash: "f00dfeed" }],
            },
          ],
        },
        { ...code, status: "regressed" },
      ],
    });
    render(
      <ProjectIssueLedgerPanel
        project={project}
        runs={runs}
        onOpenRun={() => {}}
      />,
    );
    const row = await screen.findByRole("button", {
      name: /^Retry loop has no bound/,
    });
    expect(row).toHaveTextContent(/1 review · Reported again$/);
    expect(
      screen.getByRole("button", { name: /^Identification/ }),
    ).toHaveTextContent(/Model · 1 review$/);
    expect(
      screen.getByText("1 report was not fully included."),
    ).toBeInTheDocument();

    await user.click(
      screen.getByRole("combobox", { name: "Filter by status" }),
    );
    expect(
      screen.getAllByRole("option").map((option) => option.textContent),
    ).toEqual([
      "All statuses",
      "Undecided1",
      "Reported again1",
      "Addressed0",
      "Dismissed0",
    ]);
    await user.click(screen.getByRole("option", { name: /^Undecided/ }));
    expect(screen.queryByText("Retry loop has no bound")).toBeNull();

    await user.click(screen.getByRole("button", { name: /^Identification/ }));
    expect(screen.getByText("Source 1")).toBeVisible();
    expect(screen.queryByText(/n-91|f00dfeed/)).toBeNull();
  });

  it("filters the ledger by workflow and revision", async () => {
    const user = userEvent.setup();
    render(
      <ProjectIssueLedgerPanel
        project={project}
        runs={runs}
        onOpenRun={() => {}}
      />,
    );
    await screen.findByText("Identification assumption is unstated");

    await chooseOption(
      user,
      screen.getByRole("combobox", { name: "Filter by workflow" }),
      "Code Review",
    );
    expect(screen.getByText("Retry loop has no bound")).toBeVisible();
    expect(
      screen.queryByText("Identification assumption is unstated"),
    ).not.toBeInTheDocument();

    await chooseOption(
      user,
      screen.getByRole("combobox", { name: "Filter by report" }),
      "Paper review",
    );
    expect(screen.getByText("No matches.")).toBeVisible();
    await user.click(screen.getByRole("button", { name: "Clear filters" }));
    expect(screen.getByText("Retry loop has no bound")).toBeVisible();
    expect(
      screen.getByText("Identification assumption is unstated"),
    ).toBeVisible();
  });

  it("shows the merged note on the target and keeps it on the next lifecycle change", async () => {
    const user = userEvent.setup();
    const mergedNote = "Reappeared after the refactor.";
    const merged = {
      ...ledger,
      issues: [
        {
          ...ledger.issues[0],
          note: mergedNote,
          occurrences: [
            ...ledger.issues[0].occurrences,
            ...ledger.issues[1].occurrences,
          ],
        },
      ],
    };
    invoke.mockImplementation(
      (command: string, args?: { status?: string; note?: string }) => {
        if (command === "sync_project_issue_ledger")
          return Promise.resolve(ledger);
        if (command === "merge_project_issues") return Promise.resolve(merged);
        if (command === "update_project_issue")
          return Promise.resolve({
            ...merged,
            issues: [
              {
                ...merged.issues[0],
                status: args?.status,
                note: args?.note?.trim() ?? "",
              },
            ],
          });
        return Promise.reject(new Error(`unexpected command: ${command}`));
      },
    );
    render(
      <ProjectIssueLedgerPanel
        project={project}
        runs={runs}
        onOpenRun={() => {}}
      />,
    );
    await user.click(
      await screen.findByRole("button", {
        name: /^Retry loop has no bound/,
      }),
    );
    await chooseOption(
      userEvent.setup(),
      screen.getByRole("combobox", { name: "Combine duplicate into" }),
      "Identification assumption is unstated",
    );
    const editor = screen.getByLabelText("Note for Retry loop has no bound");
    await user.type(editor, "More details");
    await user.click(screen.getByRole("button", { name: "Combine" }));
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "Save the notes",
    );
    expect(confirm).not.toHaveBeenCalled();
    await user.clear(editor);
    await user.type(editor, ledger.issues[1].note);
    confirm.mockResolvedValueOnce(false);
    await user.click(screen.getByRole("button", { name: "Combine" }));
    await waitFor(() => expect(confirm).toHaveBeenCalledOnce());
    expect(confirm.mock.calls[0][0]).toContain("can’t be undone");
    expect(invoke).not.toHaveBeenCalledWith(
      "merge_project_issues",
      expect.anything(),
    );

    confirm.mockResolvedValueOnce(true);
    await user.click(screen.getByRole("button", { name: "Combine" }));
    await waitFor(() =>
      expect(invoke).toHaveBeenCalledWith("merge_project_issues", {
        projectId: project.id,
        sourceIssueId: "issue-code",
        targetIssueId: "issue-paper",
        expectedSourceUpdated: "2026-08-09T00:00:00Z",
        expectedTargetUpdated: "2026-08-02T00:00:00Z",
      }),
    );

    const note = await screen.findByRole("textbox", {
      name: "Note for Identification assumption is unstated",
    });
    expect(note).toHaveValue(mergedNote);
    expect(screen.getByRole("button", { name: "Save note" })).toBeDisabled();

    await chooseOption(
      userEvent.setup(),
      screen.getByRole("combobox", {
        name: "Decision for Identification assumption is unstated",
      }),
      "Addressed",
    );
    await waitFor(() =>
      expect(invoke).toHaveBeenCalledWith("update_project_issue", {
        projectId: project.id,
        issueId: "issue-paper",
        status: "addressed",
        note: mergedNote,
        expectedUpdated: "2026-08-02T00:00:00Z",
      }),
    );
  });

  it("resets a saved draft to the stored note so Save note turns off", async () => {
    const user = userEvent.setup();
    render(
      <ProjectIssueLedgerPanel
        project={project}
        runs={runs}
        onOpenRun={() => {}}
      />,
    );
    await user.click(
      await screen.findByRole("button", {
        name: /^Identification assumption is unstated/,
      }),
    );
    const note = screen.getByRole("textbox", {
      name: "Note for Identification assumption is unstated",
    });
    await user.type(note, "Check the appendix.  ");
    invoke.mockImplementationOnce(
      (_command: string, args?: { status?: string; note?: string }) =>
        Promise.resolve({
          ...ledger,
          issues: ledger.issues.map((issue) =>
            issue.id === "issue-paper"
              ? { ...issue, note: args?.note?.trim() ?? "" }
              : issue,
          ),
        }),
    );
    await user.click(screen.getByRole("button", { name: "Save note" }));

    await waitFor(() => expect(note).toHaveValue("Check the appendix."));
    expect(screen.getByRole("button", { name: "Save note" })).toBeDisabled();
  });

  it("ignores a slow ledger refresh for a collection that is no longer selected", async () => {
    let resolveFirst: (value: unknown) => void = () => {};
    const otherProject = {
      ...project,
      id: "other-project",
      name: "Other project",
      run_ids: ["run_code"],
    };
    const otherLedger = {
      ...ledger,
      project_id: otherProject.id,
      issues: [ledger.issues[1]],
    };
    invoke.mockImplementation(
      (command: string, args?: { projectId?: string }) => {
        if (command !== "sync_project_issue_ledger")
          return Promise.reject(new Error(`unexpected command: ${command}`));
        if (args?.projectId === project.id)
          return new Promise((resolve) => {
            resolveFirst = resolve;
          });
        return Promise.resolve(otherLedger);
      },
    );
    const { rerender } = render(
      <ProjectIssueLedgerPanel
        project={project}
        runs={runs}
        onOpenRun={() => {}}
      />,
    );
    rerender(
      <ProjectIssueLedgerPanel
        project={otherProject}
        runs={runs}
        onOpenRun={() => {}}
      />,
    );
    expect(await screen.findByText("Retry loop has no bound")).toBeVisible();

    await act(async () => resolveFirst(ledger));
    expect(screen.getByRole("button", { name: "Refresh" })).toBeEnabled();
    expect(
      screen.queryByText("Identification assumption is unstated"),
    ).not.toBeInTheDocument();
  });

  it("shows a failed sync without claiming there is nothing to show", async () => {
    invoke.mockImplementation(() => Promise.reject(new Error("Sync failed")));
    render(
      <ProjectIssueLedgerPanel
        project={project}
        runs={runs}
        onOpenRun={() => {}}
      />,
    );
    await screen.findByText("Sync failed");
    expect(screen.getByRole("alert")).toHaveTextContent(
      "Couldn’t load the findings.",
    );
    expect(screen.queryByText(/No structured findings/)).toBeNull();
    invoke.mockImplementation(() => Promise.resolve(ledger));
    await userEvent.click(screen.getByRole("button", { name: "Retry" }));
    expect(
      await screen.findByText("Identification assumption is unstated"),
    ).toBeVisible();
    expect(screen.queryByRole("alert")).toBeNull();
  });

  it("keeps an unsaved note draft when a report joins the collection", async () => {
    const user = userEvent.setup();
    const view = (run_ids: string[]) => (
      <ProjectIssueLedgerPanel
        project={{ ...project, run_ids }}
        runs={runs}
        onOpenRun={() => {}}
      />
    );
    const page = render(view(["run_paper"]));
    await user.click(
      await screen.findByRole("button", {
        name: /^Identification assumption is unstated/,
      }),
    );
    await user.type(
      screen.getByRole("textbox", {
        name: "Note for Identification assumption is unstated",
      }),
      "Check the appendix.",
    );

    page.rerender(view(["run_paper", "run_code"]));
    await waitFor(() => expect(invoke).toHaveBeenCalledTimes(2));
    expect(
      await screen.findByRole("textbox", {
        name: "Note for Identification assumption is unstated",
      }),
    ).toHaveValue("Check the appendix.");
    expect(screen.getByRole("button", { name: "Save note" })).toBeEnabled();
  });

  it("updates only the edited card, and its controls act on the latest state", async () => {
    const user = userEvent.setup();
    render(
      <ProjectIssueLedgerPanel
        project={project}
        runs={runs}
        onOpenRun={() => {}}
      />,
    );
    const card = async (title: string) => {
      const toggle = await screen.findByRole("button", {
        name: new RegExp(`^${title}`),
      });
      if (toggle.getAttribute("aria-expanded") !== "true")
        await user.click(toggle);
      return within(toggle.closest("article")!);
    };
    const paper = await card("Identification assumption is unstated");
    const code = await card("Retry loop has no bound");

    await user.type(
      paper.getByRole("textbox", {
        name: "Note for Identification assumption is unstated",
      }),
      "See appendix B.",
    );
    expect(
      paper.getByRole("textbox", {
        name: "Note for Identification assumption is unstated",
      }),
    ).toHaveValue("See appendix B.");
    expect(paper.getByRole("button", { name: "Save note" })).toBeEnabled();
    expect(
      code.getByRole("textbox", {
        name: "Note for Retry loop has no bound",
      }),
    ).toHaveValue("Reappeared after the refactor.");
    expect(code.getByRole("button", { name: "Save note" })).toBeDisabled();

    // A save in flight disables the other card too.
    let finish: (value: unknown) => void = () => {};
    invoke.mockImplementationOnce(
      () => new Promise((resolve) => (finish = resolve)),
    );
    await chooseOption(
      userEvent.setup(),
      paper.getByRole("combobox", {
        name: "Decision for Identification assumption is unstated",
      }),
      "Addressed",
    );
    expect(invoke).toHaveBeenCalledWith("update_project_issue", {
      projectId: project.id,
      issueId: "issue-paper",
      status: "addressed",
      note: "See appendix B.",
      expectedUpdated: "2026-08-02T00:00:00Z",
    });
    expect(
      code.getByRole("combobox", {
        name: "Decision for Retry loop has no bound",
      }),
    ).toBeDisabled();
    await act(async () =>
      finish({
        ...ledger,
        issues: ledger.issues.map((issue) =>
          issue.id === "issue-paper"
            ? { ...issue, status: "addressed", note: "See appendix B." }
            : issue,
        ),
      }),
    );
    expect(
      code.getByRole("combobox", {
        name: "Decision for Retry loop has no bound",
      }),
    ).toBeEnabled();
    expect(paper.getByRole("button", { name: "Save note" })).toBeDisabled();
  });

  it("starts each collection with every filter cleared", async () => {
    const user = userEvent.setup();
    const view = (id: string) => (
      <ProjectIssueLedgerPanel
        project={{ ...project, id }}
        runs={runs}
        onOpenRun={() => {}}
      />
    );
    const page = render(view(project.id));
    await screen.findByText("Identification assumption is unstated");
    // Each filter names itself while it shows everything.
    for (const [label, all] of [
      ["status", "statuses"],
      ["severity", "severities"],
      ["workflow", "workflows"],
      ["report", "reports"],
    ]) {
      const filter = screen.getByRole("combobox", {
        name: `Filter by ${label}`,
      });
      expect(filter).toHaveTextContent(`All ${all}`);
    }
    const severity = () =>
      screen.getByRole("combobox", { name: "Filter by severity" });
    const search = () => screen.getByLabelText("Search collection findings");
    await chooseOption(user, severity(), "High");
    await user.type(search(), "retry");

    page.rerender(view("another-collection"));
    await waitFor(() => expect(selectValue(severity())).toBe("all"));
    expect(search()).toHaveValue("");
  });

  it("refuses a stale edit and offers to reload the findings", async () => {
    const user = userEvent.setup();
    invoke.mockImplementation((command: string) => {
      if (command === "sync_project_issue_ledger")
        return Promise.resolve(ledger);
      if (command === "update_project_issue")
        return Promise.reject(
          new Error(
            "This finding changed elsewhere. Reload the findings before editing it again.",
          ),
        );
      return Promise.reject(new Error(`unexpected command: ${command}`));
    });
    render(
      <ProjectIssueLedgerPanel
        project={project}
        runs={runs}
        onOpenRun={() => {}}
      />,
    );
    await user.click(
      await screen.findByRole("button", {
        name: /^Identification assumption is unstated/,
      }),
    );
    await chooseOption(
      userEvent.setup(),
      screen.getByRole("combobox", {
        name: "Decision for Identification assumption is unstated",
      }),
      "Addressed",
    );
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "changed elsewhere",
    );
    const syncs = () =>
      invoke.mock.calls.filter(([c]) => c === "sync_project_issue_ledger")
        .length;
    const before = syncs();
    await user.click(screen.getByRole("button", { name: "Reload findings" }));
    await waitFor(() => expect(syncs()).toBe(before + 1));
    expect(screen.queryByRole("alert")).toBeNull();
  });
});
