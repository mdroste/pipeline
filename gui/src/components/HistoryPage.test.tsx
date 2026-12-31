import { beforeEach, describe, expect, it, vi } from "vitest";
import {
  act,
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import HistoryPage from "./HistoryPage";
import { router } from "../lib/router";
import useRouteSnapshot from "../hooks/useRouteSnapshot";
import type { RunSummary } from "../lib/reviewTypes";

const invoke = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", () => ({ invoke }));
const listen = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/event", () => ({ listen }));
const notify = vi.hoisted(() => vi.fn());
vi.mock("./DialogService", async (importOriginal) => ({
  ...(await importOriginal<typeof import("./DialogService")>()),
  notify,
}));

function run(overrides: Partial<RunSummary>): RunSummary {
  return {
    run_id: "abc_run",
    created: "2026-07-23T12:00:00Z",
    input_name: "paper.pdf",
    input_path: "/papers/paper.pdf",
    input_mode: "document",
    profile_id: "deep-review",
    profile_name: "Deep Review",
    provider: "claude",
    status: "done",
    duration_secs: 60,
    input_tokens: 100,
    output_tokens: 20,
    cached_input_tokens: 0,
    cache_write_input_tokens: 0,
    step_count: 2,
    artifact_count: 4,
    failed_steps: [],
    resumable: false,
    title: "",
    tags: [],
    ...overrides,
  };
}

describe("HistoryPage", () => {
  beforeEach(() => {
    invoke.mockReset();
    listen.mockReset();
    listen.mockResolvedValue(() => {});
  });

  it("keeps collections and Trash available without filters in an empty library", async () => {
    invoke.mockImplementation(async (command: string) => {
      if (command === "list_projects") return { projects: [] };
      if (command === "runs_disk_usage") return { count: 0, bytes: 0 };
      return [];
    });
    const user = userEvent.setup();
    render(<HistoryPage onClose={vi.fn()} />);
    expect(await screen.findByText("No reviews yet.")).toBeVisible();
    expect(screen.getByRole("button", { name: "New review" })).toBeVisible();
    expect(
      screen.queryByRole("group", { name: "Filter by status" }),
    ).not.toBeInTheDocument();
    expect(
      screen.queryByRole("button", { name: "Compare" }),
    ).not.toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "More actions" }));
    expect(screen.getByText("Review collections")).toBeVisible();
    expect(screen.getByText("Show Trash")).toBeVisible();
  });

  it("lists a run with a misquotation as done, not degraded", async () => {
    invoke.mockImplementation((command: string) => {
      if (command === "list_runs")
        return Promise.resolve([
          run({ run_id: "one", input_name: "one.pdf", status: "degraded" }),
          run({ run_id: "two", input_name: "two.pdf", status: "done" }),
          run({ run_id: "three", input_name: "three.pdf", status: "partial" }),
        ]);
      if (command === "runs_disk_usage")
        return Promise.resolve({ count: 3, bytes: 300 });
      return Promise.reject(new Error(`unexpected command: ${command}`));
    });
    const user = userEvent.setup();
    render(<HistoryPage onClose={vi.fn()} />);

    await screen.findByText("one.pdf");
    expect(screen.queryByText("degraded")).not.toBeInTheDocument();
    const status = screen.getByRole("group", { name: "Filter by status" });
    expect(
      within(status)
        .getAllByRole("button")
        .map((button) => button.textContent),
    ).toEqual(["All3", "Running0", "Needs you1", "Finished2", "Stopped0"]);

    await user.click(within(status).getByRole("button", { name: /Finished/ }));
    expect(
      within(status).getByRole("button", { name: /Finished/ }),
    ).toHaveAttribute("aria-pressed", "true");
    expect(screen.getByText("one.pdf")).toBeVisible();
    expect(screen.getByText("two.pdf")).toBeVisible();
    expect(screen.queryByText("three.pdf")).not.toBeInTheDocument();
  });

  it("does not offer a project’s Revision list as a collection filter", async () => {
    invoke.mockImplementation((command: string) => {
      if (command === "list_runs")
        return Promise.resolve([run({ run_id: "one", input_name: "one.pdf" })]);
      if (command === "runs_disk_usage")
        return Promise.resolve({ count: 1, bytes: 100 });
      if (command === "list_projects")
        return Promise.resolve({
          projects: [
            { id: "mine", name: "Submitted version", run_ids: ["one"] },
            {
              id: "kept",
              name: "Draft findings",
              run_ids: ["one"],
              revision_list: { workspace_id: "ws" },
            },
          ],
          warnings: [],
        });
      return Promise.reject(new Error(`unexpected command: ${command}`));
    });
    const user = userEvent.setup();
    render(<HistoryPage onClose={vi.fn()} />);
    await screen.findByText("one.pdf");
    await user.click(screen.getByRole("button", { name: "Filters" }));
    await user.click(
      screen.getByRole("combobox", { name: "Filter by review collection" }),
    );
    expect(
      await screen.findByRole("option", { name: "Submitted version" }),
    ).toBeInTheDocument();
    expect(screen.queryByRole("option", { name: "Draft findings" })).toBeNull();
  });

  it("follows the page pattern: one main action, the rest in its ⋯ menu", async () => {
    invoke.mockImplementation(async (command: string) =>
      command === "list_runs" || command === "list_trashed_runs"
        ? command === "list_runs"
          ? [run({})]
          : []
        : command === "runs_disk_usage"
          ? { count: 1, bytes: 2_000_000 }
          : { projects: [] },
    );
    const user = userEvent.setup();
    render(<HistoryPage onClose={vi.fn()} showClose={false} />);
    expect(
      screen.getByRole("heading", { level: 1, name: "Review history" }),
    ).toBeVisible();
    await screen.findByRole("searchbox");
    expect(screen.queryByText(/on disk/)).toBeNull();
    expect(screen.getByRole("button", { name: "New review" })).toHaveClass(
      "ui-button--primary",
    );
    await user.click(screen.getByRole("button", { name: "More actions" }));
    expect(
      within(screen.getByRole("menu"))
        .getAllByRole("menuitem")
        .map((item) => item.textContent),
    ).toEqual(["Show usage", "Review collections", "Show Trash", "Refresh"]);
    expect(await screen.findByText("2 MB on disk")).toBeVisible();
    await user.click(screen.getByRole("menuitem", { name: "Show Trash" }));
    expect(screen.getByRole("region", { name: "Trash" })).toBeVisible();
  });

  it("keeps the document visible under a renamed review and names an unknown workflow", async () => {
    invoke.mockImplementation(async (command: string) =>
      command === "list_runs"
        ? [
            run({
              title: "Final draft",
              input_name: "labor-paper.pdf",
              profile_name: "",
              profile_id: "custom-3f2a",
              status: "partial",
              failed_steps: ["methods"],
              resumable: true,
            }),
          ]
        : command === "runs_disk_usage"
          ? { count: 1, bytes: 1024 }
          : command === "list_trashed_runs"
            ? []
            : { projects: [] },
    );
    render(<HistoryPage onClose={vi.fn()} onRerun={vi.fn()} />);
    const row = (
      await screen.findByRole("button", { name: "Final draft" })
    ).closest("tr") as HTMLElement;
    expect(within(row).getByText("labor-paper.pdf")).toBeVisible();
    expect(within(row).getAllByText("Unknown workflow")).toHaveLength(2);
    expect(row).not.toHaveTextContent("custom-3f2a");
    expect(within(row).getByText("1 step failed")).not.toHaveClass(
      "text-warning",
    );
    const resume = within(row).getByRole("button", { name: "Resume" });
    expect(resume).toHaveClass("ui-button");
    expect(resume).not.toHaveClass("text-warning");
    // Usage is in the row's ⋯ menu, not a menu of its own on every row.
    expect(
      within(row).queryByRole("button", { name: /^Usage/ }),
    ).not.toBeInTheDocument();
  });

  it("shows run rows while disk accounting and collections are still pending", async () => {
    invoke.mockImplementation((command: string) => {
      if (command === "list_runs")
        return Promise.resolve([run({ title: "Ready immediately" })]);
      if (command === "runs_disk_usage" || command === "list_projects")
        return new Promise(() => {});
      return Promise.reject(new Error(command));
    });
    render(<HistoryPage onClose={vi.fn()} />);
    expect(await screen.findByText("Ready immediately")).toBeVisible();
    await userEvent
      .setup()
      .click(screen.getByRole("button", { name: "More actions" }));
    expect(screen.getByRole("menuitem", { name: "Refresh" })).toBeEnabled();
  });

  it("counts new cache writes as uncached input and shows output separately", async () => {
    const cachedRun = run({
      input_tokens: 50_000,
      output_tokens: 2_000,
      cached_input_tokens: 40_000,
      cache_write_input_tokens: 8_000,
      model_round_trips: 7,
      tool_calls: {
        text_file: 3,
        image: 1,
        web: 2,
        shell_or_other: 0,
        unknown: 1,
      },
    });
    invoke.mockImplementation((command: string) => {
      if (command === "list_runs") return Promise.resolve([cachedRun]);
      if (command === "runs_disk_usage")
        return Promise.resolve({ count: 1, bytes: 1024 });
      return Promise.reject(new Error(`unexpected command: ${command}`));
    });
    render(<HistoryPage onClose={vi.fn()} />);

    const user = userEvent.setup();
    const more = await screen.findByRole("button", {
      name: "More actions for paper.pdf",
    });
    expect(screen.queryByText("Total input")).not.toBeInTheDocument();
    await user.click(more);
    await user.click(screen.getByRole("menuitem", { name: "Show usage" }));
    const input = screen.getByLabelText("Input tokens");
    expect(
      within(input)
        .getAllByRole("term")
        .map((term) => term.textContent),
    ).toEqual(["Uncached input", "Cached input", "Total input"]);
    expect(
      within(input)
        .getAllByRole("definition")
        .map((item) => item.textContent),
    ).toEqual(["10,000", "+40,000", "=50,000"]);
    expect(
      screen.getByText("Total output").nextElementSibling,
    ).toHaveTextContent("2,000");
    expect(
      screen.getByText("Model calls").nextElementSibling,
    ).toHaveTextContent("7");
    expect(screen.queryByText(/tool calls/i)).not.toBeInTheDocument();
    await user.click(more);
    await user.click(screen.getByRole("menuitem", { name: "Hide usage" }));
    expect(screen.queryByText("Total input")).not.toBeInTheDocument();
  });

  it("offers usage only where it was reported and shows a Usage column on request", async () => {
    const noTokens = { input_tokens: 0, output_tokens: 0 };
    const runs = [
      run({ run_id: "tokens", title: "Tokens" }),
      run({
        run_id: "calls",
        title: "Calls",
        ...noTokens,
        model_round_trips: 1,
      }),
      run({ run_id: "empty", title: "Empty", ...noTokens }),
    ];
    invoke.mockImplementation(async (command: string) => {
      if (command === "list_runs") return runs;
      if (command === "runs_disk_usage") return { count: 3, bytes: 1024 };
      return { projects: [] };
    });
    localStorage.removeItem("pipeline.history.usage");
    const user = userEvent.setup();
    render(<HistoryPage onClose={vi.fn()} />);
    await user.click(
      await screen.findByRole("button", { name: "More actions for Empty" }),
    );
    expect(screen.queryByRole("menuitem", { name: "Show usage" })).toBeNull();
    await user.keyboard("{Escape}");
    await user.click(
      screen.getByRole("button", { name: "More actions for Calls" }),
    );
    await user.click(screen.getByRole("menuitem", { name: "Show usage" }));
    expect(screen.getByText("Model calls")).toBeVisible();
    expect(screen.queryByText("Total input")).toBeNull();

    expect(
      screen.queryByRole("columnheader", { name: "Usage" }),
    ).not.toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "More actions" }));
    await user.click(screen.getByRole("menuitem", { name: "Show usage" }));
    expect(screen.getByRole("columnheader", { name: "Usage" })).toBeVisible();
    const usageCells = screen
      .getAllByRole("row")
      .slice(1)
      .filter((row) => within(row).queryAllByRole("cell").length > 1)
      .map((row) => within(row).getAllByRole("cell").at(-2)?.textContent);
    expect(usageCells).toEqual(["100 in · 20 out", "1 model call", "—"]);
    expect(localStorage.getItem("pipeline.history.usage")).toBe("true");
    await user.click(screen.getByRole("button", { name: "More actions" }));
    await user.click(screen.getByRole("menuitem", { name: "Hide usage" }));
    expect(
      screen.queryByRole("columnheader", { name: "Usage" }),
    ).not.toBeInTheDocument();
  });

  it("offers Resume only for runs with a durable restart point", async () => {
    const resumable = run({
      run_id: "cancelled_run",
      status: "cancelled",
      failed_steps: ["Run cancelled"],
      resumable: true,
    });
    const unrecoverable = run({
      run_id: "failed_run",
      status: "failed",
      failed_steps: ["Run failed"],
      resumable: false,
    });
    invoke.mockImplementation((command: string) => {
      if (command === "list_runs")
        return Promise.resolve([resumable, unrecoverable]);
      if (command === "runs_disk_usage")
        return Promise.resolve({ count: 2, bytes: 1024 });
      return Promise.reject(new Error(`unexpected command: ${command}`));
    });
    const onRerun = vi.fn();
    render(<HistoryPage onClose={vi.fn()} onRerun={onRerun} />);

    const resume = await screen.findByRole("button", { name: "Resume" });
    expect(screen.getAllByText("paper.pdf")).toHaveLength(2);
    expect(screen.getAllByRole("button", { name: "Resume" })).toHaveLength(1);

    await userEvent.setup().click(resume);
    expect(onRerun).toHaveBeenCalledWith("cancelled_run", true);
  });

  it("shows a run’s ⋯ actions on right-click too", async () => {
    invoke.mockImplementation((command: string) => {
      if (command === "list_runs")
        return Promise.resolve([run({ title: "Second draft" })]);
      if (command === "runs_disk_usage")
        return Promise.resolve({ count: 1, bytes: 1024 });
      return Promise.reject(new Error(`unexpected command: ${command}`));
    });
    const onRerun = vi.fn();
    render(<HistoryPage onClose={vi.fn()} onRerun={onRerun} />);
    const names = () =>
      within(screen.getByRole("menu"))
        .getAllByRole("menuitem")
        .map((item) => item.querySelector("span > span")?.textContent);

    const user = userEvent.setup();
    await user.click(
      await screen.findByRole("button", { name: /More actions for/ }),
    );
    const fromButton = names();
    await user.keyboard("{Escape}");
    fireEvent.contextMenu(screen.getByText("Second draft"));
    expect(names()).toEqual(fromButton);
    expect(fromButton).toEqual([
      "Open report",
      "Compare with…",
      "Show usage",
      "Regenerate",
      "Copy input path",
      "Copy review ID",
      "Details…",
      "Move to Trash",
    ]);
    await user.click(screen.getByRole("menuitem", { name: /Regenerate/ }));
    expect(onRerun).toHaveBeenCalledWith("abc_run", false);
  });

  it("disables Resume and Regenerate while a run is already in progress", async () => {
    const resumable = run({
      run_id: "cancelled_run",
      status: "cancelled",
      failed_steps: ["Run cancelled"],
      resumable: true,
    });
    invoke.mockImplementation((command: string) => {
      if (command === "list_runs") return Promise.resolve([resumable]);
      if (command === "runs_disk_usage")
        return Promise.resolve({ count: 1, bytes: 1024 });
      return Promise.reject(new Error(`unexpected command: ${command}`));
    });
    const onRerun = vi.fn();
    render(<HistoryPage onClose={vi.fn()} onRerun={onRerun} runInProgress />);

    const resume = await screen.findByRole("button", { name: "Resume" });
    const user = userEvent.setup();
    await user.click(screen.getByRole("button", { name: /More actions for/ }));
    const regenerate = screen.getByRole("menuitem", { name: /Regenerate/ });
    expect(resume).toBeDisabled();
    expect(resume).not.toHaveClass("text-warning");
    expect(regenerate).toBeDisabled();
    expect(regenerate).toHaveTextContent("A report is already being generated");

    await user.click(resume);
    await user.click(regenerate);
    expect(onRerun).not.toHaveBeenCalled();
  });

  it("orders selected comparisons chronologically, regardless of click order", async () => {
    const newer = run({
      run_id: "newer",
      title: "Newer run",
      created: "2026-07-24T12:00:00Z",
    });
    const older = run({
      run_id: "older",
      title: "Older run",
      created: "2026-07-20T12:00:00Z",
    });
    invoke.mockImplementation((command: string) => {
      if (command === "list_runs") return Promise.resolve([newer, older]);
      if (command === "runs_disk_usage")
        return Promise.resolve({ count: 2, bytes: 1024 });
      if (command === "get_run_report")
        return Promise.resolve({ step_outputs: [] });
      return Promise.reject(new Error(`unexpected command: ${command}`));
    });
    const user = userEvent.setup();
    render(<HistoryPage onClose={vi.fn()} />);

    await user.click(await screen.findByRole("button", { name: "Compare" }));
    // Select the newer run first to reproduce the historical inversion.
    await user.click(
      screen.getByRole("checkbox", { name: "Select Newer run for comparison" }),
    );
    await user.click(
      screen.getByRole("checkbox", { name: "Select Older run for comparison" }),
    );
    await user.click(screen.getByRole("button", { name: "Compare selected" }));

    await screen.findByText("Compare reports", undefined, { timeout: 5_000 });
    await waitFor(() => {
      const reportCalls = invoke.mock.calls.filter(
        ([command]) => command === "get_run_report",
      );
      expect(reportCalls).toEqual([
        ["get_run_report", { runId: "older" }],
        ["get_run_report", { runId: "newer" }],
      ]);
    });
  });

  it("drops a report moved to Trash from the comparison, and Undo brings it back", async () => {
    notify.mockReset();
    const all = [
      run({ run_id: "kept", title: "Kept run" }),
      run({ run_id: "gone", title: "Gone run" }),
    ];
    let listed = all;
    invoke.mockImplementation((command: string, args: { runId?: string }) => {
      if (command === "list_runs") return Promise.resolve(listed);
      if (command === "runs_disk_usage")
        return Promise.resolve({ count: 2, bytes: 1024 });
      if (command === "delete_run") {
        listed = listed.filter((entry) => entry.run_id !== args.runId);
        return Promise.resolve(null);
      }
      if (command === "restore_trashed_run") {
        listed = all;
        return Promise.resolve(null);
      }
      return Promise.reject(new Error(`unexpected command: ${command}`));
    });
    const user = userEvent.setup();
    render(<HistoryPage onClose={vi.fn()} />);

    await user.click(await screen.findByRole("button", { name: "Compare" }));
    await user.click(
      screen.getByRole("checkbox", { name: "Select Kept run for comparison" }),
    );
    await user.click(
      screen.getByRole("checkbox", { name: "Select Gone run for comparison" }),
    );
    expect(screen.getByText("2 of 2 selected")).toBeVisible();

    await user.click(
      screen.getByRole("button", { name: "More actions for Gone run" }),
    );
    await user.click(screen.getByRole("menuitem", { name: "Move to Trash" }));

    expect(await screen.findByText("1 of 2 selected")).toBeVisible();
    expect(
      screen.getByRole("button", { name: "Compare selected" }),
    ).toBeDisabled();
    await waitFor(() =>
      expect(screen.queryByRole("button", { name: "Gone run" })).toBeNull(),
    );
    expect(notify).toHaveBeenCalledOnce();
    const [message, , undo] = notify.mock.calls[0];
    expect(message).toBe("Moved “Gone run” to Trash.");
    expect(undo.label).toBe("Undo");
    act(() => undo.run());
    expect(
      await screen.findByRole("button", { name: "Gone run" }),
    ).toBeVisible();
    expect(invoke).toHaveBeenCalledWith("restore_trashed_run", {
      runId: "gone",
    });
  });

  it("ignores an older refresh that resolves after a newer one", async () => {
    const listResolvers: Array<(runs: RunSummary[]) => void> = [];
    invoke.mockImplementation((command: string) => {
      if (command === "list_runs") {
        return new Promise<RunSummary[]>((resolve) =>
          listResolvers.push(resolve),
        );
      }
      if (command === "runs_disk_usage") {
        return Promise.resolve({ count: 1, bytes: 1024 });
      }
      return Promise.reject(new Error(`unexpected command: ${command}`));
    });
    const user = userEvent.setup();
    render(<HistoryPage onClose={vi.fn()} />);

    await waitFor(() => expect(listResolvers).toHaveLength(1));
    await user.click(screen.getByRole("button", { name: "More actions" }));
    await user.click(screen.getByRole("menuitem", { name: "Refresh" }));
    await waitFor(() => expect(listResolvers).toHaveLength(2));

    await act(async () => {
      listResolvers[1]([run({ run_id: "fresh", title: "Fresh result" })]);
    });
    expect(await screen.findByText("Fresh result")).toBeInTheDocument();

    await act(async () => {
      listResolvers[0]([run({ run_id: "stale", title: "Stale result" })]);
    });
    expect(screen.getByText("Fresh result")).toBeInTheDocument();
    expect(screen.queryByText("Stale result")).not.toBeInTheDocument();
  });

  it("filters by status and provider, sorts by name, and paginates large histories", async () => {
    const runs = Array.from({ length: 27 }, (_, index) =>
      run({
        run_id: `run-${index}`,
        title: `Report ${String(index).padStart(2, "0")}`,
        provider: index % 2 === 0 ? "codex" : "claude",
        status: index % 3 === 0 ? "partial" : "done",
        created: `2026-08-${String((index % 23) + 1).padStart(2, "0")}T12:00:00Z`,
      }),
    );
    invoke.mockImplementation((command: string) => {
      if (command === "list_runs") return Promise.resolve(runs);
      if (command === "runs_disk_usage")
        return Promise.resolve({ count: runs.length, bytes: 1024 });
      return Promise.reject(new Error(`unexpected command: ${command}`));
    });
    const user = userEvent.setup();
    render(<HistoryPage onClose={vi.fn()} />);

    expect(await screen.findByText("Page 1 of 2")).toBeVisible();
    await user.click(screen.getByRole("button", { name: "Next" }));
    expect(screen.getByText("Page 2 of 2")).toBeVisible();
    await user.click(screen.getByRole("button", { name: "Needs you9" }));
    await user.click(screen.getByRole("button", { name: "Filters" }));
    await user.click(screen.getByRole("combobox", { name: "Filter by model" }));
    await user.click(screen.getByRole("option", { name: "ChatGPT" }));
    expect(screen.queryByText(/matching$/)).toBeNull();
    // Each status counts what it would show with the other filters.
    expect(screen.getByRole("button", { name: "Needs you5" })).toHaveAttribute(
      "aria-pressed",
      "true",
    );
    const calls = invoke.mock.calls.length;
    await user.click(screen.getByRole("button", { name: "Filters (1)" }));
    expect(
      screen.queryByRole("combobox", { name: "Filter by model" }),
    ).toBeNull();
    expect(
      screen.getByRole("button", { name: "Remove filter: Model: ChatGPT" }),
    ).toBeVisible();
    expect(invoke.mock.calls).toHaveLength(calls);
    await user.click(screen.getByRole("combobox", { name: "Sort reviews" }));
    await user.click(screen.getByRole("option", { name: "Name" }));
    const reportButtons = screen.getAllByRole("button", {
      name: /^Report \d+$/,
    });
    expect(reportButtons[0]).toHaveTextContent("Report 00");
  });

  it("marks running reviews and withholds actions the backend rejects", async () => {
    let listed = [
      run({
        run_id: "live_run",
        title: "Live review",
        status: "running",
        resumable: true,
      }),
      run({ run_id: "done_run", title: "Finished review" }),
    ];
    invoke.mockImplementation((command: string) => {
      if (command === "list_runs") return Promise.resolve(listed);
      if (command === "runs_disk_usage")
        return Promise.resolve({ count: 2, bytes: 1024 });
      return Promise.reject(new Error(`unexpected command: ${command}`));
    });
    const user = userEvent.setup();
    render(<HistoryPage onClose={vi.fn()} onRerun={vi.fn()} />);

    expect(await screen.findByText("Live review")).toBeVisible();
    expect(
      within(screen.getByRole("table")).getByText("Running", {
        selector: "span",
      }),
    ).toHaveClass("ui-status--running");
    expect(
      screen.queryByRole("button", { name: "Live review" }),
    ).not.toBeInTheDocument();
    expect(
      screen.getByRole("button", { name: "Finished review" }),
    ).toBeEnabled();
    expect(
      screen.queryByRole("button", { name: "Resume" }),
    ).not.toBeInTheDocument();
    expect(
      screen.queryByLabelText("More actions for Live review"),
    ).not.toBeInTheDocument();
    expect(
      screen.getByLabelText("More actions for Finished review"),
    ).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Running1" })).toBeVisible();

    await user.click(screen.getByRole("button", { name: "Compare" }));
    expect(
      screen.getByRole("checkbox", {
        name: "Select Live review for comparison",
      }),
    ).toBeDisabled();

    // When the queue reports the review finished, the list reloads.
    await waitFor(() => expect(listen).toHaveBeenCalled());
    const [event, onQueue] = listen.mock.calls[0];
    expect(event).toBe("runs:queue");
    listed = listed.map((entry) =>
      entry.run_id === "live_run" ? { ...entry, status: "done" } : entry,
    );
    await act(async () =>
      onQueue({
        payload: { limit: 2, runs: [{ runId: "live_run", status: "done" }] },
      }),
    );
    expect(
      await screen.findByRole("button", { name: "Live review" }),
    ).toBeEnabled();
  });

  it("starts each page and filter at the top and restores the list after a report", async () => {
    const runs = Array.from({ length: 27 }, (_, index) =>
      run({
        run_id: `run-${index}`,
        title: `Report ${String(index).padStart(2, "0")}`,
        created: `2026-08-${String((index % 23) + 1).padStart(2, "0")}T12:00:00Z`,
      }),
    );
    invoke.mockImplementation((command: string) => {
      if (command === "list_runs") return Promise.resolve(runs);
      if (command === "runs_disk_usage")
        return Promise.resolve({ count: runs.length, bytes: 1024 });
      if (command === "get_run_report")
        return Promise.resolve({ step_outputs: [], failed_steps: [] });
      if (command === "read_artifact")
        return Promise.resolve({ text: "# Saved report" });
      return Promise.reject(new Error(`unexpected command: ${command}`));
    });
    const user = userEvent.setup();
    render(<HistoryPage onClose={vi.fn()} />);
    await screen.findByText("Page 1 of 2");
    const list = () =>
      screen
        .getAllByRole("button", { name: /^Report \d+$/ })[0]
        .closest(".overflow-auto") as HTMLElement;

    list().scrollTop = 900;
    await user.click(screen.getByRole("button", { name: "Next" }));
    expect(list().scrollTop).toBe(0);

    list().scrollTop = 300;
    await user.type(
      screen.getByRole("searchbox", { name: "Filter reviews" }),
      "Report",
    );
    expect(list().scrollTop).toBe(0);

    list().scrollTop = 450;
    await user.click(
      screen.getAllByRole("button", { name: /^Report \d+$/ })[1],
    );
    await user.click(
      await screen.findByRole("button", { name: "Review history" }),
    );
    await screen.findByText("Page 1 of 2");
    expect(list().scrollTop).toBe(450);
  });

  it("follows a cited source supplied after the run route has committed", async () => {
    invoke.mockImplementation((command: string) => {
      if (command === "list_runs") return Promise.resolve([run({})]);
      if (command === "runs_disk_usage")
        return Promise.resolve({ count: 1, bytes: 1024 });
      if (command === "get_run_report")
        return Promise.resolve({ step_outputs: [], failed_steps: [] });
      if (command === "read_artifact")
        return Promise.resolve({ text: "# Saved report" });
      return Promise.reject(new Error(`unexpected command: ${command}`));
    });
    const view = render(
      <HistoryPage onClose={vi.fn()} initialRunId="abc_run" />,
    );
    expect(await screen.findByRole("tab", { name: "Report" })).toHaveAttribute(
      "aria-selected",
      "true",
    );

    view.rerender(
      <HistoryPage
        onClose={vi.fn()}
        initialRunId="abc_run"
        initialSourceSelection={{ page: 12 }}
      />,
    );
    await waitFor(() =>
      expect(screen.getByRole("tab", { name: "Sources" })).toHaveAttribute(
        "aria-selected",
        "true",
      ),
    );
  });
  it("keeps two comparison slots across filters and refuses a third selection", async () => {
    invoke.mockImplementation(async (command) =>
      command === "list_runs"
        ? ["Alpha", "Beta", "Gamma"].map((title) =>
            run({ run_id: title, title }),
          )
        : command === "runs_disk_usage"
          ? { count: 3, bytes: 300 }
          : undefined,
    );
    const user = userEvent.setup();
    render(<HistoryPage onClose={vi.fn()} />);
    await screen.findByRole("button", { name: "Alpha" });
    await user.click(screen.getByRole("button", { name: "Compare" }));
    await user.click(
      screen.getByRole("checkbox", { name: "Select Alpha for comparison" }),
    );
    await user.click(
      screen.getByRole("checkbox", { name: "Select Beta for comparison" }),
    );
    expect(
      screen.getByRole("checkbox", { name: "Select Gamma for comparison" }),
    ).toBeDisabled();
    await user.type(
      screen.getByRole("searchbox", { name: "Filter reviews" }),
      "Gamma",
    );
    expect(
      screen.getByRole("button", { name: "Remove Alpha from comparison" }),
    ).toBeVisible();
    expect(
      screen.getByRole("button", { name: "Remove Beta from comparison" }),
    ).toBeVisible();
    await user.click(
      screen.getByRole("button", { name: "Remove Alpha from comparison" }),
    );
    expect(
      screen.getByRole("checkbox", { name: "Select Gamma for comparison" }),
    ).toBeEnabled();
    await user.click(screen.getByRole("button", { name: "Clear filters" }));
    expect(
      screen.getByRole("searchbox", { name: "Filter reviews" }),
    ).toHaveValue("");
  });

  describe("navigating to History while it is open", () => {
    // Derives the run from the route, as the app shell does.
    function RoutedHistory() {
      const { route } = useRouteSnapshot();
      return (
        <HistoryPage
          onClose={vi.fn()}
          initialRunId={route.page === "history" ? route.runId : null}
        />
      );
    }
    const savedRoute = () => localStorage.getItem("pipeline.ui.route");
    beforeEach(() => {
      invoke.mockImplementation((command: string) => {
        if (command === "list_runs")
          return Promise.resolve([
            run({ run_id: "first", title: "First report" }),
            run({ run_id: "second", title: "Second report" }),
          ]);
        if (command === "runs_disk_usage")
          return Promise.resolve({ count: 2, bytes: 1024 });
        if (command === "get_run_report")
          return Promise.resolve({ step_outputs: [], failed_steps: [] });
        if (command === "read_artifact")
          return Promise.resolve({ text: "# Saved report" });
        return Promise.reject(new Error(`unexpected command: ${command}`));
      });
    });

    it("returns to the list when History is chosen again with a report open", async () => {
      act(() => router.apply({ page: "history" }));
      const user = userEvent.setup();
      render(<RoutedHistory />);
      await user.click(
        await screen.findByRole("button", { name: "First report" }),
      );
      await screen.findByRole("button", { name: "Review history" });
      expect(savedRoute()).toContain("first");

      act(() => router.apply({ page: "history" }));
      expect(
        await screen.findByRole("button", { name: "Second report" }),
      ).toBeVisible();
      expect(
        screen.queryByRole("button", { name: "Review history" }),
      ).not.toBeInTheDocument();
    });

    it("reopens a report the route already names after the user went back", async () => {
      act(() => router.apply({ page: "history", runId: "first" }));
      const user = userEvent.setup();
      render(<RoutedHistory />);
      await user.click(
        await screen.findByRole("button", { name: "Review history" }),
      );
      await screen.findByRole("button", { name: "First report" });
      // A closed report must not reopen on the next launch.
      expect(savedRoute()).not.toContain("first");

      act(() => router.apply({ page: "history", runId: "first" }));
      expect(
        await screen.findByRole("button", { name: "Review history" }),
      ).toBeVisible();
    });

    it("leaves a comparison when History is chosen again", async () => {
      act(() => router.apply({ page: "history" }));
      const user = userEvent.setup();
      render(<RoutedHistory />);
      await user.click(await screen.findByRole("button", { name: "Compare" }));
      await user.click(
        screen.getByRole("checkbox", {
          name: "Select First report for comparison",
        }),
      );
      await user.click(
        screen.getByRole("checkbox", {
          name: "Select Second report for comparison",
        }),
      );
      await user.click(
        screen.getByRole("button", { name: "Compare selected" }),
      );
      await screen.findByText("Compare reports", undefined, { timeout: 5_000 });

      act(() => router.apply({ page: "history" }));
      expect(
        await screen.findByRole("button", { name: "Second report" }),
      ).toBeVisible();
      expect(screen.queryByText("Compare reports")).not.toBeInTheDocument();
    });
  });
});
