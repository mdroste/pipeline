import { makeSettings } from "../test/settingsFixtures";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import ComparePage from "./ComparePage";

const invoke = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", () => ({ invoke }));

const exportButton = () =>
  screen.findByRole("button", { name: "Export differences…" });
/** The AI comparison starts from a popover on the header's primary action. */
async function compareWithAi(user = userEvent.setup()) {
  await user.click(
    await screen.findByRole("button", { name: /Compare findings with AI/ }),
  );
  const start = await screen.findByRole("button", { name: "Compare findings" });
  await waitFor(() => expect(start).toBeEnabled());
  await user.click(start);
}
async function exportDiff() {
  await screen.findByRole("heading", { name: "Older report" });
  await userEvent.setup().click(await exportButton());
}
/** A step's row and its summary, which opens it. */
function stepRow(label: string) {
  const region = screen.getByRole("region", {
    name: "Saved reviewer responses",
  });
  const summary = within(region).getByText(label).closest("summary")!;
  return { summary, row: summary.closest("details")! };
}

function report(text: string) {
  return {
    orientation: {},
    step_outputs: [
      {
        step_id: "review",
        step_label: "Review",
        raw_text: text,
        phase: "parallel",
        agent: "codex",
        structured_json: false,
      },
    ],
    report_date: "2026-08-23",
    paper_hash: "hash",
  };
}

function manifest(id: string, created: string, provider: string) {
  return {
    run_id: id,
    created,
    input_path: "/paper.pdf",
    input_mode: "document",
    profile_name: "Review",
    provider,
    artifacts: [
      {
        rel_path: "report.md",
        label: "Report",
        kind: "markdown",
        bytes: 10,
        sha256: "abc",
        group: "report",
      },
    ],
  };
}

