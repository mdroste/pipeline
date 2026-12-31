// What the Sources page shows for a selection. A selection is one string, so
// the page's history and evidence links share it: a saved file's path, a page
// (navigation.ts), a list such as FIGURES, or one figure or table.
import type {
  ArtifactEntry,
  RunExhibit,
  RunManifest,
} from "../../lib/artifactTypes";
import {
  artifactStem,
  comparableProducer,
  groupAgentReports,
  stepOutputIdentity,
} from "./grouping";
import { pageNumber, pageSelection, selectedPage } from "./navigation";

export const PAPER = "__view__:paper";
export const FIGURES = "__view__:figures";
export const TABLES = "__view__:tables";
export const FILES = "__view__:files";
const EXHIBIT = "__exhibit__:";
const DOCUMENT_TEXTS = ["context/document.md", "context/extracted_text.md"];

export const exhibitSelection = (id: string) => `${EXHIBIT}${id}`;

/** Selections that name a view rather than a saved file or page. */
export const isView = (selection: string) =>
  selection.startsWith("__view__:") || selection.startsWith(EXHIBIT);

export interface Reviewer {
  key: string;
  label: string;
  /** Its final result, when it has one. */
  result: ArtifactEntry | null;
  /** Each saved response, including rejected attempts. */
  responses: ArtifactEntry[];
}

export function reviewersOf(manifest: RunManifest): Reviewer[] {
  const inGroup = (group: string) =>
    manifest.artifacts.filter((artifact) => artifact.group === group);
  // A step's data or code is a file; its document is the reviewer's work.
  const results = inGroup("step").filter(({ kind }) =>
    ["markdown", "json", "text"].includes(kind),
  );
  const responses = groupAgentReports(inGroup("agent_response"), results);
  const reviewers = results.map((result, index) => {
    const { key, label, order } = stepOutputIdentity(result, index + 1);
    return { key, label, order, result, responses: [] as ArtifactEntry[] };
  });
  const byKey = new Map(reviewers.map((reviewer) => [reviewer.key, reviewer]));
  const unmatched: Reviewer[] = [];
  for (const group of responses) {
    const own = byKey.get(group.key);
    if (own) own.responses = group.items;
    else
      unmatched.push({
        key: group.key,
        label: group.label,
        result: null,
        responses: group.items,
      });
  }
  return [...reviewers.sort((a, b) => a.order - b.order), ...unmatched];
}

const isRejected = (entry: ArtifactEntry) =>
  /-rejected\b/.test(artifactStem(entry));

/** The file a reviewer's row opens: its result, or its accepted response. */
export function reviewerFile(reviewer: Reviewer): string {
  const accepted = reviewer.responses.find((entry) => !isRejected(entry));
  return (reviewer.result ?? accepted ?? reviewer.responses[0]).rel_path;
}

/** "Group 5, attempt 1 (rejected)": a response named within its reviewer. */
function responseLabel(entry: ArtifactEntry, reviewer: Reviewer) {
  const [producer = ""] = entry.label.split(" · ", 1);
  const name = comparableProducer(producer);
  const part = name.startsWith(`${reviewer.key}-`)
    ? name.slice(reviewer.key.length + 1)
    : name === reviewer.key || name === comparableProducer(reviewer.label)
      ? ""
      : name;
  const attempt = Number(/attempt-(\d+)/i.exec(entry.rel_path)?.[1] ?? 1);
  const words = part.replace(/-/g, " ");
  const label = words
    ? `${words[0].toUpperCase()}${words.slice(1)}, attempt ${attempt}`
    : `Attempt ${attempt}`;
  return isRejected(entry) ? `${label} (rejected)` : label;
}

/** The versions of a reviewer's work worth choosing between. One accepted
 * response only repeats the result, so it is not offered. */
export function reviewerVersions(
  reviewer: Reviewer,
): { value: string; label: string }[] {
  const { result, responses } = reviewer;
  const versions = responses.map((entry) => ({
    value: entry.rel_path,
    label: responseLabel(entry, reviewer),
  }));
  if (!result) return versions;
  return responses.length > 1 || responses.some(isRejected)
    ? [{ value: result.rel_path, label: "Result" }, ...versions]
    : [{ value: result.rel_path, label: "Result" }];
}

/** How many findings or edits each step returned, by reviewer key. */
export function resultCounts(
  steps: readonly { step_id: string; raw_text: string }[],
): Map<string, number> {
  const counts = new Map<string, number>();
  for (const { step_id, raw_text } of steps) {
    try {
      const { findings, edits } = JSON.parse(raw_text) ?? {};
      const items = findings ?? edits;
      if (Array.isArray(items))
        counts.set(comparableProducer(step_id), items.length);
    } catch {
      // A step that wrote prose has no number to show.
    }
  }
  return counts;
}

/** The PDF the review read, or the one Pipeline made from its slides. */
export function paperPdf(manifest: RunManifest): ArtifactEntry | null {
  const pdfs = manifest.artifacts.filter(({ kind }) => kind === "pdf");
  const captured = pdfs.filter(
    ({ group, rel_path }) =>
      group === "source" && /^source-snapshot\/[^/]+$/.test(rel_path),
  );
  if (captured.length === 1) return captured[0];
  return pdfs.find(({ group }) => group === "document") ?? null;
}

export function paperText(manifest: RunManifest): string | null {
  return (
    DOCUMENT_TEXTS.find((path) =>
      manifest.artifacts.some(({ rel_path }) => rel_path === path),
    ) ?? null
  );
}

/** What opens the paper: its PDF, its first page, or its text. */
export function paperSelection(manifest: RunManifest): string | null {
  if (paperPdf(manifest)) return PAPER;
  return pagePreview(manifest, null) ?? paperText(manifest);
}

