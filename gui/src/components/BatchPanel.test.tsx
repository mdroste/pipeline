import { beforeEach, describe, expect, it, vi } from "vitest";
import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import BatchPanel from "./BatchPanel";
import { rememberBatch } from "../lib/reviewBatch";
import type { BatchJob, QueuedRun } from "../lib/reviewTypes";

const invoke = vi.hoisted(() => vi.fn());
const listen = vi.hoisted(() => vi.fn());
const confirmDialog = vi.hoisted(() => vi.fn(async () => true));
vi.mock("@tauri-apps/api/core", () => ({ invoke }));
vi.mock("@tauri-apps/api/event", () => ({ listen }));
vi.mock("./DialogService", () => ({ confirmDialog, notify: vi.fn() }));

function run(key: string, patch: Partial<QueuedRun> = {}): QueuedRun {
  return {
    key,
    kind: "review",
    label: `${key}.pdf`,
    inputPath: `/papers/${key}.pdf`,
    profileName: "Paper Review",
    status: "done",
    stage: null,
    stageLabel: null,
    waiting: null,
    queuedAt: 0,
    startedAt: 1_000,
    finishedAt: 121_000,
    runId: `run-${key}`,
    error: null,
    partial: false,
    resultAvailable: true,
    ...patch,
  };
}

function mockBackend(jobs: BatchJob[] = []) {
  invoke.mockImplementation((command: string) => {
    if (command === "get_batch_status") return Promise.resolve(jobs);
    if (command === "list_profiles")
      return Promise.resolve([
        { id: "review", name: "Paper Review", step_count: 3, builtin: true },
      ]);
    if (command === "cancel_pipeline" || command === "cancel_batch")
      return Promise.resolve();
    return Promise.reject(new Error(`unexpected command: ${command}`));
  });
}

describe("BatchPanel", () => {
  beforeEach(() => {
    invoke.mockReset();
    listen.mockReset();
    listen.mockResolvedValue(() => {});
    confirmDialog.mockClear();
    localStorage.clear();
  });

  it("offers New review when there is no batch", async () => {
    mockBackend();
    const onNewReview = vi.fn();
    render(
      <BatchPanel onOpenRun={vi.fn()} runs={[]} onNewReview={onNewReview} />,
    );
    expect(
      screen.getByRole("heading", { level: 1, name: "Batch reviews" }),
    ).toBeVisible();
    expect(screen.getByText("No batch yet.")).toBeVisible();
    await userEvent
      .setup()
      .click(screen.getByRole("button", { name: "New review" }));
    expect(onNewReview).toHaveBeenCalled();
    // Batches start from New review: no setup form remains here.
    expect(screen.queryByRole("button", { name: /Add files/ })).toBeNull();
  });

  it("shows the latest New review batch with plain statuses and its reports", async () => {
    mockBackend();
    rememberBatch({ keys: ["a", "b", "c"], startedAt: Date.now() - 60_000 });
    const onOpenQueuedRun = vi.fn();
    render(
      <BatchPanel
        onOpenRun={vi.fn()}
        onOpenQueuedRun={onOpenQueuedRun}
        runs={[
          run("a"),
          run("b", { status: "failed", error: "Provider refused." }),
          run("c", { status: "running", finishedAt: null }),
          run("other"),
        ]}
      />,
    );
    expect(
      screen.getByRole("heading", {
        level: 1,
        name: "Batch reviews · 3 documents",
      }),
    ).toBeVisible();
    expect(screen.getByText(/^Paper Review · started/)).toBeVisible();
    expect(screen.getByRole("status")).toHaveTextContent(
      "1 of 3 reviews finished · 1 failed",
    );
    const rows = within(
      screen.getByRole("list", { name: "Documents in this batch" }),
    ).getAllByRole("listitem");
    expect(rows).toHaveLength(3);
    expect(rows[0]).toHaveTextContent("a.pdf");
    expect(rows[0]).toHaveTextContent("Finished");
    expect(rows[0]).toHaveTextContent("2m 0s");
    expect(rows[1]).toHaveTextContent("Failed");
    expect(rows[2]).toHaveTextContent("Running");
    expect(screen.queryByText(/done|pending|snapshot/)).toBeNull();
    const open = within(rows[0]).getByRole("button", { name: "Open report" });
    expect(open).not.toHaveClass("text-blue-600");
    await userEvent.setup().click(open);
    expect(onOpenQueuedRun).toHaveBeenCalledWith("a");
    expect(within(rows[1]).getByText("Why b.pdf failed")).toBeVisible();
  });

  it("confirms before stopping the reviews still running or waiting", async () => {
    mockBackend();
    rememberBatch({ keys: ["a", "b", "c"], startedAt: Date.now() });
    render(
      <BatchPanel
        onOpenRun={vi.fn()}
        runs={[
          run("a"),
          run("b", { status: "running", finishedAt: null }),
          run("c", { status: "queued", startedAt: null, finishedAt: null }),
        ]}
      />,
    );
    const stop = screen.getByRole("button", { name: "Stop batch" });
    expect(stop).not.toHaveClass("ui-button--danger");
    await userEvent.setup().click(stop);
    expect(confirmDialog).toHaveBeenCalledWith(
      expect.stringContaining("Finished reviews stay in Review history"),
      expect.objectContaining({
        title: "Stop this batch?",
        confirmLabel: "Stop batch",
      }),
    );
    await waitFor(() =>
      expect(invoke).toHaveBeenCalledWith("cancel_pipeline", { runKey: "b" }),
    );
    expect(invoke).toHaveBeenCalledWith("cancel_pipeline", { runKey: "c" });
    expect(invoke).not.toHaveBeenCalledWith("cancel_pipeline", {
      runKey: "a",
    });
  });

  it("shows a batch from an earlier version while it runs", async () => {
    mockBackend([
      {
        path: "/papers/old.pdf",
        name: "old.pdf",
        status: "running",
        run_id: null,
        error: null,
        duration_secs: 0,
        profile_id: "review",
        profile_snapshot_id: "snapshot-123",
      },
      {
        path: "/papers/done.pdf",
        name: "done.pdf",
        status: "done",
        run_id: "run-done",
        error: null,
        duration_secs: 42,
        profile_id: "review",
      },
    ]);
    const onOpenRun = vi.fn();
    render(<BatchPanel onOpenRun={onOpenRun} runs={[]} />);
    expect(
      await screen.findByRole("heading", {
        level: 1,
        name: "Batch reviews · 2 documents",
      }),
    ).toBeVisible();
    expect(await screen.findByText("Paper Review")).toBeVisible();
    expect(screen.queryByText(/snapshot-123/)).toBeNull();
    await userEvent
      .setup()
      .click(screen.getByRole("button", { name: "Open report" }));
    expect(onOpenRun).toHaveBeenCalledWith("run-done");
    await userEvent
      .setup()
      .click(screen.getByRole("button", { name: "Stop batch" }));
    await waitFor(() =>
      expect(invoke.mock.calls.map(([command]) => command)).toContain(
        "cancel_batch",
      ),
    );
  });
});
