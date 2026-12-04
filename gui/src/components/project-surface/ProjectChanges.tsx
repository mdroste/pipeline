import { lazy, Suspense, useState, type ComponentProps } from "react";
import { SegmentedControl } from "../../ui";
import RetainedWorkspaceView from "../RetainedWorkspaceView";
import ProjectEdits from "./ProjectEdits";
import ProjectPage from "./ProjectPage";
import type { SurfaceApi, ProjectTab } from "./shared";

const VersionControl = lazy(() => import("../version-control/VersionControl"));
type Mode = "assistant" | "changes" | "history";

/** One review destination; proposals, saved file changes, and commits keep their own scope. */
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
  return (
    <div className="flex min-h-0 min-w-0 flex-1 flex-col">
      <div className="shrink-0 overflow-x-auto border-b border-line px-3 py-2">
        <SegmentedControl<Mode>
          label="Changes view"
          value={mode}
          options={[
            { value: "assistant", label: "Assistant edits" },
            { value: "changes", label: "Working tree" },
            { value: "history", label: "History" },
          ]}
          onChange={(next) => {
            if (next === "assistant") api.setTab("edits");
            else {
              setGitView(next);
              api.setTab("version-control");
            }
          }}
        />
      </div>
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
          <Suspense fallback={<p>Loading version control…</p>}>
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
