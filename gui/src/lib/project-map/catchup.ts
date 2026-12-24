// What happened while the researcher was away, said in the paper's terms:
// sections, tables and figures, and the scripts behind them, grouped by who
// did it. Everything here is read from Git, the folder and Pipeline's own
// records by fixed rules; nothing calls a model.

import type { OverviewAction } from "../project-overview/types";
import type { ResearchExecution } from "../workbench/executionTypes";
import type { ResearchNote } from "../workbench/researchTypes";
import { exhibitName, fileName } from "./derive";
import type {
  HistoryChange,
  HistorySince,
  MapExhibit,
  MapMarker,
  MapSection,
  ProjectMap,
} from "./types";

export interface CatchUpInput {
  since: string;
  now: number;
  map: ProjectMap | null;
  history: HistorySince | null;
  /** Changes from the file list, used when Git has nothing to say. */
  folder?: { changed: string[]; added: string[]; removed: string[] } | null;
  executions?: ResearchExecution[];
  sessions?: { id: string; title: string; updatedAt: string }[];
  notes?: ResearchNote[];
  /** Edits the assistant proposed, as checkpoints. */
  edits?: { capturedAt: string; state: string }[];
  versions?: { title: string; capturedAt: string; revisionId: string }[];
  reviews?: {
    id: string;
    title: string;
    finishedAt: number;
    status: string;
    attention: boolean;
  }[];
}

export type CatchUpKind = "section" | "exhibit" | "script" | "data" | "file";
export interface CatchUpItem {
  id: string;
  kind: CatchUpKind;
  title: string;
  /** The title is a path. */
  mono: boolean;
  path: string;
  line?: number;
  /** The section, for a change to the paper's text. */
  section?: string;
  /** The tables and figures, for a rewritten output file. */
  exhibits?: MapExhibit[];
  /** "You", or the names of the people who committed it. */
  who: string[];
  /** `+12 −4 lines`, when Git counted them. */
  lines: string | null;
  /** What the change means for the paper, when anything follows from it. */
  detail: string;
  attention: boolean;
  action: OverviewAction;
}
export interface CatchUpGroup {
  id: string;
  kind: "coauthor" | "you" | "assistant" | "review" | "folder";
  name: string;
  initials?: string;
  meta: string;
  text: string;
  /** Commits on the remote branch that are not merged here. */
  waiting?: boolean;
  action?: OverviewAction;
}
export interface SectionChange {
  who: string;
  /** `yesterday`, or empty when only an uncommitted edit changed it. */
  when: string;
}
export interface CatchUp {
  title: string;
  groups: CatchUpGroup[];
  items: CatchUpItem[];
  /** Changes beyond those in `items`. */
  more: number;
  incoming: {
    upstream: string;
    authors: string[];
    commits: number;
    items: CatchUpItem[];
    more: number;
  } | null;
  /** Who changed each section, by section id. */
  sections: Record<string, SectionChange>;
  source: "git" | "folder";
  truncated: boolean;
}

const YOU = "You";
/** The most changes listed one by one; the rest are counted. */
const MAX_ITEMS = 30;
/** Files that change on every build or run and say nothing on their own. */
const ROUTINE =
  /(^|\/)(\.git|node_modules|__pycache__|\.pipeline[^/]*|_freeze|\.Rproj\.user|\.ipynb_checkpoints)(\/|$)|\.(aux|log|toc|out|fls|fdb_latexmk|synctex\.gz|bbl|blg|nav|snm|bcf|run\.xml)$/i;

const plural = (count: number, one: string, many = `${one}s`) =>
  `${count.toLocaleString()} ${count === 1 ? one : many}`;
const times = (count: number) =>
  count === 1 ? "" : count === 2 ? " twice" : ` ${count} times`;

/** `A and B`, `A, B and C`. */
export function listed(names: string[]): string {
  if (names.length <= 1) return names[0] ?? "";
  return `${names.slice(0, -1).join(", ")} and ${names.at(-1)}`;
}

