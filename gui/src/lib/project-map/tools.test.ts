import { describe, expect, it } from "vitest";
import { projectMapFixture } from "../../../e2e/projectMapFixture";
import type { Application, ProjectRecord } from "../projectTypes";
import type { ResponseRecord } from "../studioTypes";
import type { ResearchExecution } from "../workbench/executionTypes";
import type { ResearchRecipe } from "../workbench/releaseTypes";
import {
  BLOCK_END,
  BLOCK_START,
  MAX_LINES,
  agentsBlock,
  mergeAgents,
} from "./agentsMap";
import { askEntries, typedMention, withoutTypedMention } from "./ask";
import { cellChanges, changedLines, earlierSource } from "./earlier";
import { buildFlow, projectFlow, reachedExhibits, related } from "./flow";
import type { JournalDay } from "./journal";
import { rerunPlan } from "./rerun";
import { responseCoverage } from "./responses";
import { sessionNote } from "./sessionNote";
import { deckReports } from "./slides";
import { mentionPrompt, mentions, suggestions } from "./suggest";
import {
  dependencyChains,
  rereadPrompt,
  statementName,
  theoryRows,
  theorySummary,
} from "./theory";
import type {
  EarlierCopy,
  HistorySince,
  MapCheck,
  ProjectChecks,
} from "./types";
import { fallen, markWatchSeen, observe, toggleWatch } from "./watch";

const { map } = projectMapFixture();

describe("flow", () => {
  it("keeps an omitted selection and traces through a cycle beyond the drawing", () => {
    const graph = buildFlow(map);
    const extra = Array.from({ length: 23 }, (_, i) => ({
      id: "code:" + i,
      lane: "code" as const,
      label: "step.R",
      path: i + "/step.R",
      tone: "idle" as const,
    }));
    graph.nodes.push(...extra);
    graph.edges.push(
      ...extra.slice(1).map((node, i) => ({ from: extra[i].id, to: node.id })),
      { from: "code:22", to: "code:21" },
      { from: "code:22", to: "exhibit:e5" },
    );
    const projection = projectFlow(graph, map, "code:22");
    expect(projection.nodes.some((node) => node.id === "code:22")).toBe(true);
    expect(
      projection.nodes.filter((node) => node.lane === "code"),
    ).toHaveLength(18);
    const path = related(graph.edges, "code:22");
    expect(path.has("code:0")).toBe(true);
    expect(path.has("section:s4")).toBe(true);
  });
  it("follows script calls by full path without including a sibling with the same name", () => {
    const script = { ...map.scripts[0], reads: [], writes: [], calls: [] };
    const graph = buildFlow({
      ...map,
      scripts: [
        { ...script, path: "start.py", calls: ["a/step.py", "b/step.py"] },
        {
          ...script,
          path: "a/step.py",
          reads: [{ path: "a/data.csv", line: 4, match: "path" }],
        },
        {
          ...script,
          path: "b/step.py",
          reads: [{ path: "b/data.csv", line: 4, match: "path" }],
        },
      ],
    });
    const path = related(graph.edges, "code:a/step.py");
    expect([...path].sort()).toEqual([
      "code:a/step.py",
      "code:start.py",
      "data:a/data.csv",
    ]);
  });
  it("lays the map out in four lanes and follows a selection both ways", () => {
    const flow = projectFlow(buildFlow(map), map, null);
    const lane = (id: string) =>
      flow.nodes.filter((node) => node.lane === id).map((node) => node.label);
    expect(lane("code")).toHaveLength(6);
    expect(lane("data")).toEqual([
      "call_reports.dta",
      "compustat.dta",
      "panel.dta",
    ]);
    expect(lane("exhibits")).toHaveLength(11);
    expect(lane("paper")[0]).toBe("2 Data");
    const lit = related(flow.edges, "exhibit:e5");
    expect(lit.has("code:code/05_event_study.R")).toBe(true);
    expect(lit.has("data:data/derived/panel.dta")).toBe(true);
    expect(lit.has("code:code/01_build_panel.do")).toBe(true);
    expect(lit.has("section:s4")).toBe(true);
    // A sibling table of the same section is not upstream or downstream.
    expect(lit.has("exhibit:e4")).toBe(false);
    expect(reachedExhibits(map, lit).map((item) => item.id)).toEqual(["e5"]);
  });

  it("keeps what leads to a stale exhibit when a lane is cut short", () => {
    const flow = projectFlow(buildFlow(map), map, null, 3);
    const exhibits = flow.nodes.filter((node) => node.lane === "exhibits");
    expect(exhibits.map((node) => node.targetId)).toEqual(["e5", "e6", "e8"]);
    expect(flow.hidden.exhibits).toBe(8);
  });
});

