import { expect, it, vi } from "vitest";
import {
  act,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@testing-library/react";
import Console from "../Console";
import { EMPTY_USAGE, appendLogs, LOG_MAX } from "../../lib/runViews";
import type { LogEntry } from "../../lib/reviewRuntimeTypes";
import SavedResponses from "./SavedResponses";
import ResponseBody from "./ResponseBody";
import { artifactClient } from "../../lib/artifactClient";
import type { RunManifest, ArtifactContent } from "../../lib/artifactTypes";
vi.mock("../../lib/artifactClient", () => ({
  artifactClient: { manifest: vi.fn(), read: vi.fn(), open: vi.fn() },
}));
const log = (
  id: number,
  text: string,
  state: "streaming" | "complete" = "complete",
): LogEntry => ({
  session: id,
  label: `Review ${id}`,
  line: "Response",
  level: "info",
  t: 1,
  response: { text, state },
});
const artifact = (text: string): ArtifactContent => ({
  text,
  kind: "markdown",
  bytes: text.length,
  truncated: false,
  base64: null,
  abs_path: "/response.md",
});
it("shows live and completed output, pins selection, and retains it when the run ends", () => {
  localStorage.clear();
  const { rerender } = render(
    <Console
      logs={[log(1, "# Findings\n\nFirst response", "streaming")]}
      usage={EMPTY_USAGE}
      initialView="output"
      active
    />,
  );
  expect(screen.getByRole("heading", { name: "Findings" })).toBeVisible();
  rerender(
    <Console
      logs={[log(1, "# Findings\n\nFinished"), log(2, "Other response")]}
      usage={EMPTY_USAGE}
      initialView="output"
      active={false}
    />,
  );
  expect(screen.getByText("Finished")).toBeVisible();
  expect(screen.queryByText("Other response")).not.toBeInTheDocument();
  fireEvent.click(screen.getByRole("combobox", { name: "Model call" }));
  fireEvent.click(screen.getByRole("option", { name: /^Review 2/ }));
  expect(screen.getByText("Other response")).toBeVisible();
});
it("renders JSON fields lazily and keeps an inspectable source view", () => {
  render(
    <Console
      logs={[
        log(
          1,
          JSON.stringify({
            summary: "**Two findings**",
            issues: [{ title: "Missing control" }],
          }),
        ),
      ]}
      usage={EMPTY_USAGE}
      initialView="output"
    />,
  );
  expect(screen.getByText("Two findings")).toBeVisible();
  expect(screen.queryByText("Missing control")).not.toBeInTheDocument();
  fireEvent.click(screen.getByText("Source"));
  expect(screen.getByText(/Missing control/)).toBeVisible();
});
it("bounds large render trees and never activates HTML or remote images", () => {
  const { container, rerender } = render(
    <ResponseBody
      text={
        "<script>alert(1)</script>\n![image](https://example.com/tracker.png)\n[x](javascript:alert(1))"
      }
      source={false}
    />,
  );
  expect(
    container.querySelector("script,img,a[href^='javascript:']"),
  ).toBeNull();
  rerender(<ResponseBody text={"x".repeat(100_000)} source={false} />);
  expect(container.querySelector("p")!.textContent!.length).toBe(24_000);
  fireEvent.click(screen.getByText("Next"));
  expect(screen.getByText(/Page 2 of 5/)).toBeVisible();
});
it("replaces whole live answers and preserves final responses through activity rollover", () => {
  let entries = appendLogs(
    [log(1, "old", "streaming")],
    [log(1, "new", "streaming"), log(2, "parallel"), log(1, "final")],
  );
  expect(entries.filter((e) => e.response)).toHaveLength(2);
  expect(entries.find((e) => e.session === 1)?.response?.text).toBe("final");
  entries = appendLogs(
    entries,
    Array.from({ length: LOG_MAX }, () => ({
      line: "noise",
      session: null,
      label: null,
      level: "info",
      t: 1,
    })),
  );
  expect(entries.find((e) => e.session === 1)?.response?.text).toBe("final");
  const many = appendLogs(
    [],
    Array.from({ length: 200 }, (_, i) => log(i, "output")),
  );
  expect(many.filter((e) => e.response)).toHaveLength(128);
});
it("joins the pieces of a live response and never mixes two answers", () => {
  const piece = (stream: number, offset: number, text: string): LogEntry => ({
    ...log(1, text, "streaming"),
    response: { text, state: "streaming", stream, offset },
  });
  const text = (entries: LogEntry[]) =>
    entries.find((entry) => entry.response)?.response?.text;
  const first = appendLogs([], [piece(1, 0, "Café 🙂"), piece(1, 7, " is")]);
  expect(text(first)).toBe("Café 🙂 is");
  // Later flushes continue from what is held, and leave it untouched.
  const second = appendLogs(first, [piece(1, 10, " open")]);
  expect(text(second)).toBe("Café 🙂 is open");
  expect(text(appendLogs(first, [piece(1, 10, " open")]))).toBe(text(second));
  // A window that opened late, or missed a piece, waits for the whole text.
  const late = appendLogs([], [piece(1, 10, " open")]);
  expect(late).toHaveLength(0);
  const gap = appendLogs(first, [piece(1, 15, " today")]);
  expect(text(gap)).toBe("Café 🙂 is");
  expect(text(appendLogs(gap, [piece(1, 0, "Café 🙂 is open today")]))).toBe(
    "Café 🙂 is open today",
  );
  // A retry replaces the answer, and one whose start was missed isn't joined.
  expect(text(appendLogs(second, [piece(2, 0, "Again")]))).toBe("Again");
  expect(text(appendLogs(second, [piece(2, 15, "Again")]))).toBe(text(second));
  // A finished answer replaces the pieces, and late pieces don't change it.
  const done = appendLogs(second, [log(1, "Final"), piece(1, 15, " today")]);
  expect(done).toHaveLength(1);
  expect(text(done)).toBe("Final");
});
it("reads saved responses lazily and ignores a stale response after switching", async () => {
  vi.mocked(artifactClient.manifest).mockResolvedValue({
    artifacts: [
      { rel_path: "agent-responses/a.md", label: "First" },
      { rel_path: "agent-responses/b.md", label: "Second" },
    ],
  } as RunManifest);
  let first!: (data: ArtifactContent) => void;
  vi.mocked(artifactClient.read).mockImplementation((_run, path) =>
    path.endsWith("a.md")
      ? new Promise((resolve) => {
          first = resolve;
        })
      : Promise.resolve(artifact("Second response")),
  );
  render(<SavedResponses runId="one" copyText={vi.fn()} />);
  await waitFor(() =>
    expect(
      screen.getByRole("combobox", { name: "Saved output" }),
    ).toHaveTextContent("First"),
  );
  await waitFor(() => expect(first).toBeDefined());
  fireEvent.click(screen.getByRole("combobox", { name: "Saved output" }));
  fireEvent.click(screen.getByRole("option", { name: "Second" }));
  expect(await screen.findByText("Second response")).toBeVisible();
  await act(async () => first(artifact("Stale first response")));
  expect(screen.queryByText("Stale first response")).not.toBeInTheDocument();
});
it("surfaces saved response errors and retries", async () => {
  vi.mocked(artifactClient.manifest)
    .mockRejectedValueOnce(new Error("offline"))
    .mockResolvedValue({ artifacts: [] } as unknown as RunManifest);
  render(<SavedResponses runId="two" copyText={vi.fn()} />);
  expect(await screen.findByRole("alert")).toHaveTextContent("Couldn’t load");
  fireEvent.click(screen.getByText("Retry"));
  expect(await screen.findByText(/has no saved model responses/)).toBeVisible();
});

it("keeps large JSON structured and decodes saved journal JSON beneath its provenance", async () => {
  const findings = Array.from({ length: 2000 }, (_, index) => ({
    title: `Finding ${index}`,
    detail: "Check the identifying assumption.",
  }));
  const { container, rerender } = render(
    <ResponseBody text={JSON.stringify({ findings })} source={false} />,
  );
  expect(screen.getByText("findings (2000)")).toBeVisible();
  expect(container.querySelectorAll("details")).toHaveLength(1);
  fireEvent.click(screen.getByText("findings (2000)"));
  expect(await screen.findByText("Finding 0")).toBeVisible();
  expect(container.querySelectorAll("details").length).toBeLessThan(40);
  rerender(
    <ResponseBody
      text={
        '> **Accepted** · Producer: `review` · Source: `terminal` · Attempt: 1\n\n---\n\n{"summary":"Readable saved JSON"}'
      }
      source={false}
      journal
    />,
  );
  expect(screen.getByText("Readable saved JSON")).toBeVisible();
  expect(screen.getByText("Accepted")).toBeVisible();
});

it("protects response snapshots exactly at the activity rollover boundary", () => {
  const noise: LogEntry = {
    line: "noise",
    level: "info",
    session: null,
    label: null,
    t: 1,
  };
  const entries = [
    log(1, "older"),
    ...Array.from({ length: 2000 }, () => noise),
    log(2, "boundary"),
    ...Array.from({ length: 7999 }, () => noise),
  ];
  const result = appendLogs([], entries);
  expect(result.find((entry) => entry.session === 2)?.response?.text).toBe(
    "boundary",
  );
  expect(result.find((entry) => entry.session === 1)?.response?.text).toBe(
    "older",
  );
});

it("follows the latest page of a long live response and pauses for earlier pages", () => {
  const text = "x".repeat(48_100);
  render(
    <Console
      logs={[log(1, text, "streaming")]}
      usage={EMPTY_USAGE}
      initialView="output"
      active
    />,
  );
  expect(screen.getByText("Page 3 of 3")).toBeVisible();
  fireEvent.click(screen.getByText("Previous"));
  expect(screen.getByText("Page 2 of 3")).toBeVisible();
  expect(screen.getByText("Follow output")).toBeVisible();
});
it("stays on the last page when the reader scrolls up from a live response", () => {
  const text = "x".repeat(48_100);
  render(
    <Console
      logs={[log(1, text, "streaming")]}
      usage={EMPTY_USAGE}
      initialView="output"
      active
    />,
  );
  expect(screen.getByText("Page 3 of 3")).toBeVisible();
  const reader = document.querySelector(".console-output-reader")!;
  Object.defineProperty(reader, "scrollHeight", { value: 2000 });
  Object.defineProperty(reader, "clientHeight", { value: 500 });
  reader.scrollTop = 1000;
  fireEvent.scroll(reader);
  expect(screen.getByText("Follow output")).toBeVisible();
  expect(screen.getByText("Page 3 of 3")).toBeVisible();
});
it("stays on the last page when a followed response completes", () => {
  const text = "x".repeat(48_100);
  const { rerender } = render(
    <Console
      logs={[log(1, text, "streaming")]}
      usage={EMPTY_USAGE}
      initialView="output"
      active
    />,
  );
  expect(screen.getByText("Page 3 of 3")).toBeVisible();
  // The final snapshot also starts a new page.
  rerender(
    <Console
      logs={[log(1, text + "y".repeat(24_000), "complete")]}
      usage={EMPTY_USAGE}
      initialView="output"
      active
    />,
  );
  expect(screen.getByText("Page 4 of 4")).toBeVisible();
});
it("opens a completed long response on its first page", () => {
  render(
    <Console
      logs={[log(1, "x".repeat(48_100))]}
      usage={EMPTY_USAGE}
      initialView="output"
    />,
  );
  expect(screen.getByText("Page 1 of 3")).toBeVisible();
});
