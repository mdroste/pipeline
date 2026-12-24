import type {
  ExhibitState,
  MapCheck,
  MapExhibit,
  MapNumber,
  MapProducer,
  MapSection,
  MatchLevel,
  ProjectMap,
} from "./types";

export type MapTone = "ok" | "attention" | "idle" | "error";

/** `Table 3`, or `Figure` alone before the paper or order gave it a number. */
export const exhibitName = (exhibit: MapExhibit) =>
  `${exhibit.kind === "figure" ? "Figure" : "Table"}${exhibit.number ? ` ${exhibit.number}` : ""}`;
/**
 * The section an exhibit belongs to: the one whose text discusses it, else the
 * one it sits in. A paper that keeps its tables and figures at the end
 * discusses them elsewhere.
 */
export const exhibitSection = (exhibit: MapExhibit) =>
  exhibit.discussedIn ?? exhibit.section;

/** `A12` as its letters and its count, so `A2` sorts before `A10`. */
const numberParts = (number: string): [string, number] => {
  const found = /^(.*?)(\d+)$/.exec(number);
  return found ? [found[1], Number(found[2])] : [number, Number.NaN];
};
/**
 * `Tables 1–3 · Figures 2, 4`: several exhibits named in as few words as they
 * take. Three or more numbers in a row become a range.
 */
export function exhibitRuns(exhibits: MapExhibit[], joiner = " · "): string {
  return (["table", "figure"] as const)
    .map((kind) => {
      const ofKind = exhibits.filter((exhibit) => exhibit.kind === kind);
      if (!ofKind.length) return "";
      // Without a number for each there is only a count to give.
      if (ofKind.some((exhibit) => !exhibit.number))
        return plural(ofKind.length, kind);
      const numbers = ofKind
        .map((exhibit) => exhibit.number!)
        .sort((a, b) => {
          const [prefixA, countA] = numberParts(a);
          const [prefixB, countB] = numberParts(b);
          return prefixA.localeCompare(prefixB) || countA - countB;
        });
      const runs: string[][] = [];
      for (const number of numbers) {
        const run = runs.at(-1);
        const [prefix, count] = numberParts(number);
        const [lastPrefix, lastCount] = run
          ? numberParts(run.at(-1)!)
          : ["", Number.NaN];
        if (run && prefix === lastPrefix && count === lastCount + 1)
          run.push(number);
        else runs.push([number]);
      }
      const noun = kind === "table" ? "Table" : "Figure";
      return `${noun}${numbers.length > 1 ? "s" : ""} ${runs
        .flatMap((run) => (run.length > 2 ? [`${run[0]}–${run.at(-1)}`] : run))
        .join(", ")}`;
    })
    .filter(Boolean)
    .join(joiner);
}

export const STATE_LABEL: Record<ExhibitState, string> = {
  current: "Current",
  behind_script: "Behind its script",
  behind_data: "Behind its data",
  not_in_code: "Not in code",
  missing: "File missing",
  unknown: "Not compared",
  in_paper: "Typed in the paper",
  older_copy: "Older than its file",
};
export const stateTone = (state: ExhibitState): MapTone =>
  state === "current"
    ? "ok"
    : state === "behind_script" ||
        state === "behind_data" ||
        state === "older_copy"
      ? "attention"
      : state === "missing"
        ? "error"
        : "idle";
export const isBehind = (exhibit: MapExhibit) =>
  exhibit.state.state === "behind_script" ||
  exhibit.state.state === "behind_data";
/** A Word paper holds an earlier copy of the picture's file. */
export const isOlderCopy = (exhibit: MapExhibit) =>
  exhibit.state.state === "older_copy";

const MATCH_LABEL: Record<MatchLevel, string> = {
  path: "Path matches",
  file_name: "Matched by file name",
  pattern: "Matched by a pattern in a loop",
  chunk: "Made by a code chunk of the paper",
};
export const matchLabel = (match: MatchLevel) => MATCH_LABEL[match];

/** The script statement that writes the exhibit, when one was found. */
export function producerOf(exhibit: MapExhibit): MapProducer | null {
  for (const file of exhibit.files)
    if (file.producers.length) return file.producers[0];
  return null;
}
/** The file the exhibit shows: the generated table, or the graphic. */
export const exhibitFile = (exhibit: MapExhibit) =>
  exhibit.files.find((file) => file.producers.length) ?? exhibit.files[0];

export const fileName = (path: string) => path.split("/").at(-1) ?? path;

