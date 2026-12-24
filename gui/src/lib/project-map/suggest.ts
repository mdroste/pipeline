// Ask: questions drawn from where the project stands, places to jump to, and
// `@` mentions that carry what the map knows about a table, section or file.
// Every suggestion comes from a fixed template; nothing calls a model.

import type { OverviewAction } from "../project-overview/types";
import type { CatchUp } from "./catchup";
import {
  cellName,
  exhibitFile,
  exhibitName,
  fileName,
  isBehind,
  producerOf,
} from "./derive";
import type { StatementRow } from "./theory";
import { rereadPrompt } from "./theory";
import type { MapExhibit, ProjectMap } from "./types";

export interface Suggestion {
  id: string;
  title: string;
  prompt: string;
  /** Files to give the conversation as sources. */
  files: string[];
}

export type MentionKind = "section" | "exhibit" | "script" | "file" | "data";
export interface Mention {
  id: string;
  kind: MentionKind;
  /** What is typed after `@`, and shown. */
  label: string;
  hint: string;
  action: OverviewAction;
}

const MAX_SUGGESTIONS = 4;
const ANSWER =
  "Cite the files and lines you rely on, and say what you did not read.";

export function suggestions({
  map,
  catchUp,
  unanswered = 0,
  theory = [],
}: {
  map: ProjectMap | null;
  catchUp?: CatchUp | null;
  /** Referee comments with no reply drafted. */
  unanswered?: number;
  theory?: StatementRow[];
}): Suggestion[] {
  const found: Suggestion[] = [];
  const changed = map?.numbers.find((note) => note.status === "changed");
  if (map && changed) {
    const exhibit = map.exhibits.find((item) => item.id === changed.exhibit);
    const name = exhibit ? exhibitName(exhibit) : changed.table;
    found.push({
      id: `number-${changed.key}`,
      title: `Update the text for ${name}'s new estimate`,
      prompt: `${changed.path}, line ${changed.line}, says ${changed.value}, which was ${name}, ${cellName(changed)}. That cell is now ${changed.now ?? "different"}. Propose an edit to the sentence so it matches the table, and check whether nearby sentences quote the same estimate. ${ANSWER}`,
      files: [
        changed.path,
        ...(exhibit ? [exhibitFile(exhibit)?.path ?? ""] : []),
      ].filter(Boolean),
    });
  }
  const coauthor = catchUp?.groups.find(
    (group) => group.kind === "coauthor" && !group.waiting,
  );
  if (coauthor && catchUp) {
    const theirs = catchUp.items.filter((item) =>
      item.who.includes(coauthor.name),
    );
    const subject = theirs.find((item) => item.kind === "script") ?? theirs[0];
    if (subject)
      found.push({
        id: `coauthor-${coauthor.name}`,
        title: `Explain what ${coauthor.name} changed in ${fileName(subject.path)}`,
        prompt: `${coauthor.name} changed ${subject.path} (${coauthor.meta}). Read the Git diff of ${subject.path} and explain what changed and what it affects in the paper.${subject.detail ? ` ${subject.detail}` : ""} ${ANSWER}`,
        files: [subject.path],
      });
  }
  if (unanswered > 0)
    found.push({
      id: "responses",
      title: `Draft replies to the ${unanswered} referee ${unanswered === 1 ? "comment" : "comments"} that ${unanswered === 1 ? "has" : "have"} none`,
      prompt: `${unanswered} referee ${unanswered === 1 ? "comment has" : "comments have"} no reply drafted in Responses. Draft a reply to each, saying what was changed in the paper and where, or why nothing was changed. ${ANSWER}`,
      files: [],
    });
  const broken = map?.references[0];
  if (map && broken) {
    const section = map.sections.find(
      (item) => item.path === broken.path && item.line <= broken.line,
    );
    const where = section
      ? ` in ${section.number ? `${section.number} ` : ""}${section.title}`
      : "";
    const format = map.paper?.format || "tex";
    found.push(
      format === "word"
        ? {
            id: `reference-${broken.label}`,
            title: `Fix the broken cross-reference${where}`,
            prompt: `Paragraph ${broken.line} of ${broken.path} has a cross-reference whose target is gone: “${broken.snippet}”. Say which caption, heading or bookmark it should point at. Do not edit the document. ${ANSWER}`,
            files: [broken.path],
          }
        : {
            id: `reference-${broken.label}`,
            title: `Fix the undefined reference${where}`,
            prompt: `${broken.path}, line ${broken.line}, refers to the label “${broken.label}”, which no ${format === "tex" ? "\\label" : "label in the paper"} defines.${broken.closest ? ` The closest label is “${broken.closest}”${broken.closestPath ? ` (${broken.closestPath}:${broken.closestLine})` : ""}.` : ""} Propose the fix. ${ANSWER}`,
            files: [broken.path],
          },
    );
  }
  const reread = theory.find((row) => row.reread.length > 0);
  if (reread)
    found.push({
      id: `reread-${reread.statement.id}`,
      title: `Reread the proof of ${reread.name}`,
      prompt: rereadPrompt(reread),
      files: [reread.statement.proof?.path ?? reread.statement.path],
    });
  const behind = map?.exhibits.filter(isBehind) ?? [];
  if (map && behind.length) {
    const first = behind[0];
    const producer = producerOf(first);
    found.push({
      id: `behind-${first.id}`,
      title: `Explain what changed behind ${exhibitName(first)}`,
      prompt: `${exhibitName(first)} is older than ${first.state.because ?? "the code or data behind it"}.${producer ? ` It is written by ${producer.script}, line ${producer.line}.` : ""} Read what changed and say whether the table or figure would change if the script ran again. Do not run anything. ${ANSWER}`,
      files: producer ? [producer.script] : [],
    });
  }
  return found.slice(0, MAX_SUGGESTIONS);
}