/** `Figures 2 and 3`, `Table 2 and Figure 4`. */
export function exhibitList(exhibits: MapExhibit[]): string {
  const groups: { kind: string; names: string[] }[] = [];
  for (const exhibit of exhibits) {
    const kind = exhibit.kind === "figure" ? "Figure" : "Table";
    const last = groups.at(-1);
    if (exhibit.number && last?.kind === kind) last.names.push(exhibit.number);
    else if (exhibit.number) groups.push({ kind, names: [exhibit.number] });
    else groups.push({ kind: "", names: [exhibitName(exhibit)] });
  }
  return listed(
    groups.map(({ kind, names }) =>
      kind
        ? `${names.length > 1 ? `${kind}s` : kind} ${listed(names)}`
        : names[0],
    ),
  );
}

const dayMs = 86_400_000;
const WEEKDAYS = [
  "Sunday",
  "Monday",
  "Tuesday",
  "Wednesday",
  "Thursday",
  "Friday",
  "Saturday",
];
function midnight(ms: number) {
  const day = new Date(ms);
  day.setHours(0, 0, 0, 0);
  return day.getTime();
}
/** `today`, `yesterday`, `Thursday` within a week, else `Nov 21`. */
export function dayName(ms: number, now: number): string {
  const days = Math.round((midnight(now) - midnight(ms)) / dayMs);
  if (days <= 0) return "today";
  if (days === 1) return "yesterday";
  if (days < 7) return WEEKDAYS[new Date(ms).getDay()];
  return new Date(ms).toLocaleDateString(undefined, {
    month: "short",
    day: "numeric",
  });
}
export function sinceTitle(since: string, now: number): string {
  const day = dayName(Date.parse(since), now);
  return day === "today" ? "Since earlier today" : `Since ${day}`;
}
const initials = (name: string) =>
  name
    .split(/[\s.]+/)
    .filter(Boolean)
    .map((part) => part[0]?.toUpperCase())
    .slice(0, 2)
    .join("");

const sectionName = (section: MapSection) =>
  section.number ? `${section.number} ${section.title}` : section.title;

const lineCount = (change: { added: number | null; removed: number | null }) =>
  change.added === null || change.removed === null
    ? null
    : `+${change.added} −${change.removed} ${change.added + change.removed === 1 ? "line" : "lines"}`;

interface Reading {
  map: ProjectMap | null;
  sections: Map<string, MapSection>;
  exhibitsByFile: Map<string, MapExhibit[]>;
  writtenBy: Map<string, MapExhibit[]>;
  readBy: Map<string, string[]>;
  paperFiles: Set<string>;
}
function reading(map: ProjectMap | null): Reading {
  const sections = new Map(
    (map?.sections ?? []).map((section) => [section.id, section]),
  );
  const exhibitsByFile = new Map<string, MapExhibit[]>();
  const writtenBy = new Map<string, MapExhibit[]>();
  for (const exhibit of map?.exhibits ?? [])
    for (const file of exhibit.files) {
      exhibitsByFile.set(file.path, [
        ...(exhibitsByFile.get(file.path) ?? []),
        exhibit,
      ]);
      for (const producer of file.producers) {
        const written = writtenBy.get(producer.script) ?? [];
        if (!written.includes(exhibit))
          writtenBy.set(producer.script, [...written, exhibit]);
      }
    }
  const readBy = new Map<string, string[]>();
  for (const script of map?.scripts ?? [])
    for (const link of script.reads)
      readBy.set(link.path, [...(readBy.get(link.path) ?? []), script.path]);
  return {
    map,
    sections,
    exhibitsByFile,
    writtenBy,
    readBy,
    paperFiles: new Set(map?.paper?.files ?? []),
  };
}

const openFile = (path: string, line?: number): OverviewAction => ({
  kind: "file",
  label: "Open",
  location: line ? { path, line } : { path },
});

