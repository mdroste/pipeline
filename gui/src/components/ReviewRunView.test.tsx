import { describe, expect, it, vi } from "vitest";
import { render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import type { ComponentProps } from "react";
import ReviewRunView from "./ReviewRunView";
import { queuedRun } from "../test/queuedRunFixture";

const invoke = vi.hoisted(() => vi.fn(async (..._args: unknown[]) => {}));
vi.mock("@tauri-apps/api/core", () => ({ invoke }));

function renderView(overrides: Partial<ComponentProps<typeof ReviewRunView>>) {
  const props: ComponentProps<typeof ReviewRunView> = {
    run: null,
    runs: [],
    limit: 2,
    state: { kind: "idle" },
    plan: null,
    stageHistory: [],
    runStartedAt: null,
    passTimes: {},
    reviewRouting: null,
    onCancel: vi.fn(),
    onNewReview: vi.fn(),
    onOpenHistory: vi.fn(),
    ...overrides,
  };
  render(<ReviewRunView {...props} />);
  return props;
}

describe("ReviewRunView", () => {
  it("explains a queued review and lets it leave the queue", async () => {
    const user = userEvent.setup();
    const runs = [
      queuedRun("a", "running"),
      queuedRun("b", "running"),
      queuedRun("draft", "queued"),
    ];
    const props = renderView({ run: runs[2], runs });

    expect(screen.getByRole("heading", { name: "draft.pdf" })).toBeVisible();
    expect(
      screen.getByText(/one of the 2 running reviews finishes/),
    ).toBeVisible();
    expect(
      screen.getByText(/stays in Activity until it finishes/),
    ).toBeVisible();
    await user.click(screen.getByRole("button", { name: "Remove from queue" }));
    expect(props.onCancel).toHaveBeenCalledOnce();
    await user.click(
      screen.getByRole("button", { name: "More review actions" }),
    );
    await user.click(
      screen.getByRole("menuitem", { name: "Set up another review" }),
    );
    expect(props.onNewReview).toHaveBeenCalledOnce();
  });

  it("shows a running review's progress with its name and stop action", async () => {
    const user = userEvent.setup();
    const props = renderView({
      run: queuedRun("draft", "running"),
      state: { kind: "extracting" },
    });

    expect(screen.getByText("draft.pdf")).toBeVisible();
    expect(screen.queryByRole("button", { name: "Pause parsing" })).toBeNull();
    const stop = screen.getByRole("button", { name: "Stop review" });
    await user.hover(stop);
    expect(
      await screen.findByRole("tooltip", {
        name: "Stopping this review doesn’t stop other work in your projects.",
      }),
    ).toBeVisible();
    await user.click(stop);
    expect(props.onCancel).toHaveBeenCalledOnce();
  });

  it.each([false, true])(
    "controls only the current Full Parser parse (paused %s)",
    async (paused) => {
      const user = userEvent.setup();
      const run = queuedRun("paper", "running", {
        stage: "extracting",
        paddlePaused: paused,
      });
      const props = renderView({ run, state: { kind: "extracting" } });
      const label = paused ? "Resume parsing" : "Pause parsing";
      await user.click(screen.getByRole("button", { name: label }));
      expect(invoke).toHaveBeenCalledWith("set_paddle_paused", {
        runKey: "paper",
        paused: !paused,
      });
      if (paused)
        expect(screen.getByText(/Full Parser is paused/)).toBeVisible();
      await user.click(screen.getByRole("button", { name: "Stop review" }));
      expect(props.onCancel).toHaveBeenCalledOnce();
    },
  );

  it("says the parse is paused in the step list and the title", () => {
    const run = queuedRun("paper", "running", {
      stage: "extracting",
      paddlePaused: true,
    });
    renderView({ run, runs: [run], state: { kind: "extracting" } });

    expect(
      screen.getByRole("button", { name: /^Reading the document/ }),
    ).toHaveTextContent("Paused");
    expect(
      screen.getByRole("heading", { name: "Parsing paused" }),
    ).toBeVisible();
    expect(screen.queryByText(/Full Parser paused/)).toBeNull();
  });

  it("centers the queue message with auto margins so a tall view stays scrollable from its top", () => {
    renderView({ run: queuedRun("draft", "queued"), runs: [] });

    // Cross-axis centering (items-center) overflows tall content above the
    // scroll origin; auto margins collapse to zero instead.
    const content = screen.getByTestId("review-run-content");
    expect(content).toHaveClass("my-auto");
    expect(content.parentElement).toHaveClass("min-h-full");
    expect(content.parentElement).not.toHaveClass("items-center");
    expect(content.parentElement).not.toHaveClass("h-full");
  });

  it("shows a failure known only from the queue without inventing stages", () => {
    renderView({
      run: queuedRun("draft", "failed", { error: "usage limit reached" }),
      state: { kind: "error", message: "usage limit reached" },
    });

    expect(screen.getByRole("alert")).toHaveTextContent(
      "Couldn’t finish this review.usage limit reached",
    );
    expect(screen.queryByText("Progress")).not.toBeInTheDocument();
  });

  it("sends finished reviews whose result left memory to history", async () => {
    const user = userEvent.setup();
    const props = renderView({
      run: queuedRun("draft", "done", {
        resultAvailable: false,
        runId: "20261026-1",
      }),
    });

    await user.click(screen.getByRole("button", { name: "Open report" }));
    expect(props.onOpenHistory).toHaveBeenCalledWith("20261026-1");
  });

  it("heads a finished review with failed steps as a partial result", () => {
    renderView({
      run: queuedRun("draft", "done", {
        partial: true,
        resultAvailable: false,
        runId: "20261026-1",
      }),
    });
    expect(screen.getByText("Partial result")).toBeVisible();
    expect(screen.queryByText("Finished")).not.toBeInTheDocument();
  });

  it("says when a review is no longer listed", async () => {
    const user = userEvent.setup();
    const props = renderView({ run: null });

    expect(screen.getByText("This review is no longer listed.")).toBeVisible();
    await user.click(
      screen.getByRole("button", { name: "Open review history" }),
    );
    expect(props.onOpenHistory).toHaveBeenCalledWith();
  });
});

it("offers saved outputs and resumes the failed review without creating a fresh one", async () => {
  const props = renderView({
    run: queuedRun("draft", "failed", { runId: "saved", resumable: true }),
    state: { kind: "error", message: "Connection lost" },
    onResume: vi.fn(),
    onConnections: vi.fn(),
  });
  const user = userEvent.setup();
  await user.click(
    screen.getByRole("button", { name: "Resume unfinished steps" }),
  );
  expect(props.onResume).toHaveBeenCalledWith("saved");
  expect(props.onNewReview).not.toHaveBeenCalled();
  await user.click(screen.getByRole("button", { name: "Open saved outputs" }));
  expect(props.onOpenHistory).toHaveBeenCalledWith("saved");
});

it("keeps one action on a failed review's header and the rest in its menu", async () => {
  const props = renderView({
    run: queuedRun("draft", "failed", { runId: "saved", resumable: true }),
    state: { kind: "error", message: "Connection lost" },
    onResume: vi.fn(),
    onConnections: vi.fn(),
  });
  const header = screen.getByRole("banner");
  expect(
    within(header)
      .getAllByRole("button")
      .map((button) => button.textContent || button.getAttribute("aria-label")),
  ).toEqual(["Resume unfinished steps", "More review actions"]);
  const user = userEvent.setup();
  await user.click(screen.getByRole("button", { name: "More review actions" }));
  expect(
    within(screen.getByRole("menu"))
      .getAllByRole("menuitem")
      .map((item) => item.textContent),
  ).toEqual(["Open in Review history", "Model settings", "Start a new review"]);
  await user.click(screen.getByRole("menuitem", { name: "Model settings" }));
  expect(props.onConnections).toHaveBeenCalledOnce();
});

it.each([
  ["before its folder exists", {}],
  ["before its document was saved", { runId: "saved", resumable: false }],
])("offers no Resume for a review that stopped %s", async (_when, saved) => {
  renderView({
    run: queuedRun("draft", "failed", saved),
    state: { kind: "error", message: "The PDF can't be read" },
    onResume: vi.fn(),
  });
  expect(
    screen.queryByRole("button", { name: "Resume unfinished steps" }),
  ).not.toBeInTheDocument();
  expect(
    screen.queryByRole("button", { name: "Open saved outputs" }),
  ).not.toBeInTheDocument();
});