describe("ComparePage", () => {
  beforeEach(() => invoke.mockReset());

  it("labels older/newer provenance, summarizes changes, and exports the diff", async () => {
    invoke.mockImplementation((command: string, args?: { runId?: string }) => {
      if (command === "get_settings")
        return Promise.resolve({
          settings: {
            ...makeSettings(),
            preferred_provider: "claude",
            default_model: "opus",
          },
        });
      if (command === "get_model_catalog")
        return Promise.resolve({
          provider: "claude",
          models: [
            {
              id: "opus",
              display_name: "Opus",
              deprecated: false,
              supported_efforts: [],
            },
          ],
          roles: [],
          default_model: "opus",
        });
      if (command === "get_run_report")
        return Promise.resolve(
          report(args?.runId === "older" ? "before" : "after"),
        );
      if (command === "get_run_manifest")
        return Promise.resolve(
          args?.runId === "older"
            ? manifest("older", "2026-08-01T00:00:00Z", "claude")
            : manifest("newer", "2026-08-23T00:00:00Z", "codex"),
        );
      if (command === "save_text_file") return Promise.resolve("/tmp/diff.md");
      return Promise.resolve(undefined);
    });
    const user = userEvent.setup();
    render(<ComparePage runA="older" runB="newer" onBack={vi.fn()} />);

    expect(
      await screen.findByRole("heading", { name: "Older report" }),
    ).toBeVisible();
    expect(screen.getByRole("heading", { name: "Newer report" })).toBeVisible();
    expect(
      screen.getByText(/1 changed · 0 added · 0 removed · 0 unchanged/),
    ).toBeVisible();
    // A step's lines are compared only once its row is open.
    const { summary, row } = stepRow("Review");
    expect(summary).toHaveTextContent("ReviewChanged");
    expect(row).not.toHaveAttribute("open");
    expect(row.querySelector("pre")).toBeNull();
    await user.click(screen.getByRole("button", { name: "Next change" }));
    await waitFor(() => expect(summary).toHaveFocus());
    expect(row).toHaveAttribute("open");
    expect(await within(row).findByText("−")).toBeVisible();
    expect(within(row).getByText("+").parentElement).toHaveClass("bg-diff-add");
    await user.click(screen.getByRole("button", { name: "Collapse all" }));
    await waitFor(() => expect(row).not.toHaveAttribute("open"));
    await user.click(await exportButton());
    await waitFor(() =>
      expect(invoke).toHaveBeenCalledWith("save_text_file", {
        content: expect.stringContaining("Older run: older"),
        suggestedName: "pipeline-diff-older-newer.md",
      }),
    );
  });

  const backend = (reportFor: (runId?: string) => unknown) =>
    invoke.mockImplementation((command: string, args?: { runId?: string }) => {
      if (command === "get_settings")
        return Promise.resolve({
          settings: {
            ...makeSettings(),
            preferred_provider: "claude",
            default_model: "opus",
          },
        });
      if (command === "get_model_catalog")
        return Promise.resolve({
          provider: "claude",
          models: [
            {
              id: "opus",
              display_name: "Opus",
              deprecated: false,
              supported_efforts: [],
            },
          ],
          roles: [],
          default_model: "opus",
        });
      if (command === "get_run_report") return reportFor(args?.runId);
      if (command === "get_run_manifest")
        return Promise.resolve(
          manifest(args?.runId ?? "", "2026-08-01T00:00:00Z", "codex"),
        );
      if (command === "save_text_file") return Promise.resolve("/tmp/diff.md");
      return Promise.resolve(undefined);
    });

  it("offers nothing to export or compare when a report failed to load", async () => {
    backend((runId) =>
      runId === "failed"
        ? Promise.reject(new Error("report.json is missing"))
        : Promise.resolve(report("text")),
    );
    render(<ComparePage runA="failed" runB="newer" onBack={vi.fn()} />);
    expect(await screen.findByText("report.json is missing")).toBeVisible();
    expect(screen.getByRole("alert")).toHaveTextContent(
      "Couldn’t open both reports.",
    );
    expect(
      screen.getByRole("button", { name: /Compare findings with AI/ }),
    ).toBeDisabled();
    expect(await exportButton()).toBeDisabled();
    expect(screen.queryByText("Untitled report")).not.toBeInTheDocument();
    expect(screen.queryByText(/0 changed/)).not.toBeInTheDocument();
  });

  it("offers no export when neither report has any output", async () => {
    backend(() => Promise.resolve({ ...report(""), step_outputs: [] }));
    render(<ComparePage runA="older" runB="newer" onBack={vi.fn()} />);
    expect(await screen.findByText(/no difference to/)).toBeVisible();
    expect(
      screen.queryByRole("group", { name: "Comparison navigation" }),
    ).toBeNull();
    expect(
      screen.getByRole("button", { name: /Compare findings with AI/ }),
    ).toBeEnabled();
    expect(invoke.mock.calls.some(([name]) => name === "reconcile_runs")).toBe(
      false,
    );
    expect(await exportButton()).toBeDisabled();
  });

  it("keeps a code fence in a step output inside one exported block", async () => {
    const output = (word: string) =>
      `before\n\`\`\`\ncode ${word}\n\`\`\`\nafter`;
    backend((runId) =>
      Promise.resolve(report(output(runId === "older" ? "old" : "new"))),
    );
    render(<ComparePage runA="older" runB="newer" onBack={vi.fn()} />);
    await exportDiff();
    await waitFor(() =>
      expect(invoke).toHaveBeenCalledWith(
        "save_text_file",
        expect.objectContaining({ content: expect.anything() }),
      ),
    );
    const { content } = invoke.mock.calls.find(
      ([command]) => command === "save_text_file",
    )![1] as { content: string };
    const lines = content.split("\n");
    const open = lines.findIndex((line) => line === "````diff");
    expect(open).toBeGreaterThan(-1);
    // CommonMark: only a run at least as long as the opener closes it.
    const close = lines.findIndex(
      (line, index) => index > open && /^ {0,3}`{4,}\s*$/.test(line),
    );
    expect(
      lines
        .slice(close + 1)
        .join("")
        .trim(),
    ).toBe("");
    expect(lines.slice(open + 1, close).join("\n")).toContain("- code old");
    expect(lines.slice(open + 1, close).join("\n")).toContain("+ code new");
  });

  it("marks every line of an unchanged output in the export", async () => {
    backend(() => Promise.resolve(report("one\ntwo")));
    render(<ComparePage runA="older" runB="newer" onBack={vi.fn()} />);
    await exportDiff();
    await waitFor(() =>
      expect(invoke).toHaveBeenCalledWith("save_text_file", {
        content: expect.stringContaining("  one\n  two"),
        suggestedName: expect.any(String),
      }),
    );
  });

  it("keeps a wide table in the AI comparison inside its card", async () => {
    invoke.mockImplementation((command: string, args?: { runId?: string }) => {
      if (command === "get_settings")
        return Promise.resolve({
          settings: {
            ...makeSettings(),
            preferred_provider: "claude",
            default_model: "opus",
          },
        });
      if (command === "get_model_catalog")
        return Promise.resolve({
          provider: "claude",
          models: [
            {
              id: "opus",
              display_name: "Opus",
              deprecated: false,
              supported_efforts: [],
            },
          ],
          roles: [],
          default_model: "opus",
        });
      if (command === "get_run_report") return Promise.resolve(report("text"));
      if (command === "get_run_manifest")
        return Promise.resolve(
          manifest(args?.runId ?? "", "2026-08-01T00:00:00Z", "codex"),
        );
      if (command === "get_settings") return Promise.resolve({});
      return Promise.resolve(
        "| Addressed | New |\n| --- | --- |\n| one | two |",
      );
    });
    const view = render(
      <ComparePage runA="older" runB="newer" onBack={vi.fn()} />,
    );
    await compareWithAi();
    await waitFor(() =>
      expect(
        view.container.querySelector("div.overflow-x-auto > table"),
      ).not.toBeNull(),
    );
  });

  it("renders math in the AI comparison as the Report tab does", async () => {
    invoke.mockImplementation((command: string, args?: { runId?: string }) => {
      if (command === "get_settings")
        return Promise.resolve({
          settings: {
            ...makeSettings(),
            preferred_provider: "claude",
            default_model: "opus",
          },
        });
      if (command === "get_model_catalog")
        return Promise.resolve({
          provider: "claude",
          models: [
            {
              id: "opus",
              display_name: "Opus",
              deprecated: false,
              supported_efforts: [],
            },
          ],
          roles: [],
          default_model: "opus",
        });
      if (command === "get_run_report") return Promise.resolve(report("text"));
      if (command === "get_run_manifest")
        return Promise.resolve(
          manifest(args?.runId ?? "", "2026-08-01T00:00:00Z", "codex"),
        );
      if (command === "get_settings") return Promise.resolve({});
      return Promise.resolve("The estimate $x^2$ changed.");
    });
    const view = render(
      <ComparePage runA="older" runB="newer" onBack={vi.fn()} />,
    );
    await compareWithAi();
    await waitFor(() =>
      expect(view.container.querySelector(".katex")).not.toBeNull(),
    );
    expect(screen.queryByText(/\$x\^2\$/)).not.toBeInTheDocument();
  });

  it("names both reports at a glance and keeps the model choice in the AI action", async () => {
    backend((runId) => Promise.resolve(report(runId ?? "")));
    const user = userEvent.setup();
    render(<ComparePage runA="older" runB="newer" onBack={vi.fn()} />);
    await screen.findByRole("heading", { name: "Older report" });
    expect(screen.getAllByText("paper.pdf")).toHaveLength(2);
    expect(screen.getAllByText(/^Review · \w/)).toHaveLength(2);
    expect(
      within(screen.getByRole("navigation", { name: "Location" })).getByRole(
        "button",
        { name: "Review history" },
      ),
    ).toBeVisible();
    expect(
      screen.getByRole("heading", { name: "Saved reviewer responses" }),
    ).toBeVisible();
    expect(screen.queryByText(/Sends both reports/)).not.toBeInTheDocument();
    await user.click(
      screen.getByRole("button", { name: /Compare findings with AI/ }),
    );
    expect(
      await screen.findByRole("dialog", { name: "Compare findings with AI" }),
    ).toHaveTextContent(/Sends both reports/);
  });
});
