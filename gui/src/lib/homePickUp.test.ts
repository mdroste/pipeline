import { describe, expect, it } from "vitest";
import {
  PICK_UP_LIMIT,
  pickUpEntries,
  pickUpTime,
  workRoute,
  type PickUpSources,
} from "./homePickUp";
import type { RecentWork } from "./project-overview/continuation";
import type { QueuedRun } from "./reviewTypes";

const run = (key: string, patch: Partial<QueuedRun>): QueuedRun => ({
  key,
  kind: "review",
  label: `${key}.pdf`,
  inputPath: `/papers/${key}.pdf`,
  profileName: "Full paper review",
  status: "done",
  stage: null,
  stageLabel: null,
  waiting: null,
  queuedAt: 0,
  startedAt: 0,
  finishedAt: null,
  runId: null,
  error: null,
  partial: false,
  resultAvailable: true,
  ...patch,
});

const sources = (patch: Partial<PickUpSources> = {}): PickUpSources => ({
  runs: [],
  seenRuns: new Set(),
  batchActive: false,
  conversations: [],
  projects: [],
  recentWork: () => [],
  ...patch,
});

const at = (day: number) => new Date(Date.UTC(2026, 11, day)).toISOString();

describe("pickUpEntries", () => {
  it("puts running, then queued reviews first and the rest newest first", () => {
    const work: RecentWork = {
      id: "file:draft.tex",
      title: "draft.tex",
      at: at(3),
      tab: "files",
      location: { path: "draft.tex" },
    };
    const entries = pickUpEntries(
      sources({
        runs: [
          run("queued", { status: "queued" }),
          run("running", { status: "running", stage: null }),
          run("ready", { finishedAt: Date.parse(at(2)) }),
        ],
        conversations: [
          {
            session: { id: "c1", title: "Estimates", updatedAt: at(4) },
            projectName: "Minimum wage",
          },
          {
            session: { id: "c2", title: "Loose idea", updatedAt: at(1) },
            projectName: null,
          },
        ],
        projects: [{ id: "p1", name: "Inventory survey" }],
        recentWork: (id) => (id === "p1" ? [work] : []),
      }),
    );
    expect(entries.map((entry) => entry.title)).toEqual([
      "running.pdf",
      "queued.pdf",
      "Estimates",
      "draft.tex",
      "ready.pdf",
    ]);
    expect(entries.map((entry) => entry.detail)).toEqual([
      "Starting",
      "Waiting to start",
      "Minimum wage",
      "Inventory survey",
      "Report ready",
    ]);
    expect(entries[0].live).toBe("running");
    expect(entries[1].live).toBe("queued");
    expect(entries[2].target).toEqual({
      kind: "conversation",
      sessionId: "c1",
    });
    expect(entries[3].target).toEqual({ kind: "work", projectId: "p1", work });
  });

  it("leaves out reviews already opened and cancelled ones, and flags failures", () => {
    const entries = pickUpEntries(
      sources({
        runs: [
          run("seen", { finishedAt: 5 }),
          run("cancelled", { status: "cancelled" }),
          run("failed", { status: "failed", finishedAt: 4 }),
          run("partial", { finishedAt: 3, partial: true }),
        ],
        seenRuns: new Set(["seen"]),
      }),
    );
    expect(
      entries.map(({ title, detail, warning }) => [title, detail, warning]),
    ).toEqual([
      ["failed.pdf", "Review failed", true],
      ["partial.pdf", "Finished with errors", true],
    ]);
  });

  it("shows a running batch and never cuts live reviews to fit the limit", () => {
    const live = Array.from({ length: PICK_UP_LIMIT + 1 }, (_, index) =>
      run(`r${index}`, { status: "running" }),
    );
    const entries = pickUpEntries(
      sources({
        batchActive: true,
        runs: live,
        conversations: [
          {
            session: { id: "c", title: "Older", updatedAt: at(1) },
            projectName: null,
          },
        ],
      }),
    );
    expect(entries).toHaveLength(PICK_UP_LIMIT + 2);
    expect(entries[0]).toMatchObject({ id: "batch", live: "running" });
    expect(entries.some((entry) => entry.title === "Older")).toBe(false);
  });

  it("caps quiet items at the limit", () => {
    const conversations = Array.from({ length: 3 }, (_, index) => ({
      session: { id: `c${index}`, title: `C${index}`, updatedAt: at(9) },
      projectName: null,
    }));
    const projects = Array.from({ length: 6 }, (_, index) => ({
      id: `p${index}`,
      name: `P${index}`,
    }));
    const entries = pickUpEntries(
      sources({
        conversations,
        projects,
        recentWork: (id) => [
          { id: `doc:${id}`, title: id, at: at(1), tab: "documents" },
        ],
      }),
    );
    expect(entries).toHaveLength(PICK_UP_LIMIT);
    expect(entries.slice(0, 3).map((entry) => entry.title)).toEqual([
      "C0",
      "C1",
      "C2",
    ]);
  });
});

describe("pickUpTime", () => {
  const now = Date.parse("2026-12-05T12:00:00Z");
  it("is relative within a day and a short date after", () => {
    expect(pickUpTime("2026-12-05T11:59:40Z", now)).toBe("just now");
    expect(pickUpTime("2026-12-05T09:00:00Z", now)).toBe("3h ago");
    expect(pickUpTime("2026-09-18T09:00:00Z", now)).toMatch(/Sep/);
    expect(pickUpTime("2026-09-18T09:00:00Z", now)).not.toMatch(/2026/);
    expect(pickUpTime("2025-09-18T09:00:00Z", now)).toMatch(/2025/);
    expect(pickUpTime("not a date", now)).toBe("");
  });
});

describe("workRoute", () => {
  const base = { id: "w", title: "t", at: at(1) };
  it("reopens a document version, a file position, or the remembered view", () => {
    expect(
      workRoute("p", { ...base, tab: "writing", revisionId: "rev-1" }),
    ).toEqual({
      page: "workspace",
      projectId: "p",
      surface: "project",
      destination: "documents",
      revisionId: "rev-1",
    });
    expect(
      workRoute("p", {
        ...base,
        tab: "files",
        location: { path: "paper/main.pdf", page: 4 },
      }),
    ).toEqual({
      page: "workspace",
      projectId: "p",
      surface: "project",
      destination: "files",
      file: "paper/main.pdf",
      filePage: 4,
    });
    expect(
      workRoute("p", { ...base, tab: "responses", targetId: "r1" }),
    ).toEqual({
      page: "workspace",
      projectId: "p",
      surface: "project",
      destination: "responses",
    });
  });
});
