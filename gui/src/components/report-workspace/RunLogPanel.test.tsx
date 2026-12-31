import { beforeEach, describe, expect, it, vi } from "vitest";
import { render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import RunLogPanel from "./RunLogPanel";
import type { RunManifest } from "../../lib/artifactTypes";
import type { RunProvenance } from "../../lib/runProvenance";
import type { PipelineReport } from "../../lib/reviewTypes";
import type { LogEntry, TokenTotals } from "../../lib/reviewRuntimeTypes";

const invoke = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", () => ({ invoke }));

const SAVED_LOG = [
  "[14:00:00] [info] Starting review",
  "[14:00:02] [info] [1:Step: Technical [Section 2 · Codex]] Sent to Codex",
  "[14:00:40] [warn] [1] WARNING: slow response",
  "[14:01:14] [info] [1] Response complete",
  "[14:01:20] [info] [2:Step: Editor] Sent to Claude",
  "[14:02:00] [error] [2] ERROR: quota reached",
  "[14:02:05] [info] Review finished",
  "",
].join("\n");

const manifest = {
  run_id: "r",
  artifacts: [
    {
      rel_path: "logs/run.log",
      label: "Console log",
      kind: "text",
      group: "context",
    },
    {
      rel_path: "artifacts/01_technical.md",
      label: "Technical",
      kind: "markdown",
      group: "step",
    },
  ],
} as unknown as RunManifest;

const report = {
  step_outputs: [
    {
      step_id: "technical",
      step_label: "Technical",
      phase: "parallel",
      agent: "codex",
      provider: "codex",
      model: "gpt-5.6-sol",
      raw_text: "Output.",
      input_tokens: 131_200,
      output_tokens: 3_400,
      model_round_trips: 3,
    },
  ],
  failed_steps: [],
} as unknown as PipelineReport;

const provenance = {
  started: "2026-12-04T14:00:00",
  duration_secs: 125,
  totals: {
    input_tokens: 812_400,
    output_tokens: 24_100,
    cached_input_tokens: 0,
    cache_write_input_tokens: 0,
  },
} as unknown as RunProvenance;

function savedRun(text = SAVED_LOG, truncated = false) {
  invoke.mockImplementation(async (command: string) => {
    if (command === "read_artifact")
      return {
        kind: "text",
        bytes: text.length,
        text,
        base64: null,
        truncated,
        abs_path: "",
      };
    return null;
  });
}

function renderSaved(onOpenSource = vi.fn()) {
  render(
    <RunLogPanel
      runId="r"
      savedLog
      provenance={provenance}
      report={report}
      runManifest={manifest}
      onOpenSource={onOpenSource}
    />,
  );
  return onOpenSource;
}

const steps = () => within(screen.getByRole("region", { name: "Steps" }));
const stepLog = () => within(screen.getByRole("region", { name: "Step log" }));

describe("RunLogPanel", () => {
  beforeEach(() => invoke.mockReset());

  it("names the last Paper Review steps as the progress view did", async () => {
    savedRun(
      [
        "[14:00:00] [info] Starting review",
        "[14:00:02] [info] [1:Step: Check Related Comments (group 1 of 2)] Sent to Codex",
        "[14:01:14] [info] [1] Response complete",
        "",
      ].join("\n"),
    );
    render(
      <RunLogPanel
        runId="r"
        savedLog
        provenance={provenance}
        report={
          {
            step_outputs: [
              {
                step_id: "auto_synthesis",
                step_label: "Check Related Comments",
                phase: "sequential",
                agent: "codex",
                raw_text: "{}",
              },
            ],
          } as unknown as PipelineReport
        }
        runManifest={manifest}
      />,
    );
    const list = within(await screen.findByRole("region", { name: "Steps" }));
    expect(
      await list.findByRole("button", {
        name: /Validate reviewer feedback \(group 1 of 2\)/,
      }),
    ).toBeVisible();
  });

  it("reads the saved log and lists its steps", async () => {
    savedRun();
    renderSaved();

    expect(
      await screen.findByRole("button", { name: /Whole review/ }),
    ).toHaveAttribute("aria-pressed", "true");
    expect(invoke).toHaveBeenCalledWith("read_artifact", {
      runId: "r",
      relPath: "logs/run.log",
    });
    expect(
      steps().getByRole("button", { name: /Technical · Section 2 · Codex/ }),
    ).toHaveTextContent("1 warning");
    expect(steps().getByRole("button", { name: /Editor/ })).toHaveTextContent(
      "1 error",
    );
    // Run totals: duration, model calls, errors and tokens.
    expect(screen.getByText("2m 5s")).toBeVisible();
    expect(screen.getByText("model calls").previousSibling).toHaveTextContent(
      "3",
    );
    expect(screen.getByText("812.4k → 24.1k")).toBeVisible();
    expect(stepLog().getByText("Starting review")).toBeVisible();
    expect(stepLog().getByText("14:02:05")).toBeVisible();
  });

  it("shows one step’s lines with its model, time and saved response", async () => {
    const user = userEvent.setup();
    savedRun();
    const onOpenSource = renderSaved();

    await user.click(
      await screen.findByRole("button", {
        name: /Technical · Section 2 · Codex/,
      }),
    );
    expect(
      stepLog().getByRole("heading", { name: "Technical · Section 2 · Codex" }),
    ).toBeVisible();
    expect(
      stepLog().getByText("Codex · gpt-5.6-sol · 1:12 · 131.2k → 3.4k tokens"),
    ).toBeVisible();
    expect(stepLog().getByText("Sent to Codex")).toBeVisible();
    expect(stepLog().queryByText("Starting review")).not.toBeInTheDocument();

    await user.click(
      stepLog().getByRole("button", { name: "Open saved response" }),
    );
    expect(onOpenSource).toHaveBeenCalledWith("artifacts/01_technical.md");
  });

  it("filters by level and text", async () => {
    const user = userEvent.setup();
    savedRun();
    renderSaved();

    await user.click(await screen.findByRole("radio", { name: "Errors 1" }));
    expect(stepLog().getByText("ERROR: quota reached")).toBeVisible();
    expect(stepLog().queryByText("Sent to Codex")).not.toBeInTheDocument();

    await user.click(screen.getByRole("radio", { name: "All" }));
    await user.type(
      screen.getByRole("textbox", { name: "Search the activity log" }),
      "nothing like this",
    );
    expect(stepLog().getByText("No matches.")).toBeVisible();
    await user.click(stepLog().getByRole("button", { name: "Clear filters" }));
    expect(
      screen.getByRole("textbox", { name: "Search the activity log" }),
    ).toHaveValue("");
    expect(stepLog().getByText("Sent to Codex")).toBeVisible();
  });

  it("uses the live log of a run that just finished, with its request details", async () => {
    invoke.mockResolvedValue(null);
    const totals = (input: number, output: number): TokenTotals => ({
      input,
      output,
      cached: 0,
      cacheWrite: 0,
      modelRoundTrips: 7,
      toolCalls: {
        text_file: 0,
        image: 0,
        web: 0,
        shell_or_other: 0,
        unknown: 0,
      },
    });
    const logs: LogEntry[] = [
      {
        line: "Sent to Claude",
        session: 5,
        label: "Step: Editor",
        level: "info",
        t: 1_000,
        request: {
          provider: "claude",
          provider_label: "Anthropic",
          transport: "api",
          model: "claude-opus-5-5",
          prompt: "Review it.",
        } as LogEntry["request"],
      },
      { line: "Done", session: 5, label: null, level: "info", t: 61_000 },
    ];
    const user = userEvent.setup();
    render(
      <RunLogPanel
        runId="r"
        savedLog
        live={{
          logs,
          usage: {
            total: totals(9_000, 800),
            bySession: { 5: totals(9_000, 800) },
          },
        }}
        provenance={provenance}
        report={report}
        runManifest={manifest}
      />,
    );

    expect(screen.getByText("model calls").previousSibling).toHaveTextContent(
      "7",
    );
    expect(screen.getByText("9k → 800")).toBeVisible();
    await user.click(steps().getByRole("button", { name: /Editor/ }));
    expect(
      stepLog().getByRole("heading", { name: "Editor · Claude" }),
    ).toBeVisible();
    expect(
      stepLog().getByText(
        "Anthropic · API · claude-opus-5-5 · 1:00 · 9k → 800 tokens",
      ),
    ).toBeVisible();
    expect(invoke).not.toHaveBeenCalledWith("read_artifact", expect.anything());
  });

  it("says when a review saved no log", () => {
    render(
      <RunLogPanel
        runId="r"
        savedLog={false}
        provenance={provenance}
        report={report}
        runManifest={manifest}
      />,
    );
    expect(
      screen.getByText("This review didn’t save an activity log."),
    ).toBeVisible();
  });

  it("offers a retry when the log cannot be read", async () => {
    const user = userEvent.setup();
    invoke.mockRejectedValueOnce("The file is locked.");
    renderSaved();

    const alert = await screen.findByRole("alert");
    expect(alert).toHaveTextContent("Couldn’t read the activity log.");
    expect(alert).toHaveTextContent("The file is locked.");
    savedRun();
    await user.click(screen.getByRole("button", { name: "Retry" }));
    expect(await stepLog().findByText("Starting review")).toBeVisible();
  });

  it("notes a long log that was cut, and reveals the file", async () => {
    const user = userEvent.setup();
    savedRun(SAVED_LOG, true);
    renderSaved();

    expect(
      await screen.findByText(/only its first part is shown/),
    ).toBeVisible();
    await user.click(screen.getByRole("button", { name: "Show in folder" }));
    expect(invoke).toHaveBeenCalledWith("reveal_run_artifact", {
      runId: "r",
      relPath: "logs/run.log",
    });
  });
});
