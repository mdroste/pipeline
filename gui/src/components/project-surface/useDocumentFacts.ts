// Facts for the Documents list that the project snapshot does not carry: how
// many saved versions each document has, and when a review last used it. They
// are read only while the list is shown. A failed read leaves its cells blank
// instead of blocking the list, which already names every document.
import { useEffect, useRef, useState } from "react";
import {
  reviewDocumentId,
  reviewsForProject,
} from "../../lib/project-overview/projectPaths";
import { reviewHistoryClient } from "../../lib/reviewHistoryClient";
import { listProjectReviewLinks } from "../../lib/workbench/releaseClient";
import { researchClient } from "../../lib/workbench/researchClient";
import type { PaperWithRevision } from "../../lib/workbench/researchTypes";

/** Version lists are read a few documents at a time. */
const BATCH = 4;

export interface DocumentFacts {
  /** Saved versions per document id, once read. */
  versions: Record<string, number>;
  /** When the newest review of each document was created (ISO); null until
   *  the review history has been read. */
  reviews: Record<string, string> | null;
}

export default function useDocumentFacts(
  workspaceId: string,
  root: string | null | undefined,
  documents: PaperWithRevision[],
  enabled: boolean,
): DocumentFacts {
  const [versions, setVersions] = useState<Record<string, number>>({});
  const [reviews, setReviews] = useState<Record<string, string> | null>(null);
  const listed = useRef(documents);
  listed.current = documents;
  // A new version or a rename changes updatedAt, so the counts are reread.
  const key = documents
    .map(({ paper }) => `${paper.id}@${paper.updatedAt}`)
    .join("|");
  useEffect(() => {
    if (!enabled || !key) return;
    let live = true;
    const ids = listed.current.map(({ paper }) => paper.id);
    void (async () => {
      for (let start = 0; start < ids.length && live; start += BATCH) {
        const batch = ids.slice(start, start + BATCH);
        const results = await Promise.allSettled(
          batch.map((id) => researchClient.documentVersions(workspaceId, id)),
        );
        if (!live) return;
        setVersions((old) => {
          const next = { ...old };
          results.forEach((result, index) => {
            if (result.status === "fulfilled" && Array.isArray(result.value))
              next[batch[index]] = result.value.length;
          });
          return next;
        });
      }
    })();
    return () => {
      live = false;
    };
  }, [workspaceId, key, enabled]);
  useEffect(() => {
    if (!enabled) return;
    let live = true;
    void Promise.all([
      reviewHistoryClient.list(),
      listProjectReviewLinks(workspaceId),
    ])
      .then(([runs, links]) => {
        if (!live || !Array.isArray(runs)) return;
        const latest: Record<string, string> = {};
        for (const run of reviewsForProject(runs, root ?? null, links)) {
          const id = reviewDocumentId(run, links);
          if (id && (!latest[id] || run.created > latest[id]))
            latest[id] = run.created;
        }
        setReviews(latest);
      })
      .catch(() => undefined);
    return () => {
      live = false;
    };
  }, [workspaceId, root, enabled]);
  return { versions, reviews };
}
