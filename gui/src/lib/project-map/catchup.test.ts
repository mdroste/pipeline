import { expect, it } from "vitest";
import {
  historyFixture,
  projectMapFixture,
} from "../../../e2e/projectMapFixture";
import type { ResearchExecution } from "../workbench/executionTypes";
import type { ResearchNote } from "../workbench/researchTypes";
import {
  catchUp,
  catchUpPrompt,
  dayName,
  exhibitList,
  listed,
  sinceTitle,
} from "./catchup";

const now = Date.now();
const since = new Date(now - 24 * 3_600_000).toISOString();
const { map } = projectMapFixture();
const history = historyFixture(since).since;
const exhibit = (id: string) => map.exhibits.find((item) => item.id === id)!;

it("names lists of people and exhibits as a sentence does", () => {
  expect(listed([])).toBe("");
  expect(listed(["A"])).toBe("A");
  expect(listed(["A", "B", "C"])).toBe("A, B and C");
  expect(exhibitList([exhibit("e5"), exhibit("e6")])).toBe("Figures 2 and 3");
  expect(exhibitList([exhibit("e3"), exhibit("e8")])).toBe(
    "Table 2 and Figure 4",
  );
});

it("names days the way people say them", () => {
  const noon = new Date(2026, 11, 5, 12).getTime();
  expect(dayName(noon - 3_600_000, noon)).toBe("today");
  expect(dayName(noon - 24 * 3_600_000, noon)).toBe("yesterday");
  expect(dayName(new Date(2026, 11, 3, 17).getTime(), noon)).toBe("Thursday");
  expect(sinceTitle(new Date(2026, 11, 3, 17).toISOString(), noon)).toBe(
    "Since Thursday",
  );
  expect(sinceTitle(new Date(2026, 11, 5, 9).toISOString(), noon)).toBe(
    "Since earlier today",
  );
});

it("lists the changes in the paper's terms, sections first", () => {
  const result = catchUp({ since, now, map, history });
  expect(
    result.items.map((item) => [item.kind, item.title, item.who.join(", ")]),
  ).toEqual([
    ["section", "1 Introduction", "You"],
    ["section", "4 Main results", "You"],
    ["section", "5 Mechanisms", "A. Rivera"],
    ["script", "code/05_event_study.R", "A. Rivera"],
    ["exhibit", "Table 2 was rewritten", "You"],
    ["exhibit", "Table 3 was rewritten", "You"],
    ["file", "paper/refs.bib", "A. Rivera"],
  ]);
  const [intro, , mechanisms, script, , table3] = result.items;
  // Two hunks in one section count once, together.
  expect(mechanisms.lines).toBe("+34 −21 lines");
  expect(intro.action).toEqual({
    kind: "file",
    label: "Open",
    location: { path: "paper/intro.tex", line: 1 },
  });
  expect(script.detail).toBe(
    "It writes Figures 2 and 3, so both are now behind their script.",
  );
  expect(script.attention).toBe(true);
  expect(table3.detail).toBe("0.143 in 4 Main results no longer matches it.");
  expect(table3.action).toEqual(
    expect.objectContaining({ tab: "exhibits", targetId: "e4" }),
  );
  // A build's log changes every run and says nothing on its own.
  expect(result.items.some((item) => item.path.endsWith(".log"))).toBe(false);
});

it("groups what happened by who did it", () => {
  const notes: ResearchNote[] = [
    {
      id: "n1",
      workspaceId: "ws",
      paperId: null,
      kind: "decision",
      body: "Cluster at the bank-holding-company level in all main specifications.",
      state: "accepted",
      origin: "conversation",
      pinned: false,
      revision: 1,
      createdAt: since,
      updatedAt: new Date(now - 3_600_000).toISOString(),
    },
  ];
  const run = (script: string, hours: number): ResearchExecution =>
    ({
      id: `${script}-${hours}`,
      sessionId: null,
      command: ["stata-mp", "-b", "do", `code/${script}`],
      outcome: "completed",
      startedAt: new Date(now - hours * 3_600_000).toISOString(),
      createdAt: new Date(now - hours * 3_600_000).toISOString(),
    }) as ResearchExecution;
  const result = catchUp({
    since,
    now,
    map,
    history,
    notes,
    executions: [run("03_regressions.do", 2), run("03_regressions.do", 1)],
    sessions: [
      {
        id: "s",
        title: "Robustness checks",
        updatedAt: new Date(now - 1_800_000).toISOString(),
      },
    ],
    edits: [
      { capturedAt: new Date(now - 7_200_000).toISOString(), state: "review" },
    ],
  });
  expect(
    result.groups.map((group) => [group.kind, group.name, group.text]),
  ).toEqual([
    [
      "coauthor",
      "A. Rivera",
      "1 commit on origin/revision/r1 not merged here. They change 5 Mechanisms.",
    ],
    [
      "coauthor",
      "A. Rivera",
      "Changed 5 Mechanisms, 1 other file and 05_event_study.R, which writes Figures 2 and 3.",
    ],
    [
      "you",
      "You",
      "Ran 03_regressions.do twice. Tables 2 and 3 were rewritten; 1 number in the text no longer matches. Changed 1 Introduction and 4 Main results.",
    ],
    [
      "assistant",
      "Assistant",
      "Proposed 1 edit, and you kept 1 decision: Cluster at the bank-holding-company level in all main specifications.",
    ],
  ]);
  expect(result.groups[0]).toMatchObject({
    waiting: true,
    initials: "AR",
    action: { kind: "tab", tab: "version-control" },
  });
  // The fixture's newest coauthor commit is 18 hours old: "yesterday" before
  // 6 pm, "today" after it.
  expect(result.groups[1].meta).toBe(
    `${dayName(now - 18 * 3_600_000, now)} · 3 commits`,
  );
  expect(result.groups[2].meta).toBe("2 runs · 1 commit · 2 sections edited");
  expect(result.incoming?.items.map((item) => item.title)).toEqual([
    "5 Mechanisms",
  ]);
});