/** What the paper is written in; a reading kept from before was TeX. */
export const paperFormat = (map: ProjectMap) => map.paper?.format || "tex";
/** What a reference that names nothing is called in this paper's format. */
const brokenNoun = (map: ProjectMap) =>
  paperFormat(map) === "word"
    ? "broken cross-reference"
    : "undefined reference";

export interface MapCounts {
  exhibits: number;
  behind: number;
  /** Pictures a Word paper holds an earlier copy of. */
  older: number;
  notInCode: number;
  missing: number;
  references: number;
  numbersChanged: number;
  markers: number;
}
export function mapCounts(map: ProjectMap): MapCounts {
  const states = map.exhibits.map((exhibit) => exhibit.state.state);
  const paperFiles = new Set(map.paper?.files ?? []);
  return {
    exhibits: map.exhibits.length,
    behind: map.exhibits.filter(isBehind).length,
    older: map.exhibits.filter(isOlderCopy).length,
    notInCode: states.filter((state) => state === "not_in_code").length,
    missing: states.filter((state) => state === "missing").length,
    references: map.references.length,
    numbersChanged: map.numbers.filter((note) => note.status === "changed")
      .length,
    markers: map.markers.filter((marker) => paperFiles.has(marker.path)).length,
  };
}

const plural = (count: number, one: string, many = `${one}s`) =>
  `${count.toLocaleString()} ${count === 1 ? one : many}`;

/** `2 hours ago`, `yesterday`, then a date. */
export function ago(ms: number, now: number): string {
  const minutes = Math.round((now - ms) / 60_000);
  if (minutes < 1) return "just now";
  if (minutes < 60) return `${minutes} min ago`;
  const hours = Math.round(minutes / 60);
  if (hours < 24) return plural(hours, "hour") + " ago";
  const days = Math.round(hours / 24);
  if (days === 1) return "yesterday";
  if (days < 14) return `${days} days ago`;
  return new Date(ms).toLocaleDateString(undefined, {
    month: "short",
    day: "numeric",
    year:
      new Date(ms).getFullYear() === new Date(now).getFullYear()
        ? undefined
        : "numeric",
  });
}

/**
 * The plain facts under the project's name: when the paper was last built,
 * rendered or saved, its pages and its words.
 */
export function statusFacts(map: ProjectMap, now: number): string[] {
  if (!map.paper) return [];
  const facts: string[] = [];
  const format = paperFormat(map);
  const [built, never] =
    format === "word"
      ? ["last saved", ""]
      : format === "quarto" || format === "rmarkdown"
        ? ["rendered", "not rendered yet"]
        : ["built", "not built yet"];
  if (map.built?.builtMs)
    facts.push(
      `${built} ${ago(map.built.builtMs, now)}${map.built.by ? ` by ${map.built.by}` : ""}${map.built.behind ? ", before the last change" : ""}`,
    );
  else if (never) facts.push(never);
  if (map.built?.pages) facts.push(plural(map.built.pages, "page"));
  facts.push(plural(map.paper.words, "word"));
  return facts;
}

export interface StatusPill {
  id: "behind" | "older" | "missing" | "references" | "numbers";
  tone: MapTone;
  label: string;
  /** Where a click leads. */
  tab: "exhibits" | "checks";
}
/** What needs a look, as short counts. Empty when nothing does. */
export function statusPills(map: ProjectMap): StatusPill[] {
  const counts = mapCounts(map);
  const pills: StatusPill[] = [];
  if (counts.missing)
    pills.push({
      id: "missing",
      tone: "error",
      label: `${plural(counts.missing, "file")} not found`,
      tab: "exhibits",
    });
  if (counts.behind) {
    const kinds = new Set(
      map.exhibits.filter(isBehind).map((exhibit) => exhibit.kind),
    );
    const noun =
      kinds.size > 1 ? "exhibit" : kinds.has("figure") ? "figure" : "table";
    pills.push({
      id: "behind",
      tone: "attention",
      label: `${plural(counts.behind, noun)} behind ${counts.behind === 1 ? "its" : "their"} code`,
      tab: "exhibits",
    });
  }
  if (counts.older)
    pills.push({
      id: "older",
      tone: "attention",
      label: `${plural(counts.older, "picture")} older than ${counts.older === 1 ? "its file" : "their files"}`,
      tab: "exhibits",
    });
  if (counts.references)
    pills.push({
      id: "references",
      tone: "attention",
      label: `${plural(counts.references, brokenNoun(map))}`,
      tab: "checks",
    });
  if (counts.numbersChanged)
    pills.push({
      id: "numbers",
      tone: "attention",
      label: `${plural(counts.numbersChanged, "number")} to check`,
      tab: "checks",
    });
  return pills;
}

