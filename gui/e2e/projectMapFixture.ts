import type {
  ExhibitState,
  HistoryCommit,
  HistoryPage,
  HistorySince,
  MapCheck,
  MapExhibit,
  MapSection,
  ProjectChecks,
  ProjectMap,
} from "../src/lib/project-map/types";

/** A sample project map for the fixture pages. Its people are invented. */
export function projectMapFixture(): {
  map: ProjectMap;
  checks: ProjectChecks;
} {
  const ago = (hours: number) => Date.now() - hours * 3_600_000;
  const section = (
    index: number,
    number: string,
    title: string,
    file: string,
    words: number,
    appendix = false,
  ): MapSection => ({
    id: `s${index}`,
    number,
    title,
    level: 1,
    appendix,
    path: `paper/${file}.tex`,
    line: 1,
    words,
    parent: null,
  });
  const sections = [
    section(1, "1", "Introduction", "intro", 1480),
    section(2, "2", "Data", "data", 1120),
    section(3, "3", "Empirical strategy", "strategy", 1640),
    section(4, "4", "Main results", "results", 2310),
    section(5, "5", "Mechanisms", "mechanisms", 1720),
    section(6, "6", "Robustness", "robustness", 1390),
    section(7, "7", "Conclusion", "conclusion", 610),
    section(8, "A", "Data appendix", "appendix_a", 980, true),
    section(9, "B", "Additional results", "appendix_b", 590, true),
  ];
  let count = 0;
  const exhibit = (
    kind: "table" | "figure",
    number: string,
    caption: string,
    sectionId: string,
    line: number,
    page: string,
    file: string,
    script: [string, number, string] | null,
    state: ExhibitState,
    because?: string,
  ): MapExhibit => {
    count += 1;
    const home = sections.find((item) => item.id === sectionId)!;
    return {
      id: `e${count}`,
      kind,
      number,
      page,
      label: `${kind === "table" ? "tab" : "fig"}:${file.split("/").at(-1)!.split(".")[0]}`,
      caption,
      path: home.path,
      line,
      section: sectionId,
      files: [
        {
          path: file,
          exists: true,
          changedMs: ago(state === "current" ? 3 : 30),
          producers: script
            ? [
                {
                  script: `code/${script[0]}`,
                  line: script[1],
                  statement: script[2],
                  match: file.includes("t3") ? "file_name" : "path",
                },
              ]
            : [],
        },
      ],
      state: {
        state,
        because: because ?? null,
        becauseMs: because ? ago(5) : null,
        writtenMs: ago(state === "current" ? 3 : 30),
        basis: "file_times",
      },
    };
  };
  const exhibits = [
    exhibit(
      "table",
      "1",
      "Summary statistics",
      "s2",
      38,
      "8",
      "output/tables/t1_summary.tex",
      ["02_summary.do", 48, 'esttab using "$tables/t1_summary.tex", replace'],
      "current",
    ),
    exhibit(
      "figure",
      "1",
      "Credit exposure by county",
      "s2",
      55,
      "9",
      "figures/map.png",
      null,
      "not_in_code",
    ),
    exhibit(
      "table",
      "2",
      "Credit supply and investment",
      "s4",
      22,
      "19",
      "output/tables/t2_main.tex",
      ["03_regressions.do", 142, 'esttab using "$tables/t2_main.tex", replace'],
      "current",
    ),
    exhibit(
      "table",
      "3",
      "Heterogeneity by firm size",
      "s4",
      61,
      "21",
      "output/tables/t3_size.tex",
      ["03_regressions.do", 210, 'esttab using "$tables/t3_size.tex", replace'],
      "current",
    ),
    exhibit(
      "figure",
      "2",
      "Event study around the shock",
      "s4",
      90,
      "23",
      "output/figures/event_study.pdf",
      ["05_event_study.R", 88, 'ggsave(file.path(figures, "event_study.pdf"))'],
      "behind_script",
      "code/05_event_study.R",
    ),
    exhibit(
      "figure",
      "3",
      "Dose response",
      "s5",
      47,
      "27",
      "output/figures/dose_response.pdf",
      [
        "05_event_study.R",
        131,
        'ggsave(file.path(figures, "dose_response.pdf"))',
      ],
      "behind_script",
      "code/05_event_study.R",
    ),
    exhibit(
      "table",
      "4",
      "Robustness",
      "s6",
      18,
      "31",
      "output/tables/t4_robust.tex",
      ["04_robustness.do", 77, 'esttab using "$tables/t4_robust.tex", replace'],
      "current",
    ),
    exhibit(
      "figure",
      "4",
      "Leave-one-out estimates",
      "s6",
      64,
      "33",
      "output/figures/leave_one_out.pdf",
      [
        "06_leave_one_out.do",
        35,
        'graph export "$figures/leave_one_out.pdf", replace',
      ],
      "behind_data",
      "data/derived/panel.dta",
    ),
    exhibit(
      "table",
      "A1",
      "Variable definitions",
      "s8",
      9,
      "36",
      "output/tables/a1_defs.tex",
      null,
      "not_in_code",
    ),
    exhibit(
      "table",
      "A2",
      "Sample construction",
      "s8",
      31,
      "37",
      "output/tables/a2_sample.tex",
      [
        "01_build_panel.do",
        96,
        'esttab using "$tables/a2_sample.tex", replace',
      ],
      "current",
    ),
    exhibit(
      "figure",
      "B1",
      "Distribution of exposure",
      "s9",
      14,
      "39",
      "output/figures/exposure.pdf",
      ["02_summary.do", 71, 'graph export "$figures/exposure.pdf", replace'],
      "current",
    ),
  ];
  const script = (
    name: string,
    order: number,
    reads: string[],
    hours: number,
  ) => ({
    path: `code/${name}`,
    language: name.endsWith(".R") ? "r" : "stata",
    writes: exhibits
      .filter((item) => item.files[0].producers[0]?.script === `code/${name}`)
      .map((item) => ({
        path: item.files[0].path,
        line: item.files[0].producers[0].line,
        match: "path" as const,
      }))
      .concat(
        name === "01_build_panel.do"
          ? [{ path: "data/derived/panel.dta", line: 120, match: "path" }]
          : [],
      ),
    reads: reads.map((path, index) => ({
      path,
      line: 4 + index,
      match: "path" as const,
    })),
    calls: [],
    // Numbered as the files are; the map counts the run order from 0.
    order: order - 1,
    changedMs: ago(hours),
  });
  const map: ProjectMap = {
    state: "ready",
    paper: {
      root: "paper/main.tex",
      title: "Local credit supply and firm investment after monetary shocks",
      authors: "J. Okafor and A. Rivera",
      summary:
        "We study how bank credit supply shapes firm investment after monetary policy shocks. Using county-level variation in pre-shock bank exposure, we find that a one standard deviation contraction in local credit lowers investment by 4.1 percent over two years.",
      words: 11840,
      files: ["paper/main.tex", ...sections.map((item) => item.path)],
      others: ["slides/seminar.tex"],
    },
    sections,
    // Each section is its own file here, so its extent is that whole file.
    extents: sections.map((item) => ({
      path: item.path,
      from: 1,
      to: 400,
      section: item.id,
    })),
    exhibits,
    scripts: [
      script(
        "01_build_panel.do",
        1,
        ["data/raw/call_reports.dta", "data/raw/compustat.dta"],
        5,
      ),
      script("02_summary.do", 2, ["data/derived/panel.dta"], 40),
      script("03_regressions.do", 3, ["data/derived/panel.dta"], 6),
      script("04_robustness.do", 4, ["data/derived/panel.dta"], 40),
      script("05_event_study.R", 5, ["data/derived/panel.dta"], 5),
      script("06_leave_one_out.do", 6, ["data/derived/panel.dta"], 40),
    ],
    references: [
      {
        label: "fig:placebo",
        path: "paper/appendix_b.tex",
        line: 22,
        snippet: "as the placebo in Figure~\\ref{fig:placebo} shows",
        closest: "fig:placebo_test",
        closestPath: "paper/appendix_b.tex",
        closestLine: 14,
      },
    ],
    markers: [
      {
        kind: "TODO",
        text: "cite the new survey",
        path: "paper/robustness.tex",
        line: 12,
        section: "s6",
      },
      {
        kind: "TODO",
        text: "tighten this paragraph",
        path: "paper/robustness.tex",
        line: 40,
        section: "s6",
      },
      {
        kind: "FIXME",
        text: "cluster at the holding-company level",
        path: "code/03_regressions.do",
        line: 2,
        section: null,
      },
    ],
    numbers: [
      {
        key: "00000000000000a1",
        status: "changed",
        value: "0.143",
        path: "paper/results.tex",
        line: 74,
        snippet:
          "The coefficient for small firms is 0.143, about twice the estimate for large firms.",
        section: "s4",
        exhibit: "e4",
        table: "output/tables/t3_size.tex",
        row: "Exposure × small firm",
        column: "(2)",
        now: "0.151",
      },
      {
        key: "00000000000000a2",
        status: "matches",
        value: "0.062",
        path: "paper/results.tex",
        line: 76,
        snippet: "against 0.062 for large firms",
        section: "s4",
        exhibit: "e4",
        table: "output/tables/t3_size.tex",
        row: "Exposure × large firm",
        column: "(3)",
        now: null,
      },
      {
        key: "00000000000000a3",
        status: "matches",
        value: "48,210",
        path: "paper/results.tex",
        line: 79,
        snippet: "in a sample of 48,210 firm-years",
        section: "s4",
        exhibit: "e4",
        table: "output/tables/t3_size.tex",
        row: "Observations",
        column: "(1)",
        now: null,
      },
    ],
    unusedOutputs: ["output/tables/t9_old.tex"],
    // The strategy section states the identifying assumption and what follows.
    statements: [
      {
        id: "st1",
        kind: "Assumption",
        number: "1",
        label: "ass:trends",
        title: "Parallel trends",
        path: "paper/strategy.tex",
        line: 24,
        to: 29,
        section: "s3",
        proof: null,
        uses: [],
      },
      {
        id: "st2",
        kind: "Lemma",
        number: "1",
        label: "lem:exposure",
        title: null,
        path: "paper/strategy.tex",
        line: 41,
        to: 44,
        section: "s3",
        proof: { path: "paper/appendix_a.tex", line: 60, to: 88 },
        uses: ["st1"],
      },
      {
        id: "st3",
        kind: "Proposition",
        number: "1",
        label: "prop:identification",
        title: "Identification",
        path: "paper/strategy.tex",
        line: 52,
        to: 57,
        section: "s3",
        proof: { path: "paper/appendix_a.tex", line: 92, to: 130 },
        uses: ["st1", "st2"],
      },
    ],
    decks: [
      {
        path: "slides/seminar.tex",
        files: [
          {
            path: "output/tables/t2_main.tex",
            exists: true,
            kind: "input",
            source: "slides/seminar.tex",
            line: 48,
          },
          {
            path: "output/figures/event_study.pdf",
            exists: true,
            kind: "graphics",
            source: "slides/seminar.tex",
            line: 61,
          },
          {
            path: "output/figures/leave_one_out_v2.pdf",
            exists: true,
            kind: "graphics",
            source: "slides/seminar.tex",
            line: 77,
          },
          {
            path: "figures/photo_branch.jpg",
            exists: false,
            kind: "graphics",
            source: "slides/seminar.tex",
            line: 12,
          },
        ],
      },
    ],
    roles: {
      slides: ["slides/seminar.tex"],
      code: [
        {
          path: "code",
          files: 7,
          bytes: 61_000,
          languages: { stata: 6, r: 1 },
        },
      ],
      outputs: [
        { path: "output/tables", files: 7, bytes: 40_000, languages: {} },
        { path: "output/figures", files: 5, bytes: 900_000, languages: {} },
      ],
      data: [
        { path: "data/raw", files: 4, bytes: 1_600_000_000, languages: {} },
        { path: "data/derived", files: 2, bytes: 420_000_000, languages: {} },
      ],
      mainScript: "code/00_master.do",
      bibliographies: ["paper/refs.bib"],
    },
    numbering: { source: "aux", path: "paper/main.aux" },
    coverage: {
      texFiles: 10,
      codeFiles: 7,
      complete: true,
      skipped: [],
      notes: [],
    },
    built: {
      pdf: "paper/main.pdf",
      pages: 41,
      builtMs: ago(2),
      behind: null,
      behindMs: null,
    },
    readAt: new Date().toISOString(),
  };
  const check = (
    group: MapCheck["group"],
    id: string,
    title: string,
    status: MapCheck["status"],
    detail: string,
    evidence: MapCheck["evidence"] = [],
  ): MapCheck => ({ id, group, title, status, detail, evidence, more: 0 });
  const behind = exhibits.filter((item) => item.state.because);
  const checks: ProjectChecks = {
    meaning:
      "Read from the files as they are now; nothing was run. A check that passes does not show that a result is right.",
    checkedAt: new Date().toISOString(),
    checks: [
      check(
        "manuscript",
        "references",
        "References point at labels",
        "attention",
        "1 reference points to a label that does not exist. LaTeX prints ?? for each.",
        [
          {
            path: "paper/appendix_b.tex",
            line: 22,
            text: "fig:placebo has no label. Closest: fig:placebo_test",
            exhibit: null,
          },
        ],
      ),
      check(
        "manuscript",
        "exhibit_files",
        "Table and figure files are in the folder",
        "pass",
        "Every file a table or figure shows exists.",
      ),
      check(
        "manuscript",
        "markers",
        "Notes left in the text",
        "info",
        "2 notes are left in the paper’s files.",
        [
          {
            path: "paper/robustness.tex",
            line: 12,
            text: "TODO cite the new survey",
            exhibit: null,
          },
          {
            path: "paper/robustness.tex",
            line: 40,
            text: "TODO tighten this paragraph",
            exhibit: null,
          },
        ],
      ),
      check(
        "results",
        "behind",
        "Tables and figures are as new as their code and data",
        "attention",
        "3 tables and figures are older than the code or data behind them. Times are compared, not contents.",
        behind.map((item) => ({
          path: item.state.because,
          line: null,
          text: `Figure ${item.number} was written before ${item.state.because} last changed`,
          exhibit: item.id,
        })),
      ),
      check(
        "results",
        "not_in_code",
        "Each table and figure is written by a script",
        "info",
        "2 files are named by no script. A file like this is made by hand, by a notebook, or under a path built at run time.",
        [
          {
            path: "figures/map.png",
            line: null,
            text: "Figure 1: no script names figures/map.png",
            exhibit: "e2",
          },
          {
            path: "output/tables/a1_defs.tex",
            line: null,
            text: "Table A1: no script names output/tables/a1_defs.tex",
            exhibit: "e9",
          },
        ],
      ),
      check(
        "results",
        "numbers",
        "Numbers in the text match their tables",
        "attention",
        "1 number in the text equalled a table cell that has since changed.",
        [
          {
            path: "paper/results.tex",
            line: 74,
            text: "The text says 0.143; Exposure × small firm, column (2), now reads 0.151",
            exhibit: "e4",
          },
        ],
      ),
      check(
        "replication",
        "replication_main_script",
        "One script runs everything",
        "pass",
        "code/00_master.do calls the other six programs in order.",
      ),
      check(
        "replication",
        "replication_absolute_paths",
        "Paths work on another computer",
        "attention",
        "1 program sets a path that exists only on one computer.",
        [
          {
            path: "code/00_master.do",
            line: 6,
            text: 'global root "C:/Users/jo/research/local-credit"',
            exhibit: null,
          },
        ],
      ),
      check(
        "replication",
        "replication_random_seeds",
        "Random numbers are seeded",
        "pass",
        "Every program that draws random numbers sets a seed first.",
      ),
      check(
        "replication",
        "replication_packages",
        "Packages are listed",
        "info",
        "estout and reghdfe are used; the README names estout only.",
      ),
    ],
  };
  return { map, checks };
}

