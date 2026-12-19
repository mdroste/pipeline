import { lazy, Suspense, useState, type ComponentProps } from "react";
import type {
  Workspace,
  ConversationSnapshot,
  SessionSnapshot,
} from "../../lib/workbench/sessionTypes";
import { Sheet, Spinner } from "../../ui";
import ScriptWorkbench from "./ScriptWorkbench";
import ProjectRunDock from "./ProjectRunDock";

const ProjectFiles = lazy(() => import("../file-workspace/ProjectFiles"));
const ResearchPanel = lazy(() => import("../WorkspaceResearchPanel"));

type Props = Omit<
  ComponentProps<typeof ProjectFiles>,
  "onRunFile" | "onShowRun" | "root"
> & {
  workspace: Workspace | null;
  snapshot: ConversationSnapshot | null;
  active: boolean;
  onSnapshot?: (snapshot: SessionSnapshot) => void;
  onError: (message: string) => void;
  onChanged: () => void;
};

/** Keep the editor mounted during run setup, execution, and output inspection. */
export default function ProjectFileWorkspace({
  workspace,
  snapshot,
  active,
  onSnapshot,
  onError,
  onChanged,
  ...files
}: Props) {
  const [setup, setSetup] = useState<{ path: string; request: number }>();
  const [output, setOutput] = useState<{
    path: string;
    runId: string;
    request: number;
  }>();
  const showOutput = (path: string, runId: string) =>
    setOutput((previous) => ({
      path,
      runId,
      request: (previous?.request ?? 0) + 1,
    }));
  return (
    <div className="relative flex min-h-0 min-w-0 flex-1 flex-col">
      <ScriptWorkbench
        key={files.workspaceId}
        workspaceId={files.workspaceId}
        visible={active}
        paths={files.paths}
        root={workspace?.root}
        onRun={() => setOutput(undefined)}
        showProfile={!!output}
      >
        <div className="min-h-0 flex-1">
          <Suspense fallback={<Spinner label="Loading files…" />}>
            <ProjectFiles
              {...files}
              root={workspace?.root}
              onRunFile={(path) => setSetup({ path, request: Date.now() })}
              onShowRun={showOutput}
            />
          </Suspense>
        </div>
        {output && (
          <ProjectRunDock
            key={files.workspaceId}
            workspaceId={files.workspaceId}
            path={output.path}
            runId={output.runId}
            request={output.request}
            active={active}
            onClose={() => setOutput(undefined)}
          />
        )}
      </ScriptWorkbench>
      <Sheet
        open={!!setup}
        onClose={() => setSetup(undefined)}
        title={`Run configuration · ${setup?.path ?? ""}`}
        width={520}
      >
        <Suspense fallback={<Spinner label="Loading run configuration…" />}>
          <ResearchPanel
            embedded
            workspace={workspace}
            snapshot={snapshot}
            active={active && !!setup}
            initialTab="results"
            allowedTabs={["results"]}
            resultsView="profiles"
            initialScript={setup}
            onSnapshot={(next) => onSnapshot?.(next)}
            onError={onError}
            onChanged={onChanged}
            onClose={() => setSetup(undefined)}
            onExecutionStarted={(run) => {
              if (setup) showOutput(setup.path, run.id);
              setSetup(undefined);
            }}
          />
        </Suspense>
      </Sheet>
    </div>
  );
}