export interface SectionItem {
  tone: MapTone;
  text: string;
  /** Who changed the section since the last visit, rather than a problem. */
  change?: boolean;
}
export interface SectionRow {
  section: MapSection;
  exhibits: MapExhibit[];
  items: SectionItem[];
}
/**
 * The paper's top-level sections, each with the exhibits its text discusses
 * and its open items, and who changed it since the last visit when `changes`
 * says.
 */
export function sectionRows(
  map: ProjectMap,
  changes: Record<string, { who: string; when: string }> = {},
): SectionRow[] {
  const top = map.sections.filter((section) => section.level === 1);
  // A reference is located by file and line. The file may be one the section
  // includes, which only the extents say; an older reading has none.
  const owner = (path: string, line: number): string | undefined =>
    map.extents
      ? map.extents.find(
          (extent) =>
            extent.path === path && extent.from <= line && line <= extent.to,
        )?.section
      : top
          .filter((section) => section.path === path && section.line <= line)
          .at(-1)?.id;
  return top.map((section) => {
    const items: SectionItem[] = [];
    const exhibits = map.exhibits.filter(
      (exhibit) => exhibitSection(exhibit) === section.id,
    );
    const missing = exhibits.filter(
      (exhibit) => exhibit.state.state === "missing",
    );
    if (missing.length)
      items.push({
        tone: "error",
        text: `No file for ${exhibitRuns(missing, " and ")}`,
      });
    const behind = exhibits.filter(isBehind);
    if (behind.length)
      items.push({
        tone: "attention",
        text: `${exhibitRuns(behind, " and ")} behind ${behind.length === 1 ? "its" : "their"} code`,
      });
    const older = exhibits.filter(isOlderCopy);
    if (older.length)
      items.push({
        tone: "attention",
        text: `${exhibitRuns(older, " and ")} older than ${older.length === 1 ? "its file" : "their files"}`,
      });
    const changed = map.numbers.filter(
      (note) => note.status === "changed" && note.section === section.id,
    );
    if (changed.length === 1)
      items.push({
        tone: "attention",
        text: `${changed[0].value} no longer matches ${exhibitName(map.exhibits.find((exhibit) => exhibit.id === changed[0].exhibit) ?? ({ kind: "table", number: null } as MapExhibit))}`,
      });
    else if (changed.length)
      items.push({
        tone: "attention",
        text: `${changed.length} numbers no longer match their tables`,
      });
    const references = map.references.filter(
      (reference) => owner(reference.path, reference.line) === section.id,
    ).length;
    if (references)
      items.push({
        tone: "attention",
        text: plural(references, brokenNoun(map)),
      });
    const markers = map.markers.filter(
      (marker) => marker.section === section.id,
    );
    // A Word paper's comments and tracked changes are open items of their own.
    const comments = markers.filter((m) => m.kind === "COMMENT").length;
    const tracked = markers.filter(
      (m) => m.kind === "INSERTION" || m.kind === "DELETION",
    ).length;
    const notes = markers.length - comments - tracked;
    if (comments)
      items.push({ tone: "idle", text: plural(comments, "open comment") });
    if (tracked)
      items.push({ tone: "idle", text: plural(tracked, "tracked change") });
    if (notes)
      items.push({
        tone: "idle",
        text: `${notes} ${notes === 1 ? "note" : "notes"} left in the text`,
      });
    const change = changes[section.id];
    if (change)
      items.push({
        tone: "idle",
        text: `${change.who} changed it${change.when ? ` ${change.when}` : ""}`,
        change: true,
      });
    return { section, exhibits, items };
  });
}

/** `4 Main results · page 21`, as far as it is known. */
export function exhibitPlace(exhibit: MapExhibit, map: ProjectMap): string {
  const section = map.sections.find(
    (item) => item.id === exhibitSection(exhibit),
  );
  return [
    section && `${section.number} ${section.title}`.trim(),
    exhibit.page && `page ${exhibit.page}`,
  ]
    .filter(Boolean)
    .join(" · ");
}

const clock = (ms: number, now: number) => {
  const date = new Date(ms);
  const sameDay = new Date(now).toDateString() === date.toDateString();
  const time = date.toLocaleTimeString(undefined, {
    hour: "numeric",
    minute: "2-digit",
  });
  return sameDay
    ? `today at ${time}`
    : `${date.toLocaleDateString(undefined, { month: "short", day: "numeric" })} at ${time}`;
};

