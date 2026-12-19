// The few details Overview opens in a panel: the project's context (the
// brief and its notes, which keep unsaved drafts across closing), the build
// and review status with what could not be read, and the theory view, which
// has no project view of its own. Everything else opens its project view.
import type { LayoutProps, OverviewPanel } from "./useOverviewData";
import OverviewTheory from "../map/OverviewTheory";
import OverviewDialog, { OverviewPane } from "../OverviewDialog";
import OverviewRows from "../OverviewRows";
import OverviewBrief from "../OverviewBrief";
import OverviewSources from "../OverviewSources";

const TITLES: Record<OverviewPanel, string> = {
  brief: "Project context",
  notes: "Project context",
  draft: "Builds & reviews",
  theory: "Theory",
};

export default function Panels({
  project: props,
  model,
  act,
  panel,
  close,
  noteTarget,
}: LayoutProps & {
  panel: OverviewPanel | null;
  close: () => void;
  noteTarget: { id?: string; request: number };
}) {
  const { data, active = true, onAsk } = props;
  const { signals, reload, loading, derived } = model;
  const draft = derived.find((block) => block.id === "draft");
  return (
    <OverviewDialog
      onClose={close}
      error={props.error}
      onDismissError={props.onDismissError}
      busy={props.busy}
      open={active && panel !== null}
      title={TITLES[panel ?? "brief"]}
    >
      {panel === "theory" && (
        <OverviewTheory rows={model.theory} onAction={act} />
      )}
      <OverviewPane open={active && (panel === "brief" || panel === "notes")}>
        <OverviewBrief
          {...props}
          selectedNoteId={noteTarget.id}
          selectedNoteRequest={noteTarget.request}
          onAsk={(prompt, context) => {
            close();
            onAsk(prompt, context);
          }}
        />
      </OverviewPane>
      <OverviewPane open={active && panel === "draft"}>
        {draft && (
          <OverviewRows
            key={draft.id}
            block={draft}
            busy={loading}
            onAction={act}
            pageSize={6}
          />
        )}
        <OverviewSources
          signals={signals}
          onRefresh={reload}
          tasksPartial={Boolean(data.tasksCursor)}
        />
      </OverviewPane>
    </OverviewDialog>
  );
}