/** What follows from a script's change. */
function scriptDetail(path: string, read: Reading): string {
  const written = read.writtenBy.get(path) ?? [];
  if (!written.length) return "";
  const behind = written.filter(
    (exhibit) => exhibit.state.state === "behind_script",
  );
  const names = exhibitList(written);
  if (behind.length === written.length)
    return `It writes ${names}, so ${written.length === 1 ? "it is" : written.length === 2 ? "both are" : "all are"} now behind ${written.length === 1 ? "its" : "their"} script.`;
  if (behind.length)
    return `It writes ${names}; ${exhibitList(behind)} ${behind.length === 1 ? "is" : "are"} now behind.`;
  return `It writes ${names}.`;
}

function dataDetail(path: string, read: Reading): string {
  const scripts = read.readBy.get(path) ?? [];
  if (!scripts.length) return "";
  const written = scripts.flatMap((script) => read.writtenBy.get(script) ?? []);
  const behind = written.filter(
    (exhibit) => exhibit.state.state === "behind_data",
  );
  const names = listed(scripts.map(fileName));
  if (behind.length)
    return `Read by ${names}. ${exhibitList(behind)} ${behind.length === 1 ? "has" : "have"} not been remade since.`;
  return written.length
    ? `Read by ${names}, which ${scripts.length === 1 ? "writes" : "write"} ${exhibitList(written)}.`
    : `Read by ${names}.`;
}

function exhibitDetail(exhibits: MapExhibit[], read: Reading): string {
  const moved = (read.map?.numbers ?? []).filter(
    (note) =>
      note.status === "changed" &&
      exhibits.some((exhibit) => exhibit.id === note.exhibit),
  );
  if (!moved.length) return "";
  const where = moved[0].section ? read.sections.get(moved[0].section) : null;
  return moved.length === 1
    ? `${moved[0].value}${where ? ` in ${sectionName(where)}` : " in the text"} no longer matches it.`
    : `${plural(moved.length, "number")} in the text no longer match it.`;
}

/** The section each changed line of the paper's file belongs to. */
function sectionsOf(change: HistoryChange, read: Reading) {
  const extents = (read.map?.extents ?? []).filter(
    (extent) => extent.path === change.path,
  );
  const found = new Map<string, { added: number; removed: number }>();
  for (const hunk of change.hunks) {
    const extent = extents.find(
      (item) => item.from <= hunk.line && hunk.line <= item.to,
    );
    const id = extent?.section ?? "front";
    const counted = found.get(id) ?? { added: 0, removed: 0 };
    counted.added += hunk.added;
    counted.removed += hunk.removed;
    found.set(id, counted);
  }
  return found;
}

function whoOf(change: HistoryChange): string[] {
  const who = [...change.authors];
  if (change.uncommitted && !who.includes(YOU)) who.push(YOU);
  return who;
}