/** One sentence on why the exhibit has the state it has. */
export function stateSentence(exhibit: MapExhibit, now: number): string {
  const { state, because, becauseMs, writtenMs } = exhibit.state;
  const chunk = producerOf(exhibit)?.match === "chunk";
  const written = writtenMs
    ? `${chunk ? "rendered" : "written"} ${clock(writtenMs, now)}`
    : "";
  const copy = exhibit.files.find((file) => file.copy)?.copy;
  if (state === "behind_script" || state === "behind_data")
    return [
      written,
      because && becauseMs
        ? `${fileName(because)} changed ${clock(becauseMs, now)}`
        : because && `${fileName(because)} changed later`,
    ]
      .filter(Boolean)
      .join(" · ");
  if (state === "older_copy")
    return `The picture in the paper is an earlier copy of ${because ? fileName(because) : "its file"}; insert the file again to update it`;
  if (state === "current")
    return written && chunk
      ? `${written}, after the paper’s code and its inputs`
      : written && `${written}, after its script and that script’s inputs`;
  if (state === "not_in_code") return "No script in the folder names this file";
  if (state === "missing") return "The paper shows a file that is not there";
  if (state === "in_paper")
    return exhibit.kind === "table"
      ? "The table is typed into the paper itself"
      : "The figure is in the paper, with no file in the folder behind it";
  if (copy === "named")
    return "The picture is named for its file, but stored at another size or in another format, so the two cannot be compared";
  if (because && becauseMs)
    return `${fileName(because)} was committed ${clock(becauseMs, now)}, after this file; commit dates can’t show whether it was run again`;
  if (chunk)
    return "The paper has not been rendered, or its output was not found";
  if (!exhibit.files.length)
    return "Pipeline couldn’t tell which file the paper shows here";
  if (!producerOf(exhibit))
    return "Not all of the folder’s code was read, and no script that was read names this file";
  return "Its file and its script could not be compared";
}

export interface LineageStep {
  kind: "data" | "code" | "output" | "paper";
  path: string;
  line?: number;
  detail: string;
}
/** Data, script, file, paper: the chain behind one exhibit, as far as found. */
export function lineage(
  exhibit: MapExhibit,
  map: ProjectMap,
  now: number,
): LineageStep[] {
  const steps: LineageStep[] = [];
  const file = exhibitFile(exhibit);
  const producer = producerOf(exhibit);
  const script = producer
    ? map.scripts.find((item) => item.path === producer.script)
    : undefined;
  for (const input of (script?.reads ?? []).slice(0, 3)) {
    const writer = map.scripts.find(
      (item) =>
        item.path !== script?.path &&
        item.writes.some((link) => link.path === input.path),
    );
    steps.push({
      kind: "data",
      path: input.path,
      detail: writer
        ? `Read by the script. Written by ${fileName(writer.path)}.`
        : "Read by the script.",
    });
  }
  if (producer)
    steps.push({
      kind: "code",
      path: producer.script,
      line: producer.line,
      detail: `${producer.statement}${script?.changedMs ? ` · changed ${ago(script.changedMs, now)}` : ""}`,
    });
  // A chunk's table or figure is made in the paper itself.
  const inPaper =
    producer?.match === "chunk" && map.paper?.files.includes(file?.path ?? "");
  const copy =
    file?.copy === "same"
      ? " The picture in the paper has its bytes."
      : file?.copy === "older"
        ? " The paper holds an earlier copy."
        : file?.copy === "named"
          ? " The paper holds a copy in another form."
          : "";
  if (file && !inPaper)
    steps.push({
      kind: "output",
      path: file.path,
      detail: !file.exists
        ? "Not in the folder."
        : (file.changedMs
            ? `Written ${clock(file.changedMs, now)}.`
            : producer
              ? matchLabel(producer.match)
              : "Not written by any script.") + copy,
    });
  steps.push({
    kind: "paper",
    path: exhibit.path,
    line: exhibit.line,
    detail: exhibitPlace(exhibit, map) || "In the paper",
  });
  return steps;
}

/** `Exposure × small firm, column (2)` */
export const cellName = (note: Pick<MapNumber, "row" | "column">) =>
  `${note.row}, ${note.column.startsWith("column") ? note.column : `column ${note.column}`}`;