/** Opening the paper can start at its first saved page. A citation must
 *  match the requested page exactly, even in a sparse set of images. */
export function pagePreview(manifest: RunManifest, page: number | null) {
  if ((manifest.page_artifacts?.count ?? 0) >= (page ?? 1))
    return pageSelection(page ?? 1);
  const pages = manifest.artifacts
    .filter(({ group }) => group === "pages")
    .sort((a, b) => pageNumber(a) - pageNumber(b));
  const match = page
    ? pages.find((item) => pageNumber(item) === page)
    : pages[0];
  return match?.rel_path ?? null;
}

export type SourcesPlace =
  | { kind: "paper"; mode: "original"; page: number | null }
  | { kind: "paper"; mode: "text" }
  | { kind: "gallery"; exhibits: "figure" | "table" }
  | { kind: "exhibit"; exhibit: RunExhibit }
  | { kind: "reviewer"; reviewer: Reviewer }
  | { kind: "files" }
  | { kind: "file" };

/** The figure or table that shows a saved image, whole or in part. */
const exhibitOfFile = (exhibits: RunExhibit[], path: string) =>
  exhibits.find(
    ({ parts, panels }) =>
      parts.some((part) => part.rel_path === path) ||
      panels.some((panel) => panel.rel_paths.includes(path)),
  );

export function placeOf(
  selection: string,
  manifest: RunManifest,
  reviewers: Reviewer[],
  exhibits: RunExhibit[],
): SourcesPlace {
  if (selection === FIGURES) return { kind: "gallery", exhibits: "figure" };
  if (selection === TABLES) return { kind: "gallery", exhibits: "table" };
  if (selection === FILES) return { kind: "files" };
  if (selection === PAPER)
    return { kind: "paper", mode: "original", page: null };
  if (selection === paperText(manifest)) return { kind: "paper", mode: "text" };
  const exhibit = selection.startsWith(EXHIBIT)
    ? exhibits.find(({ id }) => exhibitSelection(id) === selection)
    : exhibitOfFile(exhibits, selection);
  if (exhibit) return { kind: "exhibit", exhibit };
  if (selection.startsWith(EXHIBIT)) return { kind: "files" };
  const page = selectedPage(selection);
  if (page !== null) return { kind: "paper", mode: "original", page };
  const entry = manifest.artifacts.find((a) => a.rel_path === selection);
  if (entry?.group === "pages")
    return { kind: "paper", mode: "original", page: pageNumber(entry) };
  if (selection === paperPdf(manifest)?.rel_path)
    return { kind: "paper", mode: "original", page: null };
  const reviewer = reviewers.find(
    ({ result, responses }) =>
      result?.rel_path === selection ||
      responses.some(({ rel_path }) => rel_path === selection),
  );
  return reviewer ? { kind: "reviewer", reviewer } : { kind: "file" };
}

/** "Figure 4. Title", or the title alone when it has no number. */
export const exhibitTitle = ({ label, title }: RunExhibit) =>
  [label, title].filter(Boolean).join(". ");

// ---- Files ----

/** Plain names for files whose saved label is a storage term. */
const FILE_NAMES: Record<string, string> = {
  "context/document.md": "Extracted text",
  "context/document_base.json": "Extracted document, before the overview",
  "context/document_bundle.json": "Extracted document",
  "context/blocks.jsonl": "Extracted passages",
  "context/paddle_structure.json": "Page layout",
  "context/run_overrides.json": "Agent and model choices",
  "context/source-snapshot.json": "Source checksum",
  "products/evidence_verification.json": "Quote checks",
};

/** What a saved file is called wherever it is listed or open. */
export const fileLabel = (entry: ArtifactEntry) =>
  FILE_NAMES[entry.rel_path] ?? entry.label;

const FILE_SECTIONS: { label: string; groups: string[] }[] = [
  { label: "Paper", groups: ["source", "document", "tables", "equations"] },
  { label: "Results", groups: ["report", "product"] },
  { label: "Reviewers", groups: ["step", "agent_response"] },
  { label: "Files from reviewers", groups: ["files"] },
  { label: "Setup and logs", groups: ["context", "checkpoint"] },
  { label: "Figures", groups: ["figures"] },
  { label: "Pages", groups: ["pages"] },
];

export interface FileSection {
  label: string;
  files: { path: string; name: string; bytes: number }[];
}

/** Every saved file, in sections. A group no section names goes last, so
 * none can disappear. */
export function fileSections(
  manifest: RunManifest,
  reviewers: Reviewer[],
): FileSection[] {
  const reviewerOf = new Map(
    reviewers.flatMap((reviewer) =>
      reviewer.responses.map((entry) => [entry.rel_path, reviewer] as const),
    ),
  );
  const name = (entry: ArtifactEntry) => {
    const reviewer = reviewerOf.get(entry.rel_path);
    if (reviewer)
      return `${reviewer.label}, ${responseLabel(entry, reviewer).replace(/^./, (c) => c.toLowerCase())}`;
    return fileLabel(entry);
  };
  const named = new Set(FILE_SECTIONS.flatMap(({ groups }) => groups));
  const section = (label: string, entries: ArtifactEntry[]) => ({
    label,
    files: entries.map((entry) => ({
      path: entry.rel_path,
      name: name(entry),
      bytes: entry.bytes,
    })),
  });
  return [
    ...FILE_SECTIONS.map(({ label, groups }) =>
      section(
        label,
        manifest.artifacts
          .filter(({ group }) => groups.includes(group))
          .sort((a, b) => groups.indexOf(a.group) - groups.indexOf(b.group)),
      ),
    ),
    section(
      "Other",
      manifest.artifacts.filter(({ group }) => !named.has(group)),
    ),
  ].filter(({ files }) => files.length > 0);
}
