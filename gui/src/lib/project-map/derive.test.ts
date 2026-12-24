import { expect, it } from "vitest";
import { projectMapFixture } from "../../../e2e/projectMapFixture";
import {
  ago,
  behindPrompt,
  cellName,
  contactSheet,
  coverageSentence,
  exhibitName,
  exhibitPlace,
  exhibitRuns,
  exhibitSummary,
  folderRows,
  lineage,
  mapCounts,
  outlineSummary,
  readmeTable,
  sectionRows,
  stateSentence,
  statusFacts,
  statusPills,
} from "./derive";
import type { MapExhibit } from "./types";

const { map } = projectMapFixture();
const exhibit = (id: string) => map.exhibits.find((item) => item.id === id)!;

it("names exhibits as the paper does", () => {
  expect(exhibitName(exhibit("e4"))).toBe("Table 3");
  expect(exhibitName({ ...exhibit("e1"), number: null })).toBe("Table");
  expect(exhibitPlace(exhibit("e4"), map)).toBe("4 Main results · page 21");
});

it("lists an undefined reference under the section that includes its file", () => {
  const included = {
    ...map,
    references: [{ ...map.references[0], path: "paper/results.tex", line: 12 }],
    extents: [
      { path: "paper/main.tex", from: 40, to: 41, section: "s4" },
      { path: "paper/results.tex", from: 1, to: 30, section: "s4" },
    ],
  };
  const owners = sectionRows(included)
    .filter((row) =>
      row.items.some((item) => item.text === "1 undefined reference"),
    )
    .map((row) => row.section.id);
  expect(owners).toEqual(["s4"]);
});

it("does not call a table typed when it cannot tell what the paper shows", () => {
  const unread = {
    ...exhibit("e1"),
    files: [],
    state: { ...exhibit("e1").state, state: "unknown" as const },
  };
  expect(stateSentence(unread, 0)).toBe(
    "Pipeline couldn’t tell which file the paper shows here",
  );
});

it("counts what needs a look and says so in the status line", () => {
  expect(mapCounts(map)).toMatchObject({
    exhibits: 11,
    behind: 3,
    notInCode: 2,
    missing: 0,
    references: 1,
    numbersChanged: 1,
    // The marker in the code is not a note left in the paper.
    markers: 2,
  });
  expect(statusFacts(map, Date.now())).toEqual([
    "built 2 hours ago",
    "41 pages",
    "11,840 words",
  ]);
  expect(statusPills(map).map((pill) => [pill.label, pill.tab])).toEqual([
    ["3 figures behind their code", "exhibits"],
    ["1 undefined reference", "checks"],
    ["1 number to check", "checks"],
  ]);
});

it("says nothing needs a look when nothing does", () => {
  const quiet = {
    ...map,
    exhibits: map.exhibits.filter((item) => item.state.state === "current"),
    references: [],
    numbers: [],
  };
  expect(statusPills(quiet)).toEqual([]);
  const unbuilt = { ...quiet, built: null };
  expect(statusFacts(unbuilt, Date.now())[0]).toBe("not built yet");
});

it("lays the paper out by section with its exhibits and open items", () => {
  const rows = sectionRows(map);
  expect(rows.map((row) => row.section.number)).toEqual([
    "1",
    "2",
    "3",
    "4",
    "5",
    "6",
    "7",
    "A",
    "B",
  ]);
  const results = rows[3];
  expect(exhibitRuns(results.exhibits)).toBe("Tables 2, 3 · Figure 2");
  expect(results.items).toEqual([
    { tone: "attention", text: "Figure 2 behind its code" },
    { tone: "attention", text: "0.143 no longer matches Table 3" },
  ]);
  expect(rows[5].items).toEqual([
    { tone: "attention", text: "Figure 4 behind its code" },
    { tone: "idle", text: "2 notes left in the text" },
  ]);
  expect(rows[8].items[0].text).toBe("1 undefined reference");
  expect(outlineSummary(map)).toBe("7 sections, 2 appendices");
  // Who changed a section since the last visit follows its open items.
  const changed = sectionRows(map, {
    s4: { who: "A. Rivera", when: "yesterday" },
    s1: { who: "You", when: "" },
  });
  expect(changed[3].items.at(-1)).toEqual({
    tone: "idle",
    text: "A. Rivera changed it yesterday",
    change: true,
  });
  expect(changed[0].items.at(-1)?.text).toBe("You changed it");
});

