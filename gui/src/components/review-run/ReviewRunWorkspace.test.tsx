import { describe, expect, it, vi, beforeEach } from "vitest";
import { act, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import type { ComponentProps } from "react";
import ReviewRunWorkspace from "./ReviewRunWorkspace";
import * as progress from "../../lib/progressStages";
import { queuedRun } from "../../test/queuedRunFixture";
import type {
  LlmRequestDetails,
  LogEntry,
  RuntimeStage,
} from "../../lib/reviewRuntimeTypes";

const invoke = vi.hoisted(() =>
  vi.fn((..._args: unknown[]): Promise<unknown> => Promise.resolve()),
);
vi.mock("@tauri-apps/api/core", () => ({ invoke }));

const stage = (
  id: string,
  kind: RuntimeStage["kind"],
  label: string,
  status: RuntimeStage["status"],
  passes: RuntimeStage["passes"] = {},
  steps: Array<[string, string]> = [],
): RuntimeStage => ({
  id,
  kind,
  label,
  stepIds: steps.map(([stepId]) => stepId),
  stepLabels: steps.map(([, stepLabel]) => stepLabel),
  mergeStepIds: [],
  mergeStepLabels: [],
  passes,
  status,
});

const prep = [
  stage("extracting", "extracting", "Creating document bundle", "done"),
  stage("orienting", "orienting", "Choosing reviewers", "done"),
];
const wave = (status: RuntimeStage["status"] = "active") =>
  stage(
    "wave-1",
    "dispatching",
    "Parallel agent wave",
    status,
    {
      "technical/claude": status === "active" ? "running" : "done",
      "technical/codex": status === "active" ? "running" : "done",
      exposition: "done",
    },
    [
      ["technical", "Technical"],
      ["exposition", "Exposition"],
    ],
  );
const validation = (status: RuntimeStage["status"] = "active") =>
  stage(
    "wave-2",
    "synthesizing",
    "Sequential agent wave",
    status,
    { validate: status === "active" ? "running" : "error" },
    [["validate", "Validate feedback"]],
  );

const request = (provider: string, label: string) =>
  ({
    provider,
    provider_label: label,
    transport: "cli",
    model: `${provider}-model`,
    model_policy: "workflow default",
    effort: "high",
    tools: [],
    timeout_secs: 600,
    max_output_tokens: null,
    output_format: "markdown",
    prompt: "Review the paper.",
    prompt_chars: 17,
    system_prompt: null,
    shared_context: null,
    shared_context_chars: 0,
    pdf_attached: false,
    write_enabled: false,
    working_directory: null,
    read_directories: [],
    write_directory: null,
    local_endpoint: null,
  }) as LlmRequestDetails;

const entry = (line: string, extra: Partial<LogEntry> = {}): LogEntry => ({
  line,
  session: null,
  label: null,
  level: "info",
  t: 0,
  ...extra,
});

const logs: LogEntry[] = [
  entry("Extracting the PDF", { stage: "extracting" }),
  entry("LLM request · Claude", {
    session: 1,
    pass: "technical/claude",
    stage: "wave-1",
    label: "Step: Technical [Claude]",
    request: request("claude", "Claude"),
  }),
  entry("Reading section 4", {
    session: 1,
    pass: "technical/claude",
    stage: "wave-1",
  }),
  entry("Model output updated", {
    session: 1,
    pass: "technical/claude",
    response: {
      text: "## Comments\n\n1. The instrument is weak.",
      state: "streaming",
    },
  }),
  entry("Checking Table 2", {
    session: 2,
    pass: "technical/codex",
    stage: "wave-1",
    label: "Step: Technical [Codex]",
  }),
];

function renderWorkspace(
  overrides: Partial<ComponentProps<typeof ReviewRunWorkspace>> = {},
) {
  const props: ComponentProps<typeof ReviewRunWorkspace> = {
    run: queuedRun("draft", "running"),
    state: { kind: "dispatching", passes: {} },
    plan: null,
    stageHistory: [...prep, wave()],
    runStartedAt: Date.now() - 65_000,
    passTimes: {
      "technical/claude": { start: Date.now() - 30_000 },
      "technical/codex": { start: Date.now() - 20_000 },
      exposition: { start: Date.now() - 40_000, end: Date.now() - 10_000 },
    },
    reviewRouting: null,
    logs,
    ...overrides,
  };
  const view = render(<ReviewRunWorkspace {...props} />);
  return {
    ...view,
    rerenderWith: (next: Partial<ComponentProps<typeof ReviewRunWorkspace>>) =>
      view.rerender(<ReviewRunWorkspace {...props} {...next} />),
  };
}

const steps = () => screen.getByRole("complementary", { name: "Review steps" });

describe("ReviewRunWorkspace", () => {
  beforeEach(() => invoke.mockClear());

  it("shares the stage list and leaves its rows alone when only logs change", () => {
    const build = vi.spyOn(progress, "buildProgressStages");
    const passStatus = vi.spyOn(progress, "passStatusState");
    try {
      const { rerenderWith } = renderWorkspace();
      expect(build).toHaveBeenCalledOnce();
      expect(passStatus).toHaveBeenCalled();
      passStatus.mockClear();
      rerenderWith({
        logs: [...logs, entry("Checking Table 3", { pass: "technical/codex" })],
      });
      expect(screen.getByText("Checking Table 3")).toBeVisible();
      expect(build).toHaveBeenCalledOnce();
      expect(passStatus).not.toHaveBeenCalled();

      rerenderWith({ stageHistory: [...prep, wave("done"), validation()] });
      expect(build).toHaveBeenCalledTimes(2);
      expect(within(steps()).getByText("Validate feedback")).toBeVisible();
    } finally {
      build.mockRestore();
      passStatus.mockRestore();
    }
  });

  it("opens on Now: the step, the clock, and each running reviewer's latest line", () => {
    renderWorkspace({
      reviewRouting: {
        primaryDomain: "Economics",
        subject: "Monetary transmission",
        specialistIds: [],
        specialistLabels: [],
      },
    });
    expect(
      screen.getByRole("heading", {
        level: 2,
        name: "Independent reviewers",
      }),
    ).toBeVisible();
    // The run clock shows once.
    expect(screen.getAllByText("1m 5s")).toHaveLength(1);
    const running = screen.getByRole("region", { name: "Running now" });
    // The list counts who has finished; this names who has not.
    expect(within(running).getAllByRole("button")).toHaveLength(2);
    expect(
      within(steps()).getByRole("button", { name: /^Independent reviewers/ }),
    ).toHaveTextContent("1 of 3");
    // A reviewer that has started writing says so, not what it read last.
    expect(
      within(running).getByRole("button", { name: /Technical \(Claude\)/ }),
    ).toHaveTextContent("Model output updated");
    expect(
      within(running).getByRole("button", { name: /Technical \(Codex\)/ }),
    ).toHaveTextContent("Checking Table 2");
    expect(
      screen.getByRole("region", { name: "About this paper" }),
    ).toHaveTextContent("Monetary transmission");
    // The running step's own row stands for the live view.
    expect(
      within(steps()).getByRole("button", { name: /^Independent reviewers/ }),
    ).toHaveAttribute("aria-current", "true");
  });

  it("opens a step from the list and stays on it while the review moves on", async () => {
    const user = userEvent.setup();
    const { rerenderWith } = renderWorkspace();
    await user.click(
      within(steps()).getByRole("button", { name: /Technical \(Claude\)/ }),
    );
    expect(
      screen.getByRole("heading", { level: 2, name: "Technical (Claude)" }),
    ).toBeVisible();
    // The output reads as a document, not as raw text.
    expect(screen.getByRole("heading", { name: "Comments" })).toBeVisible();
    expect(screen.getByText("The instrument is weak.")).toBeVisible();
    expect(screen.getByText("Live output")).toBeVisible();

    rerenderWith({
      state: { kind: "synthesizing", passes: {} },
      stageHistory: [...prep, wave("done"), validation()],
    });
    expect(
      screen.getByRole("heading", { level: 2, name: "Technical (Claude)" }),
    ).toBeVisible();
    // The list says what is running instead, and leads back to it.
    await user.click(
      within(steps()).getByRole("button", { name: /^Validate feedback/ }),
    );
    expect(
      screen.getByRole("heading", { level: 2, name: "Validate feedback" }),
    ).toBeVisible();
    expect(screen.getByRole("region", { name: "Running now" })).toBeVisible();
  });

  it("shows only the step's own lines and the request it sent", async () => {
    const user = userEvent.setup();
    renderWorkspace();
    await user.click(
      within(steps()).getByRole("button", { name: /Technical \(Claude\)/ }),
    );
    await user.click(screen.getByRole("tab", { name: /Activity/ }));
    const panel = screen.getByRole("tabpanel");
    expect(panel).toHaveTextContent("Reading section 4");
    expect(panel).not.toHaveTextContent("Checking Table 2");
    expect(panel).not.toHaveTextContent("Extracting the PDF");

    await user.click(screen.getByRole("tab", { name: "Request" }));
    expect(
      screen.getByRole("region", { name: "Request details" }),
    ).toHaveTextContent("claude-model");
  });

  it("comes back to Now with Esc, the Now button, and the running step's row", async () => {
    const user = userEvent.setup();
    renderWorkspace();
    const open = () =>
      user.click(
        within(steps()).getByRole("button", { name: /Technical \(Codex\)/ }),
      );
    const onNow = () =>
      expect(
        screen.getByRole("region", { name: "Running now" }),
      ).toBeInTheDocument();

    await open();
    // Focus inside the step returns to the row that opens the live view.
    screen.getByRole("tab", { name: /Activity/ }).focus();
    await user.keyboard("{Escape}");
    onNow();
    const row = () =>
      within(steps()).getByRole("button", { name: /^Independent reviewers/ });
    await waitFor(() => expect(row()).toHaveFocus());

    await open();
    await user.click(screen.getByRole("button", { name: "Now" }));
    onNow();

    await open();
    await user.click(row());
    onNow();
  });

  it("leaves Esc to an open dialog", async () => {
    const user = userEvent.setup();
    renderWorkspace();
    await user.click(
      within(steps()).getByRole("button", { name: /Technical \(Codex\)/ }),
    );
    const dialog = document.createElement("dialog");
    dialog.setAttribute("open", "");
    const button = document.createElement("button");
    button.textContent = "Keep running";
    dialog.append(button);
    document.body.append(dialog);
    button.focus();
    await user.keyboard("{Escape}");
    expect(
      screen.getByRole("heading", { level: 2, name: "Technical (Codex)" }),
    ).toBeInTheDocument();
    dialog.remove();
  });

  it("gives a single running step its own Stop", async () => {
    const user = userEvent.setup();
    renderWorkspace({
      state: { kind: "synthesizing", passes: {} },
      stageHistory: [...prep, wave("done"), validation()],
      passTimes: { validate: { start: Date.now() - 12_000 } },
    });
    const running = screen.getByRole("region", { name: "Running now" });
    // Its name and time are already on the page, so its card repeats neither.
    expect(running).not.toHaveTextContent("Validate feedback");
    expect(
      screen.getByRole("heading", { level: 2, name: "Validate feedback" }),
    ).toBeVisible();
    expect(within(steps()).getByText("12s")).toBeVisible();
    await user.click(
      within(running).getByRole("button", { name: "Stop step" }),
    );
    expect(invoke).toHaveBeenCalledWith("cancel_pass", {
      passKey: "validate",
      runKey: "draft",
    });
    expect(
      within(running).getByRole("button", { name: "Stopping…" }),
    ).toBeDisabled();
  });

  it("checks the same run before retrying a failed step stop across views", async () => {
    const user = userEvent.setup();
    renderWorkspace();
    const target = { runKey: "draft", passKey: "technical/claude" };
    invoke
      .mockRejectedValueOnce(new Error("Request failed"))
      .mockResolvedValueOnce({
        runs: [queuedRun("draft", "running", { stages: [wave()] })],
      });
    await user.click(
      within(steps()).getByRole("button", { name: /Technical \(Claude\)/ }),
    );
    await user.click(screen.getByRole("button", { name: "Stop step" }));
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "Couldn’t stop Technical (Claude)",
    );
    expect(invoke.mock.calls).toEqual([
      ["cancel_pass", target],
      ["list_run_queue"],
    ]);
    await user.keyboard("{Escape}");
    const running = screen.getByRole("region", { name: "Running now" });
    await user.click(within(running).getByRole("button", { name: "Retry" }));
    expect(invoke).toHaveBeenLastCalledWith("cancel_pass", target);
    expect(screen.queryByRole("alert")).toBeNull();
    await user.click(
      within(steps()).getByRole("button", { name: /Technical \(Claude\)/ }),
    );
    expect(screen.getByRole("button", { name: "Stopping…" })).toBeDisabled();
  });

  it("only rechecks status after an interruption and never retries a finished step", async () => {
    const user = userEvent.setup();
    renderWorkspace({
      state: { kind: "synthesizing", passes: {} },
      stageHistory: [...prep, wave("done"), validation()],
    });
    invoke
      .mockRejectedValueOnce(new Error("Request interrupted"))
      .mockRejectedValueOnce(new Error("Disconnected"))
      .mockResolvedValueOnce({
        runs: [
          queuedRun("another", "running", { stages: [validation()] }),
          queuedRun("draft", "done"),
        ],
      });
    await user.click(screen.getByRole("button", { name: "Stop step" }));
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "Couldn’t stop Validate feedback",
    );
    await user.click(screen.getByRole("button", { name: "Check status" }));
    expect(
      await screen.findByText("Validate feedback is no longer running."),
    ).toBeVisible();
    expect(
      screen.queryByRole("button", { name: /Retry|Stop step/ }),
    ).toBeNull();
    expect(invoke.mock.calls.map(([command]) => command)).toEqual([
      "cancel_pass",
      "list_run_queue",
      "list_run_queue",
    ]);
  });

  it("keeps finished output visible when the stop request loses a race", async () => {
    const user = userEvent.setup();
    const { rerenderWith } = renderWorkspace();
    let reject!: () => void;
    invoke
      .mockImplementationOnce(
        () =>
          new Promise<void>((_resolve, fail) => {
            reject = () => fail(new Error("Already completed"));
          }),
      )
      .mockResolvedValueOnce({
        runs: [
          queuedRun("draft", "running", {
            stages: [wave("done"), validation()],
          }),
        ],
      });
    await user.click(
      within(steps()).getByRole("button", { name: /Technical \(Claude\)/ }),
    );
    await user.click(screen.getByRole("button", { name: "Stop step" }));
    rerenderWith({
      state: { kind: "synthesizing", passes: {} },
      stageHistory: [...prep, wave("done"), validation()],
    });
    await act(async () => reject());
    expect(screen.getByText("The instrument is weak.")).toBeVisible();
    expect(
      screen.queryByRole("button", { name: /Retry|Stop step|Stopping/ }),
    ).toBeNull();
    expect(screen.queryByRole("alert")).toBeNull();
  });

  it("explains a failed review and opens the step that failed", async () => {
    const user = userEvent.setup();
    renderWorkspace({
      run: queuedRun("draft", "failed", { finishedAt: Date.now() }),
      state: { kind: "error", message: "Claude usage limit reached" },
      stageHistory: [...prep, wave("done"), validation("failed")],
    });
    expect(screen.getByText(/^Ran for/)).toBeVisible();
    expect(screen.getByRole("alert")).toHaveTextContent(
      "Claude usage limit reached",
    );
    expect(
      screen.queryByRole("region", { name: "Running now" }),
    ).not.toBeInTheDocument();
    expect(
      screen.queryByRole("button", { name: "Check model settings" }),
    ).not.toBeInTheDocument();
    await user.click(
      screen.getByRole("button", { name: "Open Validate feedback" }),
    );
    expect(
      screen.getByRole("heading", { level: 2, name: "Validate feedback" }),
    ).toBeVisible();
    const inspector = screen
      .getByRole("heading", { level: 2, name: "Validate feedback" })
      .closest("header") as HTMLElement;
    expect(within(inspector).getByText(/^Failed/)).toBeVisible();
    expect(
      screen.queryByRole("button", { name: /Stop step/ }),
    ).not.toBeInTheDocument();
  });

  it("offers model settings beside a failure about a usage limit", async () => {
    const user = userEvent.setup();
    const onModelSettings = vi.fn();
    renderWorkspace({
      run: queuedRun("draft", "failed", { finishedAt: Date.now() }),
      state: { kind: "error", message: "Claude usage limit reached" },
      stageHistory: [...prep, wave("done"), validation("failed")],
      onModelSettings,
    });
    await user.click(
      screen.getByRole("button", { name: "Check model settings" }),
    );
    expect(onModelSettings).toHaveBeenCalledOnce();
  });

  it("does not offer model settings when the researcher stopped the review", () => {
    renderWorkspace({
      run: queuedRun("draft", "cancelled", { finishedAt: Date.now() }),
      state: {
        kind: "error",
        message: "Review cancelled.",
        cancelled: true,
      },
      stageHistory: [...prep, wave("done"), validation("failed")],
      onModelSettings: vi.fn(),
    });
    expect(
      screen.queryByRole("button", { name: "Check model settings" }),
    ).not.toBeInTheDocument();
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
  });

  it("lets a stopped review open the outputs it saved", async () => {
    const user = userEvent.setup();
    invoke.mockImplementation(((command: string) =>
      Promise.resolve(
        command === "get_run_manifest" ? { artifacts: [] } : undefined,
      )) as typeof invoke);
    renderWorkspace({
      run: queuedRun("draft", "cancelled", {
        runId: "20261204-1",
        finishedAt: Date.now(),
      }),
      state: {
        kind: "error",
        message: "Review cancelled.",
        cancelled: true,
      },
      stageHistory: [...prep, wave("done"), validation("failed")],
    });
    expect(
      screen.getByRole("heading", { level: 2, name: "Review stopped" }),
    ).toBeVisible();
    await user.click(
      screen.getByRole("button", { name: "Open saved outputs" }),
    );
    expect(
      screen.getByRole("heading", { level: 2, name: "Activity log" }),
    ).toBeVisible();
    expect(screen.getByRole("radio", { name: "Saved outputs" })).toBeChecked();
    expect(
      screen.getByText(/Every model response this review saved/),
    ).toBeVisible();
    await user.click(screen.getByRole("radio", { name: "Log" }));
    expect(screen.getByText("Reading section 4")).toBeVisible();
  });

  it("keeps every line in the activity log", async () => {
    const user = userEvent.setup();
    renderWorkspace();
    await user.click(
      within(steps()).getByRole("button", { name: /Activity log/ }),
    );
    expect(
      screen.getByRole("heading", { level: 2, name: "Activity log" }),
    ).toBeVisible();
    for (const text of [
      "Extracting the PDF",
      "Reading section 4",
      "Checking Table 2",
    ])
      expect(screen.getByText(text)).toBeVisible();
    // Lines from different calls name their call; live previews stay out.
    expect(screen.getByText("Checking Table 2")).toHaveTextContent(
      "Technical · Codex · Checking Table 2",
    );
    expect(screen.queryByText("Model output updated")).toBeNull();
  });
});
