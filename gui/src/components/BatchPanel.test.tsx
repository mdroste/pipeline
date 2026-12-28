import { beforeEach, describe, expect, it, vi } from "vitest";
import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import BatchPanel from "./BatchPanel";
import { rememberBatch } from "../lib/reviewBatch";
import type { QueuedRun } from "../lib/reviewTypes";

const invoke = vi.hoisted(() => vi.fn());
const confirmDialog = vi.hoisted(() => vi.fn(async () => true));
vi.mock("@tauri-apps/api/core", () => ({ invoke }));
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

describe("BatchPanel", () => {
  beforeEach(() => {
    invoke.mockReset();
    invoke.mockResolvedValue(undefined);
    confirmDialog.mockClear();
    localStorage.clear();
  });

  it("distinguishes identical filenames and opens the partial result by keyboard", async () => {
    const open = vi.fn();
    const user = userEvent.setup();
    render(
      <BatchPanel
        onOpenRun={open}
        runs={[
          run("a", { batchId: "batch", inputPath: "/papers/old/out/main.pdf" }),
          run("b", {
            batchId: "batch",
            inputPath: "C:\\papers\\new\\out\\main.pdf",
            partial: true,
          }),
          run("c", { batchId: "batch", inputPath: "/papers/other/main.pdf" }),
        ]}
      />,
    );
    expect(screen.getByText("old/out")).toBeVisible();
    expect(screen.getByText("other")).toBeVisible();
    const label = screen.getByText("new/out");
    label.parentElement!.focus();
    expect(await screen.findByRole("tooltip")).toHaveTextContent(
      "C:\\papers\\new\\out\\main.pdf",
    );
    await user.tab();
    await user.keyboard("{Enter}");
    expect(open).toHaveBeenCalledWith("run-b");
  });

  it("offers New review when there is no batch", async () => {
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
    expect(rows[0]).toHaveTextContent("2m");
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

  it("uses the newest accepted legacy keys when storage is full", async () => {
    rememberBatch({ keys: ["old"], startedAt: Date.now() - 3000 });
    const storage = vi.spyOn(localStorage, "setItem").mockImplementation(() => {
      throw new DOMException("full", "QuotaExceededError");
    });
    try {
      rememberBatch({ keys: ["new", "next"], startedAt: Date.now() });
    } finally {
      storage.mockRestore();
    }
    expect(localStorage.getItem("pipeline.review.latestBatch")).toBeNull();
    const rows = ["old", "new", "next"].map((k) =>
      run(k, { status: "queued", finishedAt: null }),
    );
    render(<BatchPanel onOpenRun={vi.fn()} runs={rows} />);
    await userEvent
      .setup()
      .click(screen.getByRole("button", { name: "Stop batch" }));
    expect(invoke.mock.calls).toEqual([
      ["cancel_pipeline", { runKey: "new" }],
      ["cancel_pipeline", { runKey: "next" }],
    ]);
  });

  it("stops a large batch with one request and never substitutes a different batch", async () => {
    const runs = [
      run("old", { batchId: "previous", status: "running" }),
      ...Array.from({ length: 100 }, (_, i) =>
        run(String(i), {
          batchId: "current",
          status: i % 3 === 0 ? "done" : i === 1 ? "running" : "queued",
        }),
      ),
    ];
    const panel = render(<BatchPanel onOpenRun={vi.fn()} runs={runs} />);
    expect(
      screen.getByRole("heading", { name: /100 documents/ }),
    ).toBeVisible();
    await userEvent
      .setup()
      .click(screen.getByRole("button", { name: "Stop batch" }));
    expect(invoke.mock.calls).toEqual([
      ["cancel_review_batch", { batchId: "current" }],
    ]);
    panel.rerender(
      <BatchPanel batchId="previous" onOpenRun={vi.fn()} runs={runs} />,
    );
    expect(screen.getByText("old.pdf")).toBeVisible();
    panel.rerender(
      <BatchPanel batchId="dismissed" onOpenRun={vi.fn()} runs={runs} />,
    );
    expect(screen.queryByRole("button", { name: "Stop batch" })).toBeNull();
  });
});
