import SetupTab from "./research-panel/SetupTab";
import ResultsTab from "./research-panel/ResultsTab";
import ReleaseTab from "./research-panel/ReleaseTab";
import { useResearchPanelController } from "./research-panel/useResearchPanelController";
import type { ResearchTab } from "./research-panel/types";
import WorkspaceRecipesPanel from "./WorkspaceRecipesPanel";
import Button from "../ui/Button";
import Notice from "../ui/Notice";
import Tabs from "../ui/Tabs";
import type {
  ConversationSnapshot,
  SessionSnapshot,
  Workspace,
} from "../lib/workbench/sessionTypes";
import type { ReviewHandoff } from "../lib/workbench/releaseTypes";
import type { ResearchExecution } from "../lib/workbench/executionTypes";

export default function WorkspaceResearchPanel({
  snapshot,
  onSnapshot,
  onError,
  onReviewHandoff,
  onEditHarness,
  onMove,
  workspace: projectWorkspace,
  initialTab = "setup",
  allowedTabs,
  title = "Research",
  settingsDisabled = false,
  resultsView = "all",
  releaseView = "all",
  active = true,
  onBusy,
  beforeChange,
  onChanged,
  onActionStart,
  initialScript,
  executionTargetId,
  executionTargetRequest,
  onExecutionStarted,
}: {
  snapshot: ConversationSnapshot | null;
  workspace?: Workspace | null;
  initialTab?: ResearchTab;
  allowedTabs?: ResearchTab[];
  /** What the panel is called where it is mounted. */
  title?: string;
  settingsDisabled?: boolean;
  active?: boolean;
  onBusy?: (busy: boolean) => void;
  beforeChange?: () => Promise<void>;
  /** A write here succeeded, so the surrounding project view may need to reload. */
  onChanged?: () => void;
  /** An action started, so an earlier failure no longer applies. */
  onActionStart?: () => void;
  resultsView?: "all" | "runs" | "profiles";
  initialScript?: { path: string; request: number };
  executionTargetId?: string;
  /** Counts requests to open the target, so asking for the same run again
   * opens it again after the researcher closed it. */
  executionTargetRequest?: number;
  onExecutionStarted?: (run: ResearchExecution) => void;
  releaseView?: "all" | "share" | "review";
  onSnapshot: (snapshot: SessionSnapshot) => void;
  onError: (message: string) => void;
  onReviewHandoff?: (handoff: ReviewHandoff) => void;
  /** Opens the full harness editor; the Setup tab is a read-only summary. */
  onEditHarness?: () => void;
  /** Opens the move dialog so an unfiled conversation can be filed in a project. */
  onMove?: () => void;
}) {
  const {
    workspace,
    workspaceId,
    hostPreview,
    setHostPreview,
    tab,
    setTab,
    catalog,
    effective,
    papers,
    setProjectPaperId,
    profiles,
    executions,
    busy,
    profileName,
    setProfileName,
    adapter,
    setAdapter,
    argv,
    setArgv,
    inputs,
    setInputs,
    outputs,
    setOutputs,
    act,
    patchSession,
    selectedPaper,
    successor,
    tabs,
  } = useResearchPanelController({
    snapshot,
    onSnapshot,
    onError,
    workspace: projectWorkspace,
    initialTab,
    active,
    onBusy,
    beforeChange,
    onChanged,
    onActionStart,
  });

  return (
    <section
      aria-label={title}
      className="flex min-h-0 min-w-0 flex-1 flex-col overflow-hidden bg-surface text-ink"
    >
      {(!allowedTabs || allowedTabs.length > 1) && (
        <Tabs
          label="Research views"
          className="mx-4 mb-2 shrink-0"
          value={tab}
          onChange={setTab}
          tabs={tabs
            .filter(([id]) => !allowedTabs || allowedTabs.includes(id))
            .map(([value, label]) => ({ value, label }))}
        />
      )}
      <div className="workspace-research-content min-h-0 min-w-0 flex-1 overflow-auto p-5 text-ui-body">
        {!workspaceId && tab !== "setup" && (
          <Notice
            tone="warning"
            action={
              onMove && (
                <Button size="sm" disabled={busy} onClick={onMove}>
                  Move to project…
                </Button>
              )
            }
          >
            Move this conversation to a project to use guided tasks.
          </Notice>
        )}

        {/* Conversation-scoped quick settings with a full editor for inheritance. */}
        {tab === "setup" && snapshot && effective && catalog && (
          <SetupTab
            workspaceId={workspaceId}
            busy={busy}
            act={act}
            patchSession={patchSession}
            successor={successor}
            snapshot={snapshot}
            effective={effective}
            catalog={catalog}
            settingsDisabled={settingsDisabled}
            onEditHarness={onEditHarness}
          />
        )}

        {tab === "recipes" && snapshot && (
          <fieldset disabled={settingsDisabled}>
            <WorkspaceRecipesPanel
              snapshot={snapshot}
              effectiveMode={effective?.mode}
              onSnapshot={onSnapshot}
              onError={onError}
            />
          </fieldset>
        )}

        {tab === "results" && workspaceId && (
          <ResultsTab
            initialScript={initialScript}
            executionTargetId={executionTargetId}
            executionTargetRequest={executionTargetRequest}
            onExecutionStarted={onExecutionStarted}
            busy={busy}
            act={act}
            workspace={workspace}
            profileName={profileName}
            setProfileName={setProfileName}
            adapter={adapter}
            setAdapter={setAdapter}
            argv={argv}
            setArgv={setArgv}
            inputs={inputs}
            setInputs={setInputs}
            outputs={outputs}
            setOutputs={setOutputs}
            profiles={profiles}
            hostPreview={hostPreview}
            setHostPreview={setHostPreview}
            executions={executions}
            workspaceId={workspaceId}
            snapshot={snapshot}
            resultsView={resultsView}
            onError={onError}
          />
        )}

        {tab === "release" && (
          <ReleaseTab
            workspaceId={workspaceId}
            busy={busy}
            act={act}
            papers={papers}
            selectedPaper={selectedPaper}
            setProjectPaperId={setProjectPaperId}
            snapshot={snapshot}
            releaseView={releaseView}
            onError={onError}
            onReviewHandoff={onReviewHandoff}
          />
        )}
      </div>
    </section>
  );
}