export const numbersFor = (map: ProjectMap, exhibitId: string): MapNumber[] =>
  map.numbers.filter((note) => note.exhibit === exhibitId);

/** One row of the list of tables and programs, each part "" when unknown. */
export interface ReadmeRow {
  id: string;
  name: string;
  program: string;
  line: string;
  file: string;
  note: string;
}

/**
 * The list of tables and programs a replication README carries. Every row
 * comes from the map; a blank program means none was found.
 */
export const readmeRows = (map: ProjectMap): ReadmeRow[] =>
  map.exhibits.map((exhibit) => {
    const producer = producerOf(exhibit);
    return {
      id: exhibit.id,
      name: exhibitName(exhibit),
      program: producer ? producer.script : "",
      line: producer ? String(producer.line) : "",
      file: exhibitFile(exhibit)?.path ?? "",
      note: exhibit.caption ?? "",
    };
  });

/** That list as Markdown. */
export function readmeTable(map: ProjectMap): string {
  const cell = (text: string) => text.replaceAll("|", "\\|");
  const rows = readmeRows(map).map(
    ({ name, program, line, file, note }) =>
      `| ${[name, program, line, file, note].map(cell).join(" | ")} |`,
  );
  return [
    "| Table or figure | Program | Line | Output file | Note |",
    "| --- | --- | --- | --- | --- |",
    ...rows,
  ].join("\n");
}

/** A draft question about the exhibits that are behind. Never sent unasked. */
export function behindPrompt(map: ProjectMap): string {
  const lines = map.exhibits.filter(isBehind).map((exhibit) => {
    const producer = producerOf(exhibit);
    return `- ${exhibitName(exhibit)} (${exhibitFile(exhibit)?.path ?? exhibit.path})${producer ? `, written by ${producer.script}:${producer.line}` : ""}${exhibit.state.because ? `; ${exhibit.state.because} changed after it was written` : ""}`;
  });
  return `These tables and figures are older than the code or data behind them:\n${lines.join("\n")}\n\nWork out which scripts need to run again and in what order, and tell me before running anything.`;
}

export function formatBytes(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  const units = ["KB", "MB", "GB", "TB"];
  let value = bytes / 1024;
  let unit = 0;
  while (value >= 1024 && unit < units.length - 1) {
    value /= 1024;
    unit += 1;
  }
  return `${value >= 10 ? Math.round(value) : value.toFixed(1)} ${units[unit]}`;
}

const LANGUAGE: Record<string, [string, string]> = {
  stata: ["Stata do-file", "Stata do-files"],
  r: ["R script", "R scripts"],
  python: ["Python script", "Python scripts"],
  julia: ["Julia script", "Julia scripts"],
  matlab: ["MATLAB script", "MATLAB scripts"],
};

export interface FolderRow {
  id: "paper" | "slides" | "code" | "outputs" | "data";
  label: string;
  /** Paths, shown in the code face. */
  where: string;
  detail: string;
  /** A file to open for this row, when one stands for it. */
  open?: string;
}
/** How the folder's layout was read, one row per role that was found. */
export function folderRows(map: ProjectMap): FolderRow[] {
  const rows: FolderRow[] = [];
  const folders = (roles: { path: string }[]) =>
    roles
      .slice(0, 3)
      .map((role) => (role.path === "." ? "top folder" : `${role.path}/`))
      .join(" · ");
  if (map.paper)
    rows.push({
      id: "paper",
      label: "Paper",
      where: map.paper.root,
      detail: [
        map.paper.files.length > 1
          ? `Includes ${plural(map.paper.files.length - 1, "other file")}`
          : "One file",
        ...map.roles.bibliographies.slice(0, 1).map(fileName),
        map.paper.others.length
          ? `${plural(map.paper.others.length, "other document")} in the folder`
          : "",
      ]
        .filter(Boolean)
        .join(" · "),
      open: map.paper.root,
    });
  if (map.roles.slides.length)
    rows.push({
      id: "slides",
      label: "Slides",
      where: map.roles.slides.slice(0, 2).join(" · "),
      detail:
        map.roles.slides.length > 2
          ? `and ${map.roles.slides.length - 2} more`
          : "A beamer document",
      open: map.roles.slides[0],
    });
  if (map.roles.code.length) {
    const languages: Record<string, number> = {};
    for (const role of map.roles.code)
      for (const [language, count] of Object.entries(role.languages))
        languages[language] = (languages[language] ?? 0) + count;
    rows.push({
      id: "code",
      label: "Code",
      where: `${folders(map.roles.code)}${map.roles.mainScript ? ` · starts at ${fileName(map.roles.mainScript)}` : ""}`,
      detail: Object.entries(languages)
        .sort((a, b) => b[1] - a[1])
        .map(([language, count]) =>
          plural(
            count,
            LANGUAGE[language]?.[0] ?? `${language} file`,
            LANGUAGE[language]?.[1] ?? `${language} files`,
          ),
        )
        .join(" and "),
      open: map.roles.mainScript ?? undefined,
    });
  }
  if (map.roles.outputs.length)
    rows.push({
      id: "outputs",
      label: "Outputs",
      where: folders(map.roles.outputs),
      detail: "Where the paper’s inputs and the code’s exports meet",
    });
  if (map.roles.data.length)
    rows.push({
      id: "data",
      label: "Data",
      where: folders(map.roles.data),
      detail: `${formatBytes(map.roles.data.reduce((sum, role) => sum + role.bytes, 0))} in ${plural(
        map.roles.data.reduce((sum, role) => sum + role.files, 0),
        "file",
      )}`,
    });
  return rows;
}

