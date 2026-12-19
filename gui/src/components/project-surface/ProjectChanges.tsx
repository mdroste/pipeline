import { lazy, Suspense, useState, type ComponentProps } from "react";
import RetainedWorkspaceView from "../RetainedWorkspaceView";
import { usePageSession } from "../version-control/pageSession";
import ProjectEdits from "./ProjectEdits";
import ProjectPage from "./ProjectPage";
import ProjectSubnav from "./ProjectSubnav";
import Spinner from "../../ui/Spinner";
import type { SurfaceApi, ProjectTab } from "./shared";

const VersionControl = lazy(() => import("../version-control/VersionControl"));
type Mode = "assistant" | "changes" | "history";

/**
 * The Changes section: proposals, saved file changes, and commits keep their
 * own scope. Its tabs use the same header as every other section; the second
 * and third share the `version-control` destination, so links to it keep
 * working and the chosen one is kept here.
 */
export default function ProjectChanges({
  api,
  tab,
  active,
  selectedCheckpointId,
  selectedCheckpointRequest,
  onConversation,
  onAttachFolder,
  onFilesChanged,
}: {
  api: SurfaceApi;
  tab: ProjectTab;
  active: boolean;
  selectedCheckpointId?: string;
  selectedCheckpointRequest?: number;
  onConversation: ComponentProps<typeof ProjectEdits>["onConversation"];
  onAttachFolder: () => void;
  onFilesChanged: () => void;
}) {
  const [gitView, setGitView] = useState<"changes" | "history">("changes");
  const mode: Mode = tab === "edits" ? "assistant" : gitView;
  // The count comes from the last time the folder was read here.
  const [{ state }] = usePageSession(api.workspaceId);
  const changeCount = state?.state === "ready" ? state.files.length : 0;
  const show = (next: Mode) => {
    if (next === "assistant") api.setTab("edits");
    else {
      setGitView(next);
      api.setTab("version-control");
    }
  };
  return (
    <div className="flex min-h-0 min-w-0 flex-1 flex-col">
      {active && (
        <ProjectSubnav
          tab={tab}
          onSelect={api.setTab}
          views={(
            [
              ["assistant", "Assistant edits"],
              [
                "changes",
                changeCount ? `Your changes (${changeCount})` : "Your changes",
              ],
              ["history", "History"],
            ] as const
          ).map(([id, label]) => ({
            id,
            label,
            current: mode === id,
            onSelect: () => show(id),
          }))}
        />
      )}
      <RetainedWorkspaceView active={active && mode === "assistant"}>
        <ProjectPage view="edits">
          <ProjectEdits
            {...api}
            selectedCheckpointId={selectedCheckpointId}
            selectedCheckpointRequest={selectedCheckpointRequest}
            onConversation={onConversation}
          />
        </ProjectPage>
      </RetainedWorkspaceView>
      <RetainedWorkspaceView active={active && mode !== "assistant"}>
        <div className="min-h-0 flex-1">
          <Suspense fallback={<Spinner label="Loading your changes…" />}>
            <VersionControl
              workspaceId={api.workspaceId}
              data={api.data}
              active={active && mode !== "assistant"}
              view={gitView}
              onViewChange={setGitView}
              onAttachFolder={onAttachFolder}
              onFilesChanged={onFilesChanged}
            />
          </Suspense>
        </div>
      </RetainedWorkspaceView>
    </div>
  );
}
