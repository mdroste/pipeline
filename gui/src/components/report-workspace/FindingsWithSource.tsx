// The Findings tab with its source pane. On a wide report, evidence opens in a
// compact source view beside the findings, so checking a quote never leaves
// the finding. A narrower report hands the request to the workspace, which
// switches to Sources and offers a way back.
import {
  useCallback,
  useRef,
  useState,
  type KeyboardEvent,
  type ReactNode,
} from "react";
import useContainerWidth from "../../hooks/useContainerWidth";
import type { ArtifactSelectionRequest } from "../../lib/artifactTypes";
import type { Issue, IssueEvidence } from "../../lib/issues";
import Button from "../../ui/Button";
import { Icon } from "../../ui/icons";
import IconButton from "../../ui/IconButton";
import PaneToolbar from "../../ui/PaneToolbar";
import { useArtifactLabels } from "../report-viewer/artifactLabels";
import { evidenceLabel } from "../report-viewer/evidenceLabel";
import { SourceTitle } from "../artifact-explorer/SourceBars";
import {
  SourceReading,
  SourceReadingButtons,
} from "../artifact-explorer/SourceReading";

/** The report width from which evidence opens beside the findings. */
const SOURCE_PANE_MIN_WIDTH = 1100;

export type OpenEvidence = (evidence: IssueEvidence, issue?: Issue) => void;

/** The request that opens a piece of evidence in a source view. */
export function evidenceRequest(
  evidence: IssueEvidence,
): ArtifactSelectionRequest {
  return {
    key: Date.now(),
    page: evidence.page,
    relPath: evidence.artifactPath,
    line: evidence.lineStart,
    quote: evidence.quote,
  };
}

interface Pane {
  request: ArtifactSelectionRequest;
  evidence: IssueEvidence;
  issue?: Issue;
}

export default function FindingsWithSource({
  table,
  openInSources,
  renderSource,
  findingNumber,
}: {
  /** The findings list, given the handler its evidence links call. */
  table: (openEvidence: OpenEvidence) => ReactNode;
  /** Opens evidence in the Sources tab instead. */
  openInSources: OpenEvidence;
  /** A compact source view for a request. */
  renderSource: (request: ArtifactSelectionRequest) => ReactNode;
  findingNumber: (issue: Issue) => number | undefined;
}) {
  const [frame, width] = useContainerWidth<HTMLDivElement>();
  const wide = (width ?? 0) >= SOURCE_PANE_MIN_WIDTH;
  const wideRef = useRef(wide);
  wideRef.current = wide;
  const [pane, setPane] = useState<Pane | null>(null);
  const opener = useRef<HTMLElement | null>(null);
  // Stable, so the memoized finding rows do not re-render on resize.
  const openEvidence = useCallback<OpenEvidence>(
    (evidence, issue) => {
      if (!wideRef.current) return openInSources(evidence, issue);
      opener.current =
        document.activeElement instanceof HTMLElement
          ? document.activeElement
          : null;
      setPane({ request: evidenceRequest(evidence), evidence, issue });
    },
    [openInSources],
  );
  const close = () => {
    setPane(null);
    requestAnimationFrame(() => opener.current?.focus({ preventScroll: true }));
  };
  const labels = useArtifactLabels();
  const number = pane?.issue ? findingNumber(pane.issue) : undefined;
  const label = pane ? evidenceLabel(pane.evidence, 0, labels) : "";
  return (
    <div ref={frame} className="flex h-full min-h-0">
      <div className="h-full min-w-0 flex-1 overflow-auto">
        {table(openEvidence)}
      </div>
      {pane && wide && (
        <aside
          aria-label={number ? `Source for finding ${number}` : "Source"}
          data-review-tour="source-pane"
          className="flex w-[min(40%,40rem)] shrink-0 flex-col border-l border-line bg-surface"
          onKeyDown={(event: KeyboardEvent) => {
            if (event.key !== "Escape") return;
            event.stopPropagation();
            close();
          }}
        >
          <SourceReading>
            <PaneToolbar>
              <SourceTitle>
                {number ? `Finding ${number} · ${label}` : label}
              </SourceTitle>
              <SourceReadingButtons />
              <Button
                size="sm"
                variant="quiet"
                onClick={() => openInSources(pane.evidence, pane.issue)}
              >
                Open in Sources
              </Button>
              <IconButton label="Close source" size="sm" onClick={close}>
                <Icon name="close" />
              </IconButton>
            </PaneToolbar>
            <div className="min-h-0 flex-1">{renderSource(pane.request)}</div>
          </SourceReading>
        </aside>
      )}
    </div>
  );
}