/**
 * What Git says changed since the last visit in the sample project: a
 * coauthor's merged commits, the researcher's own edits and rerun tables, and
 * one commit still waiting on the remote branch.
 */
export function historyFixture(since: string): {
  since: HistorySince;
  page: HistoryPage;
} {
  const at = (hours: number) =>
    new Date(Date.now() - hours * 3_600_000).toISOString();
  const commit = (
    sha: string,
    author: string,
    hours: number,
    subject: string,
    files: [string, number | null, number | null][],
  ): HistoryCommit => ({
    sha: sha.padEnd(40, "0"),
    author,
    mine: author === "J. Okafor",
    date: at(hours),
    subject,
    files: files.map(([path, added, removed]) => ({ path, added, removed })),
  });
  const rivera = [
    commit("a3", "A. Rivera", 18, "Fix axis labels", [
      ["code/05_event_study.R", 6, 4],
    ]),
    commit("a2", "A. Rivera", 19, "Event study: add pre-period bins", [
      ["code/05_event_study.R", 32, 7],
    ]),
    commit("a1", "A. Rivera", 20, "Rewrite mechanisms section", [
      ["paper/mechanisms.tex", 34, 21],
      ["paper/refs.bib", 14, 0],
    ]),
  ];
  const mine = commit("b1", "J. Okafor", 3, "Update revision estimates", [
    ["paper/results.tex", 2, 3],
  ]);
  const older = [
    commit("c3", "J. Okafor", 70, "Draft the robustness section", [
      ["paper/robustness.tex", 120, 14],
    ]),
    commit("c2", "A. Rivera", 94, "Build the panel from call reports", [
      ["code/01_build_panel.do", 88, 12],
    ]),
    commit("c1", "J. Okafor", 400, "Start the paper", [
      ["paper/main.tex", 60, 0],
    ]),
  ];
  return {
    since: {
      repository: true,
      since,
      base: "c3".padEnd(40, "0"),
      you: "J. Okafor",
      commits: [mine, ...rivera],
      changes: [
        {
          path: "paper/intro.tex",
          added: 6,
          removed: 1,
          uncommitted: true,
          untracked: false,
          authors: [],
          hunks: [{ line: 12, added: 6, removed: 1 }],
        },
        {
          path: "paper/mechanisms.tex",
          added: 34,
          removed: 21,
          uncommitted: false,
          untracked: false,
          authors: ["A. Rivera"],
          hunks: [
            { line: 18, added: 22, removed: 15 },
            { line: 60, added: 12, removed: 6 },
          ],
        },
        {
          path: "paper/results.tex",
          added: 2,
          removed: 3,
          uncommitted: false,
          untracked: false,
          authors: ["J. Okafor"],
          hunks: [{ line: 74, added: 2, removed: 3 }],
        },
        {
          path: "code/05_event_study.R",
          added: 38,
          removed: 11,
          uncommitted: false,
          untracked: false,
          authors: ["A. Rivera"],
          hunks: [],
        },
        {
          path: "paper/refs.bib",
          added: 14,
          removed: 0,
          uncommitted: false,
          untracked: false,
          authors: ["A. Rivera"],
          hunks: [],
        },
        ...["output/tables/t2_main.tex", "output/tables/t3_size.tex"].map(
          (path) => ({
            path,
            added: 9,
            removed: 9,
            uncommitted: true,
            untracked: false,
            authors: [],
            hunks: [],
          }),
        ),
        {
          path: "paper/main.log",
          added: 40,
          removed: 38,
          uncommitted: true,
          untracked: false,
          authors: [],
          hunks: [],
        },
      ],
      upstream: "origin/revision/r1",
      incoming: [
        commit("d1", "A. Rivera", 2, "Trim the mechanisms discussion", [
          ["paper/mechanisms.tex", 3, 9],
        ]),
      ],
      incomingChanges: [
        {
          path: "paper/mechanisms.tex",
          added: 3,
          removed: 9,
          uncommitted: false,
          untracked: false,
          authors: ["A. Rivera"],
          hunks: [{ line: 44, added: 3, removed: 9 }],
        },
      ],
      truncated: false,
    },
    page: {
      repository: true,
      commits: [mine, ...rivera, ...older],
      more: false,
    },
  };
}
