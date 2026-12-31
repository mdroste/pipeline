// Response coverage: which referee comments have no reply, and where the
// change for each addressed one landed in the paper.

import type { Application, ProjectRecord } from "../projectTypes";
import type { ResponseRecord } from "../studioTypes";
import type { ProjectMap } from "./types";

export type CoverageState =
  "none" | "drafted" | "addressed" | "rejected" | "deferred";
export interface CoverageRow {
  id: string;
  number: string;
  text: string;
  state: CoverageState;
  /** Sections, or files when no section can be named, the change touched. */
  landed: string[];
}
export interface ResponseCoverage {
  rows: CoverageRow[];
  /** Comments still open with no reply drafted. */
  unanswered: number;
  /** Addressed comments with no recorded change to the paper. */
  unplaced: number;
}

const clip = (text: string, length = 140) => {
  const flat = text.replace(/\s+/g, " ").trim();
  return flat.length > length
    ? `${flat.slice(0, length - 1).trimEnd()}…`
    : flat;
};

/** Where a comment's reply stands, from its saved decision and its draft. */
const coverageState = (disposition: string, draft?: string): CoverageState =>
  disposition === "addressed" ||
  disposition === "rejected" ||
  disposition === "deferred"
    ? disposition
    : draft?.trim()
      ? "drafted"
      : "none";

/** The sections of the paper a changed file holds, or the file itself. */
function placesOf(map: ProjectMap | null, path: string): string[] {
  if (!map) return [path];
  const ids = [
    ...new Set(
      (map.extents ?? [])
        .filter((extent) => extent.path === path)
        .map((extent) => extent.section),
    ),
  ];
  if (!ids.length || ids.length > 3) return [path];
  return ids.map((id) => {
    const section = map.sections.find((item) => item.id === id);
    return section
      ? `${section.number ? `${section.number} ` : ""}${section.title}`
      : path;
  });
}

export function responseCoverage(
  records: ProjectRecord<ResponseRecord>[],
  applications: ProjectRecord<Application>[],
  map: ProjectMap | null,
): ResponseCoverage {
  const byId = new Map(applications.map((record) => [record.id, record.body]));
  const rows = records.map((record): CoverageRow => {
    // Records saved by earlier versions may lack a source or a draft.
    const { decision, source } = record.body;
    const state = coverageState(decision.disposition, decision.draft);
    const applied = decision.applicationId
      ? byId.get(decision.applicationId)
      : undefined;
    const landed = [
      ...new Set(
        (applied?.files ?? []).flatMap((file) => placesOf(map, file.path)),
      ),
    ];
    return {
      id: record.id,
      number: source?.comment?.number || decision.number,
      text: clip(
        source?.comment?.text ??
          source?.finding?.title ??
          decision.intendedResponse ??
          "",
      ),
      state,
      landed,
    };
  });
  return {
    rows,
    unanswered: rows.filter((row) => row.state === "none").length,
    unplaced: rows.filter(
      (row) => row.state === "addressed" && !row.landed.length,
    ).length,
  };
}

export const COVERAGE_LABEL: Record<CoverageState, string> = {
  none: "No reply yet",
  drafted: "Reply drafted",
  addressed: "Addressed",
  rejected: "Declined",
  deferred: "Deferred",
};

/** The statuses a researcher can give a response. */
export const RESPONSE_STATUSES = [
  "open",
  "investigating",
  "deferred",
  "rejected",
  "addressed",
];
/** A response's status in the words Overview uses for its coverage. */
export const responseStatusLabel = (disposition: string, draft?: string) =>
  disposition === "investigating"
    ? "In progress"
    : COVERAGE_LABEL[coverageState(disposition, draft)];