it("names a section's exhibits in a few words", () => {
  const numbered = (kind: "table" | "figure", numbers: (string | null)[]) =>
    numbers.map((number) => ({ ...exhibit("e1"), kind, number }));
  expect(
    exhibitRuns([
      ...numbered("figure", ["1", "2", "3", "5", "7", "8"]),
      ...numbered("table", ["10", "2", "1", "3"]),
    ]),
  ).toBe("Tables 1–3, 10 · Figures 1–3, 5, 7, 8");
  // An appendix's letter is part of the number, and of the run.
  expect(exhibitRuns(numbered("table", ["A1", "A2", "A3", "B1"]))).toBe(
    "Tables A1–A3, B1",
  );
  expect(exhibitRuns(numbered("figure", ["4"]))).toBe("Figure 4");
  // Without a number for each, there is a count.
  expect(exhibitRuns(numbered("figure", ["1", null]))).toBe("2 figures");
  expect(exhibitRuns(map.exhibits.slice(0, 2), " and ")).toBe(
    "Table 1 and Figure 1",
  );
  expect(exhibitRuns([])).toBe("");
});

it("puts an exhibit with the section whose text discusses it", () => {
  // A paper that keeps its tables and figures in a section at the end.
  const atTheEnd = {
    ...map,
    exhibits: map.exhibits.map((item) => ({
      ...item,
      section: "s9",
      discussedIn:
        item.id === "e1" ? null : item.id === "e5" ? "s1" : item.section,
      state:
        item.id === "e3"
          ? { ...item.state, state: "missing" as const }
          : item.state,
    })),
  };
  const rows = sectionRows(atTheEnd);
  expect(exhibitRuns(rows[0].exhibits)).toBe("Figure 2");
  expect(exhibitRuns(rows[3].exhibits)).toBe("Tables 2, 3");
  expect(rows[3].items[0]).toEqual({
    tone: "error",
    text: "No file for Table 2",
  });
  // What no text mentions stays where it sits.
  expect(exhibitRuns(rows[8].exhibits)).toBe("Table 1 · Figure B1");
  expect(exhibitPlace(atTheEnd.exhibits[4], atTheEnd)).toBe(
    "1 Introduction · page 23",
  );
});

it("keeps what needs a look on a short contact sheet", () => {
  const sheet = contactSheet(map, 4);
  expect(sheet.map(exhibitName)).toEqual([
    "Table 1",
    "Figure 2",
    "Figure 3",
    "Figure 4",
  ]);
  expect(contactSheet(map, 20)).toHaveLength(11);
  expect(exhibitSummary(map)).toBe(
    "11 in the paper · 3 behind · 2 not found in code",
  );
});

it("explains a state and traces an exhibit back to its data", () => {
  const now = Date.now();
  expect(stateSentence(exhibit("e5"), now)).toContain(
    "05_event_study.R changed",
  );
  expect(stateSentence(exhibit("e2"), now)).toBe(
    "No script in the folder names this file",
  );
  const unknown = (patch: Partial<MapExhibit["state"]>, id = "e5") => ({
    ...exhibit(id),
    state: {
      state: "unknown" as const,
      because: null,
      becauseMs: null,
      writtenMs: null,
      basis: null,
      ...patch,
    },
  });
  expect(
    stateSentence(
      unknown({ because: "code/05_event_study.R", becauseMs: now }),
      now,
    ),
  ).toMatch(
    /^05_event_study\.R was committed today at .+, after this file; commit dates can’t show whether it was run again$/,
  );
  expect(stateSentence(unknown({}, "e2"), now)).toBe(
    "Not all of the folder’s code was read, and no script that was read names this file",
  );
  const steps = lineage(exhibit("e4"), map, now);
  expect(steps.map((step) => [step.kind, step.path, step.line])).toEqual([
    ["data", "data/derived/panel.dta", undefined],
    ["code", "code/03_regressions.do", 210],
    ["output", "output/tables/t3_size.tex", undefined],
    ["paper", "paper/results.tex", 61],
  ]);
  expect(steps[0].detail).toBe(
    "Read by the script. Written by 01_build_panel.do.",
  );
  // A hand-made figure has no script and no data to show.
  expect(lineage(exhibit("e2"), map, now).map((step) => step.kind)).toEqual([
    "output",
    "paper",
  ]);
});

it("writes the README table from the map and nothing else", () => {
  const lines = readmeTable(map).split("\n");
  expect(lines).toHaveLength(13);
  expect(lines[0]).toBe(
    "| Table or figure | Program | Line | Output file | Note |",
  );
  expect(lines[2]).toBe(
    "| Table 1 | code/02_summary.do | 48 | output/tables/t1_summary.tex | Summary statistics |",
  );
  // No program was found for the map, so none is named.
  expect(lines[3]).toBe(
    "| Figure 1 |  |  | figures/map.png | Credit exposure by county |",
  );
  const piped = {
    ...map,
    exhibits: [{ ...exhibit("e1"), caption: "Size | age" }],
  };
  expect(readmeTable(piped)).toContain("Size \\| age");
});

