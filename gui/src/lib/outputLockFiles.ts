import type { PaperWithRevision } from "./workbench/researchTypes";
import { resolveFileLink } from "./fileLinks";
import { isMac, isWindows } from "./platform";
import type { OutputCandidate } from "./projectRoots";

export interface OutputLockFiles {
  title: string;
  source?: string;
  pdf?: string;
  findPair?: boolean;
}

export function discoveredLockFiles(row: OutputCandidate): OutputLockFiles {
  return /\.pdf$/i.test(row.path)
    ? { title: row.title, pdf: row.path }
    : { title: row.title, source: row.path, pdf: row.pdf };
}

/** Look up an unambiguous pair by either full project-relative file path. */
export function indexDiscoveredPairs(rows: OutputCandidate[]) {
  const pairs = new Map<string, OutputCandidate | null>();
  for (const row of rows) {
    if (!row.pdf) continue;
    for (const path of [row.path, row.pdf]) {
      const key = outputPathKey(path);
      pairs.set(key, pairs.has(key) ? null : row);
    }
  }
  return pairs;
}

export function documentLockFiles(
  document: PaperWithRevision,
  root: string | null | undefined,
  source: string | null | undefined,
): OutputLockFiles | null {
  if (!root || !document.revision) return null;
  const revision = document.revision;
  const entry =
    revision.entrypoint && revision.inputKind !== "source_tree"
      ? resolveFileLink("", encodeURIComponent(revision.entrypoint), root)?.path
      : undefined;
  const pdf = entry && /\.pdf$/i.test(entry) ? entry : undefined;
  const workingSource = source || (!pdf ? entry : undefined);
  if (!pdf && !workingSource) return null;
  return {
    title: document.paper.title,
    source: workingSource || undefined,
    pdf,
    findPair:
      !(pdf && workingSource) &&
      /\.(pdf|tex|typ|qmd|rmd|docx|pptx)$/i.test(pdf || workingSource || ""),
  };
}

export function outputPathKey(path: string) {
  return isMac || isWindows ? path.toLowerCase() : path;
}

/** Build the rule index once for all rows of a discovery scan. */
export function indexFileProtection(rules: string[]) {
  const byPath = new Map(rules.map((rule) => [outputPathKey(rule), rule]));
  return (path: string) => {
    const key = outputPathKey(path);
    const direct = byPath.get(key);
    let parent = key;
    while (parent.includes("/")) {
      parent = parent.slice(0, parent.lastIndexOf("/"));
      const folder = byPath.get(parent);
      if (folder) return { direct, folder };
    }
    return { direct, folder: undefined };
  };
}