it("names your own commits waiting on the remote as yours", () => {
  const [theirs] = history.incoming;
  const yours = { ...theirs, sha: "c-yours", author: "J. Okafor", mine: true };
  const both = catchUp({
    since,
    now,
    map,
    history: { ...history, incoming: [yours, theirs] },
  });
  expect(both.incoming?.authors).toEqual(["A. Rivera", "You"]);
  expect(both.groups[0].name).toBe("A. Rivera and You");
  const alone = catchUp({
    since,
    now,
    map,
    history: { ...history, incoming: [yours] },
  });
  expect(alone.groups[0]).toMatchObject({ name: "You", waiting: true });
});

it("tells the outline who changed each section", () => {
  const result = catchUp({ since, now, map, history });
  expect(result.sections).toEqual({
    s1: { who: "You", when: "" },
    s4: { who: "You", when: dayName(now - 3 * 3_600_000, now) },
    s5: { who: "A. Rivera", when: dayName(now - 20 * 3_600_000, now) },
  });
});

it("falls back to the folder's file list without Git", () => {
  const result = catchUp({
    since,
    now,
    map,
    history: null,
    folder: {
      changed: ["code/05_event_study.R", "paper/main.aux"],
      added: ["notes.md"],
      removed: [],
    },
  });
  expect(result.source).toBe("folder");
  expect(result.items.map((item) => item.title)).toEqual([
    "code/05_event_study.R",
    "notes.md",
  ]);
  expect(result.groups).toEqual([
    expect.objectContaining({
      kind: "folder",
      text: "Changed 1 other file and 05_event_study.R, which writes Figures 2 and 3.",
    }),
  ]);
  expect(result.sections).toEqual({});
});

it("counts every change when there are more than it lists", () => {
  const changed = Array.from({ length: 240 }, (_, at) => `raw/file${at}.txt`);
  const result = catchUp({
    since,
    now,
    map,
    history: null,
    folder: { changed, added: [], removed: [] },
  });
  expect(result.items).toHaveLength(30);
  expect(result.more).toBe(210);
  expect(result.groups[0]).toMatchObject({
    meta: "240 changes",
    text: "Changed 240 other files.",
  });
  expect(catchUpPrompt(result)).toContain(
    "- 225 more changes, not listed here",
  );
});

it("drafts a question that asks for sources, not a stored summary", () => {
  const prompt = catchUpPrompt(catchUp({ since, now, map, history }));
  expect(prompt).toContain("this changed in the project:");
  expect(prompt).toContain("- 5 Mechanisms (+34 −21 lines)");
  expect(prompt).toContain("citing each file or commit");
});

it("reads a Word paper's tracked changes and comments by who made them", () => {
  const top = map.sections.find((section) => section.level === 1)!;
  const recent = new Date(now - 3_600_000).toISOString();
  const before = new Date(now - 72 * 3_600_000).toISOString();
  const mark = (kind: string, author: string, date: string) => ({
    kind,
    text: "words",
    path: "paper.docx",
    line: top.line,
    section: top.id,
    author,
    date,
  });
  const word = {
    ...map,
    paper: {
      ...map.paper!,
      root: "paper.docx",
      files: ["paper.docx"],
      format: "word" as const,
    },
    markers: [
      mark("INSERTION", "J. Okafor", recent),
      mark("DELETION", "J. Okafor", recent),
      mark("COMMENT", "M. Chen", recent),
      // Made before the last visit.
      mark("COMMENT", "M. Chen", before),
    ],
  };
  const result = catchUp({ since, now, map: word, history: null });
  const name = top.number ? `${top.number} ${top.title}` : top.title;
  expect(result.groups.find((group) => group.name === "J. Okafor")?.text).toBe(
    `Made 2 tracked changes in ${name}.`,
  );
  expect(result.groups.find((group) => group.name === "M. Chen")?.text).toBe(
    "Left 1 comment.",
  );
  expect(result.sections[top.id]).toEqual({
    who: "J. Okafor",
    when: dayName(Date.parse(recent), now),
  });
});