it("drafts a question about the exhibits that are behind", () => {
  const prompt = behindPrompt(map);
  expect(prompt).toContain(
    "- Figure 2 (output/figures/event_study.pdf), written by code/05_event_study.R:88; code/05_event_study.R changed after it was written",
  );
  expect(prompt).not.toContain("Table 1");
  expect(prompt).toContain("tell me before running anything");
});

it("describes the folder's layout in rows", () => {
  const rows = folderRows(map);
  expect(rows.map((row) => row.id)).toEqual([
    "paper",
    "slides",
    "code",
    "outputs",
    "data",
  ]);
  expect(rows[2].where).toBe("code/ · starts at 00_master.do");
  expect(rows[2].detail).toBe("6 Stata do-files and 1 R script");
  expect(rows[4].detail).toBe("1.9 GB in 6 files");
  expect(folderRows({ ...map, paper: null })[0].id).toBe("slides");
});

it("says what was read", () => {
  expect(coverageSentence(map)).toBe(
    "Numbers come from the last LaTeX run (main.aux). Pipeline read 10 TeX files and 7 scripts. Notebooks and paths built at run time are not followed.",
  );
  expect(
    coverageSentence({ ...map, numbering: { source: "order", path: null } }),
  ).toContain("numbers follow the order of appearance");
});

it("writes times and cells in plain words", () => {
  const now = Date.UTC(2026, 11, 6, 12);
  expect(ago(now - 20_000, now)).toBe("just now");
  expect(ago(now - 5 * 60_000, now)).toBe("5 min ago");
  expect(ago(now - 3 * 3_600_000, now)).toBe("3 hours ago");
  expect(ago(now - 26 * 3_600_000, now)).toBe("yesterday");
  expect(ago(now - 4 * 86_400_000, now)).toBe("4 days ago");
  expect(cellName({ row: "Exposure", column: "(2)" })).toBe(
    "Exposure, column (2)",
  );
  expect(cellName({ row: "Exposure", column: "column 3" })).toBe(
    "Exposure, column 3",
  );
});

it("speaks of a Word paper as saved and a Quarto paper as rendered", () => {
  const now = Date.now();
  const top = map.sections.find((section) => section.level === 1)!;
  const note = (kind: string, author: string | null) => ({
    kind,
    text: "words",
    path: "paper.docx",
    line: top.line,
    section: top.id,
    author,
    date: "2026-12-01T10:00:00Z",
  });
  const word = {
    ...map,
    paper: {
      ...map.paper!,
      root: "paper.docx",
      files: ["paper.docx"],
      format: "word" as const,
    },
    built: {
      pdf: "paper.docx",
      pages: 14,
      builtMs: now - 3 * 3_600_000,
      behind: null,
      behindMs: null,
      by: "J. Okafor",
    },
    numbering: { source: "captions" as const, path: null },
    exhibits: map.exhibits.map((item, index) =>
      index === 0
        ? {
            ...item,
            state: {
              ...item.state,
              state: "older_copy" as const,
              because: "output/wages.png",
            },
          }
        : item,
    ),
    markers: [
      note("COMMENT", "M. Chen"),
      note("INSERTION", "J. Okafor"),
      note("TODO", null),
    ],
  };
  expect(statusFacts(word, now)).toEqual([
    "last saved 3 hours ago by J. Okafor",
    "14 pages",
    "11,840 words",
  ]);
  const pills = statusPills(word).map((pill) => pill.label);
  expect(pills).toContain("1 picture older than its file");
  expect(pills).toContain("1 broken cross-reference");
  expect(stateSentence(word.exhibits[0], now)).toBe(
    "The picture in the paper is an earlier copy of wages.png; insert the file again to update it",
  );
  const items = sectionRows(word)
    .find((row) => row.section.id === top.id)!
    .items.map((item) => item.text);
  expect(items).toContain("1 open comment");
  expect(items).toContain("1 tracked change");
  expect(items).toContain("1 note left in the text");
  expect(coverageSentence(word)).toMatch(
    /^Numbers come from the captions as Word last saved them\. Pipeline read the Word document and \d+ scripts\./,
  );

  const quarto = {
    ...map,
    paper: { ...map.paper!, format: "quarto" as const },
    built: null,
    numbering: { source: "order" as const, path: null },
  };
  expect(statusFacts(quarto, now)[0]).toBe("not rendered yet");
  expect(coverageSentence(quarto)).toMatch(
    /^Numbers follow the order of appearance\. Pipeline read 10 Quarto files/,
  );
});