const openFile = (path: string, line?: number): OverviewAction => ({
  kind: "file",
  label: "Open",
  location: line ? { path, line } : { path },
});

/** Sections, tables and figures, scripts and the paper's files, by name. */
export function mentions(map: ProjectMap | null): Mention[] {
  if (!map) return [];
  const found: Mention[] = [];
  for (const section of map.sections.filter((item) => item.level === 1))
    found.push({
      id: `section:${section.id}`,
      kind: "section",
      label: `${section.number ? `${section.number} ` : ""}${section.title}`,
      hint: `${section.path}:${section.line}`,
      action: openFile(section.path, section.line),
    });
  for (const exhibit of map.exhibits)
    found.push({
      id: `exhibit:${exhibit.id}`,
      kind: "exhibit",
      label: exhibitName(exhibit),
      hint: exhibit.caption ?? exhibitFile(exhibit)?.path ?? exhibit.path,
      action: {
        kind: "tab",
        label: "Show",
        tab: "exhibits",
        targetId: exhibit.id,
      },
    });
  for (const script of map.scripts)
    found.push({
      id: `script:${script.path}`,
      kind: "script",
      label: fileName(script.path),
      hint: script.path,
      action: openFile(script.path),
    });
  for (const path of map.paper?.files ?? [])
    found.push({
      id: `file:${path}`,
      kind: "file",
      label: fileName(path),
      hint: path,
      action: openFile(path),
    });
  for (const path of dataFiles(map))
    found.push({
      id: `data:${path}`,
      kind: "data",
      label: fileName(path),
      hint: path,
      action: openFile(path),
    });
  return found;
}

/** Stata and Parquet files: attaching one gives its dictionary, not its rows. */
const DICTIONARY_FILE = /\.(dta|parquet)$/i;
/** The data files the scripts read or write, as the map's data lane shows. */
function dataFiles(map: ProjectMap): string[] {
  const paths = map.scripts.flatMap((script) =>
    [...script.reads, ...script.writes].map((link) => link.path),
  );
  return [...new Set(paths.filter((path) => DICTIONARY_FILE.test(path)))];
}

/** Mentions whose label starts with or contains every typed word. */
export function matchMentions(all: Mention[], query: string): Mention[] {
  const words = query.toLowerCase().split(/\s+/).filter(Boolean);
  if (!words.length) return all;
  const scored = all
    .map((item) => {
      const label = item.label.toLowerCase();
      const text = `${label} ${item.hint.toLowerCase()}`;
      if (!words.every((word) => text.includes(word))) return null;
      return { item, score: label.startsWith(words[0]) ? 0 : 1 };
    })
    .filter((entry): entry is { item: Mention; score: number } =>
      Boolean(entry),
    );
  return scored.sort((a, b) => a.score - b.score).map((entry) => entry.item);
}