describe("rerun plan", () => {
  const timed = {
    ...map,
    exhibits: map.exhibits.map((item) =>
      item.id === "e8"
        ? { ...item, state: { ...item.state, becauseMs: 1_000 } }
        : item,
    ),
    scripts: map.scripts.map((script) =>
      script.path === "code/01_build_panel.do"
        ? { ...script, changedMs: 2_000 }
        : script,
    ),
  };
  const run = (script: string, seconds: number) =>
    ({
      outcome: "completed",
      command: ["Rscript", script],
      startedAt: "2026-12-01T10:00:00Z",
      endedAt: new Date(
        Date.parse("2026-12-01T10:00:00Z") + seconds * 1000,
      ).toISOString(),
    }) as unknown as ResearchExecution;

  it("orders the scripts as the main script runs them", () => {
    const plan = rerunPlan(timed, [run("code/05_event_study.R", 150)])!;
    expect(plan.exhibits.map((item) => item.id)).toEqual(["e5", "e6", "e8"]);
    expect(plan.steps.map((step) => step.script)).toEqual([
      "code/01_build_panel.do",
      "code/05_event_study.R",
      "code/06_leave_one_out.do",
    ]);
    expect(plan.steps[0].reason).toBe("Changed since it last wrote panel.dta");
    expect(plan.steps[1].reason).toBe("Writes Figures 2 and 3");
    expect(plan.steps[1].lastSeconds).toBe(150);
    expect(plan.ordered).toBe(true);
    expect(plan.basis).toContain("00_master.do");
  });

  it("includes the exact upstream script serialized by the backend", () => {
    const upstream = { "code/01_build_panel.do": "data/derived/panel.dta" };
    const built = {
      ...timed,
      exhibits: timed.exhibits.map((e) =>
        e.id === "e8"
          ? {
              ...e,
              state: {
                ...e.state,
                because: "code/01_build_panel.do",
                upstream,
              },
            }
          : e,
      ),
    };
    expect(rerunPlan(built)?.steps[0].script).toBe("code/01_build_panel.do");
  });

  it("falls back on the files' links, and says when they loop", () => {
    const unordered = {
      ...timed,
      scripts: timed.scripts.map((script) => ({ ...script, order: null })),
    };
    const plan = rerunPlan(unordered)!;
    expect(plan.steps[0].script).toBe("code/01_build_panel.do");
    expect(plan.ordered).toBe(true);
    const loop = {
      ...unordered,
      scripts: unordered.scripts.map((script) =>
        script.path === "code/01_build_panel.do"
          ? {
              ...script,
              reads: [
                ...script.reads,
                {
                  path: "output/figures/leave_one_out.pdf",
                  line: 9,
                  match: "path" as const,
                },
              ],
            }
          : script,
      ),
    };
    const looped = rerunPlan(loop)!;
    expect(looped.ordered).toBe(false);
    expect(looped.basis).toContain("loop");
    expect(rerunPlan({ ...map, exhibits: [] })).toBeNull();
  });
});

