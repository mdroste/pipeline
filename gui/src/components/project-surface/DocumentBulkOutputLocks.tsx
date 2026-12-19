import { useEffect, useState } from "react";
import type useAgentFileLocks from "../../hooks/useAgentFileLocks";
import { documentType } from "../../lib/documentTypes";
import { documentSourcePath } from "../../lib/project-overview/documentSource";
import {
  documentLockFiles,
  indexDiscoveredPairs,
  outputPathKey,
} from "../../lib/outputLockFiles";
import { discoverOutputs } from "../../lib/projectRoots";
import type { PaperWithRevision } from "../../lib/workbench/researchTypes";
import { workbenchErrorMessage } from "../../lib/workbenchError";
import Button from "../../ui/Button";
import Notice from "../../ui/Notice";
import BulkOutputLocks, { type BulkLockRow } from "./BulkOutputLocks";

export interface DocumentLockReview {
  workspaceId: string;
  root: string;
  rows: (BulkLockRow & { findPair: boolean })[];
  unavailable: number;
  query: string;
  type: string;
  archived: boolean;
}

export function importedLockRows(
  documents: PaperWithRevision[],
  root: string,
  paths: string[],
  overrides: Record<string, string> = {},
) {
  return documents.flatMap((document) => {
    const source =
      overrides[document.paper.id] ?? documentSourcePath(document, root, paths);
    const files = documentLockFiles(document, root, source);
    const path = files?.source || files?.pdf;
    if (!files || !path) return [];
    return [
      {
        documentId: document.paper.id,
        title: document.paper.title,
        type: documentType(document.paper),
        archived: Boolean(document.paper.archived),
        path,
        pdf:
          files.source &&
          files.pdf &&
          outputPathKey(files.source) !== outputPathKey(files.pdf)
            ? files.pdf
            : undefined,
        findPair: Boolean(files.findPair),
      },
    ];
  });
}

export default function DocumentBulkOutputLocks({
  review,
  locks,
  onClose,
  onLocked,
}: {
  review: DocumentLockReview;
  locks: ReturnType<typeof useAgentFileLocks>;
  onClose: () => void;
  onLocked: (count: number) => void;
}) {
  const [result, setResult] = useState<{
    rows: BulkLockRow[];
    notice?: string;
  } | null>(null);
  const [attempt, setAttempt] = useState(0);
  const needsScan = review.rows.some((row) => row.findPair);
  useEffect(() => {
    if (!needsScan) return;
    const controller = new AbortController();
    void discoverOutputs(review.workspaceId, controller.signal)
      .then((scan) => {
        if (controller.signal.aborted) return;
        const pairs = indexDiscoveredPairs(scan.rows);
        const rows = review.rows.map((row) => {
          const match = row.findPair && pairs.get(outputPathKey(row.path));
          return match ? { ...row, path: match.path, pdf: match.pdf } : row;
        });
        setResult({
          rows,
          notice: scan.partial
            ? "Some files couldn't be read. Only the listed paths will be locked."
            : undefined,
        });
      })
      .catch((error) => {
        if (!controller.signal.aborted)
          setResult({
            rows: review.rows,
            notice:
              "Couldn't check for paired files. Only the listed paths will be locked. " +
              workbenchErrorMessage(error),
          });
      });
    return () => controller.abort();
  }, [review, needsScan, attempt]);
  return (
    <BulkOutputLocks
      rows={result?.rows ?? review.rows}
      root={review.root}
      documentFilters={review}
      resolving={needsScan && !result}
      locks={locks}
      onClose={onClose}
      onLocked={onLocked}
      notice={
        <>
          {review.unavailable > 0 && (
            <p className="text-xs text-ink-muted">
              {review.unavailable}{" "}
              {review.unavailable === 1 ? "document has" : "documents have"} no
              linked working file in this project folder.
            </p>
          )}
          {result?.notice && (
            <Notice
              tone="warning"
              role="status"
              action={
                <Button
                  size="sm"
                  onClick={() => {
                    setResult(null);
                    setAttempt((n) => n + 1);
                  }}
                >
                  Retry
                </Button>
              }
            >
              {result.notice}
            </Notice>
          )}
        </>
      }
    />
  );
}