/** The changes to list, in the paper's terms, sections first. */
function items(
  changes: HistoryChange[],
  read: Reading,
  you: string | null,
): CatchUpItem[] {
  const named = (who: string[]) =>
    who
      .map((name) => (name === you ? YOU : name))
      .filter((name, index, all) => all.indexOf(name) === index);
  const found: CatchUpItem[] = [];
  for (const change of changes) {
    if (ROUTINE.test(change.path)) continue;
    const who = named(whoOf(change));
    const base = {
      path: change.path,
      who,
      lines: lineCount(change),
      attention: false,
    };
    if (read.paperFiles.has(change.path) && change.hunks.length) {
      for (const [id, counted] of sectionsOf(change, read)) {
        const section = read.sections.get(id);
        found.push({
          ...base,
          id: `section-${id}-${change.path}`,
          kind: "section",
          section: id,
          title: section
            ? sectionName(section)
            : change.path === read.map?.paper?.root
              ? "Title and abstract"
              : fileName(change.path),
          mono: !section && change.path !== read.map?.paper?.root,
          line: section?.path === change.path ? section.line : undefined,
          lines: lineCount(counted),
          detail: "",
          action: openFile(section?.path ?? change.path, section?.line),
        });
      }
      continue;
    }
    const exhibits = read.exhibitsByFile.get(change.path);
    if (exhibits?.length) {
      const detail = exhibitDetail(exhibits, read);
      found.push({
        ...base,
        id: `exhibit-${change.path}`,
        kind: "exhibit",
        exhibits,
        title: `${exhibitList(exhibits)} ${change.untracked ? "was written" : "was rewritten"}`,
        mono: false,
        lines: null,
        detail: detail || change.path,
        attention: Boolean(detail),
        action: {
          kind: "tab",
          label: "Show",
          tab: "exhibits",
          targetId: exhibits[0].id,
        },
      });
      continue;
    }
    const script = read.map?.scripts.some((item) => item.path === change.path);
    const data = read.readBy.has(change.path);
    const detail = script
      ? scriptDetail(change.path, read)
      : data
        ? dataDetail(change.path, read)
        : change.untracked
          ? "New, and not yet in Git."
          : "";
    found.push({
      ...base,
      id: `file-${change.path}`,
      kind: script ? "script" : data ? "data" : "file",
      title: change.path,
      mono: true,
      lines: data ? null : base.lines,
      detail,
      attention: /behind|not been remade/.test(detail),
      action: openFile(change.path),
    });
  }
  const order: Record<CatchUpKind, number> = {
    section: 0,
    script: 1,
    data: 2,
    exhibit: 3,
    file: 4,
  };
  const sectionOrder = new Map(
    (read.map?.sections ?? []).map((section, index) => [section.id, index]),
  );
  const rank = (item: CatchUpItem) =>
    item.section ? (sectionOrder.get(item.section) ?? -1) : 0;
  return found.sort(
    (a, b) =>
      order[a.kind] - order[b.kind] ||
      rank(a) - rank(b) ||
      a.path.localeCompare(b.path),
  );
}

/** The changes shown one by one, and how many are left. */
const firstItems = (list: CatchUpItem[]) => ({
  items: list.slice(0, MAX_ITEMS),
  more: Math.max(0, list.length - MAX_ITEMS),
});

/** `5 Mechanisms and 05_event_study.R, which writes Figures 2 and 3`. */
function touched(list: CatchUpItem[], read: Reading): string {
  const parts = list
    .filter((item) => item.kind === "section")
    .map((item) => item.title)
    .filter((title, index, all) => all.indexOf(title) === index);
  const others = list.filter(
    (item) => item.kind === "file" || item.kind === "data",
  ).length;
  if (others) parts.push(plural(others, "other file"));
  // A script goes last, so the clause about what it writes ends the list.
  for (const script of list
    .filter((item) => item.kind === "script")
    .slice(0, 2)) {
    const written = read.writtenBy.get(script.path) ?? [];
    parts.push(
      written.length
        ? `${fileName(script.path)}, which writes ${exhibitList(written)}`
        : fileName(script.path),
    );
  }
  return listed(parts.slice(-4));
}

/** The script a run started, by the last argument that names a code file. */
function scriptOf(run: ResearchExecution): string | null {
  const named = [...run.command]
    .reverse()
    .find((arg) => /\.(do|ado|r|py|jl|m|sas|sh|qmd|rmd|ipynb)$/i.test(arg));
  return named ? fileName(named) : null;
}

function runsSentence(runs: ResearchExecution[]): string | null {
  if (!runs.length) return null;
  const counts = new Map<string, number>();
  for (const run of runs) {
    const name = scriptOf(run) ?? run.command[0] ?? "a command";
    counts.set(name, (counts.get(name) ?? 0) + 1);
  }
  const named = [...counts].map(([name, count]) => `${name}${times(count)}`);
  const failed = runs.filter((run) =>
    ["failed", "timed_out", "interrupted"].includes(run.outcome),
  ).length;
  return `Ran ${listed(named.slice(0, 3))}${named.length > 3 ? ` and ${plural(named.length - 3, "other")}` : ""}${failed ? ` (${failed} did not finish)` : ""}.`;
}