describe("theory", () => {
  const history = (path: string, line: number) =>
    ({
      changes: [{ path, hunks: [{ line, added: 1, removed: 1 }] }],
    }) as unknown as HistorySince;

  it("traces indirect citations once even in a cycle", () => {
    const [assumption, lemma, proposition] = map.statements!;
    const rows = theoryRows(
      {
        ...map,
        statements: [
          assumption,
          { ...lemma, number: "2", uses: [assumption.id, proposition.id] },
          { ...proposition, number: "3", uses: [lemma.id] },
        ],
      },
      history("paper/strategy.tex", 25),
    );
    expect(
      dependencyChains(rows, assumption).map((item) => item.chain),
    ).toEqual([
      "Assumption 1 → Lemma 2",
      "Assumption 1 → Lemma 2 → Proposition 3",
    ]);
    expect(rows[2].reread).toEqual([assumption]);
  });

  it("names statements and finds the proofs to reread", () => {
    const rows = theoryRows(map, history("paper/strategy.tex", 25));
    expect(rows.map((row) => row.name)).toEqual([
      "Assumption 1",
      "Lemma 1",
      "Proposition 1",
    ]);
    expect(rows[0].edited).toBe(true);
    expect(rows[0].usedBy.map((item) => item.id)).toEqual(["st2", "st3"]);
    expect(rows[1].reread.map(statementName)).toEqual(["Assumption 1"]);
    expect(rows[2].reread.map(statementName)).toEqual(["Assumption 1"]);
    expect(theorySummary(rows)).toBe("1 assumption, 1 lemma, 1 proposition");
    expect(rereadPrompt(rows[2])).toContain(
      "paper/appendix_a.tex, lines 92–130",
    );
    expect(rereadPrompt(rows[2])).toContain(
      "do not say whether the proof is correct",
    );
  });

  it("keeps a reread suggestion when the proof was edited too", () => {
    const rows = theoryRows(map, {
      changes: [
        {
          path: "paper/strategy.tex",
          hunks: [{ line: 25, added: 1, removed: 0 }],
        },
        {
          path: "paper/appendix_a.tex",
          hunks: [{ line: 100, added: 2, removed: 2 }],
        },
      ],
    } as unknown as HistorySince);
    expect(rows[1].reread).toHaveLength(1);
    expect(rows[2].reread.map(statementName)).toEqual(["Assumption 1"]);
    expect(rows[2].proofEdited).toBe(true);
    expect(rereadPrompt(rows[2])).toContain("The proof was edited too.");
    expect(theoryRows(map, null).every((row) => !row.reread.length)).toBe(true);
    expect(statementName({ ...map.statements![1], number: null })).toBe(
      "Lemma “lem:exposure”",
    );
  });
});

describe("slides", () => {
  it("holds each deck’s files against the paper’s", () => {
    const [report] = deckReports(map);
    expect(report.rows.map((row) => [row.tone, row.text])).toEqual([
      ["ok", "Shows Table 2, as the paper does"],
      ["attention", "Shows Figure 2, which is behind its script"],
      [
        "attention",
        "Shows output/figures/leave_one_out_v2.pdf, but the paper’s Figure 4 uses output/figures/leave_one_out.pdf",
      ],
      ["error", "Shows figures/photo_branch.jpg, which is not in the folder"],
    ]);
    expect(report.attention).toBe(3);
  });

  it("tells a version of a figure from another figure", () => {
    const deck = (paths: string[]) => ({
      ...map,
      decks: [
        {
          path: "talk.tex",
          files: paths.map((path, line) => ({
            path,
            exists: true,
            kind: "graphics" as const,
            source: "talk.tex",
            line,
          })),
        },
      ],
    });
    const base = "output/figures/leave_one_out";
    const [report] = deckReports(
      deck([
        `${base}_by_region.pdf`,
        `${base}.png`,
        `${base}_old.png`,
        `${base}-2026-12-01.pdf`,
        `${base} final copy.pdf`,
      ]),
    );
    expect(report.rows.map((row) => row.text)).toEqual([
      `Shows ${base}_by_region.pdf, which the paper does not`,
      "Shows Figure 4, which is behind its data",
      ...[
        `${base}_old.png`,
        `${base}-2026-12-01.pdf`,
        `${base} final copy.pdf`,
      ].map(
        (path) => `Shows ${path}, but the paper’s Figure 4 uses ${base}.pdf`,
      ),
    ]);
  });
});