export const CHECK_GROUPS: { id: MapCheck["group"]; label: string }[] = [
  { id: "manuscript", label: "Manuscript" },
  { id: "results", label: "Results" },
  { id: "replication", label: "Replication package" },
];
export const checkTone = (status: MapCheck["status"]): MapTone =>
  status === "pass" ? "ok" : status === "attention" ? "attention" : "idle";
/** Checks that need a look first, then the rest in their own order. */
export const attentionFirst = (checks: MapCheck[]) => [
  ...checks.filter((check) => check.status === "attention"),
  ...checks.filter((check) => check.status !== "attention"),
];

/**
 * The exhibits a contact sheet of `size` shows: paper order, but an exhibit
 * that needs a look is never the one left out.
 */
export function contactSheet(map: ProjectMap, size: number): MapExhibit[] {
  if (map.exhibits.length <= size) return map.exhibits;
  const urgent = (exhibit: MapExhibit) =>
    isBehind(exhibit) ||
    isOlderCopy(exhibit) ||
    exhibit.state.state === "missing";
  const chosen = new Set(
    [
      ...map.exhibits.filter(urgent),
      ...map.exhibits.filter((exhibit) => !urgent(exhibit)),
    ]
      .slice(0, size)
      .map((exhibit) => exhibit.id),
  );
  return map.exhibits.filter((exhibit) => chosen.has(exhibit.id));
}

/** `8 in the paper · 3 behind · 1 not found in code` */
export function exhibitSummary(map: ProjectMap): string {
  const counts = mapCounts(map);
  return [
    `${counts.exhibits} in the paper`,
    counts.missing && `${counts.missing} missing`,
    counts.behind && `${counts.behind} behind`,
    counts.older &&
      `${counts.older} older than ${counts.older === 1 ? "its file" : "their files"}`,
    counts.notInCode && `${counts.notInCode} not found in code`,
  ]
    .filter(Boolean)
    .join(" · ");
}

/** What was read and what was not, in one or two sentences. */
export function coverageSentence(map: ProjectMap): string {
  const format = paperFormat(map);
  const files =
    format === "word"
      ? "the Word document"
      : plural(
          map.coverage.texFiles,
          format === "quarto"
            ? "Quarto file"
            : format === "rmarkdown"
              ? "R Markdown file"
              : "TeX file",
        );
  const read = `Pipeline read ${files} and ${plural(map.coverage.codeFiles, "script")}${map.coverage.complete ? "" : ", and stopped at a limit"}.`;
  const numbering =
    map.numbering.source === "aux"
      ? `Numbers come from the last LaTeX run${map.numbering.path ? ` (${fileName(map.numbering.path)})` : ""}.`
      : map.numbering.source === "captions"
        ? "Numbers come from the captions as Word last saved them."
        : format === "tex"
          ? "No LaTeX run was found, so numbers follow the order of appearance."
          : "Numbers follow the order of appearance.";
  return `${numbering} ${read} Notebooks and paths built at run time are not followed.`;
}

/** `7 sections, 2 appendices` */
export function outlineSummary(map: ProjectMap): string {
  const top = map.sections.filter((section) => section.level === 1);
  const appendices = top.filter((section) => section.appendix).length;
  return [
    plural(top.length - appendices, "section"),
    appendices && plural(appendices, "appendix", "appendices"),
  ]
    .filter(Boolean)
    .join(", ");
}
