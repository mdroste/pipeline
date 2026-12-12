import { expect, it } from "vitest";
import {
  historyFixture,
  projectMapFixture,
} from "../../../e2e/projectMapFixture";
import type { ResearchExecution } from "../workbench/executionTypes";
import type { ResearchNote } from "../workbench/researchTypes";
import { pickUpTiles } from "../project-overview/pickup";
import { sectionTabs } from "../workspaceNavigation";
import {
  journalDays,
  journalDecisions,
  journalEntries,
  journalOpen,
} from "./journal";

const now = new Date(2026, 11, 5, 18).getTime();
const at = (hours: number) => new Date(now - hours * 3_600_000).toISOString();
const note = (
  id: string,
  kind: ResearchNote["kind"],
  state: ResearchNote["state"],
  body: string,
  hours: number,
): ResearchNote => ({
  id,
  workspaceId: "ws",
  paperId: null,
  kind,
  body,
  state,
  origin: "conversation",
  pinned: false,
  revision: 1,
  createdAt: at(hours),
  updatedAt: at(hours),
});
const notes = [
  note("d1", "decision", "accepted", "Cluster by bank holding company.", 2),
  note("d0", "decision", "retired", "Cluster by county.", 50),
  note("q1", "question", "accepted", "Do results survive 2009?", 3),
  note("p1", "decision", "proposed", "Drop small banks.", 1),
];
const { commits } = historyFixture(at(24)).page;
const entries = journalEntries({
  commits,
  notes,
  executions: [
    {
      id: "r1",
      sessionId: null,
      command: ["Rscript", "code/05_event_study.R"],
      outcome: "failed",
      startedAt: at(1),
      createdAt: at(1),
    } as ResearchExecution,
  ],
  edits: [
    {
      id: "c1",
      capturedAt: at(5),
      state: "awaiting_review",
      instruction: "Tighten the introduction",
    },
  ],
});

it("lists commits, runs, edits and decisions, newest first", () => {
  expect(entries.find((entry) => entry.kind === "run")).toMatchObject({
    kind: "run",
    who: "You",
    title: "Ran 05_event_study.R",
    detail: "It failed.",
    attention: true,
    tags: ["analysis"],
  });
  expect(entries.map((entry) => entry.at)).toEqual(
    [...entries.map((entry) => entry.at)].sort((a, b) => b - a),
  );
  // A proposed decision is not one yet.
  expect(entries.some((entry) => entry.title.includes("small banks"))).toBe(
    false,
  );
  const retired = entries.find((entry) => entry.id === "decision-d0");
  expect(retired?.title).toBe("Retired a decision: Cluster by county.");
  const edit = entries.find((entry) => entry.kind === "edit");
  expect(edit).toMatchObject({
    who: "Assistant",
    detail: "awaiting review",
    action: { tab: "edits", targetId: "c1" },
  });
});

it("filters by kind and by words, and groups by day", () => {
  const coauthors = journalDays(entries, "coauthors", "", now);
  expect(
    coauthors
      .flatMap((day) => day.entries)
      .every((entry) => entry.who !== "You"),
  ).toBe(true);
  expect(coauthors.flatMap((day) => day.entries).length).toBeGreaterThan(0);
  const decisions = journalDays(entries, "decisions", "", now);
  expect(decisions.map((day) => day.label)).toEqual([
    "Today",
    "Thursday, December 3",
  ]);
  const searched = journalDays(entries, "all", "holding COMPANY", now);
  expect(searched.flatMap((day) => day.entries).map((e) => e.id)).toEqual([
    "decision-d1",
  ]);
  expect(journalDays(entries, "all", "nothing like this", now)).toEqual([]);
});

it("keeps decisions and what is left open beside the days", () => {
  expect(
    journalDecisions(notes).map((item) => [item.body, item.retired]),
  ).toEqual([
    ["Cluster by bank holding company.", false],
    ["Cluster by county.", true],
  ]);
  const open = journalOpen(notes, projectMapFixture().map);
  expect(open[0]).toEqual({
    id: "note-q1",
    text: "Do results survive 2009?",
    noteId: "q1",
  });
  expect(open.slice(1).every((item) => item.location)).toBe(true);
});

it("puts the journal beside the overview and its checks", () => {
  expect(sectionTabs("journal")).toEqual(["overview", "checks", "journal"]);
  expect(sectionTabs("project-settings")).toEqual([
    "project-settings",
    "execution",
    "exchange",
  ]);
});

it("offers the last conversation, place in the code and place in the paper", () => {
  const work = [
    {
      id: "a",
      title: "03_regressions.do",
      at: at(1),
      tab: "files" as const,
      location: { path: "code/03_regressions.do", line: 84 },
    },
    {
      id: "b",
      title: "results.tex",
      at: at(2),
      tab: "files" as const,
      location: { path: "paper/results.tex", line: 112 },
    },
  ];
  const tiles = pickUpTiles(work, null);
  expect(tiles.map((tile) => [tile.id, tile.where])).toEqual([
    ["code", "code/03_regressions.do · line 84"],
    ["paper", "paper/results.tex · line 112"],
  ]);
  expect(pickUpTiles([], null)).toEqual([]);
});
it("keeps the draft source, a saved version and the last PDF page distinct", () => {
  const tiles = pickUpTiles(
    [
      {
        id: "a",
        title: "Draft",
        tab: "files",
        location: { path: "draft.tex", line: 7 },
        at: at(3),
      },
      {
        id: "b",
        title: "Draft",
        tab: "documents",
        revisionId: "r1",
        at: at(2),
      },
      {
        id: "c",
        title: "Other",
        tab: "files",
        location: { path: "other.pdf", page: 9 },
        at: at(1),
      },
    ],
    null,
  );
  expect(tiles.map((tile) => tile.where)).toEqual([
    "draft.tex · line 7",
    "Saved document",
    "other.pdf · page 9",
  ]);
});