describe("response coverage", () => {
  const record = (
    id: string,
    disposition: string,
    draft = "",
    applicationId: string | null = null,
  ) =>
    ({
      id,
      body: {
        source: {
          kind: "comment",
          comment: { number: id, text: `Comment ${id}` },
        },
        decision: { number: id, disposition, draft, applicationId },
      },
    }) as unknown as ProjectRecord<ResponseRecord>;
  it("says which comments have no reply and where changes landed", () => {
    const coverage = responseCoverage(
      [
        record("R1.1", "addressed", "Done.", "a1"),
        record("R1.2", "open"),
        record("R1.3", "investigating", "We will add the test."),
        record("R2.1", "addressed", "Done."),
      ],
      [
        {
          id: "a1",
          body: { files: [{ path: "paper/results.tex" }] },
        } as unknown as ProjectRecord<Application>,
      ],
      map,
    );
    expect(
      coverage.rows.map((row) => [row.number, row.state, row.landed]),
    ).toEqual([
      ["R1.1", "addressed", ["4 Main results"]],
      ["R1.2", "none", []],
      ["R1.3", "drafted", []],
      ["R2.1", "addressed", []],
    ]);
    expect(coverage.unanswered).toBe(1);
    expect(coverage.unplaced).toBe(1);
  });

  it("reads records saved without a source or a draft", () => {
    const partial = {
      id: "old",
      body: { decision: { number: "7", disposition: "open" } },
    } as unknown as ProjectRecord<ResponseRecord>;
    expect(responseCoverage([partial], [], map).rows).toEqual([
      { id: "old", number: "7", text: "", state: "none", landed: [] },
    ]);
  });
});

describe("assistants' map", () => {
  it("writes a short block and keeps the rest of AGENTS.md", () => {
    const block = agentsBlock(map);
    expect(block.split("\n").length).toBeLessThanOrEqual(MAX_LINES);
    expect(block).toContain("- Paper: `paper/main.tex`");
    expect(block).toContain(
      "Run `stata-mp -b do code/00_master.do` from the project folder",
    );
    expect(block).toContain(
      "| Table 2 | `output/tables/t2_main.tex` | `code/03_regressions.do`:142 |",
    );
    const created = mergeAgents(null, block);
    expect(created.startsWith(BLOCK_START)).toBe(true);
    const own = "# Our rules\n\nUse tabs.\n";
    const added = mergeAgents(own, block);
    expect(added.startsWith(own.trimEnd())).toBe(true);
    const replaced = mergeAgents(`${added}\nMore of ours.\n`, "new block");
    expect(replaced).toContain(`${BLOCK_START}\nnew block\n${BLOCK_END}`);
    expect(replaced).toContain("Use tabs.");
    expect(replaced).toContain("More of ours.");
    expect(replaced).not.toContain("## Project map");
  });

  it("refuses incomplete, repeated and reversed markers and preserves CRLF outside the block", () => {
    for (const markers of [
      [BLOCK_START],
      [BLOCK_END],
      [BLOCK_END, BLOCK_START],
      [BLOCK_START, BLOCK_START, BLOCK_END],
      [BLOCK_START, BLOCK_END, BLOCK_START, BLOCK_END],
    ]) {
      const file = markers.join("\nHandwritten instruction\n");
      expect(() => mergeAgents(file, "new")).toThrow(/markers/);
    }
    const original = "Keep these spaces.  \r\n\r\n";
    const added = mergeAgents(original, "one\ntwo") + "Keep the suffix.  \r\n";
    const updated = mergeAgents(added, "three");
    expect(updated).toBe(
      original +
        BLOCK_START +
        "\r\nthree\r\n" +
        BLOCK_END +
        "\r\nKeep the suffix.  \r\n",
    );
    expect(mergeAgents(updated, "three")).toBe(updated);
  });

  it("writes the same block from the same files on any day", () => {
    const later = { ...map, readAt: "2031-07-04T12:00:00Z" };
    expect(agentsBlock(later)).toBe(agentsBlock(map));
    expect(agentsBlock(map)).not.toMatch(/\d{4}-\d{2}-\d{2}/);
  });
});

