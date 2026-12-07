import type {
  MapExhibit,
  MapMarker,
  MapSection,
  ProjectMap,
} from "../src/lib/project-map/types";

/**
 * The sample map as a paper laid out for submission: every table and figure
 * sits in an unnumbered section at the end, and the text discusses them in
 * the sections before it. `?overview&endfloats` shows it.
 */
export function endFloatsFixture(sample: ProjectMap): ProjectMap {
  const titles: [string, string, boolean][] = [
    ["1", "Introduction", false],
    ["2", "A model of wage setting", false],
    ["3", "Measuring pass-through in posted wages", false],
    ["4", "Aggregate implications", false],
    ["5", "Conclusion", false],
    ["", "Figures and Tables", false],
    ["A", "Data appendix", true],
    ["B", "Theory appendix", true],
    ["C", "Model appendix", true],
  ];
  const sections: MapSection[] = titles.map(([number, title, appendix], i) => ({
    ...sample.sections[0],
    id: `s${i + 1}`,
    number,
    title,
    appendix,
    path: "paper/main.tex",
    line: 40 + i * 120,
  }));
  const table = sample.exhibits.find((item) => item.kind === "table")!;
  const figure = sample.exhibits.find(
    (item) => item.kind === "figure" && item.state.state === "current",
  )!;
  const behind = sample.exhibits.find(
    (item) => item.state.state === "behind_script",
  )!;
  const exhibits: MapExhibit[] = [];
  const add = (
    kind: "table" | "figure",
    numbers: string[],
    sits: string,
    discussedIn: (number: string) => string | null,
    isBehind: (number: string) => boolean = () => false,
  ) => {
    for (const number of numbers) {
      const from =
        kind === "table" ? table : isBehind(number) ? behind : figure;
      exhibits.push({
        ...from,
        id: `e${exhibits.length + 1}`,
        kind,
        number,
        label: `${kind === "table" ? "tab" : "fig"}:${number}`,
        caption: CAPTIONS[kind][exhibits.length % CAPTIONS[kind].length],
        path: "paper/main.tex",
        line: 700 + exhibits.length * 9,
        section: sits,
        discussedIn: discussedIn(number),
      });
    }
  };
  const count = (from: number, to: number) =>
    Array.from({ length: to - from + 1 }, (_, i) => String(from + i));
  add("table", count(1, 11), "s6", (n) => (Number(n) <= 8 ? "s3" : "s4"));
  add(
    "figure",
    count(1, 14),
    "s6",
    (n) =>
      n === "1" ? "s2" : n === "14" ? null : Number(n) <= 9 ? "s3" : "s4",
    (n) => Number(n) >= 6 && Number(n) <= 11,
  );
  add("table", ["A1"], "s7", () => "s7");
  add("figure", ["A1", "A2"], "s7", () => "s7");
  add("table", ["C1", "C2"], "s9", () => "s9");
  add("figure", ["C1", "C2", "C3"], "s9", () => "s9");
  const marker = (section: string, line: number): MapMarker => ({
    kind: "TODO",
    text: "tighten this paragraph",
    path: "paper/main.tex",
    line,
    section,
  });
  return {
    ...sample,
    sections,
    extents: sections.map((section, i) => ({
      path: section.path,
      from: section.line,
      to: sections[i + 1]?.line ?? 2000,
      section: section.id,
    })),
    exhibits,
    markers: [
      marker("s3", 310),
      marker("s6", 660),
      marker("s6", 690),
      marker("s8", 900),
      marker("s8", 940),
    ],
    references: [],
    numbers: [],
    statements: [],
  };
}

const CAPTIONS = {
  table: [
    "Summary statistics",
    "Pass-through of local wage changes",
    "Heterogeneity by establishment size",
    "Robustness to the choice of market",
    "Alternative exposure measures",
  ],
  figure: [
    "Posted wages across local labor markets",
    "Event study around competitor wage changes",
    "Dose response",
    "Leave-one-out estimates",
    "Impulse responses to a monetary shock",
  ],
};
