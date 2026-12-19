import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import HistoryPage from "./HistoryPage";
import type { RunSummary } from "../lib/reviewTypes";

const invoke = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", () => ({ invoke }));
const listen = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/event", () => ({ listen }));
// One saved report fails to render; the others are fine.
vi.mock("./ReportWorkspace", () => ({
  default: ({ runId }: { runId: string }) => {
    if (runId === "broken") throw new Error("Malformed saved report");
    return <p>Report {runId}</p>;
  },
}));

const run = (run_id: string, title: string): RunSummary => ({
  run_id,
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
  title,
  tags: [],
});

let errors: ReturnType<typeof vi.spyOn>;
beforeEach(() => {
  errors = vi.spyOn(console, "error").mockImplementation(() => {});
  listen.mockReset().mockResolvedValue(() => {});
  invoke.mockReset().mockImplementation((command: string) => {
    if (command === "list_runs")
      return Promise.resolve([
        run("broken", "Broken report"),
        run("healthy", "Healthy report"),
      ]);
    if (command === "runs_disk_usage")
      return Promise.resolve({ count: 2, bytes: 1024 });
    return Promise.resolve(null);
  });
});
afterEach(() => errors.mockRestore());

it("opens a healthy report after a broken one failed to render", async () => {
  const view = render(<HistoryPage onClose={vi.fn()} initialRunId="broken" />);
  expect(await screen.findByText("This view stopped working")).toBeVisible();
  view.rerender(<HistoryPage onClose={vi.fn()} initialRunId="healthy" />);
  expect(await screen.findByText("Report healthy")).toBeVisible();
  expect(screen.queryByText("This view stopped working")).toBeNull();
});

it("leads back to the list from a report that failed to render", async () => {
  const user = userEvent.setup();
  render(<HistoryPage onClose={vi.fn()} initialRunId="broken" />);
  await user.click(
    await screen.findByRole("button", { name: "Back to Review history" }),
  );
  expect(
    await screen.findByRole("button", { name: "Healthy report" }),
  ).toBeVisible();
});
