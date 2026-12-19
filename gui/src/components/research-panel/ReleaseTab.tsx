import WorkspaceReleasePanel from "../WorkspaceReleasePanel";
import { useId } from "react";
import { dateTimeLabel } from "../../lib/time";
import Select from "../../ui/Select";
import type { useResearchPanelController } from "./useResearchPanelController";
import type { ConversationSnapshot } from "../../lib/workbench/sessionTypes";
import type { ReviewHandoff } from "../../lib/workbench/releaseTypes";

type Panel = ReturnType<typeof useResearchPanelController>;
type Props = Pick<
  Panel,
  | "workspaceId"
  | "busy"
  | "act"
  | "papers"
  | "selectedPaper"
  | "setProjectPaperId"
> & {
  snapshot: ConversationSnapshot | null;
  releaseView: "all" | "share" | "review";
  onError: (message: string) => void;
  onReviewHandoff?: (handoff: ReviewHandoff) => void;
};

export default function ReleaseTab({
  workspaceId,
  busy,
  act,
  papers,
  selectedPaper,
  setProjectPaperId,
  snapshot,
  releaseView,
  onError,
  onReviewHandoff,
}: Props) {
  const documentLabel = useId();
  return (
    <>
      {(releaseView === "all" || releaseView === "review") && (
        <div className="mb-4 space-y-2 text-ui-label">
          <span id={documentLabel} className="ui-field-label">
            Document to review
          </span>
          <Select
            labelledBy={documentLabel}
            className="w-full"
            value={selectedPaper?.paper.id ?? ""}
            disabled={busy}
            placeholder="Choose a document…"
            onChange={setProjectPaperId}
            options={papers.map((item) => ({
              value: item.paper.id,
              label: item.paper.title,
            }))}
          />
          {selectedPaper?.revision && (
            <span className="block text-ink-muted">
              Saved version from{" "}
              {dateTimeLabel(selectedPaper.revision.capturedAt)}
            </span>
          )}
        </div>
      )}
      <WorkspaceReleasePanel
        snapshot={snapshot}
        workspaceId={workspaceId}
        view={releaseView}
        selectedPaper={selectedPaper}
        busy={busy}
        onAction={(action) => {
          void act(action);
        }}
        onError={onError}
        onReviewHandoff={onReviewHandoff}
      />
    </>
  );
}