describe("standing checks", () => {
  const check = (status: MapCheck["status"]): MapCheck =>
    ({
      id: "refs",
      title: "References resolve",
      status,
      detail: status,
    }) as MapCheck;
  const reading = (status: MapCheck["status"], checkedAt: string) =>
    ({ checkedAt, checks: [check(status)] }) as unknown as ProjectChecks;
  it("notes a watched check that stops holding until it is seen", () => {
    let watched = toggleWatch({}, check("pass"), "2026-12-01T09:00:00.000Z");
    expect(observe(watched, reading("pass", "2026-12-01T10:00:00+00:00"))).toBe(
      watched,
    );
    watched = observe(
      watched,
      reading("attention", "2026-12-02T10:00:00+00:00"),
    );
    const later = reading("attention", "2026-12-02T11:00:00+00:00");
    expect(fallen(watched, later).map((item) => item.change?.at)).toEqual([
      "2026-12-02T10:00:00+00:00",
    ]);
    watched = markWatchSeen(watched, "2026-12-02T12:00:00.000Z");
    expect(fallen(watched, later)).toEqual([]);
    // Holding again ends it, and unwatching forgets it.
    watched = observe(watched, reading("pass", "2026-12-03T10:00:00+00:00"));
    expect(
      fallen(watched, reading("pass", "2026-12-03T10:00:00+00:00")),
    ).toEqual([]);
    expect(toggleWatch(watched, check("pass"), "now")).toEqual({});
  });
});

describe("session note", () => {
  it("drafts one day from its journal entries", () => {
    const at = Date.parse("2026-12-02T15:00:00Z");
    const day: JournalDay = {
      key: "2026-12-02",
      label: "Wednesday",
      entries: [
        {
          id: "c2",
          kind: "commit",
          at: at + 2,
          who: "A. Rivera",
          title: "Tighten the intro",
          tags: [],
        },
        {
          id: "r1",
          kind: "run",
          at: at + 1,
          who: "You",
          title: "Ran 03_regressions.do",
          tags: [],
        },
        {
          id: "c1",
          kind: "commit",
          at,
          who: "J. Okafor",
          title: "Add size split",
          tags: [],
        },
      ],
    };
    const note = sessionNote(day).split("\n");
    expect(note[0]).toMatch(/^Session note for /);
    expect(note[1]).toBe(
      "Commits (J. Okafor and A. Rivera): Add size split; Tighten the intro.",
    );
    expect(note[2]).toBe("Ran 03_regressions.do.");
    expect(note.at(-1)).toBe("Next: ");
  });
});