/**
 * A Word paper's tracked changes and comments made since `sinceMs`, by who
 * made them: Word records each one's author and time, so a coauthor who
 * edits the document without Git is seen too.
 */
function wordChanges(
  read: Reading,
  sinceMs: number,
  now: number,
  you: string | null,
): { groups: CatchUpGroup[]; sections: Record<string, SectionChange> } {
  const map = read.map;
  const groups: CatchUpGroup[] = [];
  const sections: Record<string, SectionChange> = {};
  if (map?.paper?.format !== "word") return { groups, sections };
  const root = map.paper.root;
  const byAuthor = new Map<string, { ms: number; marker: MapMarker }[]>();
  for (const marker of map.markers) {
    const ms = marker.date ? Date.parse(marker.date) : Number.NaN;
    if (!marker.author || !(ms > sinceMs) || marker.path !== root) continue;
    if (!["INSERTION", "DELETION", "COMMENT"].includes(marker.kind)) continue;
    const name = marker.author === you ? YOU : marker.author;
    byAuthor.set(name, [...(byAuthor.get(name) ?? []), { ms, marker }]);
  }
  for (const [name, marks] of byAuthor) {
    const edits = marks.filter(({ marker }) => marker.kind !== "COMMENT");
    const comments = marks.length - edits.length;
    const touched = [
      ...new Set(edits.map(({ marker }) => marker.section ?? "")),
    ].filter((id) => read.sections.has(id));
    for (const id of touched) {
      const latest = Math.max(
        ...edits
          .filter(({ marker }) => marker.section === id)
          .map(({ ms }) => ms),
      );
      sections[id] ??= { who: name, when: dayName(latest, now) };
    }
    const names = touched
      .slice(0, 3)
      .map((id) => sectionName(read.sections.get(id)!));
    const said = [
      edits.length
        ? `made ${plural(edits.length, "tracked change")}${names.length ? ` in ${listed(names)}${touched.length > 3 ? ` and ${plural(touched.length - 3, "other section")}` : ""}` : ""}`
        : null,
      comments ? `left ${plural(comments, "comment")}` : null,
    ].filter((part): part is string => Boolean(part));
    if (name === YOU || !said.length) continue;
    const text = listed(said);
    groups.push({
      id: `word-${name}`,
      kind: "coauthor",
      name,
      initials: initials(name),
      meta: `${dayName(Math.max(...marks.map(({ ms }) => ms)), now)} · ${fileName(root)}`,
      text: `${text[0].toUpperCase()}${text.slice(1)}.`,
      action: openFile(root),
    });
  }
  return { groups, sections };
}

