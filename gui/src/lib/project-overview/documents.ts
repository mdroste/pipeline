import type { ProjectHome } from "../projectClient";
import { currentManuscript } from "./manuscript";
import { documentSourcePath } from "./documentSource";
import type { PaperWithRevision } from "../workbench/researchTypes";

/** Resolve only visible documents. Reuse the inventory and the result when
 * moving a document between the heading, recent work and the shelf. */
export function workingSourceResolver(data: ProjectHome, root?: string | null) {
  const resolved = new Map<PaperWithRevision, string | null>();
  let paths: string[] | undefined;
  return (item: PaperWithRevision) => {
    if (!resolved.has(item)) {
      const path =
        data.settings.body.outputSources?.[item.paper.id] ??
        documentSourcePath(
          item,
          root,
          (paths ??= data.inventory?.body.files.map((file) => file.path) ?? []),
        );
      resolved.set(item, path);
    }
    return resolved.get(item) ?? null;
  };
}

/** All layouts share one ordering and exclude superseded or archived cards. */
export function workingDocuments(data: ProjectHome) {
  const primary = currentManuscript(data).paper?.paper.id;
  return data.papers
    .filter((item) => item.revision && !item.paper.archived)
    .sort(
      (a, b) =>
        Number(b.paper.id === primary) - Number(a.paper.id === primary) ||
        Number(Boolean(b.paper.pinned)) - Number(Boolean(a.paper.pinned)) ||
        b.paper.updatedAt.localeCompare(a.paper.updatedAt),
    );
}

/** The prompt behind "Draft a brief from the manuscript". */
export const BRIEF_PROMPT =
  "Read the current version of the paper in this project and propose a short research brief as project notes for me to accept: the research question, the main contribution, and the key identifying assumptions (one note each, in my paper's own terms). Propose them as suggested notes; do not edit any files.";