describe("earlier copies", () => {
  it("shows changed lines with a little context", () => {
    expect(
      changedLines("a\nb\nc\nd\ne\nf\ng", "a\nb\nc\nX\ne\nf\ng", 1),
    ).toEqual([
      { kind: "gap", count: 2 },
      { kind: "same", text: "c", before: 3, after: 3 },
      { kind: "del", text: "d", before: 4 },
      { kind: "add", text: "X", after: 4 },
      { kind: "same", text: "e", before: 5, after: 5 },
      { kind: "gap", count: 2 },
    ]);
    expect(changedLines("same", "same")).toEqual([]);
  });

  it("lists the cells that moved", () => {
    const grid = (first: string) => ({
      columns: ["(1)", "(2)"],
      rows: [{ label: "Exposure", line: 0, cells: [first, "0.12"] }],
    });
    expect(cellChanges(grid("0.31"), grid("0.29"))).toEqual([
      {
        row: 0,
        label: "Exposure",
        line: 0,
        column: "(1)",
        before: "0.31",
        after: "0.29",
      },
    ]);
  });

  it("says where the earlier copy comes from", () => {
    const copy = {
      repository: true,
      uncommitted: true,
      commit: {
        sha: "a",
        author: "A. Rivera",
        date: "2026-11-20T10:00:00Z",
        subject: "Rerun",
      },
    } as EarlierCopy;
    expect(earlierSource(copy)).toMatch(
      /^The folder’s copy, which is not committed/,
    );
    expect(earlierSource({ ...copy, commit: null })).toContain(
      "no earlier copy",
    );
    expect(earlierSource({ ...copy, repository: false })).toContain(
      "not in Git",
    );
  });
});

describe("ask", () => {
  const recipe = {
    id: "manuscript_consistency",
    name: "Manuscript consistency",
    description: "Check the paper against its tables",
    instructions: "Read every table.",
  } as ResearchRecipe;
  const all = mentions(map);

  it("finds the mention being typed", () => {
    expect(typedMention("compare @tab")).toEqual({ query: "tab", start: 8 });
    expect(typedMention("@")).toEqual({ query: "", start: 0 });
    expect(typedMention("mail a@b")).toBeNull();
    expect(withoutTypedMention("why did @Tab")).toBe("why did ");
  });

  it("offers the question, suggestions, places and recipes", () => {
    const found = suggestions({ map });
    expect(found.map((item) => item.title)).toEqual([
      "Update the text for Table 3’s new estimate",
      "Fix the undefined reference in B Additional results",
      "Explain what changed behind Figure 2",
    ]);
    const empty = askEntries({
      text: "",
      suggestions: found,
      mentions: all,
      recipes: [recipe],
    });
    expect(empty.map((entry) => entry.group)).toEqual([
      "Suggested",
      "Suggested",
      "Suggested",
      "Guided tasks",
    ]);
    const typed = askEntries({
      text: "Table 3",
      suggestions: found,
      mentions: all,
      recipes: [recipe],
    });
    expect(typed[0]).toMatchObject({ kind: "ask", label: "Table 3" });
    expect(typed.find((entry) => entry.group === "Jump to")?.label).toBe(
      "Table 3",
    );
    const mention = askEntries({
      text: "why @fig 2",
      suggestions: found,
      mentions: all,
      recipes: [recipe],
    });
    expect(mention.every((entry) => entry.group === "Mention")).toBe(true);
    expect(mention[0].label).toBe("Figure 2");
  });

  it("writes what each mention refers to under the question", () => {
    const table = all.find((item) => item.label === "Table 3")!;
    const { prompt, files } = mentionPrompt(map, "Why did it move?", [table]);
    expect(prompt).toContain("written by code/03_regressions.do, line 210");
    expect(prompt).toContain("now 0.151");
    expect(files).toEqual([
      "paper/results.tex",
      "output/tables/t3_size.tex",
      "code/03_regressions.do",
    ]);
  });

  it("mentions the Stata and Parquet files the scripts use, for their dictionary", () => {
    const data = all.filter((item) => item.kind === "data");
    expect(data.map((item) => item.hint)).toContain("data/derived/panel.dta");
    expect(data.every((item) => /\.(dta|parquet)$/i.test(item.hint))).toBe(
      true,
    );
    const panel = data.find((item) => item.hint === "data/derived/panel.dta")!;
    expect(panel.label).toBe("panel.dta");
    const { prompt, files } = mentionPrompt(map, "What is in it?", [panel]);
    expect(prompt).toMatch(
      /data\/derived\/panel\.dta: a data file, read by [^\n]*, written by /,
    );
    expect(prompt).toContain("without rows");
    expect(files).toEqual(["data/derived/panel.dta"]);
  });
});
