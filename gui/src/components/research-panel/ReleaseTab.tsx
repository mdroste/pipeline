import WorkspaceReleasePanel from "../WorkspaceReleasePanel";
import { dateTimeLabel } from "../../lib/time";
import Field from "../../ui/Field";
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
  return (
    <>
      {(releaseView === "all" || releaseView === "review") && (
        <Field
          label="Document to review"
          className="mb-4"
          help={
            selectedPaper?.revision &&
            `Saved version from ${dateTimeLabel(selectedPaper.revision.capturedAt)}`
          }
        >
          {(field) => (
            <Select
              id={field.id}
              labelledBy={field.labelId}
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
          )}
        </Field>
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
