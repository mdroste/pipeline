import { useSyncExternalStore } from "react";
import { liveActivityFor, liveStep } from "../../hooks/workspace/liveActivity";
import type { StreamStore } from "../../hooks/workspace/streamStore";
import WorkStatus from "../../ui/WorkStatus";
import "./WorkspaceActivity.css";

/**
 * The line under the last message while a response runs: "Thinking…" until
 * the answer arrives, and the step in progress whenever one is running. The
 * page already announces that the assistant is working, so screen readers
 * hear each new step here, not the thinking line or the answer's text.
 */
export default function WorkspaceLiveActivity({
  stream,
  sessionId,
  streaming,
}: {
  stream: StreamStore;
  sessionId: string | null | undefined;
  /** Answer text is on screen. */
  streaming: boolean;
}) {
  const store = liveActivityFor(stream);
  const step = liveStep(
    useSyncExternalStore(store.subscribe, store.get),
    sessionId,
  );
  return (
    <>
      <span role="status" className="sr-only">
        {step ?? ""}
      </span>
      {(step || !streaming) && (
        <div className="workspace-live-activity" aria-hidden="true">
          <WorkStatus size="row" state="running" label="" />
          <span className="workspace-live-activity-label">
            {step ?? "Thinking…"}
          </span>
        </div>
      )}
    </>
  );
}
