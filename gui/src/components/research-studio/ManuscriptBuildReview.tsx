import CommandReview, { rememberApproval } from "../CommandReview";

// The paper's build approval uses the same exact-command authorization as Jobs,
// with the manuscript's action and settings kept separate from run diagnostics.
import { useEffect, useRef, useState } from "react";
import {
  projectClient,
  type HostExecutionPreview,
} from "../../lib/projectClient";
import { executionClient } from "../../lib/workbench/executionClient";
import type {
  ExecutionProfile,
  ResearchExecution,
} from "../../lib/workbench/executionTypes";
import { ErrorNotice, useAction } from "./shared";

export default function ManuscriptBuildReview({
  profile,
  onQueued,
}: {
  profile: ExecutionProfile;
  onQueued: (job: ResearchExecution) => void;
}) {
  const [preview, setPreview] = useState<HostExecutionPreview | null>(null);
  const { error, busy, run } = useAction();
  const request = useRef(0);
  const review = () =>
    run(async () => {
      setPreview(null);
      const token = ++request.current;
      const next = await projectClient.previewExecution(profile.id);
      if (token === request.current) {
        rememberApproval(next);
        setPreview(next);
      }
    });
  useEffect(() => {
    void review();
    return () => {
      request.current++;
    };
  }, [profile.id, profile.revision]);
  return (
    <div className="manuscript-build-review">
      <ErrorNotice error={error} />
      {preview ? (
        <>
          <CommandReview
            preview={preview}
            target={`Build · ${profile.entrypoint || profile.name || "Manuscript"}`}
            timeout={profile.timeoutSeconds}
          />
          <div className="flex items-center gap-2">
            <button
              className="file-action primary"
              disabled={busy}
              onClick={() =>
                void run(async () => {
                  rememberApproval(
                    await projectClient.authorizeExecution(
                      profile.id,
                      preview.fingerprint,
                    ),
                  );
                  const job = await executionClient.runExecution({
                    profileId: profile.id,
                    sessionId: null,
                    testOnly: profile.testStatus !== "passed",
                    operationId: `manuscript-${crypto.randomUUID()}`,
                  });
                  setPreview(null);
                  onQueued(job);
                })
              }
            >
              {busy ? "Starting…" : "Authorize and build"}
            </button>
            <button
              className="file-action"
              disabled={busy}
              onClick={() => void review()}
            >
              Refresh
            </button>
          </div>
        </>
      ) : (
        <button
          className="file-action"
          disabled={busy}
          onClick={() => void review()}
        >
          {busy ? "Preparing build…" : "Review build"}
        </button>
      )}
    </div>
  );
}