/** What the map knows about a mention: lines for the prompt, and files. */
export function resolveMention(
  map: ProjectMap,
  mention: Mention,
): { text: string; files: string[] } {
  const [kind, ...rest] = mention.id.split(":");
  const id = rest.join(":");
  if (kind === "exhibit") {
    const exhibit = map.exhibits.find((item) => item.id === id);
    if (exhibit) return exhibitContext(map, exhibit);
  }
  if (kind === "section") {
    const section = map.sections.find((item) => item.id === id);
    const extents = (map.extents ?? []).filter((item) => item.section === id);
    if (section)
      return {
        text: `${mention.label}: ${extents.length ? extents.map((item) => `${item.path}, lines ${item.from}–${item.to}`).join("; ") : `starts at ${section.path}:${section.line}`}.`,
        files: [
          ...new Set([section.path, ...extents.map((item) => item.path)]),
        ],
      };
  }
  if (kind === "script") {
    const script = map.scripts.find((item) => item.path === id);
    if (script) {
      const writes = map.exhibits.filter((exhibit) =>
        exhibit.files.some((file) =>
          file.producers.some((producer) => producer.script === script.path),
        ),
      );
      return {
        text: `${script.path}: reads ${
          script.reads
            .map((link) => `${link.path} (line ${link.line})`)
            .slice(0, 6)
            .join(", ") || "no file the map found"
        }; writes ${
          script.writes
            .map((link) => `${link.path} (line ${link.line})`)
            .slice(0, 6)
            .join(", ") || "no file the map found"
        }${writes.length ? `, shown as ${writes.map(exhibitName).join(", ")}` : ""}.`,
        files: [script.path],
      };
    }
  }
  if (kind === "data") {
    const readers = map.scripts.filter((script) =>
      script.reads.some((link) => link.path === id),
    );
    const writers = map.scripts.filter((script) =>
      script.writes.some((link) => link.path === id),
    );
    const names = (scripts: typeof readers) =>
      scripts
        .slice(0, 6)
        .map((script) => script.path)
        .join(", ");
    return {
      text: `${id}: a data file${readers.length ? `, read by ${names(readers)}` : ""}${writers.length ? `, written by ${names(writers)}` : ""}. Pipeline attaches its dictionary when it can read the file: variables, labels, types and the row count, without rows.`,
      files: [id],
    };
  }
  return { text: `${mention.hint}.`, files: [id] };
}

function exhibitContext(
  map: ProjectMap,
  exhibit: MapExhibit,
): { text: string; files: string[] } {
  const file = exhibitFile(exhibit);
  const producer = producerOf(exhibit);
  const quoted = map.numbers
    .filter((note) => note.exhibit === exhibit.id)
    .slice(0, 6);
  const parts = [
    `${exhibitName(exhibit)}${exhibit.label ? ` (label ${exhibit.label})` : ""}: the float is at ${exhibit.path}:${exhibit.line}`,
    file ? `it shows ${file.path}` : null,
    producer
      ? `written by ${producer.script}, line ${producer.line} (${producer.statement})`
      : "no script in the folder writes it",
    quoted.length
      ? `the text quotes it at ${quoted.map((note) => `${note.path}:${note.line} (“${note.value}”${note.status === "changed" ? `, now ${note.now ?? "different"}` : ""})`).join(", ")}`
      : null,
  ].filter(Boolean);
  const textFile =
    file && /\.(tex|txt|csv|md)$/i.test(file.path) ? file.path : null;
  return {
    text: `${parts.join("; ")}.`,
    files: [
      ...new Set(
        [exhibit.path, textFile, producer?.script].filter(
          (path): path is string => Boolean(path),
        ),
      ),
    ],
  };
}

/** The question with what each mention refers to written under it. */
export function mentionPrompt(
  map: ProjectMap,
  question: string,
  chosen: Mention[],
): { prompt: string; files: string[] } {
  if (!chosen.length)
    return { prompt: `${question.trim()}\n\n${ANSWER}`, files: [] };
  const resolved = chosen.map((item) => resolveMention(map, item));
  return {
    prompt: `${question.trim()}\n\nWhat the mentions refer to:\n${resolved.map((item) => `- ${item.text}`).join("\n")}\n\n${ANSWER}`,
    files: [...new Set(resolved.flatMap((item) => item.files))],
  };
}