export function catchUp(input: CatchUpInput): CatchUp {
  const { since, now, map, history } = input;
  const sinceMs = Date.parse(since);
  const after = (at: string | null | undefined) =>
    Boolean(at) && Date.parse(at!) > sinceMs;
  const read = reading(map);
  const git = Boolean(history?.repository);
  const you = history?.you ?? null;

  const changes: HistoryChange[] = git
    ? history!.changes
    : [
        ...(input.folder?.changed ?? []),
        ...(input.folder?.added ?? []),
        ...(input.folder?.removed ?? []),
      ].map((path) => ({
        path,
        added: null,
        removed: null,
        uncommitted: false,
        untracked: input.folder?.added.includes(path) ?? false,
        authors: [],
        hunks: [],
      }));
  const list = items(changes, read, you);
  const groups: CatchUpGroup[] = [];

  // Coauthors: each person's commits here, then those not merged yet.
  const commits = history?.commits ?? [];
  const others = [
    ...new Set(
      commits.filter((commit) => !commit.mine).map((commit) => commit.author),
    ),
  ];
  for (const name of others) {
    const theirs = commits.filter(
      (commit) => commit.author === name && !commit.mine,
    );
    const mine = list.filter((item) => item.who.includes(name));
    const what = touched(mine, read);
    groups.push({
      id: `coauthor-${name}`,
      kind: "coauthor",
      name,
      initials: initials(name),
      meta: `${dayName(Date.parse(theirs[0].date), now)} · ${plural(theirs.length, "commit")}`,
      text: what
        ? `Changed ${what}.`
        : `${listed(theirs.slice(0, 2).map((commit) => `“${commit.subject}”`))}.`,
    });
  }

  // The researcher: their commits, uncommitted edits, runs and versions.
  const yours = list.filter((item) => item.who.includes(YOU));
  const runs = (input.executions ?? []).filter(
    (run) => !run.sessionId && after(run.startedAt ?? run.createdAt),
  );
  const versions = (input.versions ?? []).filter((version) =>
    after(version.capturedAt),
  );
  // Outputs no one else committed were remade here.
  const rewritten = list
    .filter(
      (item) =>
        item.kind === "exhibit" && !item.who.some((name) => name !== YOU),
    )
    .flatMap((item) => item.exhibits ?? []);
  const moved = (map?.numbers ?? []).filter(
    (note) => note.status === "changed",
  ).length;
  const edited = touched(
    yours.filter((item) => item.kind !== "exhibit"),
    read,
  );
  const yourSentences = [
    runsSentence(runs),
    rewritten.length
      ? `${exhibitList(rewritten)} ${rewritten.length === 1 ? "was" : "were"} rewritten${moved ? `; ${plural(moved, "number")} in the text no longer ${moved === 1 ? "matches" : "match"}` : ""}.`
      : null,
    edited ? `Changed ${edited}.` : null,
    versions.length
      ? `Captured a new version of ${listed(versions.map((version) => version.title).slice(0, 2))}.`
      : null,
  ].filter(Boolean);
  const yourCommits = commits.filter((commit) => commit.mine).length;
  if (yourSentences.length)
    groups.push({
      id: "you",
      kind: "you",
      name: YOU,
      meta: [
        runs.length ? plural(runs.length, "run") : null,
        yourCommits ? plural(yourCommits, "commit") : null,
        yours.some((item) => item.kind === "section")
          ? plural(
              yours.filter((item) => item.kind === "section").length,
              "section",
            ) + " edited"
          : null,
      ]
        .filter(Boolean)
        .join(" · "),
      text: yourSentences.join(" "),
    });

  // The assistant: conversations, proposed edits and notes, kept decisions.
  const conversations = (input.sessions ?? []).filter((session) =>
    after(session.updatedAt),
  );
  const proposed = (input.edits ?? []).filter((edit) =>
    after(edit.capturedAt),
  ).length;
  const notes = input.notes ?? [];
  const suggested = notes.filter(
    (note) => note.state === "proposed" && after(note.createdAt),
  ).length;
  const kept = notes.filter(
    (note) =>
      note.kind === "decision" &&
      note.state === "accepted" &&
      after(note.updatedAt),
  );
  const did: string[] = [];
  if (proposed) did.push(`proposed ${plural(proposed, "edit")}`);
  if (suggested) did.push(`suggested ${plural(suggested, "note")}`);
  if (conversations.length || did.length || kept.length) {
    let text = did.length
      ? `${listed(did)[0].toUpperCase()}${listed(did).slice(1)}`
      : "";
    if (kept.length) {
      const body = kept[0].body.replace(/\.$/, "");
      text += `${text ? ", and you" : "You"} kept ${plural(kept.length, "decision")}: ${body.length > 90 ? `${body.slice(0, 89).trimEnd()}…` : body}`;
    }
    groups.push({
      id: "assistant",
      kind: "assistant",
      name: "Assistant",
      meta: plural(conversations.length, "conversation"),
      text: text
        ? `${text}.`
        : `Worked in ${listed(conversations.slice(0, 2).map((session) => `“${session.title}”`))}.`,
    });
  }

  for (const review of (input.reviews ?? [])
    .filter((item) => item.finishedAt > sinceMs)
    .slice(0, 2))
    groups.push({
      id: `review-${review.id}`,
      kind: "review",
      name: review.title,
      meta: dayName(review.finishedAt, now),
      text: review.attention
        ? `The review stopped: ${review.status}.`
        : "The review finished; its report is ready.",
      action: { kind: "run", label: "Open report", runId: review.id },
    });

  // Without Git, the folder's own changes stand in for everyone's.
  if (!git && list.length)
    groups.unshift({
      id: "folder",
      kind: "folder",
      name: "In the folder",
      meta: plural(list.length, "change"),
      text: `Changed ${touched(list, read) || plural(list.length, "file")}.`,
    });

  // Commits waiting on the remote branch.
  let incoming: CatchUp["incoming"] = null;
  if (history?.upstream && history.incoming.length) {
    // Commits pushed from your other computer are yours, named last.
    const authors = [
      ...new Set([
        ...history.incoming
          .filter((commit) => !commit.mine)
          .map((commit) => commit.author),
        ...history.incoming.filter((commit) => commit.mine).map(() => YOU),
      ]),
    ];
    const waiting = items(history.incomingChanges, read, you);
    incoming = {
      upstream: history.upstream,
      authors,
      commits: history.incoming.length,
      ...firstItems(waiting),
    };
    const what = touched(waiting, read);
    groups.unshift({
      id: "incoming",
      kind: "coauthor",
      name: listed(authors),
      initials: initials(authors[0]),
      meta: `${dayName(Date.parse(history.incoming[0].date), now)} · ${plural(history.incoming.length, "commit")}`,
      text: `${plural(history.incoming.length, "commit")} on ${history.upstream} not merged here${what ? `. They change ${what}` : ""}.`,
      waiting: true,
      action: { kind: "tab", label: "Compare", tab: "version-control" },
    });
  }

  // Who changed each section, for the paper's outline.
  const sections: Record<string, SectionChange> = {};
  const word = wordChanges(read, sinceMs, now, you);
  // Word's coauthors go with the others, before you and the assistant.
  let at = groups.reduce(
    (last, known, index) =>
      known.kind === "coauthor" || known.kind === "folder" ? index + 1 : last,
    0,
  );
  for (const group of word.groups) {
    const same = groups.find(
      (known) =>
        known.kind === "coauthor" &&
        !known.waiting &&
        known.name === group.name,
    );
    if (same) same.text = `${same.text} ${group.text}`;
    else groups.splice(at++, 0, group);
  }
  Object.assign(sections, word.sections);
  for (const item of list) {
    const id = item.section;
    if (!id || !read.sections.has(id) || sections[id]) continue;
    const dates = commits
      .filter((commit) => commit.files.some((file) => file.path === item.path))
      .map((commit) => Date.parse(commit.date));
    // An edit not yet committed has no date of its own; say none.
    sections[id] = {
      who: listed(item.who.length ? item.who : [YOU]),
      when: dates.length ? dayName(Math.max(...dates), now) : "",
    };
  }

  return {
    title: sinceTitle(since, now),
    groups,
    ...firstItems(list),
    incoming,
    sections,
    source: git ? "git" : "folder",
    truncated: Boolean(history?.truncated),
  };
}

/** A question for the assistant, drafted from the changes; never sent unasked. */
export function catchUpPrompt(catchUp: CatchUp): string {
  const shown = catchUp.items.slice(0, 15);
  const more = catchUp.items.length + catchUp.more - shown.length;
  const lines = [
    ...catchUp.groups.map((group) => `- ${group.name}: ${group.text}`),
    ...shown.map(
      (item) =>
        `- ${item.title}${item.lines ? ` (${item.lines})` : ""}${item.detail ? `: ${item.detail}` : ""}`,
    ),
    ...(more ? [`- ${plural(more, "more change")}, not listed here`] : []),
  ];
  return `${catchUp.title}, this changed in the project:\n${lines.join("\n")}\n\nSummarize what happened in one paragraph for the paper, citing each file or commit you rely on. Read the diffs before you describe a change, and say what you did not read.`;
}
