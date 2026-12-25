// How an evidence citation is named and whether it opens anything. Kept free
// of rendering imports so eager report code can use it. Labels and citations
// name what a researcher recognizes (a page, a source file and its lines, or
// the saved file's own label) and never internal node, asset or hash ids.
import { fileName } from "../../lib/format";
import { doiUrl, type IssueEvidence } from "../../lib/issues";

/** Labels of a run's saved files, by path, as the run's file list names them. */
export type ArtifactLabels = ReadonlyMap<string, string>;

/** "42" or "42–44", or "" without a line. */
function lineRange(evidence: IssueEvidence): string {
  if (!evidence.lineStart) return "";
  return evidence.lineEnd && evidence.lineEnd !== evidence.lineStart
    ? `${evidence.lineStart}–${evidence.lineEnd}`
    : String(evidence.lineStart);
}

/** A saved file's name without folders or extension, when it has no label. */
function fileTitle(path: string): string {
  const name = fileName(path) || path;
  return name.replace(/\.[^.]+$/, "") || name;
}

/** The name of a saved file a citation points to. */
function savedFileName(path: string, labels?: ArtifactLabels): string {
  return labels?.get(path)?.trim() || fileTitle(path);
}

/** The label on an evidence link: its page, file and lines, or what it is. */
export function evidenceLabel(
  evidence: IssueEvidence,
  index: number,
  labels?: ArtifactLabels,
): string {
  const lines = lineRange(evidence);
  if (evidence.page) return `Page ${evidence.page}`;
  if (evidence.sourcePath)
    return `${evidence.sourcePath}${lines ? `:${lines}` : ""}`;
  if (evidence.artifactPath) {
    const name = savedFileName(evidence.artifactPath, labels);
    return lines
      ? `${name}, ${lines.includes("–") ? "lines" : "line"} ${lines}`
      : name;
  }
  return (
    evidence.description || (lines ? `Line ${lines}` : `Source ${index + 1}`)
  );
}

/**
 * A citation for copied or exported text: page, lines, source file, outside
 * source, then the description and the quotation.
 */
export function evidenceCitation(
  item: IssueEvidence,
  labels?: ArtifactLabels,
): string {
  const lines = lineRange(item);
  const references = [
    item.page ? `p. ${item.page}` : "",
    item.sourcePath ? item.sourcePath : "",
    lines ? `${lines.includes("–") ? "lines" : "line"} ${lines}` : "",
    !item.page && !item.sourcePath && item.artifactPath
      ? savedFileName(item.artifactPath, labels)
      : "",
    item.url ?? "",
    item.doi ? doiUrl(item.doi) : "",
    item.publisher ?? "",
    item.accessedAt ? `accessed ${item.accessedAt}` : "",
  ].filter(Boolean);
  const location = references.join(", ") || item.description || "source";
  const description =
    item.description && item.description !== location
      ? ` — ${item.description}`
      : "";
  return `${location}${description}${item.quote ? ` (“${item.quote}”)` : ""}`;
}

/** Internal identifiers of a citation, for a tooltip; never copied or exported. */
export function evidenceIdentifiers(item: IssueEvidence): string {
  return [
    item.nodeId ? `Passage ${item.nodeId}` : "",
    item.assetId ? `Image ${item.assetId}` : "",
    item.artifactPath ? `Saved file ${item.artifactPath}` : "",
    item.sourceHash ? `Source checksum ${item.sourceHash.slice(0, 12)}` : "",
  ]
    .filter(Boolean)
    .join(" · ");
}

/** Whether an evidence link opens something: a page the run saved, or a file. */
export function opensEvidence(
  evidence: IssueEvidence,
  onOpenEvidence: ((evidence: IssueEvidence) => void) | undefined,
  pagesUnavailable: boolean,
): boolean {
  return (
    !!onOpenEvidence &&
    ((!!evidence.page && !pagesUnavailable) || !!evidence.artifactPath)
  );
}
