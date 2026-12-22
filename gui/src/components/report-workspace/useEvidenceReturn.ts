// Opening Sources from a finding or an edit, and the way back. Evidence carries its
// quotation into Sources; the toolbar there offers "Back to finding N", which
// returns to the tab it came from. The tab panels keep their scroll position,
// so only focus needs restoring.
import { useCallback, useMemo, useRef, useState } from "react";
import type {
  ArtifactSelectionRequest,
  SourceReturn,
} from "../../lib/artifactTypes";
import type { Issue, IssueEvidence } from "../../lib/issues";
import { reportFindingOrder } from "../../lib/reportPresentation";
import type { OpenPassage } from "../report-viewer/EditsReader";
import { evidenceRequest } from "./FindingsWithSource";
import type { WorkspaceTab } from "./types";

/** The text the reviewers read, saved with every run that has a document. */
const READABLE_DOCUMENT = "context/document.md";

export default function useEvidenceReturn({
  issues,
  paperOrder,
  tab,
  setTab,
  setSourceRequest,
}: {
  issues: Issue[] | null;
  paperOrder: boolean;
  tab: WorkspaceTab;
  setTab: (tab: WorkspaceTab) => void;
  setSourceRequest: (request: ArtifactSelectionRequest) => void;
}) {
  // Report numbers, so "Back to finding 7" names the finding the report calls 7.
  const findingNumbers = useMemo(
    () =>
      new Map(
        reportFindingOrder(issues ?? [], paperOrder).map((issue, index) => [
          issue.id,
          index + 1,
        ]),
      ),
    [issues, paperOrder],
  );
  const [origin, setOrigin] = useState<{
    tab: WorkspaceTab;
    label: string;
    issueId?: string;
  } | null>(null);
  const [findingFocus, setFindingFocus] = useState<{
    key: number;
    id: string;
  } | null>(null);
  // The way back belongs to one visit to Sources.
  if (origin && tab !== "sources") setOrigin(null);
  const currentTab = useRef(tab);
  currentTab.current = tab;
  /** Show a source; from a finding, Sources offers a way back to it. */
  const openSource = useCallback(
    (request: ArtifactSelectionRequest, issue?: Issue) => {
      const number = issue && findingNumbers.get(issue.id);
      setOrigin(
        issue && number
          ? {
              tab: currentTab.current,
              label: `Back to finding ${number}`,
              issueId: issue.id,
            }
          : null,
      );
      setSourceRequest(request);
      setTab("sources");
    },
    [findingNumbers, setSourceRequest, setTab],
  );
  const openEvidence = useCallback(
    (evidence: IssueEvidence, issue?: Issue) => {
      if (!evidence.page && !evidence.artifactPath) return;
      openSource(evidenceRequest(evidence), issue);
    },
    [openSource],
  );
  /** Show where an edit's passage is; without a page, the readable text. */
  const openPassage = useCallback<OpenPassage>(
    ({ page, quote }, edit) => {
      setOrigin({
        tab: currentTab.current,
        label: edit ? `Back to edit ${edit}` : "Back to edits",
      });
      setSourceRequest({
        key: Date.now(),
        page,
        relPath: page ? undefined : READABLE_DOCUMENT,
        quote,
      });
      setTab("sources");
    },
    [setSourceRequest, setTab],
  );
  const returnTo: SourceReturn | null = origin
    ? {
        label: origin.label,
        onReturn: () => {
          setTab(origin.tab);
          if (origin.tab === "issues" && origin.issueId)
            setFindingFocus({ key: Date.now(), id: origin.issueId });
        },
      }
    : null;
  return {
    findingNumbers,
    findingFocus,
    openSource,
    openEvidence,
    openPassage,
    returnTo,
    clearReturn: () => setOrigin(null),
  };
}
